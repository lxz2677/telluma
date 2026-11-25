//! Playback state machine: step/sub-item progression, peek, overview, preview-all,
//! visibility queries, and target camera calculation (pure logic; no GPUI dependency).

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::model::{Board, Edge, FreeContent, FreeElement, FreeId, NodeId};

use super::camera::{Camera, ChapterProgressMetrics, Rect, Size2};
use super::geometry::nearest_node_for_free;

/// Result of pressing `Esc` in playback mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeOutcome {
    /// Consumed by exiting overview or clearing peek; stay in playback mode.
    Handled,
    /// Nothing left to dismiss; exit playback mode back to editing.
    ExitPlayMode,
}

/// Visual presentation state of a node during playback (`docs/play-mode.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodePlayVisual {
    /// Not yet revealed (`opacity: 0`, `scale: 0.94`).
    Hidden,
    /// Unrevealed ghost shown while holding `F` (`opacity: 0.32`, dashed outline).
    Ghost,
    /// Previously revealed node (not currently focused or peeked).
    Revealed,
    /// Active step node in focus (full template highlight ring + shadow).
    Current,
    /// Active step node while peeking at another node (35% ring, no shadow).
    CurrentDimmed,
    /// Previously revealed node currently being peeked (dashed accent outline + shadow).
    Peeking,
}

/// Visual presentation state of an edge during playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgePlayVisual {
    /// At least one endpoint is hidden and preview-all is off.
    Hidden,
    /// At least one endpoint is unrevealed while holding `F` (pending ghost color).
    PendingGhost,
    /// Both endpoints are revealed (normal revealed edge color).
    Revealed,
    /// Both endpoints are revealed, not in overview, and `to` is in the focus set.
    Highlighted,
}

/// Playback state machine for a single [`Board`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    /// Current playback step index (`0..board.steps.len()`).
    pub step: usize,
    /// Overview mode (zoomed out to frame all revealed content).
    pub overview: bool,
    /// Temporarily focused previously-revealed node without altering playback progress.
    pub peek: Option<NodeId>,
    /// Latched preview-all mode triggered by long-pressing `F` (shows unrevealed nodes as ghosts).
    pub preview_all: bool,
    /// `true` when `overview` was reached naturally by advancing past the final step (so `Esc`
    /// exits playback directly instead of flying back to the last card).
    pub ending_overview: bool,
    /// `true` when the presenter has manually zoomed or panned off the automatic playback camera
    /// track (never spoils unrevealed steps; cleared automatically on step changes, `0`, `Esc`,
    /// double-click empty, or clicking the zoom readout).
    pub free_camera: bool,
}

impl PlayerState {
    /// Start playback at `start_step` (clamped to valid range). Returns `None` if `board` has no steps.
    pub fn start(board: &Board, start_step: usize) -> Option<Self> {
        if board.steps.is_empty() {
            return None;
        }
        let step = start_step.min(board.steps.len() - 1);
        Some(Self {
            step,
            overview: false,
            peek: None,
            preview_all: false,
            ending_overview: false,
            free_camera: false,
        })
    }

    /// Start playback from the earliest step among `selected_nodes` (for `⌥⌘⏎`).
    pub fn start_from_selection(board: &Board, selected_nodes: &[NodeId]) -> Option<Self> {
        let start_step = selected_nodes
            .iter()
            .filter_map(|&id| board.rank(id))
            .min()
            .unwrap_or(0);
        Self::start(board, start_step)
    }

    /// Mark the camera as manually detached from the automatic playback track.
    pub fn enter_free_camera(&mut self) {
        self.free_camera = true;
    }

    /// Return to the automatic playback camera track. Returns `true` if previously detached.
    pub fn reset_free_camera(&mut self) -> bool {
        let was = self.free_camera;
        self.free_camera = false;
        was
    }

    /// Whether pressing "previous" has any effect (used to dim the HUD ‹ button).
    pub fn can_prev(&self) -> bool {
        self.step > 0 || self.overview || self.peek.is_some() || self.free_camera
    }

