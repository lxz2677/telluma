//! Single mutation gateway for [`Board`], maintaining invariants and undo snapshots.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::{
    BarItem, Board, CardSurface, Chapter, ChapterId, CodeLang, Corner, Edge, EdgeId, FreeContent,
    FreeElement, FreeId, ImageFrame, Node, NodeContent, NodeId, Side, StyleId, TemplateId,
    TextAlign, TextSize, VideoFrame, VideoPlayback, VideoSpeed, format_bar_lines,
    normalize_video_trim,
};

use super::camera::{Point2, Rect};
use super::editor::Selectable;
use super::history::History;
use super::storage::{AssetStore, encode_base64};

/// Schema magic string identifying Telluma internal board clipboard metadata JSON.
pub const TELLUMA_CLIPBOARD_MAGIC: &str = "telluma.board_clipboard.v1";

/// Serializable snapshot of selected canvas items for `⌘C`/`⌘V` (including cross-window paste).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardClipboardPayload {
    pub magic: String,
    pub nodes: Vec<Node>,
    pub frees: Vec<FreeElement>,
    /// Internal edges whose `from` and `to` both lie inside `nodes`.
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// Relative playback step grouping of the copied nodes (preserving same-step grouping).
    #[serde(default)]
    pub step_groups: Vec<Vec<NodeId>>,
    /// Measured world-space center of the copied selection at copy time (for cursor-centered paste).
    #[serde(default)]
    pub bounds_center: Option<(f32, f32)>,
    /// Base64-encoded media assets referenced by copied `Image` / `Video` nodes (`archive_path -> base64`).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub assets_b64: HashMap<String, String>,
}

/// Extract a serializable [`BoardClipboardPayload`] and a clean plain-text fallback for external apps.
pub fn extract_clipboard_payload(
    board: &Board,
    selected: &[Selectable],
    node_rects: &HashMap<NodeId, Rect>,
    assets: &AssetStore,
) -> Option<(BoardClipboardPayload, String)> {
    if selected.is_empty() {
        return None;
    }
    let selected_node_set: HashSet<NodeId> = selected
        .iter()
        .filter_map(|item| match item {
            Selectable::Node(id) => Some(*id),
            Selectable::Free(_) => None,
        })
        .collect();
    let selected_free_set: HashSet<FreeId> = selected
        .iter()
        .filter_map(|item| match item {
            Selectable::Free(id) => Some(*id),
            Selectable::Node(_) => None,
        })
        .collect();

    let nodes: Vec<Node> = board
        .nodes
        .iter()
        .filter(|n| selected_node_set.contains(&n.id))
        .cloned()
        .collect();
    let frees: Vec<FreeElement> = board
        .frees
        .iter()
        .filter(|f| selected_free_set.contains(&f.id))
        .cloned()
        .collect();
    if nodes.is_empty() && frees.is_empty() {
        return None;
    }

    let kept_nodes: HashSet<NodeId> = nodes.iter().map(|n| n.id).collect();
    let edges: Vec<Edge> = board
        .edges
        .iter()
        .filter(|e| kept_nodes.contains(&e.from) && kept_nodes.contains(&e.to))
        .cloned()
        .collect();

    let step_groups = extract_relative_step_groups(board, &kept_nodes);

    // Compute world-space bounding box center using measured card rects when available.
    let mut union: Option<Rect> = None;
    for n in &nodes {
        let r = node_rects
            .get(&n.id)
            .copied()
            .unwrap_or_else(|| Rect::new(n.x, n.y, n.w, n.min_h.max(120.0)));
        union = Some(match union {
            Some(acc) => acc.union(r),
            None => r,
        });
    }
    for f in &frees {
        let r = Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0));
        union = Some(match union {
            Some(acc) => acc.union(r),
            None => r,
        });
    }
    let bounds_center = union.map(|r| (r.x + r.w * 0.5, r.y + r.h * 0.5));

    // Embed referenced image/video/poster bytes as base64 so cross-window paste carries media cleanly.
    let mut assets_b64 = HashMap::new();
    for n in &nodes {
        match &n.content {
            NodeContent::Image {
                asset: Some(key), ..
            } => {
                if !assets_b64.contains_key(key)
                    && let Some(bytes) = assets.get(key)
                {
                    assets_b64.insert(key.clone(), encode_base64(bytes));
                }
            }
            NodeContent::Video { asset, poster, .. } => {
                for key in [asset.as_deref(), poster.as_deref()].into_iter().flatten() {
                    if !assets_b64.contains_key(key)
                        && let Some(bytes) = assets.get(key)
                    {
                        assets_b64.insert(key.to_string(), encode_base64(bytes));
                    }
                }
            }
            _ => {}
        }
    }

    // Build clean plain-text fallback so pasting outside Telluma produces readable content.
    let mut text_parts: Vec<String> = Vec::new();
    for n in &nodes {
        let piece = match &n.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. }
            | NodeContent::Video { markdown, .. } => markdown.trim().to_string(),
            NodeContent::Code { code, .. } => code.trim().to_string(),
            NodeContent::Stat { label, value, note } => [label.trim(), value.trim(), note.trim()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            NodeContent::Bar { title, items } => {
                let mut parts = Vec::new();
                if !title.trim().is_empty() {
                    parts.push(title.trim().to_string());
                }
                let lines = format_bar_lines(items);
                if !lines.is_empty() {
                    parts.push(lines);
                }
                parts.join("\n")
            }
            NodeContent::Stamp { text } => text.trim().to_string(),
        };
        if !piece.is_empty() {
            text_parts.push(piece);
        }
    }
    for f in &frees {
        let piece = match &f.content {
            FreeContent::Label { text } => text.trim().to_string(),
            FreeContent::Frame { title, .. } => title.trim().to_string(),
            FreeContent::Shape { .. } => String::new(),
        };
        if !piece.is_empty() {
            text_parts.push(piece);
        }
    }
    let plain_text = if text_parts.is_empty() {
        "Telluma".to_string()
    } else {
        text_parts.join("\n\n")
    };

    Some((
        BoardClipboardPayload {
            magic: TELLUMA_CLIPBOARD_MAGIC.to_string(),
            nodes,
            frees,
            edges,
            step_groups,
            bounds_center,
            assets_b64,
        },
        plain_text,
    ))
}

/// Parse clipboard metadata JSON into a validated [`BoardClipboardPayload`].
pub fn parse_clipboard_payload(raw: &str) -> Option<BoardClipboardPayload> {
    let payload: BoardClipboardPayload = serde_json::from_str(raw).ok()?;
    if payload.magic != TELLUMA_CLIPBOARD_MAGIC {
        return None;
    }
    if payload.nodes.is_empty() && payload.frees.is_empty() {
        return None;
    }
    Some(payload)
}

