//! Edge routing, cubic-Bezier sampling, progressive draw-in trimming, and proximity queries
//! (pure logic; no GPUI dependency).

use std::collections::HashMap;

use crate::model::{Board, EdgeId, FreeId, NodeId, Side};

use super::camera::{Point2, Rect};

/// Number of uniform parameter samples along each edge curve (`t = 0, 1/40, ..., 1`).
pub const EDGE_SAMPLES: usize = 41;

/// Concrete attachment side after resolving [`Side::Auto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolvedSide {
    Top,
    Right,
    Bottom,
    Left,
}

impl ResolvedSide {
    /// Outward unit normal vector pointing away from the node edge.
    pub const fn normal(self) -> Point2 {
        match self {
            Self::Top => Point2::new(0.0, -1.0),
            Self::Right => Point2::new(1.0, 0.0),
            Self::Bottom => Point2::new(0.0, 1.0),
            Self::Left => Point2::new(-1.0, 0.0),
        }
    }

    /// Unit tangent vector along which slot parameter `t` increases (`0.25 -> 0.75`).
    pub const fn tangent(self) -> Point2 {
        match self {
            Self::Top | Self::Bottom => Point2::new(1.0, 0.0),
            Self::Left | Self::Right => Point2::new(0.0, 1.0),
        }
    }

    /// Point at ratio `t` in `0.0..=1.0` along this side of `rect`.
    pub fn anchor_point(self, rect: Rect, t: f32) -> Point2 {
        match self {
            Self::Top => Point2::new(rect.x + rect.w * t, rect.y),
            Self::Bottom => Point2::new(rect.x + rect.w * t, rect.bottom()),
            Self::Left => Point2::new(rect.x, rect.y + rect.h * t),
            Self::Right => Point2::new(rect.right(), rect.y + rect.h * t),
        }
    }
}

/// Precomputed world-space geometry for a single directed edge.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeGeometry {
    pub edge_id: EdgeId,
    pub from_side: ResolvedSide,
    pub to_side: ResolvedSide,
    /// Cubic-Bezier start point (`P + n_P * 10`).
    pub start: Point2,
    /// First cubic-Bezier control point.
    pub ctrl1: Point2,
    /// Second cubic-Bezier control point.
    pub ctrl2: Point2,
    /// Cubic-Bezier end point (`T + n_Q * 10`).
    pub end: Point2,
    /// Sleek notched arrowhead polygon vertices: `[tip, base_left, notch_center, base_right]`.
    pub arrow: [Point2; 4],
    /// Label pill center (`t = 0.5` along the curve).
    pub label_center: Point2,
    /// 41 sampled points along the cubic Bezier.
    pub samples: [Point2; EDGE_SAMPLES],
    /// Cumulative arc length at each sample (`cum_lengths[0] == 0.0`).
    pub cum_lengths: [f32; EDGE_SAMPLES],
}

impl EdgeGeometry {
    /// Total approximate arc length of the curve in world coordinates.
    pub fn total_length(&self) -> f32 {
        self.cum_lengths[EDGE_SAMPLES - 1]
    }