    /// Advance playback (`→`, `↓`, `Space`, `PageDown`, `Enter`).
    pub fn next(&mut self, board: &Board) {
        if board.steps.is_empty() {
            return;
        }
        self.free_camera = false;

        // 1. Peeking (and not in overview): clear peek first, then advance unless already finished.
        if self.peek.is_some() && !self.overview {
            self.peek = None;
            if self.step + 1 < board.steps.len() {
                self.advance_progress(board);
            }
            return;
        }

        // 2. In overview: exit overview, returning to whatever was focused (including peek).
        if self.overview {
            self.overview = false;
            self.preview_all = false;
            self.ending_overview = false;
            return;
        }

        // 3. Normal progression: next step -> closing overview at the very end.
        self.advance_progress(board);
    }

    fn advance_progress(&mut self, board: &Board) {
        if self.step + 1 < board.steps.len() {
            self.step += 1;
            self.overview = false;
            self.ending_overview = false;
            self.peek = None;
        } else {
            self.overview = true;
            self.ending_overview = true;
        }
    }

    /// Step backward (`←`, `↑`, `PageUp`, `Backspace`).
    pub fn prev(&mut self) {
        if self.overview {
            self.overview = false;
            self.preview_all = false;
            self.ending_overview = false;
            self.free_camera = false;
        } else if self.peek.is_some() {
            self.peek = None;
            self.free_camera = false;
        } else if self.step > 0 {
            self.step -= 1;
            self.free_camera = false;
        } else {
            self.free_camera = false;
        }
    }

    /// Jump directly to a specific step (e.g. clicking a chapter segment in the top progress bar).
    pub fn jump_to_step(&mut self, board: &Board, step: usize) -> bool {
        if step >= board.steps.len() {
            return false;
        }
        self.step = step;
        self.overview = false;
        self.peek = None;
        self.preview_all = false;
        self.ending_overview = false;
        self.free_camera = false;
        true
    }

    /// Jump to the first step (`Home`).
    pub fn go_home(&mut self) {
        self.step = 0;
        self.overview = false;
        self.peek = None;
        self.preview_all = false;
        self.ending_overview = false;
        self.free_camera = false;
    }

    /// Jump to the last step (`End`).
    pub fn go_end(&mut self, board: &Board) {
        if board.steps.is_empty() {
            return;
        }
        self.step = board.steps.len() - 1;
        self.overview = false;
        self.peek = None;
        self.preview_all = false;
        self.ending_overview = false;
        self.free_camera = false;
    }

    /// Short-press `F` (triggered on key release `< 450ms`): toggle overview (also exits latched preview-all).
    pub fn toggle_overview(&mut self) {
        self.free_camera = false;
        if self.overview || self.preview_all {
            self.overview = false;
            self.preview_all = false;
            self.ending_overview = false;
        } else {
            self.overview = true;
            self.ending_overview = false;
        }
    }

    /// Long-press `F` (`>= 450ms`): latch preview-all + overview so the user can release `F`
    /// freely and either click any card to jump or short-press `F` / `Esc` to return.
    ///
    /// Returns `true` if state changed.
    pub fn enter_preview_all(&mut self) -> bool {
        if self.preview_all && self.overview && !self.free_camera {
            return false;
        }
        self.preview_all = true;
        self.overview = true;
        self.ending_overview = false;
        self.free_camera = false;
        true
    }

    /// Handle `Esc`:
    /// - While manually zoomed/panned off-track -> glide smoothly back onto track;
    /// - At the natural closing overview after the final step -> exit playback immediately;
    /// - During manual overview / long-press `F` preview -> dismiss overview back to current step;
    /// - While peeking an earlier node -> clear peek;
    /// - Otherwise -> exit playback mode.
    pub fn escape(&mut self) -> EscapeOutcome {
        if self.free_camera {
            self.free_camera = false;
            return EscapeOutcome::Handled;
        }
        if self.ending_overview && !self.preview_all {
            return EscapeOutcome::ExitPlayMode;
        }
        if self.overview || self.preview_all {
            self.overview = false;
            self.preview_all = false;
            return EscapeOutcome::Handled;
        }
        if self.peek.is_some() {
            self.peek = None;
            return EscapeOutcome::Handled;
        }
        EscapeOutcome::ExitPlayMode
    }

