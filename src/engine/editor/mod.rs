//! Pure-logic edit-mode state machine, hit-testing, alignment snapping, and default factories.
//!
//! Zero GPUI dependency — every interaction rule in `docs/edit-mode.md` is unit-tested directly.

mod factory;
mod hit_test;
mod search;
mod snap;

pub use factory::*;
pub use hit_test::*;
pub use search::*;
pub use snap::*;

use std::collections::{HashMap, HashSet};

use crate::model::{
    Board, CodeLang, EdgeId, FreeContent, FreeElement, FreeId, Node, NodeContent, NodeId,
    ShapeKind, Side, StyleId, TextSize,
};

use super::camera::{Camera, Point2, Rect};
use super::geometry::EdgeGeometry;

/// Screen-pixel threshold for alignment snapping (`docs/edit-mode.md`).
pub const SNAP_THRESHOLD_SCREEN_PX: f32 = 6.0;
/// World-pixel extension added to each end of an alignment guide line.
pub const SNAP_GUIDE_EXTEND_PX: f32 = 20.0;
/// Screen-pixel hit distance from an edge curve.
pub const EDGE_HIT_DISTANCE_SCREEN_PX: f32 = 9.0;
/// Screen-pixel hit band around a `Frame` border so interior clicks pass through.
pub const FRAME_BORDER_HIT_SCREEN_PX: f32 = 14.0;
/// Screen-pixel drag threshold before a pointer drag counts as a move (and records undo).
pub const DRAG_MOVE_THRESHOLD_SCREEN_PX: f32 = 2.0;
/// Screen-pixel drag threshold before dragging from a connection port starts drawing a wire.
pub const PORT_DRAG_THRESHOLD_SCREEN_PX: f32 = 6.0;
/// Inward screen-pixel reach of each corner resize landing pad (covers rounded corners cleanly).
pub const RESIZE_CORNER_INWARD_SCREEN_PX: f32 = 12.0;
/// Outward screen-pixel reach of each corner resize landing pad (covers outer selection ring + margin).
pub const RESIZE_CORNER_OUTWARD_SCREEN_PX: f32 = 12.0;
/// Inward screen-pixel reach of each straight edge resize band.
pub const RESIZE_EDGE_INWARD_SCREEN_PX: f32 = 8.0;

/// Zoom-adaptive screen-pixel diameter of each floating connection port dot (`6.5px` zoomed out → `12px` zoomed in).
pub fn port_diameter_screen_px(cam_s: f32) -> f32 {
    (11.5 * cam_s.max(0.05).sqrt()).clamp(6.5, 12.0)
}

/// Zoom-adaptive screen-pixel outward distance from a card's border to its 4 floating port centers.
/// Scales smoothly with zoom so ports pull snugly toward the card in overview instead of orbiting far away.
pub fn port_outset_screen_px(cam_s: f32) -> f32 {
    (18.0 * cam_s.max(0.05).sqrt()).clamp(10.0, 20.0)
}

/// Zoom-adaptive screen-pixel hit radius around each floating connection port center.
pub fn port_hit_radius_screen_px(cam_s: f32) -> f32 {
    (port_diameter_screen_px(cam_s) * 0.5 + 3.0).clamp(5.5, 9.0)
}

/// Zoom-adaptive screen-pixel outward reach of each straight edge resize band (always covers the +2px
/// selection outline while staying cleanly clear of the floating port hit zone).
pub fn resize_edge_outward_screen_px(cam_s: f32) -> f32 {
    (port_outset_screen_px(cam_s) - port_hit_radius_screen_px(cam_s) - 1.0).clamp(5.0, 10.0)
}

/// Unified 8-direction resize handle for any single-selected resizable element (`Node`, `Frame`, `Shape`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    NorthWest,
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
}

impl ResizeHandle {
    /// The 4 visible corner handles (clockwise from top-left).
    pub const CORNERS: [Self; 4] = [
        Self::NorthWest,
        Self::NorthEast,
        Self::SouthEast,
        Self::SouthWest,
    ];

    /// World-space position of this handle on an axis-aligned `rect`.
    pub fn anchor_point(self, rect: Rect) -> Point2 {
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        match self {
            Self::NorthWest => Point2::new(rect.x, rect.y),
            Self::North => Point2::new(cx, rect.y),
            Self::NorthEast => Point2::new(rect.right(), rect.y),
            Self::East => Point2::new(rect.right(), cy),
            Self::SouthEast => Point2::new(rect.right(), rect.bottom()),
            Self::South => Point2::new(cx, rect.bottom()),
            Self::SouthWest => Point2::new(rect.x, rect.bottom()),
            Self::West => Point2::new(rect.x, cy),
        }
    }

    pub const fn moves_left(self) -> bool {
        matches!(self, Self::NorthWest | Self::West | Self::SouthWest)
    }

    pub const fn moves_right(self) -> bool {
        matches!(self, Self::NorthEast | Self::East | Self::SouthEast)
    }

