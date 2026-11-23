//! Pure-logic edit-mode state machine, hit-testing, alignment snapping, and default factories.
//!
//! Zero GPUI dependency — every interaction rule in `docs/edit-mode.md` is unit-tested directly.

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
    Code,
    Sticky,
    Label,
    Frame,
    Shape,
}

impl EditTool {
    /// Whether clicking the canvas with this tool places a new element.
    pub const fn is_creation_tool(self) -> bool {
        !matches!(self, Self::Select)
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

// =============================================================================
// Hit-testing & port geometry
// =============================================================================

/// Compute the world-space position of a node's floating connection port on `side`,
/// placed `PORT_OUTSET_SCREEN_PX` outside the card border (physically separated from border resizing)
/// and rotated cleanly around the card's center.
pub fn node_port_world_pos(rect: Rect, rotation_deg: f32, side: Side, cam_s: f32) -> Point2 {
    let center = rect.center();
    let outset = port_outset_screen_px(cam_s) / cam_s.max(0.05);
    let local = match side {
        Side::Top => Point2::new(0.0, -(rect.h * 0.5 + outset)),
        Side::Right => Point2::new(rect.w * 0.5 + outset, 0.0),
        Side::Bottom => Point2::new(0.0, rect.h * 0.5 + outset),
        Side::Left => Point2::new(-(rect.w * 0.5 + outset), 0.0),
        Side::Auto => Point2::new(0.0, 0.0),
    };
    if rotation_deg.abs() <= 0.01 {
        return Point2::new(center.x + local.x, center.y + local.y);
    }
    let (sin_a, cos_a) = rotation_deg.to_radians().sin_cos();
    Point2::new(
        center.x + local.x * cos_a - local.y * sin_a,
        center.y + local.x * sin_a + local.y * cos_a,
    )
}

/// Transform `world_pt` into the unrotated local frame of `rect` rotated clockwise by `rotation_deg`.
fn world_to_local_unrotated(world_pt: Point2, rect: Rect, rotation_deg: f32) -> Point2 {
    if rotation_deg.abs() <= 0.01 {
        return world_pt;
    }
    let center = rect.center();
    let dx = world_pt.x - center.x;
    let dy = world_pt.y - center.y;
    let (sin_a, cos_a) = (-rotation_deg).to_radians().sin_cos();
    Point2::new(
        center.x + dx * cos_a - dy * sin_a,
        center.y + dx * sin_a + dy * cos_a,
    )
}

/// Test whether `world_pt` falls inside a rectangle rotated clockwise by `rotation_deg` around its center.
pub fn point_in_rotated_rect(world_pt: Point2, rect: Rect, rotation_deg: f32) -> bool {
    rect.contains(world_to_local_unrotated(world_pt, rect, rotation_deg))
}

/// Estimate the world-space rectangle of a `Frame`'s top-left title pill for hit-testing.
pub fn frame_title_pill_rect(free: &FreeElement) -> Option<Rect> {
    let FreeContent::Frame { title } = &free.content else {
        return None;
    };
    if title.is_empty() {
        return None;
    }
    // Approximate pill width cleanly from character classes (CJK ≈ 13pt, ASCII ≈ 7.5pt + 24pt pad).
    let text_w: f32 = title
        .chars()
        .map(|ch| if ch.is_ascii() { 8.0 } else { 13.5 })
        .sum();
    let pill_w = (text_w + 26.0).max(48.0);
    let pill_h = 28.0;
    Some(Rect::new(
        free.x + 24.0,
        free.y - pill_h * 0.5,
        pill_w,
        pill_h,
    ))
}

/// Hit-test a `Frame` element: hits ONLY within `FRAME_BORDER_HIT_SCREEN_PX` of its 4 borders
/// or inside its title pill (clicking interior empty space passes through per `docs/edit-mode.md`).
pub fn hit_test_frame(free: &FreeElement, world_pt: Point2, cam_s: f32) -> bool {
    if !matches!(free.content, FreeContent::Frame { .. }) {
        return false;
    }
    if let Some(pill) = frame_title_pill_rect(free)
        && pill.contains(world_pt)
    {
        return true;
    }

    let tol = FRAME_BORDER_HIT_SCREEN_PX / cam_s.max(0.05);
    let outer = Rect::new(
        free.x - tol,
        free.y - tol,
        free.w + tol * 2.0,
        free.h + tol * 2.0,
    );
    if !outer.contains(world_pt) {
        return false;
    }

    let inner_w = free.w - tol * 2.0;
    let inner_h = free.h - tol * 2.0;
    if inner_w <= 0.0 || inner_h <= 0.0 {
        return true;
    }
    let inner = Rect::new(free.x + tol, free.y + tol, inner_w, inner_h);
    !inner.contains(world_pt)
}

/// If the current selection exposes 4 outer floating connection ports, return
/// `(anchor_node_id, anchor_rect, rotation_deg)`:
/// - Single selected card -> `(node.id, node_rect, node.rotation)`.
/// - Single selected lock-group containing at least one card -> `(group_anchor_node, group_union_rect, 0.0)`.
pub fn active_port_source(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    editor: &EditorState,
) -> Option<(NodeId, Rect, f32)> {
    if editor.selected_edge.is_some() {
        return None;
    }
    if let Some(nid) = editor.single_selected_node() {
        let node = board.node(nid)?;
        let rect = *node_rects.get(&nid)?;
        return Some((nid, rect, node.rotation));
    }
    if let Some(gid) = selection_shared_group(board, &editor.selected) {
        let anchor_id = super::geometry::lock_group_anchor_node(board, gid)?;
        let rect = super::geometry::lock_group_bounds(board, node_rects, gid)?;
        return Some((anchor_id, rect, 0.0));
    }
    None
}

/// Hit-test visible connection ports on single-selected card or locked group (`13` screen px radius).
pub fn hit_test_port(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    editor: &EditorState,
    world_pt: Point2,
    cam_s: f32,
) -> Option<(NodeId, Side)> {
    let (anchor_id, rect, rotation) = active_port_source(board, node_rects, editor)?;
    let radius_sq = (port_hit_radius_screen_px(cam_s) / cam_s.max(0.05)).powi(2);
    let mut best: Option<(f32, Side)> = None;

    for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
        let p = node_port_world_pos(rect, rotation, side, cam_s);
        let d2 = (world_pt.x - p.x).powi(2) + (world_pt.y - p.y).powi(2);
        if d2 <= radius_sq && best.is_none_or(|(bd, _)| d2 < bd) {
            best = Some((d2, side));
        }
    }

    best.map(|(_, side)| (anchor_id, side))
}

/// Hit-test all edge curves (and their label pills) within `9` screen px (`docs/edit-mode.md`).
pub fn hit_test_edge(
    board: &Board,
    edges: &[EdgeGeometry],
    world_pt: Point2,
    cam_s: f32,
) -> Option<EdgeId> {
    let tol = EDGE_HIT_DISTANCE_SCREEN_PX / cam_s.max(0.05);
    let tol_sq = tol * tol;
    let mut best: Option<(f32, EdgeId)> = None;

    for geo in edges.iter().rev() {
        // Check label pill first if the edge carries text.
        if let Some(edge) = board.edge(geo.edge_id)
            && !edge.label.is_empty()
        {
            let text_w: f32 = edge
                .label
                .chars()
                .map(|ch| if ch.is_ascii() { 8.5 } else { 14.5 })
                .sum();
            let pill_w = (text_w + 26.0).max(44.0);
            let pill_h = 30.0;
            let pill_rect = Rect::new(
                geo.label_center.x - pill_w * 0.5,
                geo.label_center.y - pill_h * 0.5,
                pill_w,
                pill_h,
            );
            if pill_rect.contains(world_pt) {
                return Some(geo.edge_id);
            }
        }

        // Minimum squared distance across the 40 segments of the 41-point Bezier polyline.
        let mut min_d2 = f32::INFINITY;
        for seg in geo.samples.windows(2) {
            let d2 = dist_sq_point_to_segment(world_pt, seg[0], seg[1]);
            if d2 < min_d2 {
                min_d2 = d2;
            }
        }
        if min_d2 <= tol_sq && best.is_none_or(|(bd, _)| min_d2 < bd) {
            best = Some((min_d2, geo.edge_id));
        }
    }

    best.map(|(_, id)| id)
}

/// Unified 8-direction resize hit-test for any single-selected resizable element (`Node`, `Frame`,
/// or `Shape`):
/// - The 4 corner handles (`NW / NE / SE / SW`) are checked first (`11` screen px radius).
/// - All 4 edges (`N / E / S / W`) are checked next (`7` screen px band along each border).
/// - For `Frame`, its title pill is excluded so grabbing the title pill always moves the Frame.
pub fn hit_test_resize(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    editor: &EditorState,
    world_pt: Point2,
    cam_s: f32,
) -> Option<(Selectable, ResizeHandle)> {
    if editor.tool != EditTool::Select || editor.selected.len() != 1 || editor.selected_edge.is_some()
    {
        return None;
    }

    let (item, rect, rotation) = match editor.selected[0] {
        Selectable::Free(fid) => {
            let free = board.free(fid)?;
            if !matches!(
                free.content,
                FreeContent::Frame { .. } | FreeContent::Shape { .. }
            ) {
                return None;
            }
            if let Some(pill) = frame_title_pill_rect(free)
                && pill.contains(world_pt)
            {
                return None;
            }
            (
                Selectable::Free(fid),
                Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0)),
                0.0,
            )
        }
        Selectable::Node(nid) => {
            let node = board.node(nid)?;
            let rect = *node_rects.get(&nid)?;
            (Selectable::Node(nid), rect, node.rotation)
        }
    };

    let local_pt = world_to_local_unrotated(world_pt, rect, rotation);
    let scale = cam_s.max(0.05);

    // Clamp inward reach so small zoomed-out cards always keep a grabbable interior for dragging.
    let max_in_x = rect.w * 0.25;
    let max_in_y = rect.h * 0.25;
    let corner_in_x = (RESIZE_CORNER_INWARD_SCREEN_PX / scale).min(max_in_x);
    let corner_in_y = (RESIZE_CORNER_INWARD_SCREEN_PX / scale).min(max_in_y);
    let corner_out = RESIZE_CORNER_OUTWARD_SCREEN_PX / scale;

    // 1. Check the 4 generous corner landing boxes first (covers rounded corners & outer blue ring).
    let near_left_c = local_pt.x >= rect.x - corner_out && local_pt.x <= rect.x + corner_in_x;
    let near_right_c =
        local_pt.x >= rect.right() - corner_in_x && local_pt.x <= rect.right() + corner_out;
    let near_top_c = local_pt.y >= rect.y - corner_out && local_pt.y <= rect.y + corner_in_y;
    let near_bottom_c =
        local_pt.y >= rect.bottom() - corner_in_y && local_pt.y <= rect.bottom() + corner_out;

    if near_top_c && near_left_c {
        return Some((item, ResizeHandle::NorthWest));
    }
    if near_top_c && near_right_c {
        return Some((item, ResizeHandle::NorthEast));
    }
    if near_bottom_c && near_right_c {
        return Some((item, ResizeHandle::SouthEast));
    }
    if near_bottom_c && near_left_c {
        return Some((item, ResizeHandle::SouthWest));
    }

    // 2. Check all 4 border edges (N / E / S / W) with a zoom-adaptive outer-friendly band.
    let edge_in_x = (RESIZE_EDGE_INWARD_SCREEN_PX / scale).min(max_in_x);
    let edge_in_y = (RESIZE_EDGE_INWARD_SCREEN_PX / scale).min(max_in_y);
    let edge_out = resize_edge_outward_screen_px(cam_s) / scale;

    let in_x = local_pt.x >= rect.x - edge_out && local_pt.x <= rect.right() + edge_out;
    let in_y = local_pt.y >= rect.y - edge_out && local_pt.y <= rect.bottom() + edge_out;
    if !in_x || !in_y {
        return None;
    }

    let mut candidates: Vec<(ResizeHandle, f32)> = Vec::with_capacity(4);
    if local_pt.y >= rect.y - edge_out && local_pt.y <= rect.y + edge_in_y {
        candidates.push((ResizeHandle::North, (local_pt.y - rect.y).abs()));
    }
    if local_pt.y >= rect.bottom() - edge_in_y && local_pt.y <= rect.bottom() + edge_out {
        candidates.push((ResizeHandle::South, (local_pt.y - rect.bottom()).abs()));
    }
    if local_pt.x >= rect.x - edge_out && local_pt.x <= rect.x + edge_in_x {
        candidates.push((ResizeHandle::West, (local_pt.x - rect.x).abs()));
    }
    if local_pt.x >= rect.right() - edge_in_x && local_pt.x <= rect.right() + edge_out {
        candidates.push((ResizeHandle::East, (local_pt.x - rect.right()).abs()));
    }

    candidates
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(handle, _)| (item, handle))
}