    /// Handle clicking a node on the canvas during playback.
    ///
    /// Returns `true` if the click changed playback state.
    pub fn click_node(&mut self, board: &Board, node_id: NodeId) -> bool {
        let Some(rank) = board.rank(node_id) else {
            return false;
        };

        // Preview-all: clicking any node (including unrevealed ghosts) jumps directly to its step.
        if self.preview_all {
            self.step = rank;
            self.preview_all = false;
            self.overview = false;
            self.ending_overview = false;
            self.peek = None;
            self.free_camera = false;
            return true;
        }

        // Ignore clicks on hidden nodes outside preview-all.
        if rank > self.step {
            return false;
        }

        if board.is_node_in_step(self.step, node_id) {
            let changed = self.peek.is_some() || self.overview || self.free_camera;
            self.peek = None;
            self.overview = false;
            self.ending_overview = false;
            self.free_camera = false;
            changed
        } else {
            let changed = self.overview || self.peek != Some(node_id) || self.free_camera;
            self.overview = false;
            self.ending_overview = false;
            self.peek = Some(node_id);
            self.free_camera = false;
            changed
        }
    }

    /// Handle clicking empty canvas space during playback (clears peek).
    pub fn click_empty(&mut self) -> bool {
        if self.peek.take().is_some() {
            self.free_camera = false;
            true
        } else {
            false
        }
    }

    // =========================================================================
    // Visibility & focus queries
    // =========================================================================

    /// Whether `node_id` has been revealed at the current playback step (`rank <= step`).
    pub fn is_node_revealed(&self, board: &Board, node_id: NodeId) -> bool {
        board.rank(node_id).is_some_and(|rank| rank <= self.step)
    }

    /// Determine the visual state of `node_id` during playback.
    pub fn node_visual(&self, board: &Board, node_id: NodeId) -> NodePlayVisual {
        let Some(rank) = board.rank(node_id) else {
            return NodePlayVisual::Hidden;
        };
        if rank > self.step {
            return if self.preview_all {
                NodePlayVisual::Ghost
            } else {
                NodePlayVisual::Hidden
            };
        }
        if self.overview {
            return NodePlayVisual::Revealed;
        }
        if self.peek == Some(node_id) {
            return NodePlayVisual::Peeking;
        }
        if board.is_node_in_step(self.step, node_id) {
            return if self.peek.is_some() {
                NodePlayVisual::CurrentDimmed
            } else {
                NodePlayVisual::Current
            };
        }
        NodePlayVisual::Revealed
    }

    /// Determine the visual state of an edge during playback.
    pub fn edge_visual(&self, board: &Board, edge: &Edge) -> EdgePlayVisual {
        let from_ok = self.is_node_revealed(board, edge.from);
        let to_ok = self.is_node_revealed(board, edge.to);
        if !from_ok || !to_ok {
            return if self.preview_all {
                EdgePlayVisual::PendingGhost
            } else {
                EdgePlayVisual::Hidden
            };
        }
        if !self.overview && self.is_in_focus_set(board, edge.to) {
            EdgePlayVisual::Highlighted
        } else {
            EdgePlayVisual::Revealed
        }
    }

    /// Whether a free element is visible (follows its nearest node, or visible in preview-all).
    pub fn is_free_revealed(
        &self,
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
        free_id: FreeId,
    ) -> bool {
        if self.preview_all {
            return true;
        }
        nearest_node_for_free(board, node_rects, free_id)
            .is_some_and(|nearest| self.is_node_revealed(board, nearest))
    }

    /// Nodes currently targeted by the camera when not in overview (peek node, else current step).
    pub fn focus_nodes(&self, board: &Board) -> Vec<NodeId> {
        if let Some(peek_id) = self.peek {
            vec![peek_id]
        } else {
            board.steps.get(self.step).cloned().unwrap_or_default()
        }
    }

