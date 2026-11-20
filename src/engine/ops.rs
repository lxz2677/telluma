//! Single mutation gateway for [`Board`], maintaining invariants and undo snapshots.

use std::collections::HashSet;

use crate::model::{
    Board, CodeLang, Corner, Edge, EdgeId, FreeContent, FreeElement, FreeId, Node, NodeContent,
    NodeId, Side, StyleId, TextSize,
};

use super::history::History;

/// Stateful owner of the active [`Board`] and its undo/redo [`History`].
///
/// All board mutations must flow through `BoardStore` so that:
/// 1. Every effective mutation records an undo snapshot (no-ops never pollute history);
/// 2. Continuous edits (text editing, dragging) batch into one undo step via
///    `begin_edit` / `finish_edit`;
/// 3. Structural invariants (`steps`, `edges`, `breaks`) always remain valid.
#[derive(Debug, Clone)]
pub struct BoardStore {
    board: Board,
    history: History<Board>,
    /// Pre-transaction snapshot captured by `begin_edit`. While `Some`, intermediate
    /// mutations update `board` live without pushing individual undo entries.
    pending_snapshot: Option<Board>,
    /// Monotonically incremented whenever `board` actually changes (for autosave & layout cache).
    revision: u64,
}

impl BoardStore {
    /// Wrap an existing board in a new store.
    pub fn new(board: Board) -> Self {
        Self {
            board,
            history: History::new(),
            pending_snapshot: None,
            revision: 0,
        }
    }

    /// Read-only access to the current board.
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Monotonic revision counter bumped on every effective mutation.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
            || self
                .pending_snapshot
                .as_ref()
                .is_some_and(|snap| snap != &self.board)
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn is_editing_transaction(&self) -> bool {
        self.pending_snapshot.is_some()
    }

    /// Start a multi-step edit transaction (e.g. inline text editing or element drag).
    ///
    /// No-op if a transaction is already active, preserving the original starting snapshot.
    pub fn begin_edit(&mut self) {
        if self.pending_snapshot.is_none() {
            self.pending_snapshot = Some(self.board.clone());
        }
    }

    /// Commit an active edit transaction as a single undo step if the board changed.
    pub fn finish_edit(&mut self) -> bool {
        let Some(snapshot) = self.pending_snapshot.take() else {
            return false;
        };
        if snapshot != self.board {
            self.history.record(snapshot);
            true
        } else {
            false
        }
    }

    /// Abort an active edit transaction and restore the board to its pre-edit snapshot.
    pub fn cancel_edit(&mut self) -> bool {
        let Some(snapshot) = self.pending_snapshot.take() else {
            return false;
        };
        if snapshot != self.board {
            self.board = snapshot;
            self.revision += 1;
            true
        } else {
            false
        }
    }

    /// Undo the last change. Commits any active modified transaction first so undo reverts it.
    pub fn undo(&mut self) -> bool {
        self.finish_edit();
        let current = self.board.clone();
        if let Some(prev) = self.history.undo(current) {
            self.board = prev;
            self.revision += 1;
            true
        } else {
            false
        }
    }

    /// Redo the last undone change.
    pub fn redo(&mut self) -> bool {
        self.finish_edit();
        let current = self.board.clone();
        if let Some(next) = self.history.redo(current) {
            self.board = next;
            self.revision += 1;
            true
        } else {
            false
        }
    }

    /// Run a mutation closure, recording a snapshot outside transactions only if the board changed.
    fn mutate<R>(&mut self, f: impl FnOnce(&mut Board) -> R) -> R {
        if self.pending_snapshot.is_some() {
            let before = self.board.clone();
            let result = f(&mut self.board);
            if self.board != before {
                self.revision += 1;
            }
            result
        } else {
            let before = self.board.clone();
            let result = f(&mut self.board);
            if self.board != before {
                self.history.record(before);
                self.revision += 1;
            }
            result
        }
    }

    // =========================================================================
    // Node operations
    // =========================================================================

