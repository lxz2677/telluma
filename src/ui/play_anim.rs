//! Playback reveal animation timelines (node fade/slide, highlight ring crossfade,
//! smooth long-press `F` ghost preview fade, edge draw-in, arrow/label fade, free-element fade,
//! item slide-up, and HUD opacity).

use std::collections::HashMap;

use crate::engine::{CubicBezier, EdgePlayVisual, NodePlayVisual, PlayerState, Rect};
use crate::model::{Board, ChapterId, EdgeId, FreeId, NodeId};
use crate::theme::MotionTokens;

/// Duration (seconds) for smooth chapter progress-bar fill transitions.
const CHAPTER_FILL_SECS: f64 = 0.45;

/// Simple one-shot reveal/hide animation track (`0.0..=1.0`).
#[derive(Debug, Clone, Copy)]
struct Track {
    target_visible: bool,
    started_at: f64,
    /// Stagger delay in seconds (only applied on forward reveal).
    stagger: f64,
    /// Snapshot of progress (`0.0..=1.0`) when direction reversed mid-flight.
    from_value: f32,
}

impl Track {
    fn settled(visible: bool) -> Self {
        Self {
            target_visible: visible,
            started_at: -100.0,
            stagger: 0.0,
            from_value: if visible { 1.0 } else { 0.0 },
        }
    }

    fn eval(&self, now: f64, delay: f64, duration: f64, easing: CubicBezier) -> f32 {
        let effective_delay = if self.target_visible {
            delay + self.stagger
        } else {
            0.0
        };
        let elapsed = now - self.started_at - effective_delay;
        if elapsed <= 0.0 {
            return self.from_value;
        }
        if duration <= 0.0 || elapsed >= duration {
            return if self.target_visible { 1.0 } else { 0.0 };
        }
        let raw = (elapsed / duration).clamp(0.0, 1.0) as f32;
        let eased = easing.sample(raw);
        let to = if self.target_visible { 1.0 } else { 0.0 };
        self.from_value + (to - self.from_value) * eased
    }

    fn is_active(&self, now: f64, max_delay: f64, max_duration: f64) -> bool {
        let effective_delay = if self.target_visible {
            max_delay + self.stagger
        } else {
            0.0
        };
        (now - self.started_at) < (effective_delay + max_duration)
    }
}

/// Smooth scalar interpolation track (used for 400ms focus-ring strength crossfades).
#[derive(Debug, Clone, Copy)]
struct ScalarTrack {
    from: f32,
    to: f32,
    started_at: f64,
}

impl ScalarTrack {
    fn settled(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            started_at: -100.0,
        }
    }

    fn eval(&self, now: f64, duration: f64, easing: CubicBezier) -> f32 {
        let elapsed = now - self.started_at;
        if elapsed <= 0.0 {
            return self.from;
        }
        if duration <= 0.0 || elapsed >= duration {
            return self.to;
        }
        let eased = easing.sample((elapsed / duration).clamp(0.0, 1.0) as f32);
        self.from + (self.to - self.from) * eased
    }

    fn is_active(&self, now: f64, duration: f64) -> bool {
        (now - self.started_at) < duration
    }
}

fn target_highlight_strength(visual: NodePlayVisual) -> f32 {
    match visual {
        NodePlayVisual::Current => 1.0,
        NodePlayVisual::CurrentDimmed => 0.35,
        _ => 0.0,
    }
}

/// Opacity of unrevealed cards and free elements during long-press `F` preview-all.
const GHOST_NODE_OPACITY: f32 = 0.16;
/// Opacity multiplier of unrevealed edge arrowheads during long-press `F` preview-all.
const GHOST_EDGE_ARROW_OPACITY: f32 = 0.45;
/// Opacity of unrevealed edge label pills during long-press `F` preview-all.
const GHOST_EDGE_LABEL_OPACITY: f32 = 0.18;

/// Evaluates all per-element playback reveal animations against a single monotonic clock.
pub struct PlayAnimState {
    nodes: HashMap<NodeId, Track>,
    highlights: HashMap<NodeId, ScalarTrack>,
    edges: HashMap<EdgeId, Track>,
    frees: HashMap<FreeId, Track>,
    chapter_fills: HashMap<ChapterId, ScalarTrack>,
    ghost_preview: Track,
    hud: Track,
}

impl PlayAnimState {
    /// Initialize tracks for the starting state of playback (already-revealed items start settled).
    pub fn new(
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
        player: &PlayerState,
        now: f64,
    ) -> Self {
        let mut nodes = HashMap::with_capacity(board.nodes.len());
        let mut highlights = HashMap::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let vis = player.is_node_revealed(board, node.id);
            nodes.insert(node.id, Track::settled(vis));
            let hl = target_highlight_strength(player.node_visual(board, node.id));
            highlights.insert(
                node.id,
                ScalarTrack {
                    from: 0.0,
                    to: hl,
                    started_at: now,
                },
            );
        }