/// Full edit-mode hit-test at screen coordinate `screen_pt`, ordered strictly front-to-back:
/// `Port` → `Resize` → foreground `Free` (`Label`/`Shape`) → `Node` → `Edge` → background `Frame` → `Empty`.
pub fn hit_test(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    edges: &[EdgeGeometry],
    editor: &EditorState,
    cam: Camera,
    screen_pt: Point2,
) -> HitTarget {
    let world_pt = cam.screen_to_world(screen_pt);

    // 1. Visible connection ports (only in Select tool).
    if editor.tool == EditTool::Select
        && let Some((nid, side)) = hit_test_port(board, node_rects, editor, world_pt, cam.s)
    {
        return HitTarget::Port(nid, side);
    }

    // 2. Resize handles on single-selected Frame / Shape / Card (after ports so ports always win).
    if editor.tool == EditTool::Select
        && let Some((item, handle)) = hit_test_resize(board, node_rects, editor, world_pt, cam.s)
    {
        return HitTarget::Resize(item, handle);
    }

    // 2. Foreground free elements (`Label` and `Shape` sit above nodes).
    for free in board.frees.iter().rev() {
        if matches!(free.content, FreeContent::Frame { .. }) {
            continue;
        }
        let rect = Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0));
        if rect.contains(world_pt) {
            return HitTarget::Free(free.id);
        }
    }

    // 3. Nodes (top-most first, respecting card rotation).
    for node in board.nodes.iter().rev() {
        if let Some(&rect) = node_rects.get(&node.id)
            && point_in_rotated_rect(world_pt, rect, node.rotation)
        {
            return HitTarget::Node(node.id);
        }
    }

    // 4. Edges (9 screen px around curve or inside label pill).
    if let Some(eid) = hit_test_edge(board, edges, world_pt, cam.s) {
        return HitTarget::Edge(eid);
    }

    // 5. Background grouping frames (border 14 screen px band or title pill only).
    for free in board.frees.iter().rev() {
        if hit_test_frame(free, world_pt, cam.s) {
            return HitTarget::Free(free.id);
        }
    }

    HitTarget::Empty
}