    /// Append a new node and place it as a new playback step at the end of `steps`.
    pub fn add_node(&mut self, mut node: Node) -> NodeId {
        if matches!(node.content, NodeContent::Code { .. }) {
            node.style = StyleId::dark();
        }
        sanitize_node_breaks(&mut node);
        let id = node.id;
        self.mutate(|board| {
            board.nodes.push(node);
            board.steps.push(vec![id]);
        });
        id
    }

    /// Delete the given nodes, cascade-delete connected edges, and remove empty playback steps.
    ///
    /// Returns the number of nodes actually removed.
    pub fn delete_nodes(&mut self, ids: &[NodeId]) -> usize {
        if ids.is_empty() {
            return 0;
        }
        let target: HashSet<NodeId> = ids.iter().copied().collect();
        self.mutate(|board| {
            let before = board.nodes.len();
            board.nodes.retain(|n| !target.contains(&n.id));
            let removed = before - board.nodes.len();
            if removed > 0 {
                board
                    .edges
                    .retain(|e| !target.contains(&e.from) && !target.contains(&e.to));
                for group in &mut board.steps {
                    group.retain(|id| !target.contains(id));
                }
                board.steps.retain(|group| !group.is_empty());
            }
            removed
        })
    }

    /// Translate the specified nodes and free elements by `(dx, dy)` in world coordinates.
    pub fn move_elements(&mut self, node_ids: &[NodeId], free_ids: &[FreeId], dx: f32, dy: f32) {
        if (dx == 0.0 && dy == 0.0) || (node_ids.is_empty() && free_ids.is_empty()) {
            return;
        }
        let nodes: HashSet<NodeId> = node_ids.iter().copied().collect();
        let frees: HashSet<FreeId> = free_ids.iter().copied().collect();
        self.mutate(|board| {
            for node in &mut board.nodes {
                if nodes.contains(&node.id) {
                    node.x += dx;
                    node.y += dy;
                }
            }
            for free in &mut board.frees {
                if frees.contains(&free.id) {
                    free.x += dx;
                    free.y += dy;
                }
            }
        });
    }