    fn is_in_focus_set(&self, board: &Board, node_id: NodeId) -> bool {
        if let Some(peek_id) = self.peek {
            peek_id == node_id
        } else {
            board
                .steps
                .get(self.step)
                .is_some_and(|group| group.contains(&node_id))
        }
    }

    /// Compute the target [`Camera`] for the current playback state and viewport size.
    pub fn target_camera(
        &self,
        board: &Board,
        node_rects: &HashMap<NodeId, Rect>,
        viewport: Size2,
    ) -> Camera {
        let top_inset = if board.has_visible_progress() {
            ChapterProgressMetrics::for_viewport(viewport).top_inset
        } else {
            0.0
        };

        if self.overview {
            let mut rects = Vec::new();
            for node in &board.nodes {
                if (self.preview_all || self.is_node_revealed(board, node.id))
                    && let Some(&r) = node_rects.get(&node.id)
                {
                    rects.push(r);
                }
            }
            for free in &board.frees {
                if self.is_free_revealed(board, node_rects, free.id) {
                    rects.push(free_visual_rect(free));
                }
            }
            match Rect::union_all(rects) {
                Some(bounds) => Camera::overview_bounds_with_top_inset(viewport, bounds, top_inset),
                None => Camera::centered_origin(viewport),
            }
        } else {
            let focus = self.focus_nodes(board);
            let focus_set: HashSet<NodeId> = focus.iter().copied().collect();
            let focus_groups: HashSet<Uuid> = board
                .nodes
                .iter()
                .filter(|n| focus_set.contains(&n.id))
                .filter_map(|n| n.group_id)
                .collect();

            let mut rects: Vec<Rect> = focus
                .iter()
                .filter_map(|id| node_rects.get(id).copied())
                .collect();

            for free in &board.frees {
                let locked_with_focus = free
                    .group_id
                    .is_some_and(|gid| focus_groups.contains(&gid));
                let companion = match &free.content {
                    FreeContent::Frame { .. } => {
                        let frame_rect = Rect::new(free.x, free.y, free.w, free.h);
                        let mut has_focus_inside = false;
                        let mut has_other_revealed_inside = false;
                        for node in &board.nodes {
                            let Some(&nr) = node_rects.get(&node.id) else {
                                continue;
                            };
                            if frame_rect.contains(nr.center()) {
                                if focus_set.contains(&node.id) {
                                    has_focus_inside = true;
                                } else if self.is_node_revealed(board, node.id) {
                                    has_other_revealed_inside = true;
                                }
                            }
                        }
                        has_focus_inside && !has_other_revealed_inside
                    }
                    FreeContent::Label { .. } => {
                        nearest_node_for_free(board, node_rects, free.id).is_some_and(|nearest| {
                            focus_set.contains(&nearest)
                                && node_rects.get(&nearest).is_some_and(|nr| {
                                    rect_edge_distance(
                                        Rect::new(free.x, free.y, free.w, free.h),
                                        *nr,
                                    ) <= 140.0
                                })
                        })
                    }
                    FreeContent::Shape { .. } => false,
                };

                if locked_with_focus || companion {
                    rects.push(free_visual_rect(free));
                }
            }

            match Rect::union_all(rects) {
                Some(bounds) => Camera::focus_bounds_with_top_inset(
                    viewport,
                    bounds,
                    focus.len() > 1,
                    top_inset,
                ),
                None => Camera::centered_origin(viewport),
            }
        }
    }
}

/// Visual bounding rect of a free element, adding top headroom for a `Frame`'s floating title pill.
fn free_visual_rect(free: &FreeElement) -> Rect {
    let top_pad = match free.content {
        FreeContent::Frame { ref title, .. } if !title.trim().is_empty() => 18.0,
        _ => 0.0,
    };
    Rect::new(free.x, free.y - top_pad, free.w, free.h + top_pad)
}