fn dist_sq_point_to_segment(p: Point2, a: Point2, b: Point2) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-6 {
        return (p.x - a.x).powi(2) + (p.y - a.y).powi(2);
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.x + abx * t;
    let proj_y = a.y + aby * t;
    (p.x - proj_x).powi(2) + (p.y - proj_y).powi(2)
}

// =============================================================================
// Alignment snapping (`docs/edit-mode.md`)
// =============================================================================

/// Compute alignment snapping for a dragged selection rectangle proposed at `dragged_rect`.
///
/// Compares `dragged_rect`'s `(left, center_x, right)` and `(top, center_y, bottom)` against
/// all unselected nodes, `Label`s, and `Frame`s (`Shape`s are excluded per spec).
/// Returns world-space correction `(dx, dy)` and `#FF2D55` guide lines extending `20px` past both.
pub fn compute_snap(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    dragged_items: &[Selectable],
    dragged_rect: Rect,
    cam_s: f32,
    snap_disabled: bool,
) -> SnapResult {
    if snap_disabled {
        return SnapResult::default();
    }

    let threshold = SNAP_THRESHOLD_SCREEN_PX / cam_s.max(0.05);
    let dragged_set: HashSet<Selectable> = dragged_items.iter().copied().collect();

    // Collect candidate snap target rectangles (exclude dragged items and Shape elements).
    // Equal-spacing snapping only considers unselected cards (`Node`s) so enclosing `Frame`s
    // or free `Label`s never introduce spurious gap matches.
    let mut targets: Vec<Rect> = Vec::with_capacity(board.nodes.len() + board.frees.len());
    let mut card_targets: Vec<Rect> = Vec::with_capacity(board.nodes.len());
    for node in &board.nodes {
        if !dragged_set.contains(&Selectable::Node(node.id))
            && let Some(&r) = node_rects.get(&node.id)
        {
            targets.push(r);
            card_targets.push(r);
        }
    }
    for free in &board.frees {
        if !dragged_set.contains(&Selectable::Free(free.id))
            && !matches!(free.content, FreeContent::Shape { .. })
        {
            targets.push(Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0)));
        }
    }

    let drag_xs = [
        dragged_rect.x,
        dragged_rect.x + dragged_rect.w * 0.5,
        dragged_rect.right(),
    ];
    let drag_ys = [
        dragged_rect.y,
        dragged_rect.y + dragged_rect.h * 0.5,
        dragged_rect.bottom(),
    ];

    let mut best_x: Option<(f32, f32, f32, Rect)> = None; // (abs_err, dx, snap_x, target_rect)
    let mut best_y: Option<(f32, f32, f32, Rect)> = None; // (abs_err, dy, snap_y, target_rect)

    for target in targets {
        let target_xs = [target.x, target.x + target.w * 0.5, target.right()];
        for &dx_anchor in &drag_xs {
            for &tx in &target_xs {
                let delta = tx - dx_anchor;
                let err = delta.abs();
                if err <= threshold && best_x.is_none_or(|(be, _, _, _)| err < be) {
                    best_x = Some((err, delta, tx, target));
                }
            }
        }

        let target_ys = [target.y, target.y + target.h * 0.5, target.bottom()];
        for &dy_anchor in &drag_ys {
            for &ty in &target_ys {
                let delta = ty - dy_anchor;
                let err = delta.abs();
                if err <= threshold && best_y.is_none_or(|(be, _, _, _)| err < be) {
                    best_y = Some((err, delta, ty, target));
                }
            }
        }
    }

    let edge_dx = best_x.map_or(0.0, |(_, d, _, _)| d);
    let edge_dy = best_y.map_or(0.0, |(_, d, _, _)| d);

    // Check equal-spacing snapping along X and Y (extend left/right, extend up/down, center between).
    let spacing_x = find_equal_spacing_snap(
        &card_targets,
        Rect::new(
            dragged_rect.x,
            dragged_rect.y + edge_dy,
            dragged_rect.w,
            dragged_rect.h,
        ),
        threshold,
        true,
    );
    let spacing_y = find_equal_spacing_snap(
        &card_targets,
        Rect::new(
            dragged_rect.x + edge_dx,
            dragged_rect.y,
            dragged_rect.w,
            dragged_rect.h,
        ),
        threshold,
        false,
    );

    // Resolve each axis independently: pick whichever snap (edge or spacing) has smaller error.
    let dx = match (best_x, &spacing_x) {
        (Some((e_err, e_dx, _, _)), Some(sp)) => {
            if sp.err < e_err {
                sp.delta
            } else {
                e_dx
            }
        }
        (Some((_, e_dx, _, _)), None) => e_dx,
        (None, Some(sp)) => sp.delta,
        (None, None) => 0.0,
    };
    let dy = match (best_y, &spacing_y) {
        (Some((e_err, e_dy, _, _)), Some(sp)) => {
            if sp.err < e_err {
                sp.delta
            } else {
                e_dy
            }
        }
        (Some((_, e_dy, _, _)), None) => e_dy,
        (None, Some(sp)) => sp.delta,
        (None, None) => 0.0,
    };

    let snapped_rect = Rect::new(
        dragged_rect.x + dx,
        dragged_rect.y + dy,
        dragged_rect.w,
        dragged_rect.h,
    );

    let mut guides = Vec::with_capacity(4);
    if let Some((_, e_dx, snap_x, target)) = best_x
        && (e_dx - dx).abs() <= 0.5
    {
        let y1 = snapped_rect.y.min(target.y) - SNAP_GUIDE_EXTEND_PX;
        let y2 = snapped_rect.bottom().max(target.bottom()) + SNAP_GUIDE_EXTEND_PX;
        guides.push(SnapGuide::Vertical { x: snap_x, y1, y2 });
    }
    if let Some((_, e_dy, snap_y, target)) = best_y
        && (e_dy - dy).abs() <= 0.5
    {
        let x1 = snapped_rect.x.min(target.x) - SNAP_GUIDE_EXTEND_PX;
        let x2 = snapped_rect.right().max(target.right()) + SNAP_GUIDE_EXTEND_PX;
        guides.push(SnapGuide::Horizontal { y: snap_y, x1, x2 });
    }
    if let Some(sp) = spacing_x
        && (sp.delta - dx).abs() <= 0.5
    {
        emit_spacing_guides(&sp.chain, snapped_rect, true, &mut guides);
    }
    if let Some(sp) = spacing_y
        && (sp.delta - dy).abs() <= 0.5
    {
        emit_spacing_guides(&sp.chain, snapped_rect, false, &mut guides);
    }

    SnapResult { dx, dy, guides }
}