    /// Return the prefix polyline from the start up to `progress * total_length`,
    /// interpolating cleanly between adjacent samples (for play-mode draw-in animation).
    pub fn trimmed_polyline(&self, progress: f32) -> Vec<Point2> {
        if progress <= 0.0 {
            return Vec::new();
        }
        if progress >= 1.0 {
            return self.samples.to_vec();
        }

        let total = self.total_length();
        if total <= f32::EPSILON {
            return vec![self.start];
        }

        let target = progress * total;
        let mut points = Vec::with_capacity(EDGE_SAMPLES);
        points.push(self.samples[0]);

        for i in 1..EDGE_SAMPLES {
            let len = self.cum_lengths[i];
            if len < target {
                points.push(self.samples[i]);
            } else {
                let prev_len = self.cum_lengths[i - 1];
                let seg = len - prev_len;
                let frac = if seg > f32::EPSILON {
                    ((target - prev_len) / seg).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let p0 = self.samples[i - 1];
                let p1 = self.samples[i];
                points.push(Point2::new(
                    p0.x + (p1.x - p0.x) * frac,
                    p0.y + (p1.y - p0.y) * frac,
                ));
                break;
            }
        }

        points
    }
}

/// Build fallback node rectangles from `node.min_h` (useful in tests or before text layout).
pub fn node_rects_from_min_h(board: &Board) -> HashMap<NodeId, Rect> {
    board
        .nodes
        .iter()
        .map(|n| (n.id, Rect::new(n.x, n.y, n.w, n.min_h.max(1.0))))
        .collect()
}

/// Compute world-space geometry for all edges in `board` using the current `node_rects`.
///
/// Endpoints sharing the same `(NodeId, ResolvedSide)` are evenly spread across `0.25..=0.75`
/// ordered by the opposite node's center coordinate (`docs/play-mode.md`).
pub fn compute_edges(board: &Board, node_rects: &HashMap<NodeId, Rect>) -> Vec<EdgeGeometry> {
    // 1. Resolve concrete sides for every edge whose endpoints exist in `node_rects`.
    struct ResolvedEdge {
        edge_index: usize,
        edge_id: EdgeId,
        from: NodeId,
        to: NodeId,
        from_side: ResolvedSide,
        to_side: ResolvedSide,
    }

    let mut resolved = Vec::with_capacity(board.edges.len());
    for (edge_index, edge) in board.edges.iter().enumerate() {
        let (Some(&a), Some(&b)) = (node_rects.get(&edge.from), node_rects.get(&edge.to)) else {
            continue;
        };
        let (from_side, to_side) = resolve_sides(
            edge.from,
            a,
            edge.to,
            b,
            edge.from_side,
            edge.to_side,
            node_rects,
        );
        resolved.push(ResolvedEdge {
            edge_index,
            edge_id: edge.id,
            from: edge.from,
            to: edge.to,
            from_side,
            to_side,
        });
    }

    // 2. Group all endpoints (both outgoing and incoming) by `(node_id, side)`.
    #[derive(Clone, Copy)]
    struct SideSlotRef {
        resolved_idx: usize,
        is_to: bool,
        sort_coord: f32,
        edge_index: usize,
    }

    let mut side_groups: HashMap<(NodeId, ResolvedSide), Vec<SideSlotRef>> = HashMap::new();
    for (resolved_idx, r) in resolved.iter().enumerate() {
        let a = node_rects[&r.from];
        let b = node_rects[&r.to];
        let pa = r.from_side.anchor_point(a, 0.5);
        let pb = r.to_side.anchor_point(b, 0.5);

        // Sort slots on each side by outward polar angle `atan2(dot(v, tangent), dot(v, normal))`
        // toward the opposite endpoint's side anchor. This planar circular ordering minimizes edge
        // crossings uniformly across all 4 sides and all 360-degree relative positions.
        side_groups
            .entry((r.from, r.from_side))
            .or_default()
            .push(SideSlotRef {
                resolved_idx,
                is_to: false,
                sort_coord: side_polar_angle(r.from_side, pa, pb),
                edge_index: r.edge_index,
            });

        side_groups
            .entry((r.to, r.to_side))
            .or_default()
            .push(SideSlotRef {
                resolved_idx,
                is_to: true,
                sort_coord: side_polar_angle(r.to_side, pb, pa),
                edge_index: r.edge_index,
            });
    }

    // 3. Assign evenly distributed t ratios on each side.
    let mut from_ratios = vec![0.5_f32; resolved.len()];
    let mut to_ratios = vec![0.5_f32; resolved.len()];

    for slots in side_groups.values_mut() {
        slots.sort_by(|lhs, rhs| {
            lhs.sort_coord
                .total_cmp(&rhs.sort_coord)
                .then_with(|| lhs.edge_index.cmp(&rhs.edge_index))
                .then_with(|| lhs.is_to.cmp(&rhs.is_to))
        });

        let m = slots.len();
        for (j, slot) in slots.iter().enumerate() {
            let t = if m == 1 {
                0.5
            } else {
                0.25 + 0.5 * (j as f32) / ((m - 1) as f32)
            };
            if slot.is_to {
                to_ratios[slot.resolved_idx] = t;
            } else {
                from_ratios[slot.resolved_idx] = t;
            }
        }
    }

    // 4. Construct Bezier curves, 41-point arc lengths, arrowheads, and label midpoints.
    resolved
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            let a = node_rects[&r.from];
            let b = node_rects[&r.to];
            let p = r.from_side.anchor_point(a, from_ratios[idx]);
            let q = r.to_side.anchor_point(b, to_ratios[idx]);
            let np = r.from_side.normal();
            let nq = r.to_side.normal();

            let start = Point2::new(p.x + np.x * 10.0, p.y + np.y * 10.0);
            let tip = Point2::new(q.x + nq.x * 8.0, q.y + nq.y * 8.0);
            // Curve terminates right at the notched tail center of the arrowhead.
            let notch = Point2::new(tip.x + nq.x * 11.0, tip.y + nq.y * 11.0);
            let end = notch;

            let k = (start.distance_to(end) * 0.42).max(70.0);
            let ctrl1 = Point2::new(start.x + np.x * k, start.y + np.y * k);
            let ctrl2 = Point2::new(end.x + nq.x * k, end.y + nq.y * k);

            let base_center = Point2::new(tip.x + nq.x * 15.0, tip.y + nq.y * 15.0);
            let perp = Point2::new(-nq.y, nq.x);
            let arrow = [
                tip,
                Point2::new(base_center.x + perp.x * 5.8, base_center.y + perp.y * 5.8),
                notch,
                Point2::new(base_center.x - perp.x * 5.8, base_center.y - perp.y * 5.8),
            ];

            let mut samples = [Point2::ZERO; EDGE_SAMPLES];
            let mut cum_lengths = [0.0_f32; EDGE_SAMPLES];
            let denom = (EDGE_SAMPLES - 1) as f32;
            for i in 0..EDGE_SAMPLES {
                let t = (i as f32) / denom;
                samples[i] = eval_cubic(start, ctrl1, ctrl2, end, t);
                if i > 0 {
                    cum_lengths[i] = cum_lengths[i - 1] + samples[i - 1].distance_to(samples[i]);
                }
            }

            let label_center = eval_cubic(start, ctrl1, ctrl2, end, 0.5);

            EdgeGeometry {
                edge_id: r.edge_id,
                from_side: r.from_side,
                to_side: r.to_side,
                start,
                ctrl1,
                ctrl2,
                end,
                arrow,
                label_center,
                samples,
                cum_lengths,
            }
        })
        .collect()
}