    pub const fn moves_top(self) -> bool {
        matches!(self, Self::NorthWest | Self::North | Self::NorthEast)
    }

    pub const fn moves_bottom(self) -> bool {
        matches!(self, Self::SouthWest | Self::South | Self::SouthEast)
    }
}

/// Active tool in the edit-mode vertical toolbar (`docs/edit-mode.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditTool {
    #[default]
    Select,
    Text,
    Image,
    Video,
    Code,
    Sticky,
    Stat,
    Bar,
    Stamp,
    Label,
    Frame,
    Shape,
}

impl EditTool {
    /// Whether clicking the canvas with this tool places a new element.
    pub const fn is_creation_tool(self) -> bool {
        !matches!(self, Self::Select)
    }

    /// Whether this tool is one of the compact cards tucked under `+`.
    pub const fn is_widget_tool(self) -> bool {
        matches!(self, Self::Video | Self::Stat | Self::Bar | Self::Stamp)
    }
}

/// A selectable canvas entity participating in ordered multi-selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Selectable {
    Node(NodeId),
    Free(FreeId),
}

/// Result of hit-testing a screen-space pointer position in edit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Port(NodeId, Side),
    Resize(Selectable, ResizeHandle),
    Node(NodeId),
    Free(FreeId),
    Edge(EdgeId),
    Empty,
}

/// One alignment or equal-spacing snap guide (`#FF2D55`, 1 screen px) in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnapGuide {
    Vertical { x: f32, y1: f32, y2: f32 },
    Horizontal { y: f32, x1: f32, x2: f32 },
    /// Equal horizontal gap ruler (`|———|`) spanning `x1..x2` at vertical position `y`.
    SpacingX { x1: f32, x2: f32, y: f32 },
    /// Equal vertical gap ruler (`|———|`) spanning `y1..y2` at horizontal position `x`.
    SpacingY { y1: f32, y2: f32, x: f32 },
}

/// Outcome of [`compute_snap`]: adjusted world delta and visible alignment guides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SnapResult {
    pub dx: f32,
    pub dy: f32,
    pub guides: Vec<SnapGuide>,
}

/// Pure edit-mode UI state (never persisted in undo snapshots per `docs/edit-mode.md`).
#[derive(Debug, Clone, Default)]
pub struct EditorState {
    pub tool: EditTool,
    /// Ordered multi-selection of nodes and free elements (click order drives `L` chain connect).
    pub selected: Vec<Selectable>,
    /// Single selected edge (mutually exclusive with `selected`).
    pub selected_edge: Option<EdgeId>,
    pub hovered_edge: Option<EdgeId>,
    pub hovered_port: Option<(NodeId, Side)>,
    pub hovered_resize: Option<(Selectable, ResizeHandle)>,
}