/// Candidate equal-spacing snap along one axis.
///
/// `chain` lists the ordered rectangles participating in the equal-gap run; `None` marks the
/// dragged rectangle placeholder so guide coordinates can be finalized after both axes snap.
struct SpacingSnap {
    err: f32,
    delta: f32,
    chain: Vec<Option<Rect>>,
}

fn find_equal_spacing_snap(
    targets: &[Rect],
    dragged: Rect,
    threshold: f32,
    horizontal: bool,
) -> Option<SpacingSnap> {
    let start = |r: Rect| if horizontal { r.x } else { r.y };
    let end = |r: Rect| if horizontal { r.right() } else { r.bottom() };
    let len = |r: Rect| if horizontal { r.w } else { r.h };
    let cross_overlaps = |a: Rect, b: Rect| {
        if horizontal {
            a.y < b.bottom() && a.bottom() > b.y
        } else {
            a.x < b.right() && a.right() > b.x
        }
    };

    let band: Vec<Rect> = targets
        .iter()
        .copied()
        .filter(|&r| cross_overlaps(r, dragged))
        .collect();
    if band.len() < 2 {
        return None;
    }

    let nearest_before = |limit: f32, ref_rect: Rect| -> Option<Rect> {
        band.iter()
            .copied()
            .filter(|&r| end(r) <= limit && cross_overlaps(r, ref_rect))
            .max_by(|a, b| end(*a).total_cmp(&end(*b)))
    };
    let nearest_after = |limit: f32, ref_rect: Rect| -> Option<Rect> {
        band.iter()
            .copied()
            .filter(|&r| start(r) >= limit && cross_overlaps(r, ref_rect))
            .min_by(|a, b| start(*a).total_cmp(&start(*b)))
    };

    let extend_left = |mut rect: Rect, gap: f32| -> Vec<Option<Rect>> {
        let mut prefix = Vec::new();
        while let Some(prev) = nearest_before(start(rect) - 0.5, rect) {
            let g = start(rect) - end(prev);
            if (g - gap).abs() <= 0.5 {
                prefix.push(Some(prev));
                rect = prev;
            } else {
                break;
            }
        }
        prefix.reverse();
        prefix
    };
    let extend_right = |mut rect: Rect, gap: f32| -> Vec<Option<Rect>> {
        let mut suffix = Vec::new();
        while let Some(next) = nearest_after(end(rect) + 0.5, rect) {
            let g = start(next) - end(rect);
            if (g - gap).abs() <= 0.5 {
                suffix.push(Some(next));
                rect = next;
            } else {
                break;
            }
        }
        suffix
    };

    let mut best: Option<SpacingSnap> = None;
    let mut consider = |delta: f32, chain: Vec<Option<Rect>>| {
        let err = delta.abs();
        if err <= threshold && best.as_ref().is_none_or(|b| err < b.err) {
            best = Some(SpacingSnap { err, delta, chain });
        }
    };

    // Case 1: Extend right/down (`... — A — B — [D]`).
    if let Some(b) = nearest_before(start(dragged) + threshold, dragged)
        && let Some(a) = nearest_before(start(b) - 0.5, b)
    {
        let gap = start(b) - end(a);
        if gap > 0.5 {
            let delta = (end(b) + gap) - start(dragged);
            if delta.abs() <= threshold {
                let mut chain = extend_left(a, gap);
                chain.push(Some(a));
                chain.push(Some(b));
                chain.push(None);
                consider(delta, chain);
            }
        }
    }

    // Case 2: Extend left/up (`[D] — B — C — ...`).
    if let Some(b) = nearest_after(end(dragged) - threshold, dragged)
        && let Some(c) = nearest_after(end(b) + 0.5, b)
    {
        let gap = start(c) - end(b);
        if gap > 0.5 {
            let delta = (start(b) - gap - len(dragged)) - start(dragged);
            if delta.abs() <= threshold {
                let mut chain = vec![None, Some(b), Some(c)];
                chain.extend(extend_right(c, gap));
                consider(delta, chain);
            }
        }
    }

    // Case 3: Center between two neighbors (`... — A — [D] — C — ...`).
    if let Some(a) = nearest_before(start(dragged) + threshold, dragged)
        && let Some(c) = nearest_after(end(dragged) - threshold, dragged)
    {
        let total_space = start(c) - end(a);
        let gap = (total_space - len(dragged)) * 0.5;
        if gap > 0.5 {
            let delta = (end(a) + gap) - start(dragged);
            if delta.abs() <= threshold {
                let mut chain = extend_left(a, gap);
                chain.push(Some(a));
                chain.push(None);
                chain.push(Some(c));
                chain.extend(extend_right(c, gap));
                consider(delta, chain);
            }
        }
    }

    best
}