/// Euclidean distance between the closest edges of two axis-aligned rects (`0.0` if overlapping).
fn rect_edge_distance(a: Rect, b: Rect) -> f32 {
    let dx = (a.x - b.right()).max(b.x - a.right()).max(0.0);
    let dy = (a.y - b.bottom()).max(b.y - a.bottom()).max(0.0);
    dx.hypot(dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::geometry::node_rects_from_min_h;
    use crate::model::TemplateId;
    use crate::model::sample::{sample_board, sample_free_id, sample_node_id};

    #[test]
    fn empty_board_cannot_start_playback() {
        let empty = Board::empty(TemplateId::Beige);
        assert!(PlayerState::start(&empty, 0).is_none());
    }

    #[test]
    fn full_sample_board_step_walkthrough() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);
        let mut player = PlayerState::start(&board, 0).unwrap();

        // Step 0: only node 0 revealed; can_prev is false.
        assert!(!player.can_prev());
        assert_eq!(player.node_visual(&board, sample_node_id(0)), NodePlayVisual::Current);
        assert_eq!(player.node_visual(&board, sample_node_id(1)), NodePlayVisual::Hidden);

        // Step 1: sticky note.
        player.next(&board);
        assert_eq!(player.step, 1);

        // Step 2: [tools (3), brain (2), memory (4)] appear together as one step.
        player.next(&board);
        assert_eq!(player.step, 2);
        // Frame 100 follows nearest node (brain = node 2), so it is now revealed.
        assert!(player.is_free_revealed(&board, &rects, sample_free_id(100)));
        assert!(!player.is_free_revealed(&board, &rects, sample_free_id(101)));

        // Next moves directly to step 3 (tools.ts), and prev steps cleanly back to step 2.
        player.next(&board);
        assert_eq!(player.step, 3);
        player.prev();
        assert_eq!(player.step, 2);

        // Jump to end (step 7 = summary), then next enters overview.
        player.go_end(&board);
        assert_eq!(player.step, 7);
        assert!(!player.overview);
        player.next(&board);
        assert!(player.overview);
        assert!(player.ending_overview);
        // Pressing Esc at the closing overview exits playback mode directly in one press.
        assert_eq!(player.escape(), EscapeOutcome::ExitPlayMode);
    }

    #[test]
    fn peek_overview_and_escape_chain() {
        let board = sample_board();
        let mut player = PlayerState::start(&board, 4).unwrap(); // Step 4: loop (node 5).
        let n0 = sample_node_id(0);
        let n5 = sample_node_id(5);

        // Click earlier revealed node 0 -> peek node 0, current node 5 dimmed.
        assert!(player.click_node(&board, n0));
        assert_eq!(player.peek, Some(n0));
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::Peeking);
        assert_eq!(player.node_visual(&board, n5), NodePlayVisual::CurrentDimmed);

        // Toggle overview on & off while peeking -> preserves peek!
        player.toggle_overview();
        assert!(player.overview);
        assert_eq!(player.peek, Some(n0));
        player.next(&board); // Next in overview exits overview back to peeked node.
        assert!(!player.overview);
        assert_eq!(player.peek, Some(n0));

        // Next while peeking clears peek AND advances from step 4 to step 5.
        player.next(&board);
        assert_eq!(player.peek, None);
        assert_eq!(player.step, 5);

        // Esc chain: overview -> peek -> exit play mode.
        assert!(player.click_node(&board, n0));
        player.toggle_overview();
        assert_eq!(player.escape(), EscapeOutcome::Handled);
        assert!(!player.overview);
        assert_eq!(player.peek, Some(n0));
        assert_eq!(player.escape(), EscapeOutcome::Handled);
        assert_eq!(player.peek, None);
        assert_eq!(player.escape(), EscapeOutcome::ExitPlayMode);
    }

    #[test]
    fn latched_preview_all_toggle_and_ghost_jump() {
        let board = sample_board();
        let mut player = PlayerState::start(&board, 1).unwrap();
        let future_node = sample_node_id(10); // Step 7 (unrevealed).

        // Long-press F latches preview_all + overview; future node is Ghost.
        assert!(player.enter_preview_all());
        assert!(!player.enter_preview_all());
        assert!(player.preview_all);
        assert!(player.overview);
        assert_eq!(player.node_visual(&board, future_node), NodePlayVisual::Ghost);

        // Short-press F returns cleanly back to the previous step.
        player.toggle_overview();
        assert!(!player.preview_all);
        assert!(!player.overview);
        assert_eq!(player.step, 1);

        // Long-press F again and click future ghost node -> jumps directly to step 7.
        assert!(player.enter_preview_all());
        assert!(player.click_node(&board, future_node));
        assert_eq!(player.step, 7);
        assert!(!player.preview_all);
        assert!(!player.overview);
    }

    #[test]
    fn target_camera_computes_focus_and_overview() {
        let board = sample_board();
        let rects = node_rects_from_min_h(&board);
        let viewport = Size2::new(1440.0, 900.0);

        let mut player = PlayerState::start(&board, 2).unwrap(); // Multi-node step [3, 2, 4].
        let focus_cam = player.target_camera(&board, &rects, viewport);
        player.toggle_overview();
        let over_cam = player.target_camera(&board, &rects, viewport);

        // Overview frames nodes 0..=4 plus frame 100, so it zooms out further than step 2 focus.
        assert!(over_cam.s < focus_cam.s);
    }

    #[test]
    fn focus_camera_includes_enclosing_frame_and_nearby_labels_without_clipping() {
        let board = crate::model::sample::guide_board();
        let rects = node_rects_from_min_h(&board);
        let viewport = Size2::new(1504.0, 846.0);

        // Step 2: 3 vertical workflow cards wrapped by frame 100 ("三步上手").
        let step2 = PlayerState::start(&board, 2).unwrap();
        let cam2 = step2.target_camera(&board, &rects, viewport);
        let frame = board
            .frees
            .iter()
            .find(|f| f.id == sample_free_id(100))
            .expect("guide frame");
        let frame_screen = cam2.world_rect_to_screen(free_visual_rect(frame));
        assert!(
            frame_screen.y >= 31.5,
            "frame title pill must not clip at top: y={}",
            frame_screen.y
        );
        assert!(
            frame_screen.bottom() <= viewport.h - 31.5,
            "frame bottom must stay inside safe vertical band: bottom={}",
            frame_screen.bottom()
        );

        // Step 3: dark card 5 + nearby label 101 ("讲解与录屏").
        let step3 = PlayerState::start(&board, 3).unwrap();
        let cam3 = step3.target_camera(&board, &rects, viewport);
        let label = board
            .frees
            .iter()
            .find(|f| f.id == sample_free_id(101))
            .expect("guide label");
        let label_screen = cam3.world_rect_to_screen(Rect::new(label.x, label.y, label.w, label.h));
        assert!(
            label_screen.y >= 60.0,
            "attached label must be comfortably visible: y={}",
            label_screen.y
        );

        // Step 4: templates & atomic widgets cluster wrapped by frame 102.
        let step4 = PlayerState::start(&board, 4).unwrap();
        let cam4 = step4.target_camera(&board, &rects, viewport);
        let style_frame = board
            .frees
            .iter()
            .find(|f| f.id == sample_free_id(102))
            .expect("guide style frame");
        let style_screen = cam4.world_rect_to_screen(free_visual_rect(style_frame));
        assert!(
            style_screen.y >= 31.5 && style_screen.bottom() <= viewport.h - 31.5,
            "style frame must stay cleanly inside vertical safe band: {style_screen:?}"
        );
    }

    #[test]
    fn revisit_steps_refocus_without_hiding_or_breaking_reveal() {
        let mut board = sample_board();
        let n0 = sample_node_id(1);
        let n1 = sample_node_id(2);
        let n2 = sample_node_id(3);
        // Keep only 3 nodes with hub-and-spoke revisit flow: n0 -> n1 -> revisit n0 -> n2.
        board.nodes.retain(|n| n.id == n0 || n.id == n1 || n.id == n2);
        board.edges.retain(|e| {
            (e.from == n0 || e.from == n1 || e.from == n2)
                && (e.to == n0 || e.to == n1 || e.to == n2)
        });
        board.steps = vec![vec![n0], vec![n1], vec![n0], vec![n2]];
        assert!(board.validate().is_ok());

        let mut player = PlayerState::start(&board, 0).unwrap();
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::Current);
        assert_eq!(player.node_visual(&board, n1), NodePlayVisual::Hidden);

        player.next(&board); // step 1: n1
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::Revealed);
        assert_eq!(player.node_visual(&board, n1), NodePlayVisual::Current);

        player.next(&board); // step 2: revisit n0
        assert_eq!(player.step, 2);
        assert!(player.is_node_revealed(&board, n0));
        assert!(player.is_node_revealed(&board, n1));
        assert!(!player.is_node_revealed(&board, n2));
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::Current);
        assert_eq!(player.node_visual(&board, n1), NodePlayVisual::Revealed);
        assert_eq!(player.focus_nodes(&board), vec![n0]);
        // Clicking the currently focused revisit card does not enter peek.
        assert!(!player.click_node(&board, n0));
        assert_eq!(player.peek, None);
        // Clicking previously revealed n1 enters peek; clicking n0 returns to current revisit step.
        assert!(player.click_node(&board, n1));
        assert_eq!(player.peek, Some(n1));
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::CurrentDimmed);
        assert!(player.click_node(&board, n0));
        assert_eq!(player.peek, None);

        player.next(&board); // step 3: n2
        assert_eq!(player.node_visual(&board, n0), NodePlayVisual::Revealed);
        assert_eq!(player.node_visual(&board, n2), NodePlayVisual::Current);
    }

    #[test]
    fn free_camera_roam_reset_escape_and_chapter_jump() {
        let board = sample_board();
        let n0 = sample_node_id(0);
        let future = sample_node_id(10);
        let mut player = PlayerState::start(&board, 0).unwrap();

        assert!(!player.free_camera);
        assert!(!player.can_prev());

        // Entering free camera does not reveal future nodes, enables prev-reset on step 0, and
        // consumes one Esc before exiting playback mode.
        player.enter_free_camera();
        assert!(player.free_camera);
        assert!(player.can_prev());
        assert_eq!(player.node_visual(&board, future), NodePlayVisual::Hidden);
        assert!(!player.click_empty()); // single empty click does not break free roaming
        assert!(player.free_camera);
        assert_eq!(player.escape(), EscapeOutcome::Handled);
        assert!(!player.free_camera);
        assert_eq!(player.escape(), EscapeOutcome::ExitPlayMode);

        // Clicking the already-current card while in free camera smoothly snaps back.
        player.enter_free_camera();
        assert!(player.click_node(&board, n0));
        assert!(!player.free_camera);

        // Prev on step 0 resets free camera without underflowing.
        player.enter_free_camera();
        player.prev();
        assert_eq!(player.step, 0);
        assert!(!player.free_camera);

        // Next clears free camera and advances normally.
        player.enter_free_camera();
        player.next(&board);
        assert_eq!(player.step, 1);
        assert!(!player.free_camera);

        // Chapter jump lands on target step, clears overview/peek/free_camera, rejects out-of-range.
        player.toggle_overview();
        player.enter_free_camera();
        assert!(!player.jump_to_step(&board, 999));
        assert!(player.jump_to_step(&board, 4));
        assert_eq!(player.step, 4);
        assert!(!player.overview);
        assert!(!player.free_camera);
        assert_eq!(player.peek, None);

        // Ending overview + free camera requires one Esc to re-center overview, then second Esc exits.
        player.go_end(&board);
        player.next(&board);
        assert!(player.ending_overview);
        player.enter_free_camera();
        assert_eq!(player.escape(), EscapeOutcome::Handled);
        assert!(!player.free_camera);
        assert!(player.ending_overview);
        assert_eq!(player.escape(), EscapeOutcome::ExitPlayMode);
    }
}