    /// Update a node's position, width, and minimum height in world coordinates.
    pub fn set_node_geometry(&mut self, id: NodeId, x: f32, y: f32, w: f32, min_h: f32) {
        let clamped_w = w.max(180.0);
        let clamped_min_h = min_h.max(0.0);
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id) {
                node.x = x;
                node.y = y;
                node.w = clamped_w;
                node.min_h = clamped_min_h;
            }
        });
    }

    /// Change a node's style ID (ignored for code blocks, which always use `"dark"`).
    pub fn set_node_style(&mut self, id: NodeId, style: StyleId) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && !matches!(node.content, NodeContent::Code { .. })
            {
                node.style = style;
            }
        });
    }

    /// Change the typography size preset of a text card.
    pub fn set_text_size(&mut self, id: NodeId, size: TextSize) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Text { size: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = size;
            }
        });
    }

    /// Change the programming language of a code block.
    pub fn set_code_lang(&mut self, id: NodeId, lang: CodeLang) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Code { lang: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = lang;
            }
        });
    }

    /// Toggle line numbers on a code block.
    pub fn set_code_line_numbers(&mut self, id: NodeId, line_numbers: bool) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Code {
                        line_numbers: slot, ..
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = line_numbers;
            }
        });
    }

    /// Update tag, title, and body fields of a text card.
    pub fn set_text_fields(&mut self, id: NodeId, tag: String, title: String, body: String) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Text {
                        tag: t,
                        title: ti,
                        body: b,
                        ..
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *t = tag;
                *ti = title;
                *b = body;
            }
        });
    }

    /// Update tag and title fields of a sticky note.
    pub fn set_sticky_fields(&mut self, id: NodeId, tag: String, title: String) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Sticky {
                        tag: t,
                        title: ti,
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *t = tag;
                *ti = title;
            }
        });
    }

    /// Update caption and subtitle fields of an image card.
    pub fn set_image_fields(&mut self, id: NodeId, caption: String, sub: String) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Image {
                        caption: c,
                        sub: s,
                        ..
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *c = caption;
                *s = sub;
            }
        });
    }

    /// Update title, filename, and source code of a code block, trimming out-of-bounds breaks.
    pub fn set_code_fields(&mut self, id: NodeId, title: String, file: String, code: String) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && let NodeContent::Code {
                    title: ti,
                    file: fi,
                    code: c,
                    ..
                } = &mut node.content
            {
                *ti = title;
                *fi = file;
                *c = code;
                sanitize_node_breaks(node);
            }
        });
    }

    /// Update the text of a specific list item on a text card.
    pub fn set_text_item(&mut self, id: NodeId, index: usize, text: String) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Text { items, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
                && let Some(item) = items.get_mut(index)
            {
                *item = text;
            }
        });
    }

    /// Insert a new list item after `after_index` on a text card and update `breaks`.
    ///
    /// Rules (`docs/data-model.md`):
    /// - All breaks `> after_index` shift by `+1`;
    /// - If the node was in line-by-line mode (`old_len >= 2`, `breaks.len() == old_len - 1`,
    ///   and `0` is not in `breaks`), add a break at `after_index + 1` to preserve line-by-line.
    pub fn insert_text_item_after(
        &mut self,
        id: NodeId,
        after_index: usize,
        text: String,
    ) -> Option<usize> {
        self.mutate(|board| {
            let Node {
                content: NodeContent::Text { items, breaks, .. },
                ..
            } = board.nodes.iter_mut().find(|n| n.id == id)?
            else {
                return None;
            };
            if after_index >= items.len() {
                return None;
            }

            let old_len = items.len();
            let was_line_by_line =
                old_len >= 2 && breaks.len() == old_len - 1 && !breaks.contains(&0);

            let new_index = after_index + 1;
            items.insert(new_index, text);

            for b in breaks.iter_mut() {
                if *b > after_index {
                    *b += 1;
                }
            }
            if was_line_by_line {
                breaks.push(new_index);
                breaks.sort_unstable();
                breaks.dedup();
            }

            Some(new_index)
        })
    }

    /// Remove list item `index` on a text card and adjust `breaks` (drop `== index`, shift `> index` by `-1`).
    pub fn remove_text_item(&mut self, id: NodeId, index: usize) -> bool {
        self.mutate(|board| {
            let Some(Node {
                content: NodeContent::Text { items, breaks, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            else {
                return false;
            };
            if index >= items.len() {
                return false;
            }
            items.remove(index);
            remove_break_for_deleted_item(breaks, index);
            true
        })
    }

    /// Remove blank list items on exit from text editing while keeping `breaks` consistent.
    pub fn prune_empty_text_items(&mut self, id: NodeId) {
        self.mutate(|board| {
            let Some(Node {
                content: NodeContent::Text { items, breaks, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            else {
                return;
            };
            for idx in (0..items.len()).rev() {
                if items[idx].trim().is_empty() {
                    items.remove(idx);
                    remove_break_for_deleted_item(breaks, idx);
                }
            }
        });
    }

    // =========================================================================
    // Pause points (reveal settings)
    // =========================================================================

    /// Reveal all items at once (clear all pause points).
    pub fn set_breaks_all_at_once(&mut self, id: NodeId) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && let Some(breaks) = node_breaks_mut(node)
            {
                breaks.clear();
            }
        });
    }

    /// Reveal items line-by-line (`[1, 2, ..., n - 1]`).
    pub fn set_breaks_line_by_line(&mut self, id: NodeId) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id) {
                let count = node.item_count();
                if let Some(breaks) = node_breaks_mut(node) {
                    *breaks = (1..count).collect();
                }
            }
        });
    }

    /// Toggle the pause point immediately before `item_index`.
    pub fn toggle_break(&mut self, id: NodeId, item_index: usize) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id) {
                let count = node.item_count();
                if item_index >= count {
                    return;
                }
                if let Some(breaks) = node_breaks_mut(node) {
                    match breaks.binary_search(&item_index) {
                        Ok(pos) => {
                            breaks.remove(pos);
                        }
                        Err(pos) => {
                            breaks.insert(pos, item_index);
                        }
                    }
                }
            }
        });
    }

    // =========================================================================
    // Edge operations
    // =========================================================================

    /// Add a directed edge from `from` to `to`.
    ///
    /// Returns `None` without recording history if endpoints are invalid, equal, or already connected
    /// in the same direction.
    pub fn add_edge(
        &mut self,
        from: NodeId,
        to: NodeId,
        label: String,
        from_side: Side,
        to_side: Side,
    ) -> Option<EdgeId> {
        if from == to {
            return None;
        }
        self.mutate(|board| {
            if board.node(from).is_none() || board.node(to).is_none() {
                return None;
            }
            if board.edges.iter().any(|e| e.from == from && e.to == to) {
                return None;
            }
            let id = EdgeId::new();
            board.edges.push(Edge {
                id,
                from,
                to,
                label,
                from_side,
                to_side,
            });
            Some(id)
        })
    }

    /// Connect consecutive nodes (`A -> B -> C`) in selection order as a single undo step.
    pub fn connect_chain(&mut self, node_ids: &[NodeId]) -> Vec<EdgeId> {
        if node_ids.len() < 2 {
            return Vec::new();
        }
        self.mutate(|board| {
            let mut created = Vec::new();
            for pair in node_ids.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                if from == to
                    || board.node(from).is_none()
                    || board.node(to).is_none()
                    || board.edges.iter().any(|e| e.from == from && e.to == to)
                {
                    continue;
                }
                let id = EdgeId::new();
                board.edges.push(Edge {
                    id,
                    from,
                    to,
                    label: String::new(),
                    from_side: Side::Auto,
                    to_side: Side::Auto,
                });
                created.push(id);
            }
            created
        })
    }

    /// Delete an edge by ID.
    pub fn delete_edge(&mut self, id: EdgeId) -> bool {
        self.mutate(|board| {
            let before = board.edges.len();
            board.edges.retain(|e| e.id != id);
            board.edges.len() != before
        })
    }

    /// Update the attachment sides of an edge.
    pub fn set_edge_sides(&mut self, id: EdgeId, from_side: Side, to_side: Side) {
        self.mutate(|board| {
            if let Some(edge) = board.edges.iter_mut().find(|e| e.id == id) {
                edge.from_side = from_side;
                edge.to_side = to_side;
            }
        });
    }

    /// Update the label text of an edge.
    pub fn set_edge_label(&mut self, id: EdgeId, label: String) {
        self.mutate(|board| {
            if let Some(edge) = board.edges.iter_mut().find(|e| e.id == id) {
                edge.label = label;
            }
        });
    }

    /// Reverse an edge's direction (swapping both `from`/`to` and `from_side`/`to_side`).
    ///
    /// Returns `false` if an edge in the opposite direction already exists.
    pub fn reverse_edge(&mut self, id: EdgeId) -> bool {
        self.mutate(|board| {
            let Some(pos) = board.edges.iter().position(|e| e.id == id) else {
                return false;
            };
            let (from, to) = (board.edges[pos].from, board.edges[pos].to);
            if board
                .edges
                .iter()
                .enumerate()
                .any(|(idx, e)| idx != pos && e.from == to && e.to == from)
            {
                return false;
            }
            let edge = &mut board.edges[pos];
            std::mem::swap(&mut edge.from, &mut edge.to);
            std::mem::swap(&mut edge.from_side, &mut edge.to_side);
            true
        })
    }

    // =========================================================================
    // Free-element operations
    // =========================================================================

    /// Add a free element (not added to playback steps).
    pub fn add_free(&mut self, free: FreeElement) -> FreeId {
        let id = free.id;
        self.mutate(|board| {
            board.frees.push(free);
        });
        id
    }

    /// Delete free elements by ID.
    pub fn delete_frees(&mut self, ids: &[FreeId]) -> usize {
        if ids.is_empty() {
            return 0;
        }
        let target: HashSet<FreeId> = ids.iter().copied().collect();
        self.mutate(|board| {
            let before = board.frees.len();
            board.frees.retain(|f| !target.contains(&f.id));
            before - board.frees.len()
        })
    }

    /// Update the text of a label or title of a frame free element.
    pub fn set_free_text(&mut self, id: FreeId, text: String) {
        self.mutate(|board| {
            if let Some(free) = board.frees.iter_mut().find(|f| f.id == id) {
                match &mut free.content {
                    FreeContent::Label { text: slot } | FreeContent::Frame { title: slot } => {
                        *slot = text;
                    }
                    FreeContent::Shape { .. } => {}
                }
            }
        });
    }

    /// Update a free element's position and size in world coordinates.
    pub fn set_free_geometry(&mut self, id: FreeId, x: f32, y: f32, w: f32, h: f32) {
        let clamped_w = w.max(40.0);
        let clamped_h = h.max(40.0);
        self.mutate(|board| {
            if let Some(free) = board.frees.iter_mut().find(|f| f.id == id) {
                free.x = x;
                free.y = y;
                free.w = clamped_w;
                free.h = clamped_h;
            }
        });
    }

    // =========================================================================
    // Playback-order operations
    // =========================================================================

    /// Merge multiple nodes into the earliest step among them.
    pub fn merge_into_one_step(&mut self, node_ids: &[NodeId]) {
        // Deduplicate and keep only existing nodes.
        let mut seen = HashSet::new();
        let valid: Vec<NodeId> = node_ids
            .iter()
            .copied()
            .filter(|id| seen.insert(*id) && self.board.node(*id).is_some())
            .collect();
        if valid.len() < 2 {
            return;
        }

        self.mutate(|board| {
            let Some(target_step) = valid.iter().filter_map(|&id| board.rank(id)).min() else {
                return;
            };
            let to_merge: HashSet<NodeId> = valid.iter().copied().collect();
            let already_in_target: HashSet<NodeId> =
                board.steps[target_step].iter().copied().collect();

            // Append newly merged nodes in selection order.
            let to_append: Vec<NodeId> = valid
                .iter()
                .copied()
                .filter(|id| !already_in_target.contains(id))
                .collect();
            if to_append.is_empty() {
                return;
            }

            for (idx, group) in board.steps.iter_mut().enumerate() {
                if idx != target_step {
                    group.retain(|id| !to_merge.contains(id));
                }
            }
            board.steps[target_step].extend(to_append);
            board.steps.retain(|group| !group.is_empty());
        });
    }

    /// Split a node out of its current group into a standalone step immediately after it.
    ///
    /// No-op if the node is already alone in its step.
    pub fn split_node_to_own_step(&mut self, id: NodeId) {
        self.mutate(|board| {
            let Some(step_idx) = board.rank(id) else {
                return;
            };
            if board.steps[step_idx].len() <= 1 {
                return;
            }
            board.steps[step_idx].retain(|&n| n != id);
            board.steps.insert(step_idx + 1, vec![id]);
        });
    }

    /// Move a node out into a brand-new standalone step inserted at `insert_step_index`.
    pub fn move_node_to_new_step(&mut self, id: NodeId, insert_step_index: usize) {
        self.mutate(|board| {
            let Some(old_step) = board.rank(id) else {
                return;
            };
            board.steps[old_step].retain(|&n| n != id);
            let old_emptied = board.steps[old_step].is_empty();
            if old_emptied {
                board.steps.remove(old_step);
            }
            let adjusted = if old_emptied && old_step < insert_step_index {
                insert_step_index.saturating_sub(1)
            } else {
                insert_step_index
            };
            let pos = adjusted.min(board.steps.len());
            board.steps.insert(pos, vec![id]);
        });
    }

    /// Move a node into `target_step_index` at `insert_pos_in_group` (supports both merging
    /// into another step and reordering within the same step).
    pub fn move_node_into_step(
        &mut self,
        id: NodeId,
        target_step_index: usize,
        insert_pos_in_group: usize,
    ) {
        self.mutate(|board| {
            let Some(old_step) = board.rank(id) else {
                return;
            };
            if target_step_index >= board.steps.len() {
                return;
            }
            let Some(old_pos) = board.steps[old_step].iter().position(|&n| n == id) else {
                return;
            };

            if old_step == target_step_index {
                board.steps[old_step].remove(old_pos);
                let adjusted_pos = if old_pos < insert_pos_in_group {
                    insert_pos_in_group.saturating_sub(1)
                } else {
                    insert_pos_in_group
                };
                let pos = adjusted_pos.min(board.steps[old_step].len());
                board.steps[old_step].insert(pos, id);
            } else {
                board.steps[old_step].remove(old_pos);
                let old_emptied = board.steps[old_step].is_empty();
                if old_emptied {
                    board.steps.remove(old_step);
                }
                let adjusted_step = if old_emptied && old_step < target_step_index {
                    target_step_index - 1
                } else {
                    target_step_index
                };
                let pos = insert_pos_in_group.min(board.steps[adjusted_step].len());
                board.steps[adjusted_step].insert(pos, id);
            }
        });
    }

    /// Move an entire step row from `from_step` to before `insert_before_step`.
    pub fn move_step(&mut self, from_step: usize, insert_before_step: usize) {
        self.mutate(|board| {
            if from_step >= board.steps.len() {
                return;
            }
            let group = board.steps.remove(from_step);
            let adjusted = if from_step < insert_before_step {
                insert_before_step.saturating_sub(1)
            } else {
                insert_before_step
            };
            let pos = adjusted.min(board.steps.len());
            board.steps.insert(pos, group);
        });
    }

    // =========================================================================
    // Per-board signature overrides
    // =========================================================================

    /// Toggle signature visibility for this board.
    pub fn set_signature_visible(&mut self, visible: bool) {
        self.mutate(|board| {
            board.signature.visible = visible;
        });
    }

    /// Override the signature corner for this board (`None` inherits the global default).
    pub fn set_signature_position(&mut self, position: Option<Corner>) {
        self.mutate(|board| {
            board.signature.position = position;
        });
    }
}