impl EditorState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_tool(&mut self, tool: EditTool) {
        self.tool = tool;
    }

    pub fn is_node_selected(&self, id: NodeId) -> bool {
        self.selected.contains(&Selectable::Node(id))
    }

    pub fn is_free_selected(&self, id: FreeId) -> bool {
        self.selected.contains(&Selectable::Free(id))
    }

    pub fn is_edge_selected(&self, id: EdgeId) -> bool {
        self.selected_edge == Some(id)
    }

    pub fn is_empty_selection(&self) -> bool {
        self.selected.is_empty() && self.selected_edge.is_none()
    }

    /// Return all selected node IDs in exact selection order (used by `L` chain connect).
    pub fn selected_nodes(&self) -> Vec<NodeId> {
        self.selected
            .iter()
            .filter_map(|item| match item {
                Selectable::Node(id) => Some(*id),
                Selectable::Free(_) => None,
            })
            .collect()
    }

    /// Return all selected free-element IDs in exact selection order.
    pub fn selected_frees(&self) -> Vec<FreeId> {
        self.selected
            .iter()
            .filter_map(|item| match item {
                Selectable::Free(id) => Some(*id),
                Selectable::Node(_) => None,
            })
            .collect()
    }

    /// Return the node ID if and only if that single node is the entire selection.
    pub fn single_selected_node(&self) -> Option<NodeId> {
        if self.selected.len() == 1
            && self.selected_edge.is_none()
            && let Selectable::Node(id) = self.selected[0]
        {
            Some(id)
        } else {
            None
        }
    }

    /// Return the free-element ID if and only if that single free element is the entire selection.
    pub fn single_selected_free(&self) -> Option<FreeId> {
        if self.selected.len() == 1
            && self.selected_edge.is_none()
            && let Selectable::Free(id) = self.selected[0]
        {
            Some(id)
        } else {
            None
        }
    }

    /// Whether the 4 side connection ports should be shown for `node_id` (only when single-selected).
    pub fn ports_visible_for_node(&self, node_id: NodeId) -> bool {
        self.single_selected_node() == Some(node_id)
    }

    /// Select exactly one canvas item (replacing any previous selection or edge selection).
    pub fn select_only(&mut self, item: Selectable) {
        self.selected.clear();
        self.selected.push(item);
        self.selected_edge = None;
    }

    /// Replace selection with all items from `items` (e.g. `⌘A` Select All).
    pub fn select_many(&mut self, items: impl IntoIterator<Item = Selectable>) {
        self.selected.clear();
        self.selected.extend(items);
        self.selected_edge = None;
    }

    /// Toggle `item` in multi-selection (`Shift+click`), preserving existing selection order.
    pub fn toggle_select(&mut self, item: Selectable) {
        self.selected_edge = None;
        if let Some(pos) = self.selected.iter().position(|x| *x == item) {
            self.selected.remove(pos);
        } else {
            self.selected.push(item);
        }
    }

    /// Select a single edge (clears node/free selection).
    pub fn select_edge(&mut self, id: EdgeId) {
        self.selected.clear();
        self.selected_edge = Some(id);
    }

    /// Clear all node, free-element, and edge selections.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.selected_edge = None;
    }

    /// Handle `Esc` in edit mode: clear selection and return to [`EditTool::Select`].
    /// Returns `true` if any state changed.
    pub fn escape(&mut self) -> bool {
        let changed = !self.is_empty_selection() || self.tool != EditTool::Select;
        self.clear_selection();
        self.tool = EditTool::Select;
        changed
    }

    /// Drop any selected or hovered IDs that no longer exist in `board` (e.g. after delete/undo).
    pub fn prune_missing(&mut self, board: &Board) {
        self.selected.retain(|item| match item {
            Selectable::Node(id) => board.node(*id).is_some(),
            Selectable::Free(id) => board.free(*id).is_some(),
        });
        if let Some(eid) = self.selected_edge
            && board.edge(eid).is_none()
        {
            self.selected_edge = None;
        }
        if let Some(eid) = self.hovered_edge
            && board.edge(eid).is_none()
        {
            self.hovered_edge = None;
        }
        if let Some((nid, _)) = self.hovered_port
            && board.node(nid).is_none()
        {
            self.hovered_port = None;
        }
        if let Some((item, _)) = self.hovered_resize {
            let exists = match item {
                Selectable::Node(nid) => board.node(nid).is_some(),
                Selectable::Free(fid) => board.free(fid).is_some(),
            };
            if !exists {
                self.hovered_resize = None;
            }
        }
    }

    /// World-space union bounding rectangle of all selected nodes and free elements.
    pub fn selection_bounds(
        &self,
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
    ) -> Option<Rect> {
        let iter = self.selected.iter().filter_map(|item| match item {
            Selectable::Node(id) => node_rects.get(id).copied(),
            Selectable::Free(id) => board
                .free(*id)
                .map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0))),
        });
        Rect::union_all(iter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::compute_edges;
    use crate::model::sample::{sample_board, sample_edge_id, sample_free_id, sample_node_id};

    fn sample_rects(board: &Board) -> HashMap<NodeId, Rect> {
        board
            .nodes
            .iter()
            .map(|n| (n.id, Rect::new(n.x, n.y, n.w, n.min_h)))
            .collect()
    }

    #[test]
    fn ordered_selection_toggle_edge_exclusivity_and_prune() {
        let board = sample_board();
        let n0 = sample_node_id(0);
        let n1 = sample_node_id(1);
        let n2 = sample_node_id(2);
        let f0 = sample_free_id(100);
        let e0 = sample_edge_id(0);

        let mut ed = EditorState::new();
        assert!(ed.is_empty_selection());

        // Shift-click preserves exact click order (n2 -> n0 -> n1).
        ed.select_only(Selectable::Node(n2));
        assert_eq!(ed.single_selected_node(), Some(n2));
        assert!(ed.ports_visible_for_node(n2));

        ed.toggle_select(Selectable::Node(n0));
        ed.toggle_select(Selectable::Free(f0));
        ed.toggle_select(Selectable::Node(n1));
        assert_eq!(ed.selected_nodes(), vec![n2, n0, n1]);
        assert_eq!(ed.selected_frees(), vec![f0]);
        assert_eq!(ed.single_selected_node(), None);

        // Removing middle item keeps order of remaining items.
        ed.toggle_select(Selectable::Node(n0));
        assert_eq!(ed.selected_nodes(), vec![n2, n1]);

        // Selecting an edge clears node/free selection; selecting a node clears edge.
        ed.select_edge(e0);
        assert!(ed.is_edge_selected(e0));
        assert!(ed.selected.is_empty());
        ed.select_only(Selectable::Node(n0));
        assert_eq!(ed.selected_edge, None);

        // Esc clears selection and resets creation tool to Select.
        ed.set_tool(EditTool::Code);
        assert!(ed.escape());
        assert!(ed.is_empty_selection());
        assert_eq!(ed.tool, EditTool::Select);
        assert!(!ed.escape());

        // Prune drops missing IDs safely.
        let ghost = NodeId::new();
        ed.select_only(Selectable::Node(ghost));
        ed.prune_missing(&board);
        assert!(ed.is_empty_selection());
    }

    #[test]
    fn frame_hit_test_hits_interior_border_and_title_pill_while_cards_on_top_win() {
        let board = sample_board();
        let rects = sample_rects(&board);
        let edges = compute_edges(&board, &rects);
        let ed = EditorState::new();
        let cam = Camera::new(1.0, 0.0, 0.0);
        let frame_id = sample_free_id(100);
        let frame = board.free(frame_id).unwrap();

        // Interior empty point hits the frame so users can click & drag from its middle.
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x + frame.w * 0.5, frame.y + frame.h * 0.5),
            1.0
        ));
        // Point on the left border and top-left title pill both hit.
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x - 4.0, frame.y + 300.0),
            1.0
        ));
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x + 40.0, frame.y),
            1.0
        ));
        // Well outside the frame does not hit.
        assert!(!hit_test_frame(
            frame,
            Point2::new(frame.x - 30.0, frame.y + 300.0),
            1.0
        ));
        // Empty margin inside the frame resolves to the Frame via full hit_test,
        // while a card sitting inside the frame still wins over the Frame.
        assert_eq!(
            hit_test(
                &board,
                &rects,
                &edges,
                &ed,
                cam,
                Point2::new(frame.x + 12.0, frame.y + 12.0),
            ),
            HitTarget::Free(frame_id)
        );
        let inner_card_id = sample_node_id(2);
        let inner_card_center = rects[&inner_card_id].center();
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, inner_card_center),
            HitTarget::Node(inner_card_id)
        );
    }

    #[test]
    fn hit_test_respects_ports_rotated_sticky_edges_and_layer_priority() {
        let board = sample_board();
        let rects = sample_rects(&board);
        let edges = compute_edges(&board, &rects);
        let cam = Camera::new(1.0, 0.0, 0.0);

        let mut ed = EditorState::new();
        let n0 = sample_node_id(0);
        let n1 = sample_node_id(1); // Sticky rotated -2.5 deg at (-140, 400, 340x210)

        // Clicking inside title card hits node 0.
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, Point2::new(50.0, 0.0)),
            HitTarget::Node(n0)
        );

        // Selecting node 0 exposes its 4 outer floating ports; clicking right floating port hits Right port.
        ed.select_only(Selectable::Node(n0));
        let right_port = node_port_world_pos(rects[&n0], 0.0, Side::Right, cam.s);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, right_port),
            HitTarget::Port(n0, Side::Right)
        );

        // Locking a Frame + 2 cards exposes 4 floating ports on the outer union bounds of the group.
        let gid = uuid::Uuid::from_u128(999);
        let mut locked_board = board.clone();
        for n in &mut locked_board.nodes {
            if n.id == n0 || n.id == n1 {
                n.group_id = Some(gid);
            }
        }
        if let Some(f) = locked_board.frees.first_mut() {
            f.group_id = Some(gid);
        }
        let mut locked_ed = EditorState::new();
        locked_ed.select_many(expand_item_group(&locked_board, Selectable::Node(n0)));
        let (anchor, grp_rect, rot) =
            active_port_source(&locked_board, &rects, &locked_ed).expect("locked group ports");
        assert_eq!(rot, 0.0);
        let grp_right = node_port_world_pos(grp_rect, 0.0, Side::Right, cam.s);
        assert_eq!(
            hit_test(&locked_board, &rects, &edges, &locked_ed, cam, grp_right),
            HitTarget::Port(anchor, Side::Right)
        );

        // Clicking center of rotated sticky note hits n1.
        let sticky_center = rects[&n1].center();
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, sticky_center),
            HitTarget::Node(n1)
        );

        // Clicking an edge midpoint hits that edge.
        let first_edge = &edges[0];
        let mid_pt = first_edge.samples[first_edge.samples.len() / 2];
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, mid_pt),
            HitTarget::Edge(first_edge.edge_id)
        );

        // Clicking empty far canvas returns Empty.
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, Point2::new(-999.0, -999.0)),
            HitTarget::Empty
        );
    }

    #[test]
    fn alignment_snapping_snaps_within_6px_excludes_shapes_and_respects_cmd_disable() {
        let mut board = Board::empty(crate::model::TemplateId::Beige);
        let a = Node {
            id: sample_node_id(0),
            x: 100.0,
            y: 100.0,
            w: 200.0,
            min_h: 120.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: "# A".into(),
            },
        };
        let b = Node {
            id: sample_node_id(1),
            x: 400.0,
            y: 300.0,
            w: 200.0,
            min_h: 120.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: "# B".into(),
            },
        };
        let shape = FreeElement {
            id: sample_free_id(1),
            x: 103.0,
            y: 500.0,
            w: 200.0,
            h: 100.0,
            group_id: None,
            content: FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        };
        board.nodes = vec![a.clone(), b.clone()];
        board.frees = vec![shape];
        let rects = sample_rects(&board);

        // Dragging B to x = 104 (4px from A's left edge x=100) snaps dx = -4 and emits a vertical guide.
        let proposed = Rect::new(104.0, 290.0, 200.0, 120.0);
        let res = compute_snap(
            &board,
            &rects,
            &[Selectable::Node(b.id)],
            proposed,
            1.0,
            false,
        );
        assert!((res.dx - (-4.0)).abs() < 1e-4);
        assert_eq!(res.dy, 0.0);
        assert_eq!(res.guides.len(), 1);
        assert_eq!(
            res.guides[0],
            SnapGuide::Vertical {
                x: 100.0,
                y1: 100.0 - SNAP_GUIDE_EXTEND_PX,
                y2: 410.0 + SNAP_GUIDE_EXTEND_PX,
            }
        );

        // Holding Cmd disables snapping completely.
        let disabled = compute_snap(
            &board,
            &rects,
            &[Selectable::Node(b.id)],
            proposed,
            1.0,
            true,
        );
        assert_eq!(disabled, SnapResult::default());

        // Shapes must NOT act as snap targets (test near shape x=103 after removing A).
        board.nodes.retain(|n| n.id == b.id);
        let rects_no_a = sample_rects(&board);
        let near_shape = compute_snap(
            &board,
            &rects_no_a,
            &[Selectable::Node(b.id)],
            Rect::new(104.0, 290.0, 200.0, 120.0),
            1.0,
            false,
        );
        assert_eq!(near_shape, SnapResult::default());
    }

    #[test]
    fn equal_spacing_snaps_horizontal_vertical_and_centered_with_guides() {
        let make_node = |idx: u128, x: f32, y: f32, w: f32, h: f32| Node {
            id: sample_node_id(idx),
            x,
            y,
            w,
            min_h: h,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Sticky {
                markdown: format!("# N{idx}"),
            },
        };
        let mut board = Board::empty(crate::model::TemplateId::Beige);
        // Three cards in a row with different widths: A=[0..100], B=[140..280] (gap AB=40), C dragged.
        let a = make_node(1, 0.0, 100.0, 100.0, 120.0);
        let b = make_node(2, 140.0, 100.0, 140.0, 120.0);
        let c = make_node(3, 500.0, 100.0, 110.0, 120.0);
        // Enclosing Frame should be ignored by equal-spacing calculations.
        let frame = FreeElement {
            id: sample_free_id(9),
            x: -40.0,
            y: 60.0,
            w: 700.0,
            h: 200.0,
            group_id: None,
            content: FreeContent::Frame {
                title: "Group".into(),
                style: StyleId::default_slot(),
            },
        };
        board.nodes = vec![a.clone(), b.clone(), c.clone()];
        board.frees = vec![frame];
        let rects = sample_rects(&board);

        // 1) Extend right (`A — B — [C]`): B.right=280, desired C.x=320; drag C to (323, 102).
        // Y also snaps top edge to 100 (dy=-2) while X snaps equal spacing (dx=-3).
        let res_right = compute_snap(
            &board,
            &rects,
            &[Selectable::Node(c.id)],
            Rect::new(323.0, 102.0, 110.0, 120.0),
            1.0,
            false,
        );
        assert!((res_right.dx - (-3.0)).abs() < 1e-4);
        assert!((res_right.dy - (-2.0)).abs() < 1e-4);
        assert!(res_right.guides.contains(&SnapGuide::SpacingX {
            x1: 100.0,
            x2: 140.0,
            y: 160.0,
        }));
        assert!(res_right.guides.contains(&SnapGuide::SpacingX {
            x1: 280.0,
            x2: 320.0,
            y: 160.0,
        }));

        // 2) Extend left (`[C] — A — B`): A.x=0, gap AB=40, C.w=110 -> desired C.x=-150.
        let res_left = compute_snap(
            &board,
            &rects,
            &[Selectable::Node(c.id)],
            Rect::new(-147.0, 100.0, 110.0, 120.0),
            1.0,
            false,
        );
        assert!((res_left.dx - (-3.0)).abs() < 1e-4);
        assert!(res_left.guides.contains(&SnapGuide::SpacingX {
            x1: -40.0,
            x2: 0.0,
            y: 160.0,
        }));
        assert!(res_left.guides.contains(&SnapGuide::SpacingX {
            x1: 100.0,
            x2: 140.0,
            y: 160.0,
        }));

        // 3) Center between (`A — [B] — C`): A=[0..100], C=[300..410], B.w=120 -> space=200, gap=40 -> B.x=140.
        let c_fixed = make_node(3, 300.0, 100.0, 110.0, 120.0);
        board.nodes = vec![a.clone(), make_node(2, 144.0, 100.0, 120.0, 120.0), c_fixed];
        let rects_mid = sample_rects(&board);
        let res_mid = compute_snap(
            &board,
            &rects_mid,
            &[Selectable::Node(b.id)],
            Rect::new(144.0, 100.0, 120.0, 120.0),
            1.0,
            false,
        );
        assert!((res_mid.dx - (-4.0)).abs() < 1e-4);
        assert!(res_mid.guides.contains(&SnapGuide::SpacingX {
            x1: 100.0,
            x2: 140.0,
            y: 160.0,
        }));
        assert!(res_mid.guides.contains(&SnapGuide::SpacingX {
            x1: 260.0,
            x2: 300.0,
            y: 160.0,
        }));

        // 4) Vertical extend down (`A / B / [C]`): A.y=0..100, B.y=130..230 (gap=30), C dragged to y=264 -> snaps to 260.
        let va = make_node(1, 100.0, 0.0, 200.0, 100.0);
        let vb = make_node(2, 100.0, 130.0, 200.0, 100.0);
        let vc = make_node(3, 100.0, 264.0, 200.0, 100.0);
        board.nodes = vec![va, vb, vc.clone()];
        let vrects = sample_rects(&board);
        let res_v = compute_snap(
            &board,
            &vrects,
            &[Selectable::Node(vc.id)],
            Rect::new(100.0, 264.0, 200.0, 100.0),
            1.0,
            false,
        );
        assert!((res_v.dy - (-4.0)).abs() < 1e-4);
        assert!(res_v.guides.contains(&SnapGuide::SpacingY {
            y1: 100.0,
            y2: 130.0,
            x: 200.0,
        }));
        assert!(res_v.guides.contains(&SnapGuide::SpacingY {
            y1: 230.0,
            y2: 260.0,
            x: 200.0,
        }));
    }

    #[test]
    fn default_factories_match_edit_mode_spec() {
        let p = Point2::new(500.0, 400.0);
        let text = default_node_for_tool(EditTool::Text, p, true).unwrap();
        assert_eq!(text.w, 400.0);
        assert_eq!(text.display_name(), "新的要点");

        // Drag-to-empty places top edge 30px above drop point.
        let code = default_node_for_tool(EditTool::Code, p, false).unwrap();
        assert_eq!(code.w, 460.0);
        assert_eq!(code.y, 370.0);
        assert_eq!(code.style, StyleId::dark());

        let sticky = default_node_for_tool(EditTool::Sticky, p, true).unwrap();
        assert_eq!(sticky.w, 300.0);
        assert_eq!(sticky.rotation, -2.0);

        let frame = default_free_for_tool(EditTool::Frame, p).unwrap();
        assert_eq!((frame.w, frame.h), (520.0, 360.0));
        assert!(default_node_for_tool(EditTool::Select, p, true).is_none());
    }

    #[test]
    fn resize_hit_test_and_geometry_respect_ports_frames_and_clamping() {
        let board = sample_board();
        let rects = sample_rects(&board);
        let edges = compute_edges(&board, &rects);
        let cam = Camera::new(1.0, 0.0, 0.0);

        // 1. Selected Frame exposes 8 corner + edge-midpoint handles; title pill still drags/moves.
        let mut ed = EditorState::new();
        let fid = sample_free_id(100);
        let frame = board.free(fid).unwrap();
        ed.select_only(Selectable::Free(fid));

        let south_pt = Point2::new(frame.x + frame.w * 0.5, frame.y + frame.h);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, south_pt),
            HitTarget::Resize(Selectable::Free(fid), ResizeHandle::South)
        );
        let se_pt = Point2::new(frame.x + frame.w, frame.y + frame.h);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, se_pt),
            HitTarget::Resize(Selectable::Free(fid), ResizeHandle::SouthEast)
        );
        // Clicking the title pill still hits the Frame itself (for moving), not a resize handle.
        let pill_pt = Point2::new(frame.x + 40.0, frame.y);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, pill_pt),
            HitTarget::Free(fid)
        );

        // 2. Selected Card uses the exact same 4-corner + 4-edge resize model, with zero conflict
        //    against the outer floating connection ports (18px outside border).
        let n0 = sample_node_id(0);
        let r0 = rects[&n0];
        ed.select_only(Selectable::Node(n0));
        let port_right = node_port_world_pos(r0, 0.0, Side::Right, cam.s);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, port_right),
            HitTarget::Port(n0, Side::Right)
        );
        // Right edge midpoint and outer blue-outline zone (+7px at 100%) are clean East resize (not blocked by port!).
        let right_border_mid = Point2::new(r0.right(), r0.y + r0.h * 0.5);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, right_border_mid),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::East)
        );
        let right_outer_ring = Point2::new(r0.right() + 7.0, r0.y + r0.h * 0.5);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, right_outer_ring),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::East)
        );
        // Zoomed-out (35% overview): ports pull closer & shrink proportionally while border resize still hits cleanly.
        let zoom_out = Camera::new(0.35, 0.0, 0.0);
        assert!(port_outset_screen_px(0.35) < 12.0);
        assert!(port_diameter_screen_px(0.35) < 8.0);
        let port_right_zo_screen =
            zoom_out.world_to_screen(node_port_world_pos(r0, 0.0, Side::Right, zoom_out.s));
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, zoom_out, port_right_zo_screen),
            HitTarget::Port(n0, Side::Right)
        );
        let border_right_zo_screen = zoom_out.world_to_screen(right_border_mid);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, zoom_out, border_right_zo_screen),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::East)
        );
        // Bottom-right corner (including rounded-corner interior offset -9px, -9px) hits SouthEast resize!
        let card_se = Point2::new(r0.right(), r0.bottom());
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, card_se),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::SouthEast)
        );
        let card_se_rounded = Point2::new(r0.right() - 9.0, r0.bottom() - 9.0);
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, card_se_rounded),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::SouthEast)
        );
        // Bottom edge of card hits South vertical resize!
        let card_south = Point2::new(r0.x + r0.w * 0.5, r0.bottom());
        assert_eq!(
            hit_test(&board, &rects, &edges, &ed, cam, card_south),
            HitTarget::Resize(Selectable::Node(n0), ResizeHandle::South)
        );

        // 3. compute_resized_rect anchors opposite edges and clamps cleanly.
        let base = Rect::new(100.0, 200.0, 300.0, 200.0);
        let stretched_south =
            compute_resized_rect(base, ResizeHandle::South, 50.0, 120.0, 160.0, 100.0, None);
        assert_eq!(stretched_south, Rect::new(100.0, 200.0, 300.0, 320.0));

        let shrunk_west =
            compute_resized_rect(base, ResizeHandle::West, 250.0, 0.0, 200.0, 100.0, Some(900.0));
        assert_eq!(shrunk_west, Rect::new(200.0, 200.0, 200.0, 200.0));
    }

    #[test]
    fn smart_paste_classifies_code_json_markdown_and_plain_text() {
        // 1. Fenced code block respects language hint.
        let fenced = classify_pasted_text("```rs\nfn main() {\n    println!(\"hi\");\n}\n```");
        assert_eq!(
            fenced,
            PastedTextKind::Code {
                lang: CodeLang::Rust,
                code: "fn main() {\n    println!(\"hi\");\n}".into(),
            }
        );

        // 2. Plain multi-line Python code is detected automatically.
        let py = classify_pasted_text("def agent_loop(goal):\n    return run(goal)");
        assert!(matches!(
            py,
            PastedTextKind::Code {
                lang: CodeLang::Python,
                ..
            }
        ));

        // 3. Valid JSON object is detected as JSON code.
        let json = classify_pasted_text("{\"model\": \"gpt\", \"steps\": 3}");
        assert!(matches!(
            json,
            PastedTextKind::Code {
                lang: CodeLang::Json,
                ..
            }
        ));

        // 4. Short plain Chinese text becomes a heading card.
        let plain = classify_pasted_text("为什么 Agent 需要工具");
        assert_eq!(
            plain,
            PastedTextKind::Text {
                markdown: "# 为什么 Agent 需要工具".into(),
            }
        );

        // 5. Existing Markdown is preserved intact.
        let md = classify_pasted_text("> 结论\n# 大道至简\n- 少即是多");
        assert_eq!(
            md,
            PastedTextKind::Text {
                markdown: "> 结论\n# 大道至简\n- 少即是多".into(),
            }
        );

        // 6. Image extension filter and aspect-fit math.
        assert!(is_supported_image_extension("PNG"));
        assert!(is_supported_image_extension(".webp"));
        assert!(!is_supported_image_extension("pdf"));

        let (ox, oy, dw, dh) = aspect_fit_rect(400.0, 200.0, 1600.0, 800.0);
        assert!((ox).abs() < 0.01 && (oy).abs() < 0.01 && (dw - 400.0).abs() < 0.01 && (dh - 200.0).abs() < 0.01);
        let (ox2, oy2, dw2, dh2) = aspect_fit_rect(400.0, 200.0, 500.0, 500.0);
        assert!((ox2 - 100.0).abs() < 0.01 && (oy2).abs() < 0.01 && (dw2 - 200.0).abs() < 0.01 && (dh2 - 200.0).abs() < 0.01);
    }

    #[test]
    fn marquee_selection_intersects_edges_skips_enclosing_frame_interior_and_merges_additively() {
        let mut board = sample_board();
        let rects = crate::engine::node_rects_from_min_h(&board);
        // Frame 100 encloses nodes 2, 3, 4 ("三件套").
        let frame_id = sample_free_id(100);
        let n2 = sample_node_id(2);
        let n3 = sample_node_id(3);
        let n0 = sample_node_id(0);
        let r2 = rects[&n2];

        // 1. Marquee drawn strictly inside Frame 100 touching only n2's edge hits n2 without grabbing Frame 100.
        let inner_marquee = Rect::new(r2.x - 10.0, r2.y - 10.0, 20.0, 20.0);
        let inner_hits = hit_test_marquee(&board, &rects, inner_marquee);
        assert_eq!(inner_hits, vec![Selectable::Node(n2)]);

        // 2. Additive merge keeps pre-existing selection n0 in original order and appends n2.
        let merged = merge_additive_selection(&[Selectable::Node(n0)], &inner_hits);
        assert_eq!(merged, vec![Selectable::Node(n0), Selectable::Node(n2)]);

        // 3. Marquee crossing Frame 100's left border grabs Frame 100 as well.
        let frame = board.free(frame_id).unwrap();
        let border_marquee = Rect::new(frame.x - 20.0, frame.y + 40.0, 35.0, 40.0);
        let border_hits = hit_test_marquee(&board, &rects, border_marquee);
        assert!(border_hits.contains(&Selectable::Free(frame_id)));

        // 4. Touching one member of a locked group pulls in the entire locked group.
        let gid = uuid::Uuid::new_v4();
        board.nodes.iter_mut().find(|n| n.id == n2).unwrap().group_id = Some(gid);
        board.nodes.iter_mut().find(|n| n.id == n3).unwrap().group_id = Some(gid);
        let group_hits = hit_test_marquee(&board, &rects, inner_marquee);
        assert!(group_hits.contains(&Selectable::Node(n2)));
        assert!(group_hits.contains(&Selectable::Node(n3)));
    }

    #[test]
    fn search_board_matches_cards_code_frees_and_edges_in_step_order() {
        let board = sample_board();

        // Empty / whitespace query yields no matches.
        assert!(search_board(&board, "   ").is_empty());

        // Case-insensitive search matches code card by filename / language / code body.
        let code_hits = search_board(&board, "tools.ts");
        assert_eq!(
            code_hits,
            vec![SearchMatch {
                target: SearchTarget::Node(sample_node_id(9))
            }]
        );

        // Multi-token search matches a card containing all tokens regardless of case.
        let multi = search_board(&board, "typescript tools");
        assert!(
            multi
                .iter()
                .any(|m| m.target == SearchTarget::Node(sample_node_id(9)))
        );

        // Frame title and Label text match as Free targets.
        let frame_hits = search_board(&board, "三块拼图");
        assert!(
            frame_hits
                .iter()
                .any(|m| m.target == SearchTarget::Free(sample_free_id(100)))
        );
        let label_hits = search_board(&board, "拼回去");
        assert!(
            label_hits
                .iter()
                .any(|m| m.target == SearchTarget::Free(sample_free_id(101)))
        );

        // Matches spanning multiple steps are ordered by playback step rank (nodes before frees/edges).
        let broad = search_board(&board, "Agent");
        let node_ranks: Vec<usize> = broad
            .iter()
            .filter_map(|m| match m.target {
                SearchTarget::Node(nid) => board.rank(nid),
                _ => None,
            })
            .collect();
        assert!(!node_ranks.is_empty());
        assert!(node_ranks.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn video_factory_and_path_detection_follow_spec() {
        use std::path::Path;

        assert!(is_supported_video_extension("mp4"));
        assert!(is_supported_video_extension(".MOV"));
        assert!(is_supported_video_extension("m4v"));
        assert!(!is_supported_video_extension("webm"));
        assert!(!is_supported_video_extension("png"));

        assert!(is_supported_video_path(Path::new("/tmp/demo.mp4")));
        assert!(is_supported_video_path(Path::new("/tmp/screen.MOV")));
        assert!(is_supported_video_path(Path::new("/tmp/clip.m4v")));
        assert!(!is_supported_video_path(Path::new("/tmp/photo.png")));
        assert!(!is_supported_video_path(Path::new("/tmp/noext")));

        let anchor = Point2::new(400.0, 300.0);
        let node = default_video_node(anchor, true);
        assert_eq!(node.w, 560.0);
        assert_eq!(node.min_h, 0.0);
        assert!(matches!(
            node.content,
            NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: crate::model::VideoFrame::Seamless,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                ref markdown,
            } if markdown.is_empty()
        ));

        let via_tool = default_node_for_tool(EditTool::Video, anchor, false).unwrap();
        assert_eq!(via_tool.w, 560.0);
        assert!(matches!(via_tool.content, NodeContent::Video { .. }));
        assert!(EditTool::Video.is_widget_tool());

        assert_eq!(recommended_video_card_width(1920, 1080), 560.0);
        assert_eq!(recommended_video_card_width(1080, 1080), 560.0);
        assert_eq!(recommended_video_card_width(1080, 1920), 270.0);
        assert_eq!(recommended_video_card_width(0, 0), 560.0);

        assert_eq!(format_video_duration(0), "");
        assert_eq!(format_video_duration(6_000), "6.0s");
        assert_eq!(format_video_duration(12_460), "12.5s");
        assert_eq!(format_video_duration(84_000), "1:24");
    }
}