fn extract_relative_step_groups(board: &Board, target_nodes: &HashSet<NodeId>) -> Vec<Vec<NodeId>> {
    let mut seen: HashSet<NodeId> = HashSet::new();
    let mut groups: Vec<Vec<NodeId>> = Vec::new();
    for step in &board.steps {
        let mut group = Vec::new();
        for &id in step {
            if target_nodes.contains(&id) && seen.insert(id) {
                group.push(id);
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }
    for node in &board.nodes {
        if target_nodes.contains(&node.id) && seen.insert(node.id) {
            groups.push(vec![node.id]);
        }
    }
    groups
}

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

    /// Replace the entire board with `next` as a single undoable step (used for external reloads).
    /// Returns `false` if `next` is identical to the current board.
    pub fn replace_board_undoable(&mut self, next: Board) -> bool {
        self.finish_edit();
        if self.board == next {
            return false;
        }
        let prev = std::mem::replace(&mut self.board, next);
        self.history.record(prev);
        self.revision += 1;
        true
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
                remove_empty_steps(board);
                prune_singleton_groups(board);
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

    /// Change the visual surface style (`Solid` / `Outline` / `Plain` / `Callout`) of a text card.
    pub fn set_text_surface(&mut self, id: NodeId, surface: CardSurface) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && let NodeContent::Text { surface: slot, .. } = &mut node.content
            {
                *slot = surface;
                // Trim factory default 160px box floor when switching to frameless/strip surfaces
                // so bare headlines and 1-line callouts hug their text cleanly.
                if matches!(surface, CardSurface::Plain | CardSurface::Callout)
                    && node.min_h <= 165.0
                {
                    node.min_h = 0.0;
                }
            }
        });
    }

    /// Change the horizontal text alignment (`Left` / `Center`) of a text card.
    pub fn set_text_align(&mut self, id: NodeId, align: TextAlign) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Text { align: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = align;
            }
        });
    }

    /// Change the decorative frame style (`None` / `Window` / `Polaroid`) of an image card.
    pub fn set_image_frame(&mut self, id: NodeId, frame: ImageFrame) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Image { frame: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = frame;
            }
        });
    }

    /// Set a card's rotation angle in degrees (clamped to `-45.0..=45.0`).
    pub fn set_node_rotation(&mut self, id: NodeId, rotation_deg: f32) {
        let clamped = if rotation_deg.is_finite() {
            rotation_deg.clamp(-45.0, 45.0)
        } else {
            0.0
        };
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id) {
                node.rotation = clamped;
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

    /// Update the Markdown content of a `Text`, `Sticky`, `Image`, or `Video` card.
    pub fn set_node_markdown(&mut self, id: NodeId, markdown: String) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id) {
                match &mut node.content {
                    NodeContent::Text { markdown: slot, .. }
                    | NodeContent::Sticky { markdown: slot }
                    | NodeContent::Image { markdown: slot, .. }
                    | NodeContent::Video { markdown: slot, .. } => {
                        *slot = markdown;
                    }
                    NodeContent::Code { .. }
                    | NodeContent::Stat { .. }
                    | NodeContent::Bar { .. }
                    | NodeContent::Stamp { .. } => {}
                }
            }
        });
    }

    /// Update the fields of a `Stat` hero metric card (undoable).
    pub fn set_stat_fields(&mut self, id: NodeId, label: String, value: String, note: String) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Stat {
                        label: l,
                        value: v,
                        note: n,
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *l = label;
                *v = value;
                *n = note;
            }
        });
    }

    /// Update the title and proportional comparison items of a `Bar` card (undoable).
    pub fn set_bar_fields(&mut self, id: NodeId, title: String, items: Vec<BarItem>) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Bar {
                        title: t,
                        items: slot,
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *t = title;
                *slot = items;
            }
        });
    }

    /// Update the badge text of a `Stamp` sticker card (undoable).
    pub fn set_stamp_text(&mut self, id: NodeId, text: String) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Stamp { text: slot },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = text;
            }
        });
    }

    /// Update the embedded asset path (`assets/<sha256>.<ext>`) of an `Image` card (undoable).
    pub fn set_image_asset(&mut self, id: NodeId, asset: Option<String>) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && let NodeContent::Image {
                    asset: slot, crop, ..
                } = &mut node.content
            {
                *slot = asset;
                *crop = None;
            }
        });
    }

    /// Update the embedded video asset, poster PNG, duration, and optional card width of a `Video` card (undoable).
    ///
    /// Resets any previous clip trim bounds (`trim_start_ms = 0`, `trim_end_ms = 0`) because they
    /// belonged to the old media asset.
    pub fn set_video_media(
        &mut self,
        id: NodeId,
        asset: Option<String>,
        poster: Option<String>,
        duration_ms: u32,
        width: Option<f32>,
    ) {
        self.mutate(|board| {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == id)
                && let NodeContent::Video {
                    asset: asset_slot,
                    poster: poster_slot,
                    duration_ms: dur_slot,
                    trim_start_ms,
                    trim_end_ms,
                    ..
                } = &mut node.content
            {
                *asset_slot = asset;
                *poster_slot = poster;
                *dur_slot = duration_ms;
                *trim_start_ms = 0;
                *trim_end_ms = 0;
                if let Some(w) = width
                    && w.is_finite()
                {
                    node.w = w.max(180.0);
                }
            }
        });
    }

    /// Change the playback speed preset (`1×` / `1.25×` / `1.5×` / `2×`) of a `Video` card (undoable).
    pub fn set_video_speed(&mut self, id: NodeId, speed: VideoSpeed) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Video { speed: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = speed;
            }
        });
    }

    /// Update non-destructive playback trim bounds (`trim_start_ms`, `trim_end_ms`) on a `Video`
    /// card (undoable). Bounds are normalized against `duration_ms` (`trim_end_ms == 0` means full end).
    pub fn set_video_trim(&mut self, id: NodeId, trim_start_ms: u32, trim_end_ms: u32) {
        self.mutate(|board| {
            if let Some(Node {
                content:
                    NodeContent::Video {
                        duration_ms,
                        trim_start_ms: start_slot,
                        trim_end_ms: end_slot,
                        ..
                    },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                let (norm_start, norm_end) =
                    normalize_video_trim(*duration_ms, trim_start_ms, trim_end_ms);
                *start_slot = norm_start;
                *end_slot = norm_end;
            }
        });
    }

    /// Check whether a `Video` card still matches an in-flight async poster extraction request.
    pub fn video_matches_poster_request(
        &self,
        id: NodeId,
        expected_asset: &str,
        expected_start_ms: u32,
        expected_end_ms: u32,
    ) -> bool {
        matches!(
            self.board.node(id),
            Some(Node {
                content: NodeContent::Video {
                    asset: Some(asset),
                    trim_start_ms,
                    trim_end_ms,
                    ..
                },
                ..
            }) if asset == expected_asset
                && *trim_start_ms == expected_start_ms
                && *trim_end_ms == expected_end_ms
        )
    }

    /// Update a `Video` card's derived poster asset key in-place without pushing an extra undo
    /// snapshot, only if the node's `(asset, trim_start_ms, trim_end_ms)` still match the async
    /// extraction request. Returns `true` if updated.
    pub fn update_video_poster_if_matching(
        &mut self,
        id: NodeId,
        expected_asset: &str,
        expected_start_ms: u32,
        expected_end_ms: u32,
        poster_key: String,
    ) -> bool {
        if let Some(Node {
            content:
                NodeContent::Video {
                    asset: Some(asset),
                    poster: poster_slot,
                    trim_start_ms,
                    trim_end_ms,
                    ..
                },
            ..
        }) = self.board.nodes.iter_mut().find(|n| n.id == id)
            && asset == expected_asset
            && *trim_start_ms == expected_start_ms
            && *trim_end_ms == expected_end_ms
            && poster_slot.as_deref() != Some(poster_key.as_str())
        {
            *poster_slot = Some(poster_key);
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        false
    }

    /// Change the visual frame style (`Seamless` / `Card` / `Window`) of a `Video` card (undoable).
    pub fn set_video_frame(&mut self, id: NodeId, frame: VideoFrame) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Video { frame: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = frame;
            }
        });
    }

    /// Change the playback behavior (`Hold` / `Loop`) of a `Video` card (undoable).
    pub fn set_video_playback(&mut self, id: NodeId, playback: VideoPlayback) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Video { playback: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = playback;
            }
        });
    }

    /// Toggle muted audio playback on a `Video` card (undoable).
    pub fn set_video_muted(&mut self, id: NodeId, muted: bool) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Video { muted: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = muted;
            }
        });
    }

    /// Update the Markdown caption of a `Video` card (undoable).
    pub fn set_video_markdown(&mut self, id: NodeId, markdown: String) {
        self.mutate(|board| {
            if let Some(Node {
                content: NodeContent::Video { markdown: slot, .. },
                ..
            }) = board.nodes.iter_mut().find(|n| n.id == id)
            {
                *slot = markdown;
            }
        });
    }

    /// Duplicate `selected` nodes, free elements, and internal edges translated by `(dx, dy)` in
    /// world space. Cloned nodes are inserted immediately after the latest original step (keeping
    /// same-step grouping, chapters, and custom step names aligned). Returns the new selection.
    pub fn duplicate_selection(
        &mut self,
        selected: &[Selectable],
        dx: f32,
        dy: f32,
    ) -> Vec<Selectable> {
        let empty_rects = HashMap::new();
        let empty_assets = AssetStore::new();
        let Some((payload, _)) =
            extract_clipboard_payload(&self.board, selected, &empty_rects, &empty_assets)
        else {
            return Vec::new();
        };
        self.insert_cloned_payload(&payload, dx, dy, selected)
    }

    /// Paste a [`BoardClipboardPayload`] centered around `target_center_world` (when provided),
    /// applying a gentle `cascade_nudge` if the target would land directly on top of an existing
    /// copied source element. Cloned nodes insert right after the original step (same-board paste)
    /// or right after the active selection (or at the end when nothing is selected).
    pub fn paste_clipboard_payload(
        &mut self,
        payload: &BoardClipboardPayload,
        target_center_world: Option<Point2>,
        cascade_nudge: (f32, f32),
        active_selection: &[Selectable],
    ) -> Vec<Selectable> {
        if payload.nodes.is_empty() && payload.frees.is_empty() {
            return Vec::new();
        }
        let (mut dx, mut dy) = if let Some(target) = target_center_world {
            let (cx, cy) = payload
                .bounds_center
                .unwrap_or_else(|| payload_fallback_center(payload));
            (target.x - cx, target.y - cy)
        } else {
            cascade_nudge
        };

        // If pasting directly on top of an existing copied element in the same board, nudge gently
        // so the new copy is immediately visible and draggable.
        let overlaps_exact = payload.nodes.iter().any(|src| {
            self.board.node(src.id).is_some_and(|existing| {
                ((existing.x - (src.x + dx)).abs() < 6.0)
                    && ((existing.y - (src.y + dy)).abs() < 6.0)
            })
        }) || payload.frees.iter().any(|src| {
            self.board.free(src.id).is_some_and(|existing| {
                ((existing.x - (src.x + dx)).abs() < 6.0)
                    && ((existing.y - (src.y + dy)).abs() < 6.0)
            })
        });
        if overlaps_exact {
            dx += cascade_nudge.0;
            dy += cascade_nudge.1;
        }

        self.insert_cloned_payload(payload, dx, dy, active_selection)
    }

    fn insert_cloned_payload(
        &mut self,
        payload: &BoardClipboardPayload,
        dx: f32,
        dy: f32,
        fallback_selection: &[Selectable],
    ) -> Vec<Selectable> {
        if payload.nodes.is_empty() && payload.frees.is_empty() {
            return Vec::new();
        }
        self.mutate(|board| {
            // 1. Determine insertion step index:
            //    - Prefer right after the latest original copied node's step (if still on this board);
            //    - Else right after the latest currently selected node's step;
            //    - Else append at the end.
            let source_max_rank = payload
                .nodes
                .iter()
                .filter_map(|n| board.rank(n.id))
                .max();
            let fallback_max_rank = fallback_selection
                .iter()
                .filter_map(|item| match item {
                    Selectable::Node(id) => board.rank(*id),
                    Selectable::Free(_) => None,
                })
                .max();
            let mut insert_at = source_max_rank
                .or(fallback_max_rank)
                .map(|r| r + 1)
                .unwrap_or(board.steps.len())
                .min(board.steps.len());

            // 2. Count group_ids within the payload so only >=2-member lock groups get remapped.
            let mut group_counts: HashMap<Uuid, usize> = HashMap::new();
            for n in &payload.nodes {
                if let Some(g) = n.group_id {
                    *group_counts.entry(g).or_insert(0) += 1;
                }
            }
            for f in &payload.frees {
                if let Some(g) = f.group_id {
                    *group_counts.entry(g).or_insert(0) += 1;
                }
            }
            let mut group_remap: HashMap<Uuid, Uuid> = HashMap::new();
            let mut map_group = |orig: Option<Uuid>| -> Option<Uuid> {
                let g = orig?;
                if group_counts.get(&g).copied().unwrap_or(0) < 2 {
                    return None;
                }
                Some(*group_remap.entry(g).or_insert_with(Uuid::new_v4))
            };

            // 3. Clone nodes with fresh IDs and translated coordinates.
            let mut node_remap: HashMap<NodeId, NodeId> = HashMap::new();
            let mut new_selection: Vec<Selectable> =
                Vec::with_capacity(payload.nodes.len() + payload.frees.len());

            for src in &payload.nodes {
                let mut cloned = src.clone();
                let new_id = NodeId::new();
                node_remap.insert(src.id, new_id);
                cloned.id = new_id;
                cloned.x += dx;
                cloned.y += dy;
                cloned.group_id = map_group(src.group_id);
                if matches!(cloned.content, NodeContent::Code { .. }) {
                    cloned.style = StyleId::dark();
                }
                board.nodes.push(cloned);
                new_selection.push(Selectable::Node(new_id));
            }

            // 4. Clone free elements with fresh IDs and translated coordinates.
            for src in &payload.frees {
                let mut cloned = src.clone();
                let new_id = FreeId::new();
                cloned.id = new_id;
                cloned.x += dx;
                cloned.y += dy;
                cloned.group_id = map_group(src.group_id);
                board.frees.push(cloned);
                new_selection.push(Selectable::Free(new_id));
            }

            // 5. Clone internal edges whose endpoints were both copied.
            for src_edge in &payload.edges {
                if let (Some(&new_from), Some(&new_to)) =
                    (node_remap.get(&src_edge.from), node_remap.get(&src_edge.to))
                    && new_from != new_to
                {
                    board.edges.push(Edge {
                        id: EdgeId::new(),
                        from: new_from,
                        to: new_to,
                        label: src_edge.label.clone(),
                        from_side: src_edge.from_side,
                        to_side: src_edge.to_side,
                    });
                }
            }

            // 6. Insert cloned playback steps right after the source step while keeping chapters intact.
            let mut inserted_nodes: HashSet<NodeId> = HashSet::new();
            let mut groups_to_insert: Vec<Vec<NodeId>> = Vec::new();
            for group in &payload.step_groups {
                let mapped: Vec<NodeId> = group
                    .iter()
                    .filter_map(|old_id| node_remap.get(old_id).copied())
                    .filter(|new_id| inserted_nodes.insert(*new_id))
                    .collect();
                if !mapped.is_empty() {
                    groups_to_insert.push(mapped);
                }
            }
            for src in &payload.nodes {
                if let Some(&new_id) = node_remap.get(&src.id)
                    && inserted_nodes.insert(new_id)
                {
                    groups_to_insert.push(vec![new_id]);
                }
            }

            for group in groups_to_insert {
                // Shift any chapter starting at `insert_at` or later so the new step stays inside
                // the same chapter as the original step it immediately follows.
                let before_ch = board.chapters.iter().position(|c| c.start_step >= insert_at);
                insert_step_at(
                    board,
                    insert_at,
                    group,
                    String::new(),
                    String::new(),
                    before_ch,
                );
                insert_at += 1;
            }

            new_selection
        })
    }

    /// Update title, filename, and source code of a code block.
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

    /// Delete all edges connecting any two nodes inside `node_ids` as one undoable step.
    /// Returns the number of removed edges.
    pub fn disconnect_between_nodes(&mut self, node_ids: &[NodeId]) -> usize {
        if node_ids.len() < 2 {
            return 0;
        }
        let target: HashSet<NodeId> = node_ids.iter().copied().collect();
        self.mutate(|board| {
            let before = board.edges.len();
            board
                .edges
                .retain(|e| !(target.contains(&e.from) && target.contains(&e.to)));
            before - board.edges.len()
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
            let removed = before - board.frees.len();
            if removed > 0 {
                prune_singleton_groups(board);
            }
            removed
        })
    }

    /// Update the text of a label or title of a frame free element.
    pub fn set_free_text(&mut self, id: FreeId, text: String) {
        self.mutate(|board| {
            if let Some(free) = board.frees.iter_mut().find(|f| f.id == id) {
                match &mut free.content {
                    FreeContent::Label { text: slot }
                    | FreeContent::Frame { title: slot, .. } => {
                        *slot = text;
                    }
                    FreeContent::Shape { .. } => {}
                }
            }
        });
    }

    /// Update the semantic style slot of a grouping frame free element.
    pub fn set_frame_style(&mut self, id: FreeId, style: StyleId) {
        self.mutate(|board| {
            if let Some(free) = board.frees.iter_mut().find(|f| f.id == id)
                && let FreeContent::Frame { style: slot, .. } = &mut free.content
            {
                *slot = style;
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

            // Remove each appended node from its initial reveal step (leaving any later revisit steps intact).
            let mut first_steps_to_prune: Vec<(usize, NodeId)> = Vec::new();
            for &id in &to_append {
                if let Some(first) = board.rank(id)
                    && first != target_step
                {
                    first_steps_to_prune.push((first, id));
                }
            }
            for (step_idx, id) in first_steps_to_prune {
                if let Some(group) = board.steps.get_mut(step_idx) {
                    group.retain(|&n| n != id);
                }
            }
            board.steps[target_step].extend(to_append);
            // Preserve speaker notes from any steps emptied and absorbed into `target_step`.
            let mut absorbed_notes = Vec::new();
            for (idx, group) in board.steps.iter().enumerate() {
                if group.is_empty() && idx != target_step {
                    let note = board.step_note(idx).trim();
                    if !note.is_empty() {
                        absorbed_notes.push(note.to_string());
                    }
                }
            }
            for note in absorbed_notes {
                merge_step_note_into(board, target_step, &note);
            }
            remove_empty_steps(board);
        });
    }

    /// Split a node out of its first step into a standalone step immediately after it.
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
            let next_ch = board
                .chapters
                .iter()
                .position(|ch| ch.start_step >= step_idx + 1);
            insert_step_at(
                board,
                step_idx + 1,
                vec![id],
                String::new(),
                String::new(),
                next_ch,
            );
        });
    }

    /// Split a set of nodes currently sharing the same first step back into consecutive standalone
    /// steps (single undoable step), keeping subsequent chapters & custom step names aligned.
    ///
    /// Returns `true` if steps were split.
    pub fn unmerge_nodes_to_separate_steps(&mut self, node_ids: &[NodeId]) -> bool {
        if !are_nodes_in_same_step(&self.board, node_ids) {
            return false;
        }
        let target: HashSet<NodeId> = node_ids.iter().copied().collect();
        self.mutate(|board| {
            let Some(step_idx) = node_ids.iter().find_map(|&id| board.rank(id)) else {
                return false;
            };
            let ordered: Vec<NodeId> = board.steps[step_idx]
                .iter()
                .copied()
                .filter(|id| target.contains(id))
                .collect();
            if ordered.len() < 2 {
                return false;
            }
            let has_unselected = board.steps[step_idx]
                .iter()
                .any(|id| !target.contains(id));

            let to_insert: Vec<NodeId> = if has_unselected {
                // Keep unselected cards in `step_idx` and split all selected cards right after it.
                board.steps[step_idx].retain(|id| !target.contains(id));
                ordered
            } else {
                // Keep the first card in `step_idx` (preserving step name & chapter start) and
                // split each remaining card into its own step immediately after.
                let first = ordered[0];
                board.steps[step_idx].retain(|&id| id == first);
                ordered[1..].to_vec()
            };

            let mut insert_at = step_idx + 1;
            for nid in to_insert {
                let next_ch = board
                    .chapters
                    .iter()
                    .position(|ch| ch.start_step >= insert_at);
                insert_step_at(
                    board,
                    insert_at,
                    vec![nid],
                    String::new(),
                    String::new(),
                    next_ch,
                );
                insert_at += 1;
            }
            true
        })
    }

    /// Insert a revisit/refocus step referencing existing `node_ids` at `insert_step_index`.
    ///
    /// Returns the actual inserted step index, or `None` if no valid nodes were provided.
    pub fn add_revisit_step(
        &mut self,
        node_ids: &[NodeId],
        insert_step_index: usize,
        before_chapter_idx: Option<usize>,
    ) -> Option<usize> {
        let mut seen = HashSet::new();
        let valid: Vec<NodeId> = node_ids
            .iter()
            .copied()
            .filter(|id| seen.insert(*id) && self.board.node(*id).is_some())
            .collect();
        if valid.is_empty() {
            return None;
        }
        self.mutate(|board| {
            let idx = insert_step_index.min(board.steps.len());
            insert_step_at(
                board,
                idx,
                valid,
                String::new(),
                String::new(),
                before_chapter_idx,
            );
            Some(idx)
        })
    }

    /// Insert a revisit occurrence of `id` into an existing step row at `insert_pos_in_group`.
    ///
    /// Returns `false` if `id` does not exist, `target_step_index` is out of bounds, or `id`
    /// is already present in `target_step_index`.
    pub fn add_revisit_into_step(
        &mut self,
        id: NodeId,
        target_step_index: usize,
        insert_pos_in_group: usize,
    ) -> bool {
        if self.board.node(id).is_none()
            || target_step_index >= self.board.steps.len()
            || self.board.is_node_in_step(target_step_index, id)
        {
            return false;
        }
        self.mutate(|board| {
            let pos = insert_pos_in_group.min(board.steps[target_step_index].len());
            board.steps[target_step_index].insert(pos, id);
            true
        })
    }

    /// Remove an entire step row if every node in it still appears in at least one other step.
    ///
    /// Never deletes cards or leaves any card unplayable; returns `true` if removed.
    pub fn remove_step_if_redundant(&mut self, step_index: usize) -> bool {
        if !self.board.can_remove_step(step_index) {
            return false;
        }
        self.mutate(|board| {
            remove_step_at(board, step_index);
            true
        })
    }

    /// Remove one occurrence of `id` from `step_index` if `id` still appears in another step.
    ///
    /// Removes the step row cleanly if it becomes empty; returns `true` if removed.
    pub fn remove_node_from_step(&mut self, step_index: usize, id: NodeId) -> bool {
        if !self.board.is_node_in_step(step_index, id) || self.board.node_step_count(id) <= 1 {
            return false;
        }
        self.mutate(|board| {
            board.steps[step_index].retain(|&n| n != id);
            if board.steps[step_index].is_empty() {
                remove_step_at(board, step_index);
            }
            true
        })
    }

    /// Move a node out of its first step into a brand-new standalone step inserted at `insert_step_index`.
    pub fn move_node_to_new_step(&mut self, id: NodeId, insert_step_index: usize) {
        self.move_node_to_new_step_at_slot(id, insert_step_index, None);
    }

    /// Move a node out of its first step into a brand-new standalone step at `insert_step_index`.
    pub fn move_node_to_new_step_at_slot(
        &mut self,
        id: NodeId,
        insert_step_index: usize,
        before_chapter_idx: Option<usize>,
    ) {
        let Some(old_step) = self.board.rank(id) else {
            return;
        };
        self.move_node_from_step_to_new_step_at_slot(
            old_step,
            id,
            insert_step_index,
            before_chapter_idx,
        );
    }

    /// Move a specific occurrence of `id` out of `from_step` into a brand-new standalone step at
    /// `insert_step_index`, shifting any chapter at index `>= before_chapter_idx` at that slot.
    pub fn move_node_from_step_to_new_step_at_slot(
        &mut self,
        from_step: usize,
        id: NodeId,
        insert_step_index: usize,
        before_chapter_idx: Option<usize>,
    ) {
        self.mutate(|board| {
            if !board.is_node_in_step(from_step, id) {
                return;
            }
            board.steps[from_step].retain(|&n| n != id);
            let old_emptied = board.steps[from_step].is_empty();
            let (preserved_name, preserved_note) = if old_emptied {
                let (_, name, note) = remove_step_at(board, from_step);
                (name, note)
            } else {
                (String::new(), String::new())
            };
            let adjusted = if old_emptied && from_step < insert_step_index {
                insert_step_index.saturating_sub(1)
            } else {
                insert_step_index
            };
            insert_step_at(
                board,
                adjusted,
                vec![id],
                preserved_name,
                preserved_note,
                before_chapter_idx,
            );
        });
    }

    /// Move a node's first occurrence into `target_step_index` at `insert_pos_in_group`.
    pub fn move_node_into_step(
        &mut self,
        id: NodeId,
        target_step_index: usize,
        insert_pos_in_group: usize,
    ) {
        let Some(old_step) = self.board.rank(id) else {
            return;
        };
        self.move_node_from_step_into_step(old_step, id, target_step_index, insert_pos_in_group);
    }

    /// Move a specific occurrence of `id` from `from_step` into `target_step_index` at
    /// `insert_pos_in_group` (supports both merging into another step and intra-step reordering).
    pub fn move_node_from_step_into_step(
        &mut self,
        from_step: usize,
        id: NodeId,
        target_step_index: usize,
        insert_pos_in_group: usize,
    ) {
        self.mutate(|board| {
            if from_step >= board.steps.len() || target_step_index >= board.steps.len() {
                return;
            }
            let Some(old_pos) = board.steps[from_step].iter().position(|&n| n == id) else {
                return;
            };

            if from_step == target_step_index {
                board.steps[from_step].remove(old_pos);
                let adjusted_pos = if old_pos < insert_pos_in_group {
                    insert_pos_in_group.saturating_sub(1)
                } else {
                    insert_pos_in_group
                };
                let pos = adjusted_pos.min(board.steps[from_step].len());
                board.steps[from_step].insert(pos, id);
            } else {
                // Never introduce duplicate occurrences of the same card inside one step row.
                if board.steps[target_step_index].contains(&id) {
                    return;
                }
                board.steps[from_step].remove(old_pos);
                let old_emptied = board.steps[from_step].is_empty();
                let removed_note = if old_emptied {
                    remove_step_at(board, from_step).2
                } else {
                    String::new()
                };
                let adjusted_step = if old_emptied && from_step < target_step_index {
                    target_step_index - 1
                } else {
                    target_step_index
                };
                let pos = insert_pos_in_group.min(board.steps[adjusted_step].len());
                board.steps[adjusted_step].insert(pos, id);
                if !removed_note.trim().is_empty() {
                    merge_step_note_into(board, adjusted_step, removed_note.trim());
                }
            }
        });
    }

    /// Move an entire step row from `from_step` to before `insert_before_step`.
    pub fn move_step(&mut self, from_step: usize, insert_before_step: usize) {
        self.move_step_to_slot(from_step, insert_before_step, None);
    }

    /// Move an entire step row from `from_step` to `insert_before_step`, optionally placing it
    /// strictly before `before_chapter_idx` when a chapter boundary sits at that step index.
    pub fn move_step_to_slot(
        &mut self,
        from_step: usize,
        insert_before_step: usize,
        before_chapter_idx: Option<usize>,
    ) {
        self.mutate(|board| {
            if from_step >= board.steps.len() {
                return;
            }
            let (group, name, note) = remove_step_at(board, from_step);
            let adjusted = if from_step < insert_before_step {
                insert_before_step.saturating_sub(1)
            } else {
                insert_before_step
            };
            insert_step_at(board, adjusted, group, name, note, before_chapter_idx);
        });
    }

    /// Set (or clear when whitespace-only) the speaker notes for a playback step.
    pub fn set_step_note(&mut self, step_index: usize, note: String) {
        self.mutate(|board| {
            if step_index >= board.steps.len() {
                return;
            }
            if note.trim().is_empty() {
                if let Some(slot) = board.step_notes.get_mut(step_index) {
                    slot.clear();
                }
            } else {
                if board.step_notes.len() <= step_index {
                    board.step_notes.resize(step_index + 1, String::new());
                }
                board.step_notes[step_index] = note;
            }
            trim_step_metadata(board);
        });
    }

    /// Set (or clear when empty) the custom display name of a playback step.
    pub fn set_step_name(&mut self, step_index: usize, name: String) {
        self.mutate(|board| {
            if step_index >= board.steps.len() {
                return;
            }
            let clean = name.trim().to_string();
            if clean.is_empty() {
                if let Some(slot) = board.step_names.get_mut(step_index) {
                    slot.clear();
                }
            } else {
                if board.step_names.len() <= step_index {
                    board.step_names.resize(step_index + 1, String::new());
                }
                board.step_names[step_index] = clean;
            }
            trim_step_names(board);
        });
    }

    /// Toggle whether the play-mode top chapter progress bar is enabled for this board.
    pub fn set_show_progress(&mut self, show: bool) {
        self.mutate(|board| {
            board.show_progress = show;
        });
    }

    /// Switch the board's visual canvas template losslessly (undoable).
    pub fn set_template(&mut self, template: TemplateId) {
        self.mutate(|board| {
            board.template = template;
        });
    }

    /// Insert a new parent chapter header starting at `start_step`.
    pub fn add_chapter(&mut self, title: String, start_step: usize) -> ChapterId {
        let id = ChapterId::new();
        self.mutate(|board| {
            let clamped = start_step.min(board.steps.len());
            // Insert after existing chapters with `start_step <= clamped` so ordering stays monotonic.
            let pos = board
                .chapters
                .iter()
                .position(|ch| ch.start_step > clamped)
                .unwrap_or(board.chapters.len());
            board.chapters.insert(
                pos,
                Chapter {
                    id,
                    title: title.trim().to_string(),
                    start_step: clamped,
                },
            );
        });
        id
    }

    /// Rename an existing chapter header by ID.
    pub fn rename_chapter(&mut self, id: ChapterId, title: String) {
        self.mutate(|board| {
            if let Some(ch) = board.chapters.iter_mut().find(|c| c.id == id) {
                ch.title = title.trim().to_string();
            }
        });
    }

    /// Delete a chapter header by ID without deleting any playback steps inside it.
    pub fn delete_chapter(&mut self, id: ChapterId) -> bool {
        self.mutate(|board| {
            let before = board.chapters.len();
            board.chapters.retain(|c| c.id != id);
            board.chapters.len() != before
        })
    }

    /// Move an entire chapter (header + all of its owned steps and step names) from
    /// `from_chapter_idx` to before `before_chapter_idx` (`0..=chapters.len()`).
    pub fn move_chapter(&mut self, from_chapter_idx: usize, before_chapter_idx: usize) {
        self.mutate(|board| {
            let ch_count = board.chapters.len();
            if from_chapter_idx >= ch_count {
                return;
            }
            let target = before_chapter_idx.min(ch_count);
            if target == from_chapter_idx || target == from_chapter_idx + 1 {
                return;
            }

            // Partition into leading ungrouped steps + one owned block per chapter.
            let leading_end = board.chapters[0].start_step.min(board.steps.len());
            let mut full_names = board.step_names.clone();
            full_names.resize(board.steps.len(), String::new());
            let mut full_notes = board.step_notes.clone();
            full_notes.resize(board.steps.len(), String::new());

            let leading_steps = board.steps[..leading_end].to_vec();
            let leading_names = full_names[..leading_end].to_vec();
            let leading_notes = full_notes[..leading_end].to_vec();

            let mut blocks: Vec<(Chapter, Vec<Vec<NodeId>>, Vec<String>, Vec<String>)> =
                Vec::with_capacity(ch_count);
            for i in 0..ch_count {
                let (start, end) = board.chapter_step_range(i).unwrap_or((0, 0));
                blocks.push((
                    board.chapters[i].clone(),
                    board.steps[start..end].to_vec(),
                    full_names[start..end].to_vec(),
                    full_notes[start..end].to_vec(),
                ));
            }

            let moved = blocks.remove(from_chapter_idx);
            let insert_at = if from_chapter_idx < target {
                target - 1
            } else {
                target
            };
            blocks.insert(insert_at, moved);

            // Rebuild flat steps, step_names, step_notes, and monotonic chapter start indices.
            let mut new_steps = leading_steps;
            let mut new_names = leading_names;
            let mut new_notes = leading_notes;
            let mut new_chapters = Vec::with_capacity(ch_count);
            for (mut ch, ch_steps, ch_names, ch_notes) in blocks {
                ch.start_step = new_steps.len();
                new_chapters.push(ch);
                new_steps.extend(ch_steps);
                new_names.extend(ch_names);
                new_notes.extend(ch_notes);
            }
            board.steps = new_steps;
            board.step_names = new_names;
            board.step_notes = new_notes;
            board.chapters = new_chapters;
            trim_step_metadata(board);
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

    // =========================================================================
    // Lock-grouping & batch alignment / distribution
    // =========================================================================

    /// Lock 2 or more selected nodes/free elements together under a shared `group_id` so clicking
    /// and dragging any member moves the entire locked unit together. Undoable in one step.
    pub fn group_items(&mut self, items: &[Selectable]) -> Option<Uuid> {
        let mut unique: Vec<Selectable> = Vec::with_capacity(items.len());
        for &item in items {
            if !unique.contains(&item) {
                unique.push(item);
            }
        }
        if unique.len() < 2 {
            return None;
        }
        let gid = Uuid::new_v4();
        self.mutate(|board| {
            for &item in &unique {
                match item {
                    Selectable::Node(id) => {
                        if let Some(n) = board.nodes.iter_mut().find(|n| n.id == id) {
                            n.group_id = Some(gid);
                        }
                    }
                    Selectable::Free(id) => {
                        if let Some(f) = board.frees.iter_mut().find(|f| f.id == id) {
                            f.group_id = Some(gid);
                        }
                    }
                }
            }
            prune_singleton_groups(board);
        });
        Some(gid)
    }

    /// Unlock (clear `group_id`) for all selected nodes/free elements. Undoable in one step.
    pub fn ungroup_items(&mut self, items: &[Selectable]) -> bool {
        if items.is_empty() {
            return false;
        }
        self.mutate(|board| {
            let mut changed = false;
            for &item in items {
                match item {
                    Selectable::Node(id) => {
                        if let Some(n) = board.nodes.iter_mut().find(|n| n.id == id)
                            && n.group_id.take().is_some()
                        {
                            changed = true;
                        }
                    }
                    Selectable::Free(id) => {
                        if let Some(f) = board.frees.iter_mut().find(|f| f.id == id)
                            && f.group_id.take().is_some()
                        {
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                prune_singleton_groups(board);
            }
            changed
        })
    }

    /// Apply per-item `(dx, dy)` world offsets in a single undoable step (used for align & distribute).
    pub fn apply_item_deltas(&mut self, deltas: &[(Selectable, f32, f32)]) -> bool {
        if deltas.is_empty() {
            return false;
        }
        self.mutate(|board| {
            let mut changed = false;
            for &(item, dx, dy) in deltas {
                if dx.abs() <= f32::EPSILON && dy.abs() <= f32::EPSILON {
                    continue;
                }
                match item {
                    Selectable::Node(id) => {
                        if let Some(n) = board.nodes.iter_mut().find(|n| n.id == id) {
                            n.x += dx;
                            n.y += dy;
                            changed = true;
                        }
                    }
                    Selectable::Free(id) => {
                        if let Some(f) = board.frees.iter_mut().find(|f| f.id == id) {
                            f.x += dx;
                            f.y += dy;
                            changed = true;
                        }
                    }
                }
            }
            changed
        })
    }
}

fn trim_step_metadata(board: &mut Board) {
    board.step_names.truncate(board.steps.len());
    while board.step_names.last().is_some_and(|s| s.trim().is_empty()) {
        board.step_names.pop();
    }
    board.step_notes.truncate(board.steps.len());
    while board.step_notes.last().is_some_and(|s| s.trim().is_empty()) {
        board.step_notes.pop();
    }
}

fn trim_step_names(board: &mut Board) {
    trim_step_metadata(board);
}

fn merge_step_note_into(board: &mut Board, target_step: usize, extra_note: &str) {
    let trimmed = extra_note.trim();
    if trimmed.is_empty() || target_step >= board.steps.len() {
        return;
    }
    if board.step_notes.len() <= target_step {
        board.step_notes.resize(target_step + 1, String::new());
    }
    let existing = board.step_notes[target_step].trim_end();
    if existing.is_empty() {
        board.step_notes[target_step] = trimmed.to_string();
    } else {
        board.step_notes[target_step] = format!("{existing}\n\n{trimmed}");
    }
}

fn remove_step_at(board: &mut Board, idx: usize) -> (Vec<NodeId>, String, String) {
    let group = board.steps.remove(idx);
    let name = if idx < board.step_names.len() {
        board.step_names.remove(idx)
    } else {
        String::new()
    };
    let note = if idx < board.step_notes.len() {
        board.step_notes.remove(idx)
    } else {
        String::new()
    };
    for ch in &mut board.chapters {
        if ch.start_step > idx {
            ch.start_step -= 1;
        }
    }
    trim_step_metadata(board);
    (group, name, note)
}

fn remove_empty_steps(board: &mut Board) {
    for idx in (0..board.steps.len()).rev() {
        if board.steps[idx].is_empty() {
            remove_step_at(board, idx);
        }
    }
}

fn insert_step_at(
    board: &mut Board,
    idx: usize,
    group: Vec<NodeId>,
    name: String,
    note: String,
    before_chapter_idx: Option<usize>,
) {
    let pos = idx.min(board.steps.len());
    board.steps.insert(pos, group);
    let clean_name = name.trim().to_string();
    if !clean_name.is_empty() || pos < board.step_names.len() {
        if board.step_names.len() < pos {
            board.step_names.resize(pos, String::new());
        }
        board.step_names.insert(pos, clean_name);
    }
    let clean_note = if note.trim().is_empty() {
        String::new()
    } else {
        note
    };
    if !clean_note.is_empty() || pos < board.step_notes.len() {
        if board.step_notes.len() < pos {
            board.step_notes.resize(pos, String::new());
        }
        board.step_notes.insert(pos, clean_note);
    }
    for (ch_i, ch) in board.chapters.iter_mut().enumerate() {
        if ch.start_step > pos
            || (ch.start_step == pos && before_chapter_idx.is_some_and(|c| ch_i >= c))
        {
            ch.start_step += 1;
        }
    }
    trim_step_metadata(board);
}

/// Returns `true` when `node_ids` (>= 2 distinct nodes) all share the same primary playback step.
pub fn are_nodes_in_same_step(board: &Board, node_ids: &[NodeId]) -> bool {
    let mut seen = HashSet::new();
    let mut first_rank: Option<usize> = None;
    for &id in node_ids {
        if !seen.insert(id) {
            continue;
        }
        let Some(r) = board.rank(id) else {
            return false;
        };
        match first_rank {
            None => first_rank = Some(r),
            Some(prev) if prev != r => return false,
            Some(_) => {}
        }
    }
    seen.len() >= 2
}

/// Returns `true` when every consecutive pair in `node_ids` (>= 2 nodes) is already connected by
/// an edge in either direction (so clicking Connect again cleanly toggles/removes the links).
pub fn are_nodes_connected_chain(board: &Board, node_ids: &[NodeId]) -> bool {
    if node_ids.len() < 2 {
        return false;
    }
    node_ids.windows(2).all(|pair| {
        let (a, b) = (pair[0], pair[1]);
        a != b
            && board
                .edges
                .iter()
                .any(|e| (e.from == a && e.to == b) || (e.from == b && e.to == a))
    })
}

fn payload_fallback_center(payload: &BoardClipboardPayload) -> (f32, f32) {
    let mut union: Option<Rect> = None;
    for n in &payload.nodes {
        let r = Rect::new(n.x, n.y, n.w, n.min_h.max(120.0));
        union = Some(match union {
            Some(acc) => acc.union(r),
            None => r,
        });
    }
    for f in &payload.frees {
        let r = Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0));
        union = Some(match union {
            Some(acc) => acc.union(r),
            None => r,
        });
    }
    union
        .map(|r| (r.x + r.w * 0.5, r.y + r.h * 0.5))
        .unwrap_or((0.0, 0.0))
}

/// Clear any lock-group ID left on fewer than 2 surviving board elements so lone items never stay
/// spuriously marked as grouped after deletion or partial ungrouping.
fn prune_singleton_groups(board: &mut Board) {
    let mut counts: HashMap<Uuid, usize> = HashMap::new();
    for n in &board.nodes {
        if let Some(gid) = n.group_id {
            *counts.entry(gid).or_insert(0) += 1;
        }
    }
    for f in &board.frees {
        if let Some(gid) = f.group_id {
            *counts.entry(gid).or_insert(0) += 1;
        }
    }
    for n in &mut board.nodes {
        if let Some(gid) = n.group_id
            && counts.get(&gid).copied().unwrap_or(0) < 2
        {
            n.group_id = None;
        }
    }
    for f in &mut board.frees {
        if let Some(gid) = f.group_id
            && counts.get(&gid).copied().unwrap_or(0) < 2
        {
            f.group_id = None;
        }
    }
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
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: format!("# {title}"),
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
        store.set_node_markdown(id, "# 第一稿".into());
        store.set_node_markdown(id, "# 最终稿\n正文".into());
        assert!(store.finish_edit());
        assert!(store.revision() > rev_after_add);

        // One undo reverts directly back to the initial title.
        assert!(store.undo());
        assert_eq!(store.board().node(id).unwrap().display_name(), "初始");

        // A transaction with no net change must not record an undo step.
        store.begin_edit();
        store.set_node_markdown(id, "# 初始".into());
        assert!(!store.finish_edit());
    }

    #[test]
    fn code_block_enforces_dark_style_and_updates_fields() {
        let mut store = BoardStore::new(sample_board());
        let zsh = sample_node_id(8);

        // Changing style on a code block is a no-op and must not record undo history.
        store.set_node_style(zsh, StyleId::accent());
        assert!(!store.can_undo());
        assert_eq!(store.board().node(zsh).unwrap().style, StyleId::dark());

        store.set_code_fields(zsh, "终端".into(), "zsh".into(), "line1\nline2".into());
        assert!(store.can_undo());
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
            group_id: None,
            content: FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            },
        });
        store.move_elements(&[], &[free_id, sample_free_id(101)], 5.0, -5.0);
        assert_eq!(store.board().free(free_id).unwrap().x, 15.0);
        assert_eq!(store.delete_frees(&[free_id]), 1);
        assert!(store.board().free(free_id).is_none());
        assert!(store.board().validate().is_ok());

        // Frame style updates are undoable.
        let frame_id = sample_free_id(100);
        store.set_frame_style(frame_id, StyleId::sky());
        assert!(matches!(
            &store.board().free(frame_id).unwrap().content,
            FreeContent::Frame { style, .. } if style.as_str() == StyleId::SKY_ID
        ));
        assert!(store.undo());
        assert!(matches!(
            &store.board().free(frame_id).unwrap().content,
            FreeContent::Frame { style, .. } if style.as_str() == StyleId::DEFAULT_ID
        ));
    }

    #[test]
    fn lock_group_align_distribute_and_undo_work_across_cards_and_frees() {
        use super::super::editor::{
            AlignAxis, DistributeAxis, compute_align_deltas, compute_distribute_deltas,
            expand_item_group, selection_shared_group,
        };
        use super::super::camera::Rect;

        let mut store = BoardStore::new(sample_board());
        let n0 = Selectable::Node(sample_node_id(0));
        let n1 = Selectable::Node(sample_node_id(1));
        let f1 = Selectable::Free(sample_free_id(101));

        // Group card + free label together.
        let gid = store.group_items(&[n0, f1]).expect("group 2 items");
        assert_eq!(selection_shared_group(store.board(), &[n0, f1]), Some(gid));
        let expanded = expand_item_group(store.board(), n0);
        assert_eq!(expanded.len(), 2);
        assert!(expanded.contains(&n0) && expanded.contains(&f1));

        // Undo clears group cleanly.
        assert!(store.undo());
        assert_eq!(selection_shared_group(store.board(), &[n0, f1]), None);
        assert!(store.redo());
        assert_eq!(selection_shared_group(store.board(), &[n0, f1]), Some(gid));

        // Deleting one member auto-prunes the singleton group from the survivor.
        store.delete_frees(&[sample_free_id(101)]);
        assert_eq!(store.board().node(sample_node_id(0)).unwrap().group_id, None);
        assert!(store.undo());
        assert_eq!(store.board().node(sample_node_id(0)).unwrap().group_id, Some(gid));

        // Ungroup explicitly.
        assert!(store.ungroup_items(&[n0, f1]));
        assert_eq!(selection_shared_group(store.board(), &[n0, f1]), None);

        // Align & distribute pure delta math + single-step undoable apply.
        let items = vec![
            (n0, Rect::new(100.0, 20.0, 200.0, 100.0)),
            (n1, Rect::new(350.0, 80.0, 100.0, 100.0)),
            (f1, Rect::new(700.0, 200.0, 100.0, 40.0)),
        ];
        let align_left = compute_align_deltas(&items, AlignAxis::Left);
        assert_eq!(align_left, vec![(n1, -250.0, 0.0), (f1, -600.0, 0.0)]);

        // Total horizontal span = 800 - 100 = 700, total widths = 400 => equal gap = 150.
        // Middle item `n1` moves from x=350 to x=100+200+150 = 450 (+100).
        let dist_h = compute_distribute_deltas(&items, DistributeAxis::Horizontal);
        assert_eq!(dist_h, vec![(n1, 100.0, 0.0)]);

        let prev_x = store.board().node(sample_node_id(1)).unwrap().x;
        assert!(store.apply_item_deltas(&dist_h));
        assert_eq!(store.board().node(sample_node_id(1)).unwrap().x, prev_x + 100.0);
        assert!(store.undo());
        assert_eq!(store.board().node(sample_node_id(1)).unwrap().x, prev_x);
    }

    #[test]
    fn step_names_and_chapters_stay_consistent_across_edits_and_undo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("A"));
        let n1 = store.add_node(make_text_node("B"));
        let n2 = store.add_node(make_text_node("C"));
        let n3 = store.add_node(make_text_node("D"));

        // Step custom names & trimming.
        store.set_step_name(0, "开场".into());
        store.set_step_name(2, "核心".into());
        assert_eq!(store.board().step_custom_name(0), "开场");
        assert_eq!(store.board().step_custom_name(1), "");
        assert_eq!(store.board().step_custom_name(2), "核心");

        // Add parent chapters & enable progress bar.
        let ch1 = store.add_chapter("背景".into(), 0);
        let ch2 = store.add_chapter("原理".into(), 2);
        store.set_show_progress(true);
        assert!(store.board().validate().is_ok());
        assert!(store.board().has_visible_progress());
        assert_eq!(store.board().chapter_step_range(0), Some((0, 2)));
        assert_eq!(store.board().chapter_step_range(1), Some((2, 4)));

        // Move step 0 across the boundary into Chapter 2 (after ch2 header).
        store.move_step_to_slot(0, 2, None);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().steps, vec![vec![n1], vec![n0], vec![n2], vec![n3]]);
        assert_eq!(store.board().step_custom_name(1), "开场");
        assert_eq!(store.board().chapter_step_range(0), Some((0, 1)));
        assert_eq!(store.board().chapter_step_range(1), Some((1, 4)));

        // Undo restores original order, step name, and chapter boundary.
        assert!(store.undo());
        assert_eq!(store.board().steps, vec![vec![n0], vec![n1], vec![n2], vec![n3]]);
        assert_eq!(store.board().step_custom_name(0), "开场");
        assert_eq!(store.board().chapter_step_range(0), Some((0, 2)));
        assert_eq!(store.board().chapter_step_range(1), Some((2, 4)));

        // Move whole Chapter 2 (steps 2..4) before Chapter 1 (steps 0..2).
        store.move_chapter(1, 0);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().chapters[0].id, ch2);
        assert_eq!(store.board().chapters[1].id, ch1);
        assert_eq!(store.board().steps, vec![vec![n2], vec![n3], vec![n0], vec![n1]]);
        assert_eq!(store.board().step_custom_name(0), "核心");
        assert_eq!(store.board().step_custom_name(2), "开场");
        assert_eq!(store.board().chapter_step_range(0), Some((0, 2)));
        assert_eq!(store.board().chapter_step_range(1), Some((2, 4)));

        // Deleting a chapter header keeps all steps intact.
        assert!(store.delete_chapter(ch1));
        assert_eq!(store.board().steps.len(), 4);
        assert_eq!(store.board().chapters.len(), 1);
        assert_eq!(store.board().chapter_step_range(0), Some((0, 4)));

        // Deleting a node inside a chapter keeps chapter bounds valid.
        store.delete_nodes(&[n2]);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().steps.len(), 3);
        assert_eq!(store.board().chapter_step_range(0), Some((0, 3)));
    }

    #[test]
    fn revisit_steps_add_move_remove_delete_and_undo_cleanly() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("总览"));
        let n1 = store.add_node(make_text_node("第一条"));
        let n2 = store.add_node(make_text_node("第二条"));
        assert_eq!(store.board().steps, vec![vec![n0], vec![n1], vec![n2]]);

        // Insert a revisit of n0 after n1 (at index 2).
        assert_eq!(store.add_revisit_step(&[n0], 2, None), Some(2));
        assert_eq!(
            store.board().steps,
            vec![vec![n0], vec![n1], vec![n0], vec![n2]]
        );
        assert!(store.board().validate().is_ok());
        assert!(store.board().is_revisit_step(2));
        assert!(store.board().can_remove_step(2));
        assert!(!store.board().can_remove_step(1));

        // Moving the revisit occurrence specifically from step 2 to step 4 leaves step 0 untouched.
        store.move_node_from_step_to_new_step_at_slot(2, n0, 4, None);
        assert_eq!(
            store.board().steps,
            vec![vec![n0], vec![n1], vec![n2], vec![n0]]
        );

        // Cannot remove a unique step (n1), CAN remove a redundant revisit step (step 3).
        assert!(!store.remove_step_if_redundant(1));
        assert!(store.remove_step_if_redundant(3));
        assert_eq!(store.board().steps, vec![vec![n0], vec![n1], vec![n2]]);

        // Undo brings back the revisit step; deleting n0 cleans up ALL occurrences of n0.
        assert!(store.undo());
        assert_eq!(
            store.board().steps,
            vec![vec![n0], vec![n1], vec![n2], vec![n0]]
        );
        store.delete_nodes(&[n0]);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().steps, vec![vec![n1], vec![n2]]);
    }

    #[test]
    fn replace_board_undoable_records_single_undo_step_and_skips_noop() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("本地初稿"));
        let rev_before = store.revision();

        // Replacing with identical board is a no-op.
        let same = store.board().clone();
        assert!(!store.replace_board_undoable(same));
        assert_eq!(store.revision(), rev_before);

        // Replacing with an externally modified board bumps revision and is undoable/redoable.
        let mut external = Board::empty(TemplateId::Beige);
        let ext_node = make_text_node("Agent 改版");
        let ext_id = ext_node.id;
        external.nodes.push(ext_node);
        external.steps.push(vec![ext_id]);

        assert!(store.replace_board_undoable(external));
        assert_eq!(store.revision(), rev_before + 1);
        assert_eq!(store.board().nodes.len(), 1);
        assert_eq!(store.board().nodes[0].id, ext_id);

        assert!(store.undo());
        assert_eq!(store.board().nodes.len(), 1);
        assert_eq!(store.board().nodes[0].id, n0);

        assert!(store.redo());
        assert_eq!(store.board().nodes[0].id, ext_id);
    }

    #[test]
    fn duplicate_and_clipboard_paste_preserve_edges_groups_chapters_and_undo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("第 1 步"));
        let n1 = store.add_node(make_text_node("第 2 步"));
        let n2 = store.add_node(make_text_node("第 3 步"));
        let label_id = store.add_free(FreeElement {
            id: FreeId::new(),
            x: 10.0,
            y: 20.0,
            w: 120.0,
            h: 32.0,
            group_id: None,
            content: FreeContent::Label {
                text: "标签".into(),
            },
        });
        // Wire n0 -> n1 (internal when both selected) and n1 -> n2 (external, must not clone).
        store.add_edge(n0, n1, "内部连线".into(), Side::Auto, Side::Auto);
        store.add_edge(n1, n2, "外部连线".into(), Side::Auto, Side::Auto);
        // Lock n0 + label_id into a group, add two chapters (Ch1 at step 0, Ch2 at step 2).
        store.group_items(&[Selectable::Node(n0), Selectable::Free(label_id)]);
        let orig_group = store.board().node(n0).unwrap().group_id.unwrap();
        store.add_chapter("第一章".into(), 0);
        store.add_chapter("第二章".into(), 2);
        store.set_step_name(2, "收尾".into());

        // Duplicate [n0, n1, label_id] by (+28, +28):
        // latest original step is n1 (step 1), so cloned steps insert at indices 2 and 3,
        // staying inside Chapter 1 and pushing Chapter 2 from start_step 2 -> 4!
        let cloned = store.duplicate_selection(
            &[
                Selectable::Node(n0),
                Selectable::Node(n1),
                Selectable::Free(label_id),
            ],
            28.0,
            28.0,
        );
        assert_eq!(cloned.len(), 3);
        assert!(store.board().validate().is_ok());
        assert_eq!(store.board().nodes.len(), 5);
        assert_eq!(store.board().frees.len(), 2);
        // Only internal edge n0->n1 cloned (total edges: 2 original + 1 cloned = 3).
        assert_eq!(store.board().edges.len(), 3);
        assert_eq!(store.board().edges[2].label, "内部连线");

        // Cloned steps landed right after step 1 (at 2 and 3); n2 shifted to step 4 with name + Chapter 2 intact.
        assert_eq!(store.board().steps.len(), 5);
        assert_eq!(store.board().steps[4], vec![n2]);
        assert_eq!(store.board().step_custom_name(4), "收尾");
        assert_eq!(store.board().chapters[0].start_step, 0);
        assert_eq!(store.board().chapters[1].start_step, 4);

        // Lock group remapped to a fresh group_id distinct from the original group.
        let Selectable::Node(c0) = cloned[0] else {
            panic!("expected cloned node");
        };
        let Selectable::Free(cf0) = cloned[2] else {
            panic!("expected cloned free");
        };
        let cloned_group = store.board().node(c0).unwrap().group_id.unwrap();
        assert_ne!(cloned_group, orig_group);
        assert_eq!(store.board().free(cf0).unwrap().group_id, Some(cloned_group));

        // Single undo reverts the entire duplicate cleanly.
        assert!(store.undo());
        assert_eq!(store.board().nodes.len(), 3);
        assert_eq!(store.board().frees.len(), 1);
        assert_eq!(store.board().edges.len(), 2);
        assert_eq!(store.board().chapters[1].start_step, 2);

        // Clipboard payload extract + JSON roundtrip + cross-board paste with embedded image asset.
        let mut assets = AssetStore::new();
        let img_key = assets.insert_bytes(vec![1, 2, 3, 4, 5], "png");
        let img_id = store.add_node(Node {
            id: NodeId::new(),
            x: 100.0,
            y: 100.0,
            w: 360.0,
            min_h: 200.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: Some(img_key.clone()),
                crop: None,
                frame: ImageFrame::None,
                markdown: "截图说明".into(),
            },
        });
        let mut rects = HashMap::new();
        rects.insert(img_id, Rect::new(100.0, 100.0, 360.0, 240.0));
        let (payload, plain) = extract_clipboard_payload(
            store.board(),
            &[Selectable::Node(img_id)],
            &rects,
            &assets,
        )
        .expect("payload extracted");
        assert_eq!(plain, "截图说明");
        assert!(payload.assets_b64.contains_key(&img_key));

        let raw_json = serde_json::to_string(&payload).unwrap();
        let parsed = parse_clipboard_payload(&raw_json).expect("valid payload");
        assert_eq!(parsed, payload);
        assert!(parse_clipboard_payload("{\"other\": 1}").is_none());

        // Cross-board paste centers at cursor (500, 400).
        let mut other_store = BoardStore::new(Board::empty(TemplateId::Beige));
        let pasted = other_store.paste_clipboard_payload(
            &parsed,
            Some(Point2::new(500.0, 400.0)),
            (28.0, 28.0),
            &[],
        );
        assert_eq!(pasted.len(), 1);
        assert!(other_store.board().validate().is_ok());
        let pasted_node = &other_store.board().nodes[0];
        assert!((pasted_node.x - (500.0 - 180.0)).abs() < 0.01);
        assert!((pasted_node.y - (400.0 - 120.0)).abs() < 0.01);
    }

    #[test]
    fn multi_select_connect_and_merge_toggle_states_and_undo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("卡 A"));
        let n1 = store.add_node(make_text_node("卡 B"));
        let n2 = store.add_node(make_text_node("卡 C"));
        store.add_chapter("第一章".into(), 0);
        store.add_chapter("第二章".into(), 2);

        // Initially neither connected nor in the same step.
        assert!(!are_nodes_connected_chain(store.board(), &[n0, n1]));
        assert!(!are_nodes_in_same_step(store.board(), &[n0, n1]));

        // Connect A -> B: detected regardless of selection order [A, B] or [B, A].
        assert_eq!(store.connect_chain(&[n0, n1]).len(), 1);
        assert!(are_nodes_connected_chain(store.board(), &[n0, n1]));
        assert!(are_nodes_connected_chain(store.board(), &[n1, n0]));

        // Toggle off: disconnect removes internal edge cleanly and is undoable.
        assert_eq!(store.disconnect_between_nodes(&[n1, n0]), 1);
        assert!(!are_nodes_connected_chain(store.board(), &[n0, n1]));
        assert!(store.undo());
        assert!(are_nodes_connected_chain(store.board(), &[n0, n1]));

        // Merge A + B into step 0 -> detected as same step; Chapter 2 shifts from 2 -> 1.
        store.merge_into_one_step(&[n0, n1]);
        assert!(are_nodes_in_same_step(store.board(), &[n0, n1]));
        assert_eq!(store.board().steps, vec![vec![n0, n1], vec![n2]]);
        assert_eq!(store.board().chapters[1].start_step, 1);

        // Toggle off: unmerge splits [A, B] back into [A], [B] inside Chapter 1; Chapter 2 shifts 1 -> 2.
        assert!(store.unmerge_nodes_to_separate_steps(&[n0, n1]));
        assert!(!are_nodes_in_same_step(store.board(), &[n0, n1]));
        assert_eq!(store.board().steps, vec![vec![n0], vec![n1], vec![n2]]);
        assert_eq!(store.board().chapters[1].start_step, 2);
        assert!(store.board().validate().is_ok());

        // Single undo restores the merged step cleanly.
        assert!(store.undo());
        assert!(are_nodes_in_same_step(store.board(), &[n0, n1]));
        assert_eq!(store.board().steps, vec![vec![n0, n1], vec![n2]]);
    }

    #[test]
    fn step_notes_stay_consistent_across_reorder_merge_chapter_move_and_undo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let n0 = store.add_node(make_text_node("开场"));
        let n1 = store.add_node(make_text_node("问题"));
        let n2 = store.add_node(make_text_node("方案"));
        store.add_chapter("第一章".into(), 0);
        store.add_chapter("第二章".into(), 2);

        assert!(!store.board().has_any_notes());
        store.set_step_note(0, "第一句开场白\n第二行停顿".into());
        store.set_step_note(2, "方案讲稿".into());
        assert_eq!(store.board().noted_step_count(), 2);
        assert_eq!(store.board().step_note(0), "第一句开场白\n第二行停顿");
        assert_eq!(store.board().step_note(1), "");
        assert_eq!(store.board().step_note(2), "方案讲稿");

        // Reordering step 0 to index 2 moves its note along with it.
        store.move_step(0, 2);
        assert_eq!(store.board().step_note(0), "");
        assert_eq!(store.board().step_note(1), "第一句开场白\n第二行停顿");
        assert_eq!(store.board().step_note(2), "方案讲稿");

        // Undo restores original alignment.
        assert!(store.undo());
        assert_eq!(store.board().step_note(0), "第一句开场白\n第二行停顿");
        assert_eq!(store.board().step_note(2), "方案讲稿");

        // Moving chapter 1 ("第二章", step 2) before chapter 0 carries its note cleanly.
        store.move_chapter(1, 0);
        assert_eq!(store.board().steps, vec![vec![n2], vec![n0], vec![n1]]);
        assert_eq!(store.board().step_note(0), "方案讲稿");
        assert_eq!(store.board().step_note(1), "第一句开场白\n第二行停顿");
        assert!(store.undo());

        // Merging step 0 (n0) and step 2 (n2) preserves both speaker notes joined cleanly.
        store.merge_into_one_step(&[n0, n2]);
        assert_eq!(store.board().steps, vec![vec![n0, n2], vec![n1]]);
        assert_eq!(
            store.board().step_note(0),
            "第一句开场白\n第二行停顿\n\n方案讲稿"
        );
        assert_eq!(store.board().step_notes.len(), 1);

        // Clearing note trims trailing empty vec so JSON stays clean.
        store.set_step_note(0, "   \n  ".into());
        assert!(!store.board().has_any_notes());
        assert!(store.board().step_notes.is_empty());

        // JSON roundtrip preserves multi-line notes and omits when empty.
        let json_empty = store.board().to_json_pretty().unwrap();
        assert!(!json_empty.contains("step_notes"));
        assert!(store.undo());
        let json_with_notes = store.board().to_json_pretty().unwrap();
        assert!(json_with_notes.contains("step_notes"));
        let decoded = Board::from_json_str(&json_with_notes).unwrap();
        assert_eq!(decoded.step_note(0), store.board().step_note(0));
    }

    #[test]
    fn card_surface_align_frame_and_rotation_support_undo_redo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let t_id = store.add_node(make_text_node("标题"));
        let i_id = store.add_node(Node {
            id: NodeId::new(),
            x: 500.0,
            y: 0.0,
            w: 420.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: None,
                crop: None,
                frame: ImageFrame::None,
                markdown: String::new(),
            },
        });

        store.set_text_surface(t_id, CardSurface::Plain);
        store.set_text_align(t_id, TextAlign::Center);
        store.set_image_frame(i_id, ImageFrame::Window);
        store.set_node_rotation(t_id, -2.5);

        assert!(matches!(
            store.board().node(t_id).unwrap().content,
            NodeContent::Text {
                surface: CardSurface::Plain,
                align: TextAlign::Center,
                ..
            }
        ));
        assert!((store.board().node(t_id).unwrap().rotation - (-2.5)).abs() < 1e-5);
        assert!(matches!(
            store.board().node(i_id).unwrap().content,
            NodeContent::Image {
                frame: ImageFrame::Window,
                ..
            }
        ));

        assert!(store.undo());
        assert_eq!(store.board().node(t_id).unwrap().rotation, 0.0);
        assert!(store.undo());
        assert!(matches!(
            store.board().node(i_id).unwrap().content,
            NodeContent::Image {
                frame: ImageFrame::None,
                ..
            }
        ));
        assert!(store.redo());
        assert!(matches!(
            store.board().node(i_id).unwrap().content,
            NodeContent::Image {
                frame: ImageFrame::Window,
                ..
            }
        ));
    }

    #[test]
    fn stat_bar_and_stamp_mutations_are_undoable() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let s_id = store.add_node(Node {
            id: NodeId::new(),
            x: 0.0,
            y: 0.0,
            w: 260.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Stat {
                label: "指标".into(),
                value: "10x".into(),
                note: String::new(),
            },
        });
        let b_id = store.add_node(Node {
            id: NodeId::new(),
            x: 320.0,
            y: 0.0,
            w: 380.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Bar {
                title: "对比".into(),
                items: vec![],
            },
        });
        let st_id = store.add_node(Node {
            id: NodeId::new(),
            x: 740.0,
            y: 0.0,
            w: 156.0,
            min_h: 0.0,
            rotation: -4.0,
            style: StyleId::accent(),
            group_id: None,
            content: NodeContent::Stamp {
                text: "草稿".into(),
            },
        });

        store.set_stat_fields(s_id, "帧率".into(), "120 FPS".into(), "Metal".into());
        store.set_bar_fields(
            b_id,
            "速度".into(),
            vec![BarItem {
                label: "A".into(),
                value: 100.0,
                display: "100".into(),
            }],
        );
        store.set_stamp_text(st_id, "已发布".into());

        assert_eq!(store.board().node(s_id).unwrap().display_name(), "120 FPS · 帧率");
        assert_eq!(store.board().node(b_id).unwrap().display_name(), "速度");
        assert_eq!(store.board().node(st_id).unwrap().display_name(), "已发布");

        assert!(store.undo());
        assert_eq!(store.board().node(st_id).unwrap().display_name(), "草稿");
        assert!(store.undo());
        assert_eq!(store.board().node(b_id).unwrap().display_name(), "对比");
        assert!(store.undo());
        assert_eq!(store.board().node(s_id).unwrap().display_name(), "10x · 指标");

        // Template switching is undoable and preserves all board content.
        assert_eq!(store.board().template, TemplateId::Beige);
        store.set_template(TemplateId::Slate);
        assert_eq!(store.board().template, TemplateId::Slate);
        store.set_template(TemplateId::Editorial);
        assert_eq!(store.board().template, TemplateId::Editorial);
        assert!(store.undo());
        assert_eq!(store.board().template, TemplateId::Slate);
        assert!(store.undo());
        assert_eq!(store.board().template, TemplateId::Beige);
    }

    #[test]
    fn video_ops_and_clipboard_preserve_asset_poster_and_undo() {
        let mut store = BoardStore::new(Board::empty(TemplateId::Beige));
        let v_id = store.add_node(Node {
            id: NodeId::new(),
            x: 100.0,
            y: 120.0,
            w: 560.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: VideoFrame::Seamless,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
        });

        let mut assets = AssetStore::new();
        let mp4_bytes = b"fake-mp4-video-stream".to_vec();
        let poster_bytes = b"fake-png-poster-frame".to_vec();
        let vid_key = assets.insert_bytes(mp4_bytes.clone(), "mp4");
        let poster_key = assets.insert_bytes(poster_bytes.clone(), "png");

        // 1. Undoable video ops.
        store.set_video_media(
            v_id,
            Some(vid_key.clone()),
            Some(poster_key.clone()),
            6000,
            Some(640.0),
        );
        store.set_video_frame(v_id, VideoFrame::Window);
        store.set_video_playback(v_id, VideoPlayback::Loop);
        store.set_video_speed(v_id, VideoSpeed::X1_5);
        store.set_video_trim(v_id, 1000, 4500);
        store.set_video_muted(v_id, false);
        store.set_video_markdown(v_id, "# 注意力机制动效".into());

        let node = store.board().node(v_id).unwrap();
        assert_eq!(node.w, 640.0);
        assert_eq!(node.display_name(), "注意力机制动效");
        assert!(matches!(
            &node.content,
            NodeContent::Video {
                asset: Some(a),
                poster: Some(p),
                duration_ms: 6000,
                frame: VideoFrame::Window,
                playback: VideoPlayback::Loop,
                speed: VideoSpeed::X1_5,
                trim_start_ms: 1000,
                trim_end_ms: 4500,
                muted: false,
                markdown,
            } if a == &vid_key && p == &poster_key && markdown == "# 注意力机制动效"
        ));

        // In-place poster refresh respects matching trim bounds and does not pollute undo history.
        let trimmed_poster_key = assets.insert_bytes(b"trimmed-poster".to_vec(), "png");
        assert!(!store.update_video_poster_if_matching(
            v_id,
            &vid_key,
            999,
            4500,
            trimmed_poster_key.clone()
        ));
        assert!(store.update_video_poster_if_matching(
            v_id,
            &vid_key,
            1000,
            4500,
            trimmed_poster_key.clone()
        ));
        assert!(matches!(
            &store.board().node(v_id).unwrap().content,
            NodeContent::Video { poster: Some(p), .. } if p == &trimmed_poster_key
        ));
        // Restore original poster_key for the clipboard round-trip check below.
        assert!(store.update_video_poster_if_matching(
            v_id,
            &vid_key,
            1000,
            4500,
            poster_key.clone()
        ));

        // Unified `set_node_markdown` also updates Video cards.
        store.set_node_markdown(v_id, "# 统一更新说明".into());
        assert_eq!(store.board().node(v_id).unwrap().display_name(), "统一更新说明");
        assert!(store.undo());
        assert_eq!(store.board().node(v_id).unwrap().display_name(), "注意力机制动效");

        // 2. Clipboard payload carries BOTH video asset and poster bytes + plain-text fallback.
        let (payload, plain_text) = extract_clipboard_payload(
            store.board(),
            &[Selectable::Node(v_id)],
            &HashMap::new(),
            &assets,
        )
        .expect("clipboard payload");
        assert_eq!(plain_text, "# 注意力机制动效");
        assert_eq!(payload.assets_b64.len(), 2);
        assert_eq!(
            crate::engine::decode_base64(payload.assets_b64.get(&vid_key).unwrap()),
            Some(mp4_bytes)
        );
        assert_eq!(
            crate::engine::decode_base64(payload.assets_b64.get(&poster_key).unwrap()),
            Some(poster_bytes)
        );

        let serialized = serde_json::to_string(&payload).unwrap();
        let parsed = parse_clipboard_payload(&serialized).expect("parse clipboard payload");
        assert_eq!(parsed, payload);

        let pasted = store.paste_clipboard_payload(
            &parsed,
            Some(Point2::new(800.0, 200.0)),
            (32.0, 32.0),
            &[Selectable::Node(v_id)],
        );
        assert_eq!(pasted.len(), 1);
        let Selectable::Node(pasted_id) = pasted[0] else {
            panic!("expected pasted node");
        };
        assert_ne!(pasted_id, v_id);
        assert!(matches!(
            &store.board().node(pasted_id).unwrap().content,
            NodeContent::Video {
                asset: Some(a),
                poster: Some(p),
                duration_ms: 6000,
                frame: VideoFrame::Window,
                playback: VideoPlayback::Loop,
                speed: VideoSpeed::X1_5,
                trim_start_ms: 1000,
                trim_end_ms: 4500,
                muted: false,
                ..
            } if a == &vid_key && p == &poster_key
        ));

        // 3. Undo unwinds paste and every individual video op cleanly.
        assert!(store.undo()); // undo paste
        assert_eq!(store.board().nodes.len(), 1);
        assert!(store.undo()); // undo markdown
        assert!(store.undo()); // undo muted
        assert!(store.undo()); // undo trim
        assert!(store.undo()); // undo speed
        assert!(store.undo()); // undo playback
        assert!(store.undo()); // undo frame
        assert!(store.undo()); // undo set_video_media
        let reverted = store.board().node(v_id).unwrap();
        assert_eq!(reverted.w, 560.0);
        assert!(matches!(
            reverted.content,
            NodeContent::Video {
                asset: None,
                poster: None,
                duration_ms: 0,
                frame: VideoFrame::Seamless,
                playback: VideoPlayback::Hold,
                speed: VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                ..
            }
        ));
    }
}