        let mut edges = HashMap::with_capacity(board.edges.len());
        for edge in &board.edges {
            let vis = matches!(
                player.edge_visual(board, edge),
                EdgePlayVisual::Revealed | EdgePlayVisual::Highlighted
            );
            edges.insert(edge.id, Track::settled(vis));
        }

        let mut frees = HashMap::with_capacity(board.frees.len());
        for free in &board.frees {
            let vis = player.is_free_revealed(board, node_rects, free.id);
            frees.insert(free.id, Track::settled(vis));
        }

        let mut chapter_fills = HashMap::new();
        if let Some(snap) = board.playback_progress(player.step) {
            for seg in snap.segments {
                chapter_fills.insert(seg.id, ScalarTrack::settled(seg.fill));
            }
        }

        // HUD starts visible on entering playback (auto-hides after 2.5s via timer).
        let hud = Track {
            target_visible: true,
            started_at: now,
            stagger: 0.0,
            from_value: 0.0,
        };

        Self {
            nodes,
            highlights,
            edges,
            frees,
            chapter_fills,
            ghost_preview: Track::settled(false),
            hud,
        }
    }

    /// Immediately settle all element reveal, highlight, edge, free, and ghost tracks to
    /// match `player`'s current state (used for direct jumps such as clicking a card while
    /// holding `F`, or `Home`/`End`, so intermediate steps do not replay cluttered animations).
    pub fn snap_to_state(
        &mut self,
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
        player: &PlayerState,
    ) {
        self.ghost_preview = Track::settled(player.preview_all);

        for node in &board.nodes {
            let vis = player.is_node_revealed(board, node.id);
            self.nodes.insert(node.id, Track::settled(vis));
            let hl = target_highlight_strength(player.node_visual(board, node.id));
            self.highlights.insert(node.id, ScalarTrack::settled(hl));
        }

        for edge in &board.edges {
            let vis = player.is_node_revealed(board, edge.from)
                && player.is_node_revealed(board, edge.to);
            self.edges.insert(edge.id, Track::settled(vis));
        }

        for free in &board.frees {
            let vis = player.is_free_revealed(board, node_rects, free.id);
            self.frees.insert(free.id, Track::settled(vis));
        }

        self.chapter_fills.clear();
        if let Some(snap) = board.playback_progress(player.step) {
            for seg in snap.segments {
                self.chapter_fills.insert(seg.id, ScalarTrack::settled(seg.fill));
            }
        }
    }

    /// Reconcile animation tracks after any [`PlayerState`] transition.
    pub fn sync(
        &mut self,
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
        player: &PlayerState,
        now: f64,
        motion: &MotionTokens,
    ) {
        let current_group = board.steps.get(player.step).map(Vec::as_slice).unwrap_or(&[]);
        let stagger_for = |node_id: NodeId| -> f64 {
            current_group
                .iter()
                .position(|&id| id == node_id)
                .map(|pos| pos as f64 * motion.step_stagger_secs)
                .unwrap_or(0.0)
        };

        // 0. Smooth preview-all (`hold F`) ghost fade track: waits briefly while camera pulls back.
        if self.ghost_preview.target_visible != player.preview_all {
            let cur = self.ghost_factor(now, motion);
            self.ghost_preview = Track {
                target_visible: player.preview_all,
                started_at: now,
                stagger: 0.0,
                from_value: cur,
            };
        }

        // 1. Nodes & focus-ring highlight crossfades.
        for node in &board.nodes {
            let target = player.is_node_revealed(board, node.id);
            let prev_track = self
                .nodes
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| Track::settled(false));

            if prev_track.target_visible != target {
                let current_val = prev_track.eval(
                    now,
                    motion.node_fade_delay_secs,
                    motion.node_fade_secs,
                    motion.ease,
                );
                self.nodes.insert(
                    node.id,
                    Track {
                        target_visible: target,
                        started_at: now,
                        stagger: if target { stagger_for(node.id) } else { 0.0 },
                        from_value: current_val,
                    },
                );
            }

            let target_hl = target_highlight_strength(player.node_visual(board, node.id));
            let prev_hl = self
                .highlights
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| ScalarTrack::settled(0.0));
            if (prev_hl.to - target_hl).abs() > 1e-3 {
                let cur_hl = prev_hl.eval(now, motion.highlight_fade_secs, motion.ease);
                self.highlights.insert(
                    node.id,
                    ScalarTrack {
                        from: cur_hl,
                        to: target_hl,
                        started_at: now,
                    },
                );
            }
        }

        // 2. Edges (staggered by destination node).
        for edge in &board.edges {
            let target = player.is_node_revealed(board, edge.from)
                && player.is_node_revealed(board, edge.to);
            let prev_track = self
                .edges
                .get(&edge.id)
                .copied()
                .unwrap_or_else(|| Track::settled(false));
            if prev_track.target_visible != target {
                let current_val = prev_track.eval(
                    now,
                    motion.edge_draw_delay_secs,
                    motion.edge_draw_secs,
                    motion.edge_draw_easing,
                );
                self.edges.insert(
                    edge.id,
                    Track {
                        target_visible: target,
                        started_at: now,
                        stagger: if target { stagger_for(edge.to) } else { 0.0 },
                        from_value: current_val,
                    },
                );
            }
        }

        // 3. Free elements (staggered by nearest node).
        for free in &board.frees {
            let nearest = crate::engine::nearest_node_for_free(board, node_rects, free.id);
            let target = nearest.is_some_and(|nid| player.is_node_revealed(board, nid));
            let prev_track = self
                .frees
                .get(&free.id)
                .copied()
                .unwrap_or_else(|| Track::settled(false));
            if prev_track.target_visible != target {
                let current_val = prev_track.eval(
                    now,
                    motion.free_fade_delay_secs,
                    motion.free_fade_secs,
                    motion.ease,
                );
                self.frees.insert(
                    free.id,
                    Track {
                        target_visible: target,
                        started_at: now,
                        stagger: if target {
                            nearest.map(stagger_for).unwrap_or(0.0)
                        } else {
                            0.0
                        },
                        from_value: current_val,
                    },
                );
            }
        }

        // 4. Smooth chapter progress-bar fill transitions.
        if let Some(snap) = board.playback_progress(player.step) {
            for seg in snap.segments {
                let prev = self
                    .chapter_fills
                    .get(&seg.id)
                    .copied()
                    .unwrap_or_else(|| ScalarTrack::settled(seg.fill));
                if (prev.to - seg.fill).abs() > 1e-3 {
                    let cur = prev.eval(now, CHAPTER_FILL_SECS, motion.ease);
                    self.chapter_fills.insert(
                        seg.id,
                        ScalarTrack {
                            from: cur,
                            to: seg.fill,
                            started_at: now,
                        },
                    );
                }
            }
        }
    }

    /// Smoothly show or hide the bottom playback HUD.
    pub fn set_hud_visible(&mut self, visible: bool, now: f64, motion: &MotionTokens) {
        if self.hud.target_visible != visible {
            let cur = self.hud.eval(now, 0.0, motion.hud_fade_secs, motion.ease);
            self.hud = Track {
                target_visible: visible,
                started_at: now,
                stagger: 0.0,
                from_value: cur,
            };
        }
    }

    pub fn hud_visible(&self) -> bool {
        self.hud.target_visible
    }

    pub fn hud_opacity(&self, now: f64, motion: &MotionTokens) -> f32 {
        self.hud.eval(now, 0.0, motion.hud_fade_secs, motion.ease)
    }

    /// Smooth preview-all ghost intensity (`0.0..=1.0`).
    ///
    /// Delays slightly (`ghost_fade_delay_secs`) when holding `F` so the camera starts pulling
    /// back before unrevealed ghost cards materialize, and dissolves smoothly on release.
    pub fn ghost_factor(&self, now: f64, motion: &MotionTokens) -> f32 {
        if self.ghost_preview.target_visible {
            self.ghost_preview.eval(
                now,
                motion.ghost_fade_delay_secs,
                motion.ghost_fade_secs,
                motion.ease,
            )
        } else {
            self.ghost_preview
                .eval(now, 0.0, motion.ghost_hide_secs, motion.ease)
        }
    }

    /// Smooth focus-ring highlight strength (`0.0` none, `0.35` dimmed, `1.0` active current).
    pub fn node_highlight_strength(
        &self,
        node_id: NodeId,
        now: f64,
        motion: &MotionTokens,
    ) -> f32 {
        self.highlights
            .get(&node_id)
            .map_or(0.0, |t| t.eval(now, motion.highlight_fade_secs, motion.ease))
    }

    /// Evaluate `(opacity, offset_y_world_px)` for a node during playback.
    pub fn node_transform(
        &self,
        node_id: NodeId,
        visual: NodePlayVisual,
        now: f64,
        motion: &MotionTokens,
    ) -> (f32, f32) {
        let ghost = self.ghost_factor(now, motion);
        if visual == NodePlayVisual::Ghost {
            return (GHOST_NODE_OPACITY * ghost, 0.0);
        }
        let Some(track) = self.nodes.get(&node_id) else {
            return if ghost > 0.005 {
                (GHOST_NODE_OPACITY * ghost, 0.0)
            } else {
                (0.0, 14.0)
            };
        };
        let opacity = track.eval(
            now,
            motion.node_fade_delay_secs,
            motion.node_fade_secs,
            motion.ease,
        );
        if !track.target_visible && ghost > 0.005 {
            // Keep unrevealed cards dissolving cleanly as `F` is released.
            return (opacity.max(GHOST_NODE_OPACITY * ghost), 0.0);
        }
        let slide_t = track.eval(
            now,
            motion.node_scale_delay_secs,
            motion.node_scale_secs,
            motion.spring_out,
        );
        let offset_y = (1.0 - slide_t) * 14.0;
        (opacity, offset_y)
    }

    /// Evaluate `(draw_progress, arrow_opacity, label_opacity)` for an edge during playback.
    pub fn edge_progress(
        &self,
        edge_id: EdgeId,
        visual: EdgePlayVisual,
        now: f64,
        motion: &MotionTokens,
    ) -> (f32, f32, f32) {
        let ghost = self.ghost_factor(now, motion);
        if visual == EdgePlayVisual::PendingGhost {
            return if ghost > 0.005 {
                (
                    1.0,
                    GHOST_EDGE_ARROW_OPACITY * ghost,
                    GHOST_EDGE_LABEL_OPACITY * ghost,
                )
            } else {
                (0.0, 0.0, 0.0)
            };
        }
        let Some(track) = self.edges.get(&edge_id) else {
            return (0.0, 0.0, 0.0);
        };
        let draw = track.eval(
            now,
            motion.edge_draw_delay_secs,
            motion.edge_draw_secs,
            motion.edge_draw_easing,
        );
        let arrow = track.eval(
            now,
            motion.edge_arrow_delay_secs,
            motion.edge_arrow_fade_secs,
            motion.ease,
        );
        let label = track.eval(
            now,
            motion.edge_label_delay_secs,
            motion.edge_label_fade_secs,
            motion.ease,
        );
        if !track.target_visible && ghost > 0.005 {
            return (
                1.0,
                arrow.max(GHOST_EDGE_ARROW_OPACITY * ghost),
                label.max(GHOST_EDGE_LABEL_OPACITY * ghost),
            );
        }
        (draw, arrow, label)
    }

    /// Evaluate opacity for a free element during playback.
    pub fn free_opacity(&self, free_id: FreeId, now: f64, motion: &MotionTokens) -> f32 {
        let ghost = self.ghost_factor(now, motion);
        let Some(track) = self.frees.get(&free_id) else {
            return GHOST_NODE_OPACITY * ghost;
        };
        let op = track.eval(
            now,
            motion.free_fade_delay_secs,
            motion.free_fade_secs,
            motion.ease,
        );
        if !track.target_visible && ghost > 0.005 {
            op.max(GHOST_NODE_OPACITY * ghost)
        } else {
            op
        }
    }

    /// Smoothly interpolated fill fraction (`0.0..=1.0`) for a chapter progress segment.
    pub fn chapter_fill(
        &self,
        chapter_id: ChapterId,
        fallback: f32,
        now: f64,
        motion: &MotionTokens,
    ) -> f32 {
        self.chapter_fills
            .get(&chapter_id)
            .map(|t| t.eval(now, CHAPTER_FILL_SECS, motion.ease).clamp(0.0, 1.0))
            .unwrap_or(fallback)
    }

    /// Whether any reveal/hide, highlight crossfade, ghost preview, chapter progress, or HUD animation is in flight.
    pub fn is_animating(&self, now: f64, motion: &MotionTokens) -> bool {
        if self.hud.is_active(now, 0.0, motion.hud_fade_secs) {
            return true;
        }
        if self
            .chapter_fills
            .values()
            .any(|t| t.is_active(now, CHAPTER_FILL_SECS))
        {
            return true;
        }
        let ghost_dur = if self.ghost_preview.target_visible {
            motion.ghost_fade_secs
        } else {
            motion.ghost_hide_secs
        };
        if self
            .ghost_preview
            .is_active(now, motion.ghost_fade_delay_secs, ghost_dur)
        {
            return true;
        }
        if self
            .highlights
            .values()
            .any(|t| t.is_active(now, motion.highlight_fade_secs))
        {
            return true;
        }
        if self.nodes.values().any(|t| {
            t.is_active(
                now,
                motion.node_scale_delay_secs,
                motion.node_scale_secs.max(motion.node_fade_secs),
            )
        }) {
            return true;
        }
        if self.edges.values().any(|t| {
            t.is_active(
                now,
                motion.edge_arrow_delay_secs,
                motion.edge_arrow_fade_secs.max(motion.edge_draw_secs),
            )
        }) {
            return true;
        }
        self.frees
            .values()
            .any(|t| t.is_active(now, motion.free_fade_delay_secs, motion.free_fade_secs))
    }
}