fn emit_spacing_guides(
    chain: &[Option<Rect>],
    snapped_dragged: Rect,
    horizontal: bool,
    guides: &mut Vec<SnapGuide>,
) {
    let resolved: Vec<Rect> = chain
        .iter()
        .map(|slot| slot.unwrap_or(snapped_dragged))
        .collect();
    if resolved.len() < 2 {
        return;
    }

    // Prefer one unified cross-axis line across all participating cards when their bands overlap.
    let shared_cross = if horizontal {
        let top = resolved.iter().map(|r| r.y).fold(f32::NEG_INFINITY, f32::max);
        let bot = resolved.iter().map(|r| r.bottom()).fold(f32::INFINITY, f32::min);
        (top < bot).then_some((top + bot) * 0.5)
    } else {
        let left = resolved.iter().map(|r| r.x).fold(f32::NEG_INFINITY, f32::max);
        let right = resolved.iter().map(|r| r.right()).fold(f32::INFINITY, f32::min);
        (left < right).then_some((left + right) * 0.5)
    };

    for pair in resolved.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if horizontal {
            let x1 = a.right();
            let x2 = b.x;
            if x2 - x1 > 0.5 {
                let y = shared_cross.unwrap_or_else(|| {
                    let top = a.y.max(b.y);
                    let bot = a.bottom().min(b.bottom());
                    (top + bot) * 0.5
                });
                guides.push(SnapGuide::SpacingX { x1, x2, y });
            }
        } else {
            let y1 = a.bottom();
            let y2 = b.y;
            if y2 - y1 > 0.5 {
                let x = shared_cross.unwrap_or_else(|| {
                    let left = a.x.max(b.x);
                    let right = a.right().min(b.right());
                    (left + right) * 0.5
                });
                guides.push(SnapGuide::SpacingY { y1, y2, x });
            }
        }
    }
}

/// Compute a resized rectangle from `initial` given pointer delta `(dx, dy)` on `handle`.
pub fn compute_resized_rect(
    initial: Rect,
    handle: ResizeHandle,
    dx: f32,
    dy: f32,
    min_w: f32,
    min_h: f32,
    max_w: Option<f32>,
) -> Rect {
    let max_w = max_w.unwrap_or(f32::INFINITY).max(min_w);

    let (x, w) = if handle.moves_left() {
        let new_w = (initial.w - dx).clamp(min_w, max_w);
        (initial.right() - new_w, new_w)
    } else if handle.moves_right() {
        let new_w = (initial.w + dx).clamp(min_w, max_w);
        (initial.x, new_w)
    } else {
        (initial.x, initial.w)
    };

    let (y, h) = if handle.moves_top() {
        let new_h = (initial.h - dy).max(min_h);
        (initial.bottom() - new_h, new_h)
    } else if handle.moves_bottom() {
        let new_h = (initial.h + dy).max(min_h);
        (initial.y, new_h)
    } else {
        (initial.y, initial.h)
    };

    Rect::new(x, y, w, h)
}

