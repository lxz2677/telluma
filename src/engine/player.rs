//! Playback state machine: step/sub-item progression, peek, overview, preview-all,
//! visibility queries, and target camera calculation (pure logic; no GPUI dependency).

use std::collections::HashMap;

use crate::model::{Board, Edge, FreeId, NodeId};

use super::camera::{Camera, Rect, Size2};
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
    /// Extra key presses already consumed within `step` for internal item reveals.
    pub sub: usize,
    /// Overview mode (zoomed out to frame all revealed content).
    pub overview: bool,
    /// Temporarily focused previously-revealed node without altering playback progress.
    pub peek: Option<NodeId>,
    /// Preview-all mode while holding `F` (shows unrevealed nodes as clickable ghosts).
    pub preview_all: bool,
    overview_before_hold: Option<bool>,
    jumped_during_hold: bool,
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
            sub: 0,
            overview: false,
            peek: None,
            preview_all: false,
            overview_before_hold: None,
            jumped_during_hold: false,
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

    /// Whether pressing "previous" has any effect (used to dim the HUD ‹ button).
    pub fn can_prev(&self) -> bool {
        self.step > 0 || self.sub > 0 || self.overview || self.peek.is_some()
    }

    /// Advance playback (`→`, `↓`, `Space`, `PageDown`, `Enter`).
    pub fn next(&mut self, board: &Board) {
        if board.steps.is_empty() {
            return;
        }

        // 1. Peeking (and not in overview): clear peek first, then advance unless already finished.
        if self.peek.is_some() && !self.overview {
            self.peek = None;
            let at_end = self.step + 1 >= board.steps.len()
                && self.sub >= board.step_presses(self.step);
            if !at_end {
                self.advance_progress(board);
            }
            return;
        }

        // 2. In overview: exit overview, returning to whatever was focused (including peek).
        if self.overview {
            self.overview = false;
            self.preview_all = false;
            self.overview_before_hold = None;
            return;
        }

        // 3. Normal progression: sub-reveal -> next step -> overview at the very end.
        self.advance_progress(board);
    }

    fn advance_progress(&mut self, board: &Board) {
        let presses = board.step_presses(self.step);
        if self.sub < presses {
            self.sub += 1;
        } else if self.step + 1 < board.steps.len() {
            self.step += 1;
            self.sub = 0;
            self.overview = false;
            self.peek = None;
        } else {
            self.overview = true;
        }
    }

    /// Step backward (`←`, `↑`, `PageUp`, `Backspace`).
    pub fn prev(&mut self, board: &Board) {
        if self.overview {
            self.overview = false;
            self.preview_all = false;
            self.overview_before_hold = None;
        } else if self.peek.is_some() {
            self.peek = None;
        } else if self.sub > 0 {
            self.sub -= 1;
        } else if self.step > 0 {
            self.step -= 1;
            self.sub = board.step_presses(self.step);
        }
    }

    /// Jump to the first step with `sub = 0` (`Home`).
    pub fn go_home(&mut self) {
        self.step = 0;
        self.sub = 0;
        self.overview = false;
        self.peek = None;
        self.preview_all = false;
        self.overview_before_hold = None;
    }

    /// Jump to the last step with all internal items revealed (`End`).
    pub fn go_end(&mut self, board: &Board) {
        if board.steps.is_empty() {
            return;
        }
        let last = board.steps.len() - 1;
        self.step = last;
        self.sub = board.step_presses(last);
        self.overview = false;
        self.peek = None;
        self.preview_all = false;
        self.overview_before_hold = None;
    }

    /// Short-press `F` (triggered on key release `< 450ms`): toggle overview.
    pub fn toggle_overview(&mut self) {
        self.preview_all = false;
        self.overview_before_hold = None;
        self.overview = !self.overview;
    }

    /// Hold `F` (`>= 450ms`): enter preview-all + overview, remembering prior overview state.
    pub fn begin_preview_all(&mut self) {
        if !self.preview_all {
            self.overview_before_hold = Some(self.overview);
            self.jumped_during_hold = false;
            self.preview_all = true;
            self.overview = true;
        }
    }

    /// Release `F` after holding: restore prior overview state unless the user jumped to a node.
    pub fn end_preview_all(&mut self) {
        if self.jumped_during_hold {
            self.jumped_during_hold = false;
            self.overview_before_hold = None;
            return;
        }
        if self.preview_all {
            self.preview_all = false;
            if let Some(prev) = self.overview_before_hold.take() {
                self.overview = prev;
            }
        }
    }

    /// Handle `Esc`: dismiss overview (and preview-all) -> clear peek -> exit playback mode.
    pub fn escape(&mut self) -> EscapeOutcome {
        if self.overview || self.preview_all {
            self.overview = false;
            self.preview_all = false;
            self.overview_before_hold = None;
            self.jumped_during_hold = false;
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
            self.sub = 0;
            self.preview_all = false;
            self.overview = false;
            self.peek = None;
            self.overview_before_hold = None;
            self.jumped_during_hold = true;
            return true;
        }

        // Ignore clicks on hidden nodes outside preview-all.
        if rank > self.step {
            return false;
        }

        if rank == self.step {
            let changed = self.peek.is_some() || self.overview;
            self.peek = None;
            self.overview = false;
            changed
        } else {
            let changed = self.overview || self.peek != Some(node_id);
            self.overview = false;
            self.peek = Some(node_id);
            changed
        }
    }

    /// Handle clicking empty canvas space during playback (clears peek).
    pub fn click_empty(&mut self) -> bool {
        self.peek.take().is_some()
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
        if rank == self.step {
            return if self.peek.is_some() {
                NodePlayVisual::CurrentDimmed
            } else {
                NodePlayVisual::Current
            };
        }
        NodePlayVisual::Revealed
    }

    /// Whether internal item `item_index` (list item or code line) of `node_id` is revealed.
    ///
    /// Unrevealed items still reserve layout space at `opacity: 0` so card height never jumps.
    pub fn is_item_revealed(&self, board: &Board, node_id: NodeId, item_index: usize) -> bool {
        let Some(rank) = board.rank(node_id) else {
            return false;
        };
        if rank < self.step {
            return true;
        }
        if rank > self.step {
            return false;
        }

        let Some(group) = board.steps.get(self.step) else {
            return false;
        };
        let mut base = 0usize;
        for &member_id in group {
            if member_id == node_id {
                break;
            }
            if let Some(member) = board.node(member_id) {
                base += member.presses();
            }
        }

        let revealed_presses = self.sub.saturating_sub(base);
        let Some(node) = board.node(node_id) else {
            return false;
        };
        let required_presses = node.breaks().iter().filter(|&&b| b <= item_index).count();
        required_presses <= revealed_presses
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
                    rects.push(Rect::new(free.x, free.y, free.w, free.h));
                }
            }
            match Rect::union_all(rects) {
                Some(bounds) => Camera::overview_bounds(viewport, bounds),
                None => Camera::centered_origin(viewport),
            }
        } else {
            let focus = self.focus_nodes(board);
            let rects: Vec<Rect> = focus
                .iter()
                .filter_map(|id| node_rects.get(id).copied())
                .collect();
            match Rect::union_all(rects) {
                Some(bounds) => Camera::focus_bounds(viewport, bounds, focus.len() > 1),
                None => Camera::centered_origin(viewport),
            }
        }
    }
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
    fn full_sample_board_walkthrough_and_item_reveals() {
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
        assert_eq!(player.sub, 0);

        // Step 2: [tools (3), brain (2, breaks=[1,2]), memory (4)].
        player.next(&board);
        assert_eq!(player.step, 2);
        assert_eq!(player.sub, 0);
        // Frame 100 follows nearest node (brain = node 2), so it is now revealed.
        assert!(player.is_free_revealed(&board, &rects, sample_free_id(100)));
        assert!(!player.is_free_revealed(&board, &rects, sample_free_id(101)));

        // Brain reveals item 0 immediately, then items 1 and 2 on extra presses.
        let brain = sample_node_id(2);
        assert!(player.is_item_revealed(&board, brain, 0));
        assert!(!player.is_item_revealed(&board, brain, 1));
        assert!(!player.is_item_revealed(&board, brain, 2));

        player.next(&board);
        assert_eq!((player.step, player.sub), (2, 1));
        assert!(player.is_item_revealed(&board, brain, 1));
        assert!(!player.is_item_revealed(&board, brain, 2));

        player.next(&board);
        assert_eq!((player.step, player.sub), (2, 2));
        assert!(player.is_item_revealed(&board, brain, 2));

        // Prev retracts items one by one.
        player.prev(&board);
        assert_eq!((player.step, player.sub), (2, 1));
        assert!(!player.is_item_revealed(&board, brain, 2));

        // Advance to step 3 (tools.ts), then prev back to step 2 -> step 2 fully expanded (sub=2).
        player.next(&board);
        player.next(&board);
        assert_eq!((player.step, player.sub), (3, 0));
        player.prev(&board);
        assert_eq!((player.step, player.sub), (2, 2));

        // Jump to end (step 7 = summary), then next enters overview.
        player.go_end(&board);
        assert_eq!(player.step, 7);
        assert!(!player.overview);
        player.next(&board);
        assert!(player.overview);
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
    fn hold_f_preview_all_restore_and_ghost_jump() {
        let board = sample_board();
        let mut player = PlayerState::start(&board, 1).unwrap();
        let future_node = sample_node_id(10); // Step 7 (unrevealed).

        // Hold F -> preview_all + overview, future node is Ghost.
        player.begin_preview_all();
        assert!(player.preview_all);
        assert!(player.overview);
        assert_eq!(player.node_visual(&board, future_node), NodePlayVisual::Ghost);

        // Release F without clicking -> restores prior non-overview state.
        player.end_preview_all();
        assert!(!player.preview_all);
        assert!(!player.overview);
        assert_eq!(player.step, 1);

        // Hold F again and click future ghost node -> jumps to step 7; release F stays at step 7.
        player.begin_preview_all();
        assert!(player.click_node(&board, future_node));
        assert_eq!(player.step, 7);
        assert!(!player.preview_all);
        assert!(!player.overview);
        player.end_preview_all();
        assert_eq!(player.step, 7);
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
}