fn node_breaks_mut(node: &mut Node) -> Option<&mut Vec<usize>> {
    match &mut node.content {
        NodeContent::Text { breaks, .. } | NodeContent::Code { breaks, .. } => Some(breaks),
        NodeContent::Sticky { .. } | NodeContent::Image { .. } => None,
    }
}

fn sanitize_node_breaks(node: &mut Node) {
    let count = node.item_count();
    if let Some(breaks) = node_breaks_mut(node) {
        breaks.retain(|&b| b < count);
        breaks.sort_unstable();
        breaks.dedup();
    }
}

fn remove_break_for_deleted_item(breaks: &mut Vec<usize>, deleted_index: usize) {
    breaks.retain(|&b| b != deleted_index);
    for b in breaks.iter_mut() {
        if *b > deleted_index {
            *b -= 1;
        }
    }
    breaks.sort_unstable();
    breaks.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample::{sample_board, sample_edge_id, sample_free_id, sample_node_id};
    use crate::model::{FreeContent, ShapeKind, TemplateId};

    fn make_text_node(title: &str) -> Node {
        Node {
            id: NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 400.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            content: NodeContent::Text {
                size: TextSize::M,
                tag: String::new(),
                title: title.into(),
                body: String::new(),
                items: Vec::new(),
                breaks: Vec::new(),
            },
        }
    }

    #[test]
    fn add_delete_nodes_maintains_edges_steps_and_undo() {
        let mut store = BoardStore::new(sample_board());
        // Node 1 has 4 connected edges (0->1, 1->3, 1->2, 1->4) and is alone in step 1.
        let n1 = sample_node_id(1);

        let removed = store.delete_nodes(&[n1]);
        assert_eq!(removed, 1);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().nodes.len(), 10);
        assert_eq!(store.board().edges.len(), 9);
        assert_eq!(store.board().steps.len(), 7);
        assert!(store.can_undo());

        // Undo restores the full board.
        assert!(store.undo());
        assert_eq!(store.board().nodes.len(), 11);
        assert_eq!(store.board().edges.len(), 13);
        assert_eq!(store.board().steps.len(), 8);
        assert!(store.board().validate().is_ok());

        // Redo reapplies the deletion.
        assert!(store.redo());
        assert_eq!(store.board().nodes.len(), 10);
    }

    #[test]
    fn transaction_batches_multiple_edits_into_one_undo_step() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let id = store.add_node(make_text_node("初始"));
        let rev_after_add = store.revision();

        // Simulate entering text editing and typing multiple updates.
        store.begin_edit();
        store.set_text_fields(id, String::new(), "第一稿".into(), String::new());
        store.set_text_fields(id, String::new(), "最终稿".into(), "正文".into());
        assert!(store.finish_edit());
        assert!(store.revision() > rev_after_add);

        // One undo reverts directly back to the initial title.
        assert!(store.undo());
        assert_eq!(store.board().node(id).unwrap().display_name(), "初始");

        // A transaction with no net change must not record an undo step.
        store.begin_edit();
        store.set_text_fields(id, String::new(), "初始".into(), String::new());
        assert!(!store.finish_edit());
    }

    #[test]
    fn text_items_insertion_deletion_and_prune_maintain_breaks() {
        let mut store = BoardStore::new(sample_board());
        // Brain node: 3 items, breaks = [1, 2] (line-by-line mode).
        let brain = sample_node_id(2);

        // Inserting after item 1 keeps line-by-line mode: [1, 2, 3].
        let new_idx = store.insert_text_item_after(brain, 1, "新步骤".into());
        assert_eq!(new_idx, Some(2));
        assert_eq!(store.board().node(brain).unwrap().breaks(), &[1, 2, 3]);
        assert!(store.board().validate().is_ok());

        // Insert a blank item and prune it on edit exit.
        store.insert_text_item_after(brain, 2, "   ".into());
        assert_eq!(store.board().node(brain).unwrap().breaks(), &[1, 2, 3, 4]);
        store.prune_empty_text_items(brain);
        assert_eq!(store.board().node(brain).unwrap().item_count(), 4);
        assert_eq!(store.board().node(brain).unwrap().breaks(), &[1, 2, 3]);

        // Removing item 1 adjusts breaks back to [1, 2].
        assert!(store.remove_text_item(brain, 1));
        assert_eq!(store.board().node(brain).unwrap().breaks(), &[1, 2]);
        assert!(store.board().validate().is_ok());
    }

    #[test]
    fn code_edit_trims_out_of_bounds_breaks_and_enforces_dark_style() {
        let mut store = BoardStore::new(sample_board());
        // Shell node: 4 lines, breaks = [1, 2, 3].
        let zsh = sample_node_id(8);

        // Changing style on a code block is a no-op and must not record undo history.
        store.set_node_style(zsh, StyleId::accent());
        assert!(!store.can_undo());
        assert_eq!(store.board().node(zsh).unwrap().style, StyleId::dark());

        // Shortening to 2 lines trims breaks to [1].
        store.set_code_fields(zsh, "终端".into(), "zsh".into(), "line1\nline2".into());
        assert_eq!(store.board().node(zsh).unwrap().breaks(), &[1]);
        assert!(store.board().validate().is_ok());
    }

    #[test]
    fn edge_operations_sides_reverse_chain_and_undo() {
        let mut store = BoardStore::new(sample_board());
        // Edge 9: 5 -> 7, Right -> Left.
        let e9 = sample_edge_id(9);

        store.set_edge_sides(e9, Side::Right, Side::Top);
        assert!(store.reverse_edge(e9));

        let edge = store.board().edge(e9).unwrap();
        assert_eq!(edge.from, sample_node_id(7));
        assert_eq!(edge.to, sample_node_id(5));
        assert_eq!(edge.from_side, Side::Top);
        assert_eq!(edge.to_side, Side::Right);
        assert!(store.board().validate().is_ok());

        // Two undos restore the original edge state.
        assert!(store.undo());
        assert!(store.undo());
        let edge = store.board().edge(e9).unwrap();
        assert_eq!(edge.from, sample_node_id(5));
        assert_eq!(edge.to, sample_node_id(7));
        assert_eq!(edge.from_side, Side::Right);
        assert_eq!(edge.to_side, Side::Left);

        // Chain connect A -> B -> C skips existing 0 -> 1 and creates only 1 -> 10.
        let created = store.connect_chain(&[sample_node_id(0), sample_node_id(1), sample_node_id(10)]);
        assert_eq!(created.len(), 1);
        assert!(store.board().validate().is_ok());
    }

    #[test]
    fn step_reordering_split_merge_and_noop_guard() {
        let mut store = BoardStore::new(sample_board());
        let n0 = sample_node_id(0);
        let n2 = sample_node_id(2); // Initially in step 2: [3, 2, 4].
        let n3 = sample_node_id(3);
        let n4 = sample_node_id(4);

        // 1. Drag node 2 before step 2 as a standalone step.
        store.move_node_to_new_step(n2, 2);
        assert_eq!(store.board().steps[2], vec![n2]);
        assert_eq!(store.board().steps[3], vec![n3, n4]);
        assert!(store.board().validate().is_ok());

        // 2. Drag node 2 back to the end of step 3 to merge again.
        store.move_node_into_step(n2, 3, 2);
        assert_eq!(store.board().steps[2], vec![n3, n4, n2]);
        assert!(store.board().validate().is_ok());

        // 3. Reorder within the group: move node 2 to index 0.
        store.move_node_into_step(n2, 2, 0);
        assert_eq!(store.board().steps[2], vec![n2, n3, n4]);

        // 4. Split node 3 into its own step right after step 2.
        store.split_node_to_own_step(n3);
        assert_eq!(store.board().steps[2], vec![n2, n4]);
        assert_eq!(store.board().steps[3], vec![n3]);

        // 5. Merge node 3 with node 0 into the earliest step (step 0).
        store.merge_into_one_step(&[n3, n0]);
        assert_eq!(store.board().steps[0], vec![n0, n3]);
        assert!(store.board().validate().is_ok());

        // 6. Moving a step to its current position is a no-op.
        let rev = store.revision();
        store.move_step(0, 0);
        assert_eq!(store.revision(), rev);
    }

    #[test]
    fn signature_and_free_element_changes_are_undoable() {
        let mut store = BoardStore::new(sample_board());
        store.set_signature_visible(false);
        store.set_signature_position(Some(Corner::TopRight));
        assert!(!store.board().signature.visible);
        assert_eq!(store.board().signature.position, Some(Corner::TopRight));

        assert!(store.undo());
        assert_eq!(store.board().signature.position, None);
        assert!(store.undo());
        assert!(store.board().signature.visible);

        // Free-element add, move, and delete.
        let free_id = store.add_free(FreeElement {
            id: FreeId::new(),
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 50.0,
            content: FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        });
        store.move_elements(&[], &[free_id, sample_free_id(101)], 5.0, -5.0);
        assert_eq!(store.board().free(free_id).unwrap().x, 15.0);
        assert_eq!(store.delete_frees(&[free_id]), 1);
        assert!(store.board().free(free_id).is_none());
        assert!(store.board().validate().is_ok());
    }
}