/// Apply alignment snapping to the active edge(s) being dragged during a resize gesture.
///
/// Only snaps the edge(s) controlled by `handle`, keeping the opposite anchor edge fixed.
#[allow(clippy::too_many_arguments)]
pub fn compute_resize_snap(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    target_item: Selectable,
    handle: ResizeHandle,
    proposed: Rect,
    min_w: f32,
    min_h: f32,
    max_w: Option<f32>,
    cam_s: f32,
    snap_disabled: bool,
) -> (Rect, Vec<SnapGuide>) {
    if snap_disabled {
        return (proposed, Vec::new());
    }

    let threshold = SNAP_THRESHOLD_SCREEN_PX / cam_s.max(0.05);
    let max_w = max_w.unwrap_or(f32::INFINITY).max(min_w);

    let mut targets: Vec<Rect> = Vec::with_capacity(board.nodes.len() + board.frees.len());
    for node in &board.nodes {
        if target_item != Selectable::Node(node.id)
            && let Some(&r) = node_rects.get(&node.id)
        {
            targets.push(r);
        }
    }
    for free in &board.frees {
        if target_item != Selectable::Free(free.id)
            && !matches!(free.content, FreeContent::Shape { .. })
        {
            targets.push(Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0)));
        }
    }

    let mut best_x: Option<(f32, f32, Rect)> = None; // (abs_err, snap_x, target_rect)
    if handle.moves_left() || handle.moves_right() {
        let moving_x = if handle.moves_left() {
            proposed.x
        } else {
            proposed.right()
        };
        for &target in &targets {
            for tx in [target.x, target.x + target.w * 0.5, target.right()] {
                let err = (tx - moving_x).abs();
                if err <= threshold && best_x.is_none_or(|(be, _, _)| err < be) {
                    best_x = Some((err, tx, target));
                }
            }
        }
    }

    let mut best_y: Option<(f32, f32, Rect)> = None; // (abs_err, snap_y, target_rect)
    if handle.moves_top() || handle.moves_bottom() {
        let moving_y = if handle.moves_top() {
            proposed.y
        } else {
            proposed.bottom()
        };
        for &target in &targets {
            for ty in [target.y, target.y + target.h * 0.5, target.bottom()] {
                let err = (ty - moving_y).abs();
                if err <= threshold && best_y.is_none_or(|(be, _, _)| err < be) {
                    best_y = Some((err, ty, target));
                }
            }
        }
    }

    let mut snapped = proposed;
    let mut snapped_x_guide = None;
    if let Some((_, snap_x, target)) = best_x {
        if handle.moves_left() {
            let new_w = (proposed.right() - snap_x).clamp(min_w, max_w);
            let actual_x = proposed.right() - new_w;
            if (actual_x - snap_x).abs() < 0.5 {
                snapped.x = actual_x;
                snapped.w = new_w;
                snapped_x_guide = Some((snap_x, target));
            }
        } else if handle.moves_right() {
            let new_w = (snap_x - proposed.x).clamp(min_w, max_w);
            if ((proposed.x + new_w) - snap_x).abs() < 0.5 {
                snapped.w = new_w;
                snapped_x_guide = Some((snap_x, target));
            }
        }
    }

    let mut snapped_y_guide = None;
    if let Some((_, snap_y, target)) = best_y {
        if handle.moves_top() {
            let new_h = (proposed.bottom() - snap_y).max(min_h);
            let actual_y = proposed.bottom() - new_h;
            if (actual_y - snap_y).abs() < 0.5 {
                snapped.y = actual_y;
                snapped.h = new_h;
                snapped_y_guide = Some((snap_y, target));
            }
        } else if handle.moves_bottom() {
            let new_h = (snap_y - proposed.y).max(min_h);
            if ((proposed.y + new_h) - snap_y).abs() < 0.5 {
                snapped.h = new_h;
                snapped_y_guide = Some((snap_y, target));
            }
        }
    }

    let mut guides = Vec::with_capacity(2);
    if let Some((snap_x, target)) = snapped_x_guide {
        guides.push(SnapGuide::Vertical {
            x: snap_x,
            y1: snapped.y.min(target.y) - SNAP_GUIDE_EXTEND_PX,
            y2: snapped.bottom().max(target.bottom()) + SNAP_GUIDE_EXTEND_PX,
        });
    }
    if let Some((snap_y, target)) = snapped_y_guide {
        guides.push(SnapGuide::Horizontal {
            y: snap_y,
            x1: snapped.x.min(target.x) - SNAP_GUIDE_EXTEND_PX,
            x2: snapped.right().max(target.right()) + SNAP_GUIDE_EXTEND_PX,
        });
    }

    (snapped, guides)
}

// =============================================================================
// Spec-compliant default element factories (`docs/edit-mode.md:52-62`)
// =============================================================================

/// Create a new [`Node`] with spec defaults for a node creation [`EditTool`].
///
/// When `center_on_anchor` is `true`, centers the card on `anchor_world`; when `false`
/// (drag-from-port "New & Connect"), places the card's top edge `30px` above `anchor_world`.
pub fn default_node_for_tool(
    tool: EditTool,
    anchor_world: Point2,
    center_on_anchor: bool,
) -> Option<Node> {
    let (w, min_h, rotation, style, content) = match tool {
        EditTool::Text => (
            400.0,
            160.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Text {
                size: TextSize::M,
                markdown: "# 新的要点".into(),
            },
        ),
        EditTool::Image => (
            420.0,
            260.0,
            0.0,
            StyleId::default_slot(),
            NodeContent::Image {
                asset: None,
                markdown: "# 图片说明".into(),
                crop: None,
            },
        ),
        EditTool::Code => (
            460.0,
            160.0,
            0.0,
            StyleId::dark(),
            NodeContent::Code {
                lang: CodeLang::Python,
                code: "print(\"hello\")".into(),
                title: "代码".into(),
                file: "main.py".into(),
                line_numbers: true,
            },
        ),
        EditTool::Sticky => (
            300.0,
            180.0,
            -2.0,
            StyleId::sticky(),
            NodeContent::Sticky {
                markdown: "# 写点什么…".into(),
            },
        ),
        _ => return None,
    };

    let x = anchor_world.x - w * 0.5;
    let y = if center_on_anchor {
        anchor_world.y - min_h * 0.5
    } else {
        anchor_world.y - 30.0
    };

    Some(Node {
        id: NodeId::new(),
        x,
        y,
        w,
        min_h,
        rotation,
        style,
        group_id: None,
        content,
    })
}

/// Create a new [`FreeElement`] with spec defaults for `Label`, `Frame`, or `Shape` tools.
pub fn default_free_for_tool(tool: EditTool, anchor_world: Point2) -> Option<FreeElement> {
    let (w, h, content) = match tool {
        EditTool::Label => (
            140.0,
            44.0,
            FreeContent::Label {
                text: "纯文字".into(),
            },
        ),
        EditTool::Frame => (
            520.0,
            360.0,
            FreeContent::Frame {
                title: "分组".into(),
            },
        ),
        EditTool::Shape => (
            200.0,
            120.0,
            FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        ),
        _ => return None,
    };

    Some(FreeElement {
        id: FreeId::new(),
        x: anchor_world.x - w * 0.5,
        y: anchor_world.y - h * 0.5,
        w,
        h,
        group_id: None,
        content,
    })
}

/// Alignment axis for arranging 2+ selected canvas elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignAxis {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

/// Equal-spacing distribution axis for arranging 3+ selected canvas elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistributeAxis {
    Horizontal,
    Vertical,
}