/// Find the node whose center is closest to the center of `free_id`.
///
/// Used by playback mode to determine which node a free element follows (`docs/data-model.md`).
pub fn nearest_node_for_free(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    free_id: FreeId,
) -> Option<NodeId> {
    let free = board.free(free_id)?;
    let free_center = Rect::new(free.x, free.y, free.w, free.h).center();

    let mut best: Option<(NodeId, f32)> = None;
    for node in &board.nodes {
        let rect = node_rects
            .get(&node.id)
            .copied()
            .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(1.0)));
        let dist = free_center.distance_to(rect.center());
        if best.is_none_or(|(_, best_dist)| dist < best_dist) {
            best = Some((node.id, dist));
        }
    }

    best.map(|(id, _)| id)
}

fn resolve_sides(
    from_id: NodeId,
    a: Rect,
    to_id: NodeId,
    b: Rect,
    from_pref: Side,
    to_pref: Side,
    node_rects: &HashMap<NodeId, Rect>,
) -> (ResolvedSide, ResolvedSide) {
    let ac = a.center();
    let bc = b.center();
    let dx = bc.x - ac.x;
    let dy = bc.y - ac.y;

    let horizontal = dx.abs() / (a.w + b.w).max(1.0) >= dy.abs() / (a.h + b.h).max(1.0);
    let (mut auto_from, mut auto_to) = if horizontal {
        if dx >= 0.0 {
            (ResolvedSide::Right, ResolvedSide::Left)
        } else {
            (ResolvedSide::Left, ResolvedSide::Right)
        }
    } else if dy >= 0.0 {
        (ResolvedSide::Bottom, ResolvedSide::Top)
    } else {
        (ResolvedSide::Top, ResolvedSide::Bottom)
    };

    // Obstacle-aware auto side selection: if a third card directly blocks the natural exit or
    // entry face (e.g., dragging a target below a vertical stack), reroute to an open orthogonal
    // face so the curve arches cleanly around the stack instead of plunging through neighbors.
    if from_pref == Side::Auto && is_side_blocked(from_id, a, auto_from, to_id, node_rects) {
        for alt in orthogonal_alternatives(auto_from, dx, dy) {
            if !is_side_blocked(from_id, a, alt, to_id, node_rects) {
                auto_from = alt;
                break;
            }
        }
    }
    if to_pref == Side::Auto && is_side_blocked(to_id, b, auto_to, from_id, node_rects) {
        for alt in orthogonal_alternatives(auto_to, -dx, -dy) {
            if !is_side_blocked(to_id, b, alt, from_id, node_rects) {
                auto_to = alt;
                break;
            }
        }
    }

    let from_side = match from_pref {
        Side::Auto => auto_from,
        Side::Top => ResolvedSide::Top,
        Side::Right => ResolvedSide::Right,
        Side::Bottom => ResolvedSide::Bottom,
        Side::Left => ResolvedSide::Left,
    };
    let to_side = match to_pref {
        Side::Auto => auto_to,
        Side::Top => ResolvedSide::Top,
        Side::Right => ResolvedSide::Right,
        Side::Bottom => ResolvedSide::Bottom,
        Side::Left => ResolvedSide::Left,
    };

    (from_side, to_side)
}

