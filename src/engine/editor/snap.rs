//! Alignment snapping, equal-spacing snapping, and resize geometry clamping.

use super::*;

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