/// Compute per-item `(dx, dy)` world offsets to align `items` along `axis`.
pub fn compute_align_deltas(
    items: &[(Selectable, Rect)],
    axis: AlignAxis,
) -> Vec<(Selectable, f32, f32)> {
    if items.len() < 2 {
        return Vec::new();
    }
    let min_x = items.iter().map(|(_, r)| r.x).fold(f32::INFINITY, f32::min);
    let max_r = items
        .iter()
        .map(|(_, r)| r.right())
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = items.iter().map(|(_, r)| r.y).fold(f32::INFINITY, f32::min);
    let max_b = items
        .iter()
        .map(|(_, r)| r.bottom())
        .fold(f32::NEG_INFINITY, f32::max);
    let mid_x = (min_x + max_r) * 0.5;
    let mid_y = (min_y + max_b) * 0.5;

    items
        .iter()
        .filter_map(|&(item, r)| {
            let (dx, dy) = match axis {
                AlignAxis::Left => (min_x - r.x, 0.0),
                AlignAxis::CenterH => (mid_x - (r.x + r.w * 0.5), 0.0),
                AlignAxis::Right => (max_r - r.right(), 0.0),
                AlignAxis::Top => (0.0, min_y - r.y),
                AlignAxis::CenterV => (0.0, mid_y - (r.y + r.h * 0.5)),
                AlignAxis::Bottom => (0.0, max_b - r.bottom()),
            };
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                Some((item, dx.round(), dy.round()))
            } else {
                None
            }
        })
        .collect()
}