/// Return the two sides orthogonal to `primary`, preferring the one facing `(toward_dx, toward_dy)`.
fn orthogonal_alternatives(
    primary: ResolvedSide,
    toward_dx: f32,
    toward_dy: f32,
) -> [ResolvedSide; 2] {
    match primary {
        ResolvedSide::Top | ResolvedSide::Bottom => {
            if toward_dx >= 0.0 {
                [ResolvedSide::Right, ResolvedSide::Left]
            } else {
                [ResolvedSide::Left, ResolvedSide::Right]
            }
        }
        ResolvedSide::Left | ResolvedSide::Right => {
            if toward_dy >= 0.0 {
                [ResolvedSide::Bottom, ResolvedSide::Top]
            } else {
                [ResolvedSide::Top, ResolvedSide::Bottom]
            }
        }
    }
}

/// Check whether any third node sits directly in front of `rect`'s `side` exit/entry corridor.
fn is_side_blocked(
    owner_id: NodeId,
    rect: Rect,
    side: ResolvedSide,
    other_endpoint_id: NodeId,
    node_rects: &HashMap<NodeId, Rect>,
) -> bool {
    const PROBE_DEPTH: f32 = 84.0;
    const GAP: f32 = 2.0;

    let probe = match side {
        ResolvedSide::Bottom => Rect::new(
            rect.x + rect.w * 0.1,
            rect.bottom() + GAP,
            rect.w * 0.8,
            PROBE_DEPTH,
        ),
        ResolvedSide::Top => Rect::new(
            rect.x + rect.w * 0.1,
            rect.y - GAP - PROBE_DEPTH,
            rect.w * 0.8,
            PROBE_DEPTH,
        ),
        ResolvedSide::Right => Rect::new(
            rect.right() + GAP,
            rect.y + rect.h * 0.1,
            PROBE_DEPTH,
            rect.h * 0.8,
        ),
        ResolvedSide::Left => Rect::new(
            rect.x - GAP - PROBE_DEPTH,
            rect.y + rect.h * 0.1,
            PROBE_DEPTH,
            rect.h * 0.8,
        ),
    };

    node_rects.iter().any(|(&id, &other)| {
        id != owner_id && id != other_endpoint_id && rects_intersect(probe, other)
    })
}

fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

/// Signed angle in `[-pi, pi]` from `side`'s outward normal toward `side`'s positive tangent.
fn side_polar_angle(side: ResolvedSide, origin: Point2, target: Point2) -> f32 {
    let vx = target.x - origin.x;
    let vy = target.y - origin.y;
    let n = side.normal();
    let u = side.tangent();
    let along_tangent = vx * u.x + vy * u.y;
    let along_normal = vx * n.x + vy * n.y;
    along_tangent.atan2(along_normal)
}

fn eval_cubic(p0: Point2, p1: Point2, p2: Point2, p3: Point2, t: f32) -> Point2 {
    let inv = 1.0 - t;
    let inv2 = inv * inv;
    let t2 = t * t;
    let w0 = inv2 * inv;
    let w1 = 3.0 * inv2 * t;
    let w2 = 3.0 * inv * t2;
    let w3 = t2 * t;
    Point2::new(
        w0 * p0.x + w1 * p1.x + w2 * p2.x + w3 * p3.x,
        w0 * p0.y + w1 * p1.y + w2 * p2.y + w3 * p3.y,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample::{sample_board, sample_edge_id, sample_free_id, sample_node_id};

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-2
    }

    #[test]
    fn sample_board_edges_distribute_three_outgoing_from_sticky_right_side() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);
        let geometries = compute_edges(&board, &rects);
        assert_eq!(geometries.len(), 13);

        // Node 1 (sticky, y=400, h=210) connects right -> left to nodes 3 (top), 2 (mid), 4 (bot).
        let e1_to_3 = geometries
            .iter()
            .find(|g| g.edge_id == sample_edge_id(1))
            .unwrap();
        let e1_to_2 = geometries
            .iter()
            .find(|g| g.edge_id == sample_edge_id(2))
            .unwrap();
        let e1_to_4 = geometries
            .iter()
            .find(|g| g.edge_id == sample_edge_id(3))
            .unwrap();

        assert_eq!(e1_to_3.from_side, ResolvedSide::Right);
        assert_eq!(e1_to_2.from_side, ResolvedSide::Right);
        assert_eq!(e1_to_4.from_side, ResolvedSide::Right);

        // Anchor ratios 0.25, 0.50, 0.75 along y in [400, 610] => 452.5, 505.0, 557.5.
        assert!(approx_eq(e1_to_3.start.y, 400.0 + 210.0 * 0.25));
        assert!(approx_eq(e1_to_2.start.y, 400.0 + 210.0 * 0.50));
        assert!(approx_eq(e1_to_4.start.y, 400.0 + 210.0 * 0.75));
        // Outgoing normal for Right is +x, so start.x = right + 10 = (-140 + 340) + 10 = 210.
        assert!(approx_eq(e1_to_2.start.x, 210.0));
    }

    #[test]
    fn explicit_sides_and_arrow_geometry_match_spec() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);
        let geometries = compute_edges(&board, &rects);

        // Edge 9: 5 -> 7 with explicit Right -> Left.
        let e9 = geometries
            .iter()
            .find(|g| g.edge_id == sample_edge_id(9))
            .unwrap();
        assert_eq!(e9.from_side, ResolvedSide::Right);
        assert_eq!(e9.to_side, ResolvedSide::Left);

        // Arrow tip is 8px outside target's Left side (x = 2400 - 8 = 2392); wing tips sit 15px left.
        let tip = e9.arrow[0];
        assert!(approx_eq(tip.x, 2392.0));
        assert!(approx_eq(e9.arrow[1].x, 2392.0 - 15.0));
        assert!(approx_eq(e9.arrow[2].x, 2392.0 - 11.0));
        assert!(approx_eq(e9.arrow[3].x, 2392.0 - 15.0));
        assert!(approx_eq((e9.arrow[1].y - e9.arrow[3].y).abs(), 11.6));
        assert_eq!(e9.label_center, e9.samples[20]);
    }

    #[test]
    fn trimmed_polyline_interpolates_by_arc_length() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);
        let geometries = compute_edges(&board, &rects);
        let edge = &geometries[0];

        assert!(edge.trimmed_polyline(0.0).is_empty());
        assert_eq!(edge.trimmed_polyline(1.0).len(), EDGE_SAMPLES);

        let half = edge.trimmed_polyline(0.5);
        assert!(half.len() >= 2);
        assert_eq!(half[0], edge.start);

        // Measured length of half polyline should equal ~50% of total arc length.
        let mut measured = 0.0_f32;
        for seg in half.windows(2) {
            measured += seg[0].distance_to(seg[1]);
        }
        assert!(approx_eq(measured, edge.total_length() * 0.5));
    }

    #[test]
    fn nearest_node_for_free_matches_sample_layout() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);

        // Frame 100 encloses tools/brain/memory; center (730, 475) is closest to brain (node 2).
        assert_eq!(
            nearest_node_for_free(&board, &rects, sample_free_id(100)),
            Some(sample_node_id(2))
        );
        // Label 101 ("拼回去") sits right above node 5 (core loop).
        assert_eq!(
            nearest_node_for_free(&board, &rects, sample_free_id(101)),
            Some(sample_node_id(5))
        );
        // Shape 102 (ellipse) sits over node 6 (example image).
        assert_eq!(
            nearest_node_for_free(&board, &rects, sample_free_id(102)),
            Some(sample_node_id(6))
        );
    }

    #[test]
    fn obstacle_aware_auto_side_avoids_blocked_bottom_in_vertical_stack() {
        let mut board = sample_board();
        // Move node 5 ("核心·循环") straight underneath the vertical stack (nodes 3, 2, 4).
        if let Some(n5) = board.nodes.iter_mut().find(|n| n.id == sample_node_id(5)) {
            n5.x = 680.0;
            n5.y = 1020.0;
        }
        let rects = node_rects_from_min_h(&board);
        let geos = compute_edges(&board, &rects);

        // Node 3 ("工具", top of stack) has node 2 ("大脑") directly below it -> exits Right, not Bottom!
        let from_tools = geos
            .iter()
            .find(|g| board.edge(g.edge_id).is_some_and(|e| e.from == sample_node_id(3) && e.to == sample_node_id(5)))
            .expect("edge tools -> loop");
        assert_eq!(from_tools.from_side, ResolvedSide::Right);

        // Node 4 ("记忆", bottom of stack) has open space below -> exits Bottom cleanly!
        let from_memory = geos
            .iter()
            .find(|g| board.edge(g.edge_id).is_some_and(|e| e.from == sample_node_id(4) && e.to == sample_node_id(5)))
            .expect("edge memory -> loop");
        assert_eq!(from_memory.from_side, ResolvedSide::Bottom);

        // Polar-angle slot ordering on black card's Top side places bottom-left memory on the
        // left-most slot, brain in the middle, and top-most tools on the right-most slot (no crossing!).
        let from_brain = geos
            .iter()
            .find(|g| board.edge(g.edge_id).is_some_and(|e| e.from == sample_node_id(2) && e.to == sample_node_id(5)))
            .expect("edge brain -> loop");
        assert!(
            from_memory.arrow[0].x < from_brain.arrow[0].x
                && from_brain.arrow[0].x < from_tools.arrow[0].x,
            "expected non-crossing left-to-right landing order (memory < brain < tools), got {} / {} / {}",
            from_memory.arrow[0].x,
            from_brain.arrow[0].x,
            from_tools.arrow[0].x
        );
    }
}
