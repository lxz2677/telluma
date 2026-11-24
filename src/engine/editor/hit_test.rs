//! Pure-logic hit testing for ports, resize handles, edges, frames, cards, and free elements.

use super::*;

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

/// Axis-aligned bounding box enclosing `rect` after clockwise rotation by `rotation_deg`.
pub fn rotated_rect_aabb(rect: Rect, rotation_deg: f32) -> Rect {
    if rotation_deg.abs() <= 0.01 {
        return rect;
    }
    let center = rect.center();
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let (sin_a, cos_a) = rotation_deg.to_radians().sin_cos();
    let ext_x = hw * cos_a.abs() + hh * sin_a.abs();
    let ext_y = hw * sin_a.abs() + hh * cos_a.abs();
    Rect::new(center.x - ext_x, center.y - ext_y, ext_x * 2.0, ext_y * 2.0)
}

/// Find all canvas items intersected by an edit-mode marquee rectangle (`Shift + drag empty`),
/// expanding locked groups cleanly so group members never split.
///
/// - Cards (`Node`), `Label`, and `Shape`: touching any edge selects the item.
/// - Background `Frame`: touching the frame border, title pill, or enclosing the frame selects it,
///   while drawing a marquee strictly inside a frame's interior only grabs inner cards without
///   accidentally pulling in the huge background frame.
pub fn hit_test_marquee(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    marquee_world: Rect,
) -> Vec<Selectable> {
    let mut hits: Vec<Selectable> = Vec::new();
    let mut push_with_group = |item: Selectable| {
        for member in expand_item_group(board, item) {
            if !hits.contains(&member) {
                hits.push(member);
            }
        }
    };

    for node in &board.nodes {
        let Some(&rect) = node_rects.get(&node.id) else {
            continue;
        };
        if rotated_rect_aabb(rect, node.rotation).intersects(marquee_world) {
            push_with_group(Selectable::Node(node.id));
        }
    }

    for free in &board.frees {
        let rect = Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0));
        let touched = match free.content {
            FreeContent::Frame { .. } => {
                frame_title_pill_rect(free).is_some_and(|p| p.intersects(marquee_world))
                    || (rect.intersects(marquee_world)
                        && !rect.strictly_contains_rect(marquee_world))
            }
            FreeContent::Label { .. } | FreeContent::Shape { .. } => rect.intersects(marquee_world),
        };
        if touched {
            push_with_group(Selectable::Free(free.id));
        }
    }

    hits
}

/// Merge `newly_hit` marquee items additively onto `base` selection (preserving existing order
/// and avoiding duplicates).
pub fn merge_additive_selection(base: &[Selectable], newly_hit: &[Selectable]) -> Vec<Selectable> {
    let mut out = Vec::with_capacity(base.len() + newly_hit.len());
    for &item in base {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    for &item in newly_hit {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// Test whether `world_pt` falls inside a rectangle rotated clockwise by `rotation_deg` around its center.
pub fn point_in_rotated_rect(world_pt: Point2, rect: Rect, rotation_deg: f32) -> bool {
    rect.contains(world_to_local_unrotated(world_pt, rect, rotation_deg))
}

/// Estimate the world-space rectangle of a `Frame`'s top-left title pill for hit-testing.
pub fn frame_title_pill_rect(free: &FreeElement) -> Option<Rect> {
    let FreeContent::Frame { title, .. } = &free.content else {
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

/// Hit-test a `Frame` element: hits anywhere inside the frame body, within a forgiving outward
/// border margin, or inside its top-left title pill. Because `hit_test` evaluates foreground
/// frees, cards, and edges before background frames, elements placed on top remain directly
/// clickable while any empty interior area selects and drags the frame cleanly.
pub fn hit_test_frame(free: &FreeElement, world_pt: Point2, cam_s: f32) -> bool {
    if !matches!(free.content, FreeContent::Frame { .. }) {
        return false;
    }
    if let Some(pill) = frame_title_pill_rect(free)
        && pill.contains(world_pt)
    {
        return true;
    }

    let tol = (FRAME_BORDER_HIT_SCREEN_PX * 0.5) / cam_s.max(0.05);
    let outer = Rect::new(
        free.x - tol,
        free.y - tol,
        free.w.max(1.0) + tol * 2.0,
        free.h.max(1.0) + tol * 2.0,
    );
    outer.contains(world_pt)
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
        let anchor_id = crate::engine::geometry::lock_group_anchor_node(board, gid)?;
        let rect = crate::engine::geometry::lock_group_bounds(board, node_rects, gid)?;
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

    // 5. Background grouping frames (full interior, outward border band, or title pill).
    // When frames are nested, prefer the smallest-area containing frame (ties break by topmost z-order).
    let mut best_frame: Option<(FreeId, f32)> = None;
    for free in board.frees.iter().rev() {
        if hit_test_frame(free, world_pt, cam.s) {
            let area = free.w.max(1.0) * free.h.max(1.0);
            if best_frame.is_none_or(|(_, best_area)| area < best_area) {
                best_frame = Some((free.id, area));
            }
        }
    }
    if let Some((fid, _)) = best_frame {
        return HitTarget::Free(fid);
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