/// Compute per-item `(dx, dy)` world offsets to equalize spacing between 3+ selected elements,
/// keeping the two outermost items anchored in place.
pub fn compute_distribute_deltas(
    items: &[(Selectable, Rect)],
    axis: DistributeAxis,
) -> Vec<(Selectable, f32, f32)> {
    if items.len() < 3 {
        return Vec::new();
    }
    let mut sorted = items.to_vec();
    match axis {
        DistributeAxis::Horizontal => {
            sorted.sort_by(|a, b| {
                a.1.x
                    .partial_cmp(&b.1.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let first = sorted[0].1;
            let last = sorted[sorted.len() - 1].1;
            let total_span = last.right() - first.x;
            let total_w: f32 = sorted.iter().map(|(_, r)| r.w).sum();
            let gap = (total_span - total_w) / (sorted.len() - 1) as f32;

            let mut cursor = first.x;
            let mut deltas = Vec::new();
            for &(item, r) in &sorted {
                let dx = (cursor - r.x).round();
                if dx.abs() > 0.01 {
                    deltas.push((item, dx, 0.0));
                }
                cursor += r.w + gap;
            }
            deltas
        }
        DistributeAxis::Vertical => {
            sorted.sort_by(|a, b| {
                a.1.y
                    .partial_cmp(&b.1.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let first = sorted[0].1;
            let last = sorted[sorted.len() - 1].1;
            let total_span = last.bottom() - first.y;
            let total_h: f32 = sorted.iter().map(|(_, r)| r.h).sum();
            let gap = (total_span - total_h) / (sorted.len() - 1) as f32;

            let mut cursor = first.y;
            let mut deltas = Vec::new();
            for &(item, r) in &sorted {
                let dy = (cursor - r.y).round();
                if dy.abs() > 0.01 {
                    deltas.push((item, 0.0, dy));
                }
                cursor += r.h + gap;
            }
            deltas
        }
    }
}

/// Return all canvas items belonging to the same lock-group as `item` (or just `[item]` if unlocked).
pub fn expand_item_group(board: &Board, item: Selectable) -> Vec<Selectable> {
    let gid = match item {
        Selectable::Node(id) => board.node(id).and_then(|n| n.group_id),
        Selectable::Free(id) => board.free(id).and_then(|f| f.group_id),
    };
    let Some(gid) = gid else {
        return vec![item];
    };
    let (nodes, frees) = board.group_members(gid);
    let mut out = Vec::with_capacity(nodes.len() + frees.len());
    // Put clicked `item` first so selection ordering stays predictable.
    out.push(item);
    for nid in nodes {
        let s = Selectable::Node(nid);
        if s != item {
            out.push(s);
        }
    }
    for fid in frees {
        let s = Selectable::Free(fid);
        if s != item {
            out.push(s);
        }
    }
    out
}

/// If all selected items (`len >= 2`) share one identical lock-group ID, return `Some(group_id)`.
pub fn selection_shared_group(board: &Board, selected: &[Selectable]) -> Option<uuid::Uuid> {
    if selected.len() < 2 {
        return None;
    }
    let mut shared: Option<uuid::Uuid> = None;
    for &item in selected {
        let gid = match item {
            Selectable::Node(id) => board.node(id).and_then(|n| n.group_id),
            Selectable::Free(id) => board.free(id).and_then(|f| f.group_id),
        }?;
        match shared {
            None => shared = Some(gid),
            Some(existing) if existing == gid => {}
            Some(_) => return None,
        }
    }
    shared
}

/// Classification result for pasted clipboard text (`⌘V`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PastedTextKind {
    Code { lang: CodeLang, code: String },
    Text { markdown: String },
}

/// Supported local image file extensions for drag-and-drop and file picker import.
pub fn is_supported_image_extension(ext: &str) -> bool {
    matches!(
        ext.trim().trim_start_matches('.').to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "svg"
    )
}

/// Compute aspect-ratio-preserving centered `(offset_x, offset_y, draw_w, draw_h)` fitting an
/// `img_w × img_h` image cleanly inside a `box_w × box_h` frame without distortion or clipping.
pub fn aspect_fit_rect(box_w: f32, box_h: f32, img_w: f32, img_h: f32) -> (f32, f32, f32, f32) {
    if box_w <= 0.0 || box_h <= 0.0 || img_w <= 0.0 || img_h <= 0.0 {
        return (0.0, 0.0, box_w.max(0.0), box_h.max(0.0));
    }
    let scale = (box_w / img_w).min(box_h / img_h);
    let draw_w = img_w * scale;
    let draw_h = img_h * scale;
    ((box_w - draw_w) * 0.5, (box_h - draw_h) * 0.5, draw_w, draw_h)
}

/// Classify clipboard text as either a [`CodeLang`] code snippet or Markdown text card content.
pub fn classify_pasted_text(raw: &str) -> PastedTextKind {
    let trimmed = raw.trim_matches(|c| c == '\r' || c == '\n');
    let trimmed_all = raw.trim();
    if trimmed_all.is_empty() {
        return PastedTextKind::Text {
            markdown: String::new(),
        };
    }

    // 1. Explicit Markdown fenced code block (```lang ... ```).
    if let Some(rest) = trimmed_all.strip_prefix("```")
        && let Some(first_nl) = rest.find('\n')
    {
        let lang_hint = rest[..first_nl].trim();
        let after_header = &rest[first_nl + 1..];
        if let Some(body) = after_header.strip_suffix("```") {
            let code = body.trim_end_matches(['\r', '\n']).to_string();
            let lang = parse_code_lang_hint(lang_hint).unwrap_or_else(|| detect_code_lang(&code));
            return PastedTextKind::Code { lang, code };
        }
    }

    // 2. Valid JSON object/array (single-line or multi-line).
    if ((trimmed_all.starts_with('{') && trimmed_all.ends_with('}'))
        || (trimmed_all.starts_with('[') && trimmed_all.ends_with(']')))
        && trimmed_all.len() >= 4
        && serde_json::from_str::<serde_json::Value>(trimmed_all).is_ok()
    {
        return PastedTextKind::Code {
            lang: CodeLang::Json,
            code: trimmed.to_string(),
        };
    }

    // 3. Heuristic detection for multi-line or strongly code-like snippets.
    let non_empty_lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if looks_like_code(&non_empty_lines) {
        return PastedTextKind::Code {
            lang: detect_code_lang(trimmed),
            code: trimmed.to_string(),
        };
    }

    // 4. Plain text / Markdown card formatting.
    let first = non_empty_lines.first().copied().unwrap_or("");
    let already_markdown = first.starts_with('#')
        || first.starts_with('>')
        || first.starts_with("- ")
        || first.starts_with("* ")
        || (first.len() >= 3
            && first.as_bytes()[0].is_ascii_digit()
            && first.contains(". "));
    let markdown = if already_markdown {
        trimmed.to_string()
    } else if non_empty_lines.len() == 1 && first.chars().count() <= 48 {
        format!("# {first}")
    } else {
        let mut lines = trimmed.lines();
        let head = lines.next().unwrap_or("").trim();
        let rest: Vec<&str> = lines.collect();
        if head.chars().count() <= 42 && !rest.is_empty() {
            format!("# {head}\n{}", rest.join("\n"))
        } else {
            trimmed.to_string()
        }
    };
    PastedTextKind::Text { markdown }
}

fn parse_code_lang_hint(hint: &str) -> Option<CodeLang> {
    match hint.to_ascii_lowercase().as_str() {
        "py" | "python" => Some(CodeLang::Python),
        "ts" | "tsx" | "typescript" => Some(CodeLang::TypeScript),
        "js" | "jsx" | "javascript" => Some(CodeLang::JavaScript),
        "rs" | "rust" => Some(CodeLang::Rust),
        "sh" | "bash" | "zsh" | "shell" => Some(CodeLang::Shell),
        "json" => Some(CodeLang::Json),
        _ => None,
    }
}

fn looks_like_code(lines: &[&str]) -> bool {
    if lines.is_empty() {
        return false;
    }
    if lines[0].starts_with("#!/") {
        return true;
    }
    let mut score = 0usize;
    let mut semi_or_brace = 0usize;
    for &line in lines {
        if line.starts_with("fn ")
            || line.starts_with("pub fn ")
            || line.starts_with("struct ")
            || line.starts_with("impl ")
            || line.starts_with("use ")
            || line.starts_with("def ")
            || line.starts_with("async def ")
            || line.starts_with("class ")
            || line.starts_with("import ")
            || line.starts_with("from ")
            || line.starts_with("export ")
            || line.starts_with("const ")
            || line.starts_with("let ")
            || line.starts_with("function ")
            || line.starts_with("interface ")
            || line.starts_with("type ")
            || line.starts_with("return ")
            || line.starts_with("$ ")
        {
            score += 2;
        }
        if line.ends_with(';') || line.ends_with('{') || line == "}" || line == "};" {
            semi_or_brace += 1;
        }
        if line.contains("=>") || line.contains("::") || line.contains("->") {
            score += 1;
        }
    }
    if semi_or_brace >= 2 {
        score += 2;
    }
    (lines.len() >= 2 && score >= 3) || score >= 4
}

fn detect_code_lang(code: &str) -> CodeLang {
    if code.contains("fn ") || code.contains("impl ") || code.contains("pub struct ") || code.contains("println!") {
        return CodeLang::Rust;
    }
    if code.contains("def ") || code.contains("elif ") || code.contains("import ") && !code.contains(';') {
        return CodeLang::Python;
    }
    if code.contains("interface ") || code.contains(": string") || code.contains(": number") || code.contains(": boolean") {
        return CodeLang::TypeScript;
    }
    if code.contains("const ") || code.contains("function ") || code.contains("=>") || code.contains("console.log") {
        return CodeLang::JavaScript;
    }
    if code.starts_with("#!/") || code.lines().any(|l| l.trim_start().starts_with("$ ")) {
        return CodeLang::Shell;
    }
    CodeLang::Python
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
    fn frame_hit_test_hits_border_and_title_pill_but_passes_through_interior() {
        let board = sample_board();
        let frame = board.free(sample_free_id(100)).unwrap();

        // Interior empty point well away from borders must NOT hit the frame.
        assert!(!hit_test_frame(
            frame,
            Point2::new(frame.x + frame.w * 0.5, frame.y + frame.h * 0.5),
            1.0
        ));
        // Point within 14px of left border hits.
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x + 8.0, frame.y + 300.0),
            1.0
        ));
        // Point on the top-left title pill hits.
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x + 40.0, frame.y),
            1.0
        ));
        // At 0.5x zoom, 14 screen px = 28 world px, so 22 world px from border hits at 0.5x but not 1.0x.
        assert!(hit_test_frame(
            frame,
            Point2::new(frame.x + 22.0, frame.y + 300.0),
            0.5
        ));
        assert!(!hit_test_frame(
            frame,
            Point2::new(frame.x + 22.0, frame.y + 300.0),
            1.0
        ));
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
}
