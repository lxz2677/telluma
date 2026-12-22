//! Pure board data model (no GPUI dependency).
//!
//! All coordinates and sizes are in world units (logical pixels at camera scale `s = 1.0`).
//! Actual card heights are derived from text layout measurement at runtime and are not persisted.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::types::{
    BarItem, CardSurface, CodeLang, Corner, CropRect, ImageFrame, ShapeKind, Side, StyleId,
    TemplateId, TextAlign, TextSize, VideoFrame, VideoPlayback, VideoSpeed,
};

/// Current supported board file format version.
pub const BOARD_VERSION: u32 = 1;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            /// Generate a new random v4 UUID.
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Build a deterministic ID from a fixed 128-bit integer (for fixtures and tests).
            pub const fn from_u128(value: u128) -> Self {
                Self(Uuid::from_u128(value))
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

define_id!(
    /// Unique identifier for a node.
    NodeId
);
define_id!(
    /// Unique identifier for an edge.
    EdgeId
);
define_id!(
    /// Unique identifier for a free element.
    FreeId
);
define_id!(
    /// Unique identifier for a playback chapter.
    ChapterId
);

/// A named chapter header grouping contiguous playback steps starting at `start_step`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    pub id: ChapterId,
    /// Display title shown in the playback order panel and play-mode top progress bar.
    #[serde(default)]
    pub title: String,
    /// 0-based index into `Board::steps` where this chapter begins (`0..=steps.len()`).
    pub start_step: usize,
}

/// One effective (non-empty) chapter segment evaluated for the play-mode top progress bar.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressChapterSegment {
    pub id: ChapterId,
    pub title: String,
    /// Inclusive first step index in this chapter.
    pub start_step: usize,
    /// Exclusive end step index in this chapter.
    pub end_step: usize,
    /// Number of steps belonging to this chapter (always >= 1).
    pub step_count: usize,
    /// Fill fraction (`0.0..=1.0`) at the queried playback step.
    pub fill: f32,
    /// Whether the queried playback step currently lies inside this chapter.
    pub is_active: bool,
    /// Whether the queried playback step has already moved past this chapter.
    pub is_done: bool,
}

/// Complete play-mode top chapter progress snapshot at a given step.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackProgressSnapshot {
    pub segments: Vec<ProgressChapterSegment>,
    /// Title of the active chapter when `current_step` is inside one.
    pub active_title: Option<String>,
    /// Index of the active segment in `segments`, if any.
    pub active_index: Option<usize>,
}

const fn is_false(v: &bool) -> bool {
    !*v
}

fn is_default_style(style: &StyleId) -> bool {
    style.as_str().is_empty() || style.as_str() == StyleId::DEFAULT_ID
}

/// Per-board override for the signature overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasSignature {
    /// Whether the signature is visible on this board.
    #[serde(default = "default_true")]
    pub visible: bool,
    /// `None` inherits the global default corner.
    #[serde(default)]
    pub position: Option<Corner>,
}

impl Default for CanvasSignature {
    fn default() -> Self {
        Self {
            visible: true,
            position: None,
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn is_true(v: &bool) -> bool {
    *v
}

const fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// A canvas card that can be connected by edges and participates in playback steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    /// Top-left world X coordinate.
    pub x: f32,
    /// Top-left world Y coordinate.
    pub y: f32,
    /// Card width in world coordinates.
    pub w: f32,
    /// Minimum height; effective height is `max(min_h, measured_content_height)`. Defaults to 0.
    #[serde(default)]
    pub min_h: f32,
    /// Rotation angle in degrees. Preserved in the model; rendered upright in v1 due to GPUI limits.
    #[serde(default)]
    pub rotation: f32,
    /// Card style identifier resolved against the active template palette.
    #[serde(default)]
    pub style: StyleId,
    /// Optional lock-group ID shared by elements that move together as one locked unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<Uuid>,
    /// Kind-specific node payload.
    #[serde(flatten)]
    pub content: NodeContent,
}

/// Kind-specific payload for a [`Node`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeContent {
    /// Text card storing lightweight Markdown (`> tag`, `# H1`, `## H2`, `- ` / `1. ` lists,
    /// and paragraphs with `**bold**` / `` `code` ``).
    Text {
        #[serde(default)]
        size: TextSize,
        #[serde(default, skip_serializing_if = "CardSurface::is_default")]
        surface: CardSurface,
        #[serde(default, skip_serializing_if = "TextAlign::is_default")]
        align: TextAlign,
        #[serde(default)]
        markdown: String,
    },
    /// Sticky note card (lightweight Markdown: `> tag`, `# heading`, paragraphs, lists).
    Sticky {
        #[serde(default)]
        markdown: String,
    },
    /// Image card with an optional image asset and lightweight Markdown caption block below.
    Image {
        /// Package-relative image path (e.g. `assets/<hash>.png`), or `None` for a placeholder.
        #[serde(default)]
        asset: Option<String>,
        /// Optional normalized crop rectangle.
        #[serde(default)]
        crop: Option<CropRect>,
        #[serde(default, skip_serializing_if = "ImageFrame::is_default")]
        frame: ImageFrame,
        #[serde(default)]
        markdown: String,
    },
    /// Code block card.
    Code {
        #[serde(default)]
        lang: CodeLang,
        #[serde(default)]
        code: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        file: String,
        #[serde(default = "default_true")]
        line_numbers: bool,
    },
    /// Hero metric card spotlighting one key figure with an eyebrow label and optional footnote.
    Stat {
        #[serde(default)]
        label: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        note: String,
    },
    /// Minimal horizontal proportional bar comparison card (2–6 rows, auto-normalized by max value).
    Bar {
        #[serde(default)]
        title: String,
        #[serde(default)]
        items: Vec<BarItem>,
    },
    /// Compact tactile micro-tilted status badge / stamp sticker.
    Stamp {
        #[serde(default)]
        text: String,
    },
    /// Video card with an embedded MP4/MOV/M4V clip, 95% end-frame poster PNG, and optional Markdown caption.
    Video {
        #[serde(default)]
        asset: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        poster: Option<String>,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        duration_ms: u32,
        #[serde(default, skip_serializing_if = "VideoFrame::is_default")]
        frame: VideoFrame,
        #[serde(default, skip_serializing_if = "VideoPlayback::is_default")]
        playback: VideoPlayback,
        #[serde(default, skip_serializing_if = "VideoSpeed::is_default")]
        speed: VideoSpeed,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        trim_start_ms: u32,
        #[serde(default, skip_serializing_if = "is_zero_u32")]
        trim_end_ms: u32,
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        muted: bool,
        #[serde(default)]
        markdown: String,
    },
}

impl Node {
    /// Effective style ID used during rendering (code blocks always resolve to `"dark"`).
    pub fn effective_style(&self) -> &str {
        match self.content {
            NodeContent::Code { .. } => StyleId::DARK_ID,
            _ => self.style.as_str(),
        }
    }

    /// Derived display label shown in the playback order panel (not persisted).
    ///
    /// Uses the first heading/line of `markdown` for text cards, first line of `title` for sticky
    /// notes, `file` (falling back to `title`) for code blocks, and first line of `caption` for images.
    pub fn display_name(&self) -> String {
        match &self.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. }
            | NodeContent::Video { markdown, .. } => super::markdown_display_name(markdown),
            NodeContent::Code { file, title, .. } => {
                let name = first_line(file);
                if name.is_empty() {
                    first_line(title).to_string()
                } else {
                    name.to_string()
                }
            }
            NodeContent::Stat { label, value, .. } => {
                let v = first_line(value);
                let l = first_line(label);
                match (v.is_empty(), l.is_empty()) {
                    (false, false) => format!("{v} · {l}"),
                    (false, true) => v.to_string(),
                    (true, false) => l.to_string(),
                    (true, true) => String::new(),
                }
            }
            NodeContent::Bar { title, items } => {
                let t = first_line(title);
                if !t.is_empty() {
                    t.to_string()
                } else {
                    items
                        .iter()
                        .map(|i| first_line(&i.label))
                        .find(|l| !l.is_empty())
                        .unwrap_or("")
                        .to_string()
                }
            }
            NodeContent::Stamp { text } => first_line(text).to_string(),
        }
    }
}

fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("").trim()
}

/// Decorative canvas element that cannot be wired with edges or placed in playback steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreeElement {
    pub id: FreeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Optional lock-group ID shared by elements that move together as one locked unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<Uuid>,
    #[serde(flatten)]
    pub content: FreeContent,
}

/// Kind-specific payload for a [`FreeElement`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FreeContent {
    /// Standalone text label.
    Label {
        #[serde(default)]
        text: String,
    },
    /// Grouping frame with a corner title badge and optional semantic style slot.
    Frame {
        #[serde(default)]
        title: String,
        #[serde(default, skip_serializing_if = "is_default_style")]
        style: StyleId,
    },
    /// Geometric shape (v1 supports ellipse only).
    Shape {
        #[serde(default)]
        shape: ShapeKind,
    },
}

/// Directed arrow connecting two nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub from_side: Side,
    #[serde(default)]
    pub to_side: Side,
}

/// Persisted board model representing a single video's entire canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub version: u32,
    #[serde(default)]
    pub template: TemplateId,
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub frees: Vec<FreeElement>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// Playback order: each step contains one or more nodes revealed together.
    #[serde(default)]
    pub steps: Vec<Vec<NodeId>>,
    /// Optional custom display names aligned with `steps` (`""` falls back to derived card names).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_names: Vec<String>,
    /// Optional multi-line speaker notes aligned with `steps` (`""` means no note for that step).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub step_notes: Vec<String>,
    /// Optional parent chapter headers partitioning `steps`, sorted by `start_step`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    /// Whether to show the top chapter progress bar during playback (strictly requires chapters).
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_progress: bool,
    #[serde(default)]
    pub signature: CanvasSignature,
}

/// Errors that can occur when loading a [`Board`] from JSON.
#[derive(Debug)]
pub enum LoadError {
    /// File format version is newer than this version of Telluma supports.
    UnsupportedVersion { found: u32, supported: u32 },
    /// JSON syntax or schema deserialization error.
    Parse(serde_json::Error),
    /// Board violates internal data invariants.
    Invalid(ValidationError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "这个画布是用更新版本的 Telluma 创建的（格式版本 {found}，当前仅支持至 {supported}），请升级后再打开"
            ),
            Self::Parse(err) => write!(f, "画板文件解析失败：{err}"),
            Self::Invalid(err) => write!(f, "画板数据不合法：{err}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Invariant violation reported by [`Board::validate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    DuplicateNodeId(NodeId),
    DuplicateFreeId(FreeId),
    DuplicateEdgeId(EdgeId),
    EmptyStep { step_index: usize },
    UnknownNodeInStep { step_index: usize, node_id: NodeId },
    DuplicateNodeInSteps(NodeId),
    NodeMissingFromSteps(NodeId),
    EdgeSelfLoop { edge_id: EdgeId, node_id: NodeId },
    EdgeUnknownNode { edge_id: EdgeId, node_id: NodeId },
    DuplicateDirectedEdge { from: NodeId, to: NodeId },
    DuplicateChapterId(ChapterId),
    ChapterStartOutOfBounds { chapter_index: usize, start_step: usize, step_count: usize },
    ChaptersNotOrdered { chapter_index: usize },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateNodeId(id) => write!(f, "存在重复的节点 ID：{id}"),
            Self::DuplicateFreeId(id) => write!(f, "存在重复的自由元素 ID：{id}"),
            Self::DuplicateEdgeId(id) => write!(f, "存在重复的连线 ID：{id}"),
            Self::EmptyStep { step_index } => write!(f, "第 {step_index} 步为空"),
            Self::UnknownNodeInStep {
                step_index,
                node_id,
            } => write!(f, "第 {step_index} 步引用了不存在的节点：{node_id}"),
            Self::DuplicateNodeInSteps(id) => write!(f, "节点在播放顺序中重复出现：{id}"),
            Self::NodeMissingFromSteps(id) => write!(f, "节点未出现在播放顺序中：{id}"),
            Self::EdgeSelfLoop { edge_id, node_id } => {
                write!(f, "连线 {edge_id} 不能形成自环（节点 {node_id}）")
            }
            Self::EdgeUnknownNode { edge_id, node_id } => {
                write!(f, "连线 {edge_id} 引用了不存在的节点：{node_id}")
            }
            Self::DuplicateDirectedEdge { from, to } => {
                write!(f, "节点 {from} 到 {to} 存在重复的同向连线")
            }
            Self::DuplicateChapterId(id) => write!(f, "存在重复的章节 ID：{id}"),
            Self::ChapterStartOutOfBounds {
                chapter_index,
                start_step,
                step_count,
            } => write!(
                f,
                "第 {chapter_index} 个章节的起始步 {start_step} 超出总步数 {step_count}"
            ),
            Self::ChaptersNotOrdered { chapter_index } => {
                write!(f, "第 {chapter_index} 个章节的起始步顺序不合法")
            }
        }
    }
}

impl std::error::Error for ValidationError {}

#[derive(Deserialize)]
struct VersionHeader {
    version: u32,
}

impl Board {
    /// Create an empty board with the given template.
    pub fn empty(template: TemplateId) -> Self {
        Self {
            version: BOARD_VERSION,
            template,
            nodes: Vec::new(),
            frees: Vec::new(),
            edges: Vec::new(),
            steps: Vec::new(),
            step_names: Vec::new(),
            step_notes: Vec::new(),
            chapters: Vec::new(),
            show_progress: false,
            signature: CanvasSignature::default(),
        }
    }

    /// Deserialize a board from JSON.
    ///
    /// Inspects `version` first so files from newer versions return `UnsupportedVersion`
    /// instead of failing on unknown fields or future enum variants.
    pub fn from_json_str(json: &str) -> Result<Self, LoadError> {
        let header: VersionHeader = serde_json::from_str(json).map_err(LoadError::Parse)?;
        if header.version > BOARD_VERSION {
            return Err(LoadError::UnsupportedVersion {
                found: header.version,
                supported: BOARD_VERSION,
            });
        }
        let board: Self = serde_json::from_str(json).map_err(LoadError::Parse)?;
        board.validate().map_err(LoadError::Invalid)?;
        Ok(board)
    }

    /// Serialize the board to pretty-printed JSON.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Look up a node by ID.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Look up a free element by ID.
    pub fn free(&self, id: FreeId) -> Option<&FreeElement> {
        self.frees.iter().find(|f| f.id == id)
    }

    /// Return all `(nodes, frees)` that share lock-group `group_id`.
    pub fn group_members(&self, group_id: Uuid) -> (Vec<NodeId>, Vec<FreeId>) {
        let nodes = self
            .nodes
            .iter()
            .filter(|n| n.group_id == Some(group_id))
            .map(|n| n.id)
            .collect();
        let frees = self
            .frees
            .iter()
            .filter(|f| f.group_id == Some(group_id))
            .map(|f| f.id)
            .collect();
        (nodes, frees)
    }

    /// Look up an edge by ID.
    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// Return the 0-based playback step index (`rank`) in which `id` is first revealed.
    pub fn rank(&self, id: NodeId) -> Option<usize> {
        self.steps.iter().position(|group| group.contains(&id))
    }

    /// Whether `id` is included in `steps[step_index]`.
    pub fn is_node_in_step(&self, step_index: usize, id: NodeId) -> bool {
        self.steps
            .get(step_index)
            .is_some_and(|group| group.contains(&id))
    }

    /// Whether `id` at `step_index` is a revisit/refocus occurrence (already revealed in an earlier step).
    pub fn is_revisit_occurrence(&self, step_index: usize, id: NodeId) -> bool {
        self.is_node_in_step(step_index, id)
            && self.rank(id).is_some_and(|first| first < step_index)
    }

    /// Number of playback steps in which `id` appears.
    pub fn node_step_count(&self, id: NodeId) -> usize {
        self.steps
            .iter()
            .filter(|group| group.contains(&id))
            .count()
    }

    /// All 0-based playback step indices in which `id` appears, in ascending order.
    pub fn node_steps(&self, id: NodeId) -> Vec<usize> {
        self.steps
            .iter()
            .enumerate()
            .filter_map(|(idx, group)| group.contains(&id).then_some(idx))
            .collect()
    }

    /// Whether every node in `steps[step_index]` was already revealed in an earlier step.
    pub fn is_revisit_step(&self, step_index: usize) -> bool {
        self.steps.get(step_index).is_some_and(|group| {
            !group.is_empty()
                && group
                    .iter()
                    .all(|&id| self.rank(id).is_some_and(|first| first < step_index))
        })
    }

    /// Whether `steps[step_index]` can be removed without leaving any card missing from `steps`.
    pub fn can_remove_step(&self, step_index: usize) -> bool {
        self.steps.get(step_index).is_some_and(|group| {
            !group.is_empty() && group.iter().all(|&id| self.node_step_count(id) > 1)
        })
    }

    /// Return the user-assigned custom display name for `step_index`, or `""` if none.
    pub fn step_custom_name(&self, step_index: usize) -> &str {
        self.step_names
            .get(step_index)
            .map(|s| s.trim())
            .unwrap_or("")
    }

    /// Return the speaker note for `step_index`, or `""` if none.
    pub fn step_note(&self, step_index: usize) -> &str {
        self.step_notes
            .get(step_index)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Whether `step_index` currently has non-empty speaker notes.
    pub fn has_step_note(&self, step_index: usize) -> bool {
        !self.step_note(step_index).trim().is_empty()
    }

    /// Count how many steps currently carry non-empty speaker notes.
    pub fn noted_step_count(&self) -> usize {
        self.steps
            .iter()
            .enumerate()
            .filter(|(idx, _)| self.has_step_note(*idx))
            .count()
    }

    /// Whether any step on this board carries non-empty speaker notes.
    pub fn has_any_notes(&self) -> bool {
        self.noted_step_count() > 0
    }

    /// Return the half-open step index range `[start, end)` owned by `chapters[chapter_index]`.
    pub fn chapter_step_range(&self, chapter_index: usize) -> Option<(usize, usize)> {
        let ch = self.chapters.get(chapter_index)?;
        let start = ch.start_step.min(self.steps.len());
        let end = self
            .chapters
            .get(chapter_index + 1)
            .map(|next| next.start_step.min(self.steps.len()))
            .unwrap_or(self.steps.len())
            .max(start);
        Some((start, end))
    }

    /// Return the index into `self.chapters` that owns `step_index`, if any.
    pub fn chapter_index_for_step(&self, step_index: usize) -> Option<usize> {
        if step_index >= self.steps.len() {
            return None;
        }
        // The last chapter with `start_step <= step_index` owns `step_index`.
        self.chapters
            .iter()
            .enumerate()
            .rev()
            .find(|(_, ch)| ch.start_step <= step_index)
            .map(|(idx, _)| idx)
    }

    /// Whether this board contains at least one non-empty chapter (owns >= 1 step).
    pub fn has_effective_chapters(&self) -> bool {
        if self.chapters.is_empty() || self.steps.is_empty() {
            return false;
        }
        (0..self.chapters.len()).any(|i| {
            self.chapter_step_range(i)
                .is_some_and(|(start, end)| start < end)
        })
    }

    /// Whether the play-mode top chapter progress bar should be rendered.
    ///
    /// Strictly requires both `show_progress == true` and at least one non-empty chapter
    /// (zero implicit guessing).
    pub fn has_visible_progress(&self) -> bool {
        self.show_progress && self.has_effective_chapters()
    }

    /// Build all effective (non-empty) chapter segments evaluated at `current_step`,
    /// independent of `show_progress` (used by HTML export & playback HUD).
    pub fn effective_progress_segments(&self, current_step: usize) -> PlaybackProgressSnapshot {
        let mut segments = Vec::new();
        let mut active_index = None;
        let mut active_title = None;

        for (i, ch) in self.chapters.iter().enumerate() {
            let Some((start, end)) = self.chapter_step_range(i) else {
                continue;
            };
            if start >= end {
                continue;
            }
            let step_count = end - start;
            let (is_done, is_active, fill) = if current_step >= end {
                (true, false, 1.0)
            } else if current_step >= start {
                let frac = (current_step - start + 1) as f32 / step_count as f32;
                (false, true, frac.clamp(0.0, 1.0))
            } else {
                (false, false, 0.0)
            };

            let clean_title = ch.title.trim().to_string();
            if is_active {
                active_index = Some(segments.len());
                if !clean_title.is_empty() {
                    active_title = Some(clean_title.clone());
                }
            }

            segments.push(ProgressChapterSegment {
                id: ch.id,
                title: clean_title,
                start_step: start,
                end_step: end,
                step_count,
                fill,
                is_active,
                is_done,
            });
        }

        PlaybackProgressSnapshot {
            segments,
            active_title,
            active_index,
        }
    }

    /// Compute the play-mode top chapter progress snapshot at `current_step`.
    ///
    /// Returns `None` when `show_progress` is off or there are no non-empty chapters.
    pub fn playback_progress(&self, current_step: usize) -> Option<PlaybackProgressSnapshot> {
        if !self.show_progress || self.chapters.is_empty() || self.steps.is_empty() {
            return None;
        }
        let snap = self.effective_progress_segments(current_step);
        if snap.segments.is_empty() {
            None
        } else {
            Some(snap)
        }
    }

    /// Verify that the board satisfies all structural invariants.
    pub fn validate(&self) -> Result<(), ValidationError> {
        // 1. Unique node IDs.
        let mut node_ids = HashSet::with_capacity(self.nodes.len());
        for node in &self.nodes {
            if !node_ids.insert(node.id) {
                return Err(ValidationError::DuplicateNodeId(node.id));
            }
        }

        // 2. Unique free-element IDs.
        let mut free_ids = HashSet::with_capacity(self.frees.len());
        for free in &self.frees {
            if !free_ids.insert(free.id) {
                return Err(ValidationError::DuplicateFreeId(free.id));
            }
        }

        // 3. Unique edge IDs, valid endpoints, no self-loops, unique directed pairs.
        let mut edge_ids = HashSet::with_capacity(self.edges.len());
        let mut directed_pairs = HashSet::with_capacity(self.edges.len());
        for edge in &self.edges {
            if !edge_ids.insert(edge.id) {
                return Err(ValidationError::DuplicateEdgeId(edge.id));
            }
            if edge.from == edge.to {
                return Err(ValidationError::EdgeSelfLoop {
                    edge_id: edge.id,
                    node_id: edge.from,
                });
            }
            if !node_ids.contains(&edge.from) {
                return Err(ValidationError::EdgeUnknownNode {
                    edge_id: edge.id,
                    node_id: edge.from,
                });
            }
            if !node_ids.contains(&edge.to) {
                return Err(ValidationError::EdgeUnknownNode {
                    edge_id: edge.id,
                    node_id: edge.to,
                });
            }
            if !directed_pairs.insert((edge.from, edge.to)) {
                return Err(ValidationError::DuplicateDirectedEdge {
                    from: edge.from,
                    to: edge.to,
                });
            }
        }

        // 4. `steps` covers all `nodes` with no empty steps and no duplicate IDs within the same
        //    step; a node may appear across multiple steps to revisit/refocus an already-revealed card.
        let mut seen_in_steps = HashSet::with_capacity(self.nodes.len());
        for (step_index, group) in self.steps.iter().enumerate() {
            if group.is_empty() {
                return Err(ValidationError::EmptyStep { step_index });
            }
            let mut seen_in_group = HashSet::with_capacity(group.len());
            for &node_id in group {
                if !node_ids.contains(&node_id) {
                    return Err(ValidationError::UnknownNodeInStep {
                        step_index,
                        node_id,
                    });
                }
                if !seen_in_group.insert(node_id) {
                    return Err(ValidationError::DuplicateNodeInSteps(node_id));
                }
                seen_in_steps.insert(node_id);
            }
        }
        for node in &self.nodes {
            if !seen_in_steps.contains(&node.id) {
                return Err(ValidationError::NodeMissingFromSteps(node.id));
            }
        }

        // 5. `chapters` have unique IDs, in-bounds `start_step`, and non-decreasing order.
        let mut chapter_ids = HashSet::with_capacity(self.chapters.len());
        let mut prev_start = 0usize;
        for (chapter_index, ch) in self.chapters.iter().enumerate() {
            if !chapter_ids.insert(ch.id) {
                return Err(ValidationError::DuplicateChapterId(ch.id));
            }
            if ch.start_step > self.steps.len() {
                return Err(ValidationError::ChapterStartOutOfBounds {
                    chapter_index,
                    start_step: ch.start_step,
                    step_count: self.steps.len(),
                });
            }
            if chapter_index > 0 && ch.start_step < prev_start {
                return Err(ValidationError::ChaptersNotOrdered { chapter_index });
            }
            prev_start = ch.start_step;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_text_node(id: NodeId, title: &str, items: Vec<&str>) -> Node {
        let mut md = String::from("> 大脑\n");
        for line in title.split('\n') {
            md.push_str("# ");
            md.push_str(line);
            md.push('\n');
        }
        for (i, item) in items.iter().enumerate() {
            md.push_str(&format!("{}. {item}\n", i + 1));
        }
        Node {
            id,
            x: 100.0,
            y: 200.0,
            w: 400.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Text {
                size: TextSize::M,
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                markdown: md.trim_end().to_string(),
            },
        }
    }

    #[test]
    fn empty_board_is_valid_and_roundtrips() {
        let board = Board::empty(TemplateId::Beige);
        assert_eq!(board.version, BOARD_VERSION);
        assert!(board.signature.visible);
        assert_eq!(board.signature.position, None);
        assert!(board.validate().is_ok());

        let json = board.to_json_pretty().unwrap();
        let parsed = Board::from_json_str(&json).unwrap();
        assert_eq!(board, parsed);
    }

    #[test]
    fn full_board_json_roundtrip_and_queries() {
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let e1 = EdgeId::from_u128(10);
        let f1 = FreeId::from_u128(100);

        let mut board = Board::empty(TemplateId::Beige);
        board.nodes.push(sample_text_node(
            n1,
            "AI Agent\n是怎么工作的？",
            vec!["第一条", "第二条", "第三条"],
        ));
        board.nodes.push(Node {
            id: n2,
            x: 600.0,
            y: 200.0,
            w: 460.0,
            min_h: 200.0,
            rotation: 0.0,
            style: StyleId::default_slot(), // Effective style for code nodes must still resolve to Dark.
            group_id: None,
            content: NodeContent::Code {
                lang: CodeLang::Python,
                code: "line1\nline2\nline3".into(),
                title: "写成代码".into(),
                file: "agent.py".into(),
                line_numbers: true,
            },
        });
        board.frees.push(FreeElement {
            id: f1,
            x: 0.0,
            y: 0.0,
            w: 500.0,
            h: 400.0,
            group_id: None,
            content: FreeContent::Frame {
                title: "拼图".into(),
                style: StyleId::sage(),
            },
        });
        board.edges.push(Edge {
            id: e1,
            from: n1,
            to: n2,
            label: "写成代码".into(),
            from_side: Side::Right,
            to_side: Side::Left,
        });
        board.steps = vec![vec![n1, n2]];

        assert!(board.validate().is_ok());
        assert_eq!(board.rank(n1), Some(0));
        assert_eq!(board.rank(n2), Some(0));

        let node1 = board.node(n1).unwrap();
        assert_eq!(node1.display_name(), "AI Agent");

        let node2 = board.node(n2).unwrap();
        assert_eq!(node2.effective_style(), StyleId::DARK_ID);
        assert_eq!(node2.display_name(), "agent.py");

        let json = board.to_json_pretty().unwrap();
        let parsed = Board::from_json_str(&json).unwrap();
        assert_eq!(board, parsed);
    }

    #[test]
    fn rejects_newer_board_version_before_full_parse() {
        let future_json = r#"{
            "version": 99,
            "template": "brand_new_template_from_future",
            "nodes": []
        }"#;
        let err = Board::from_json_str(future_json).unwrap_err();
        assert!(matches!(
            err,
            LoadError::UnsupportedVersion {
                found: 99,
                supported: BOARD_VERSION
            }
        ));
    }

    #[test]
    fn ignores_unknown_fields_in_same_version() {
        let json = r#"{
            "version": 1,
            "template": "beige",
            "extra_future_hint": 123,
            "nodes": [],
            "frees": [],
            "edges": [],
            "steps": [],
            "signature": { "visible": true, "position": null }
        }"#;
        let board = Board::from_json_str(json).unwrap();
        assert_eq!(board, Board::empty(TemplateId::Beige));
    }

    #[test]
    fn validate_catches_invariant_violations() {
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);

        // Node missing from steps.
        let mut board = Board::empty(TemplateId::Beige);
        board.nodes.push(sample_text_node(n1, "A", vec![]));
        assert_eq!(
            board.validate(),
            Err(ValidationError::NodeMissingFromSteps(n1))
        );

        // Empty step.
        board.steps = vec![vec![], vec![n1]];
        assert_eq!(
            board.validate(),
            Err(ValidationError::EmptyStep { step_index: 0 })
        );

        // Valid opposite-direction edges vs duplicate same-direction edge.
        board.nodes.push(sample_text_node(n2, "B", vec![]));
        board.steps = vec![vec![n1], vec![n2]];
        board.edges.push(Edge {
            id: EdgeId::from_u128(1),
            from: n1,
            to: n2,
            label: String::new(),
            from_side: Side::Auto,
            to_side: Side::Auto,
        });
        // Reverse direction is allowed.
        board.edges.push(Edge {
            id: EdgeId::from_u128(2),
            from: n2,
            to: n1,
            label: String::new(),
            from_side: Side::Auto,
            to_side: Side::Auto,
        });
        assert!(board.validate().is_ok());

        // Duplicate same-direction edge is invalid.
        board.edges.push(Edge {
            id: EdgeId::from_u128(3),
            from: n1,
            to: n2,
            label: String::new(),
            from_side: Side::Auto,
            to_side: Side::Auto,
        });
        assert_eq!(
            board.validate(),
            Err(ValidationError::DuplicateDirectedEdge { from: n1, to: n2 })
        );

        // Revisit steps across different step rows are valid; duplicate inside the same step is not.
        board.edges.pop();
        board.steps = vec![vec![n1], vec![n2], vec![n1]];
        assert!(board.validate().is_ok());
        assert_eq!(board.rank(n1), Some(0));
        assert_eq!(board.node_steps(n1), vec![0, 2]);
        assert!(!board.is_revisit_occurrence(0, n1));
        assert!(board.is_revisit_occurrence(2, n1));
        assert!(board.is_revisit_step(2));
        assert!(board.can_remove_step(2));
        assert!(board.can_remove_step(0));
        assert!(!board.can_remove_step(1));

        board.steps = vec![vec![n1, n1], vec![n2]];
        assert_eq!(
            board.validate(),
            Err(ValidationError::DuplicateNodeInSteps(n1))
        );
    }

    #[test]
    fn chapters_and_progress_snapshot_follow_strict_chapter_rule() {
        let n1 = NodeId::from_u128(1);
        let n2 = NodeId::from_u128(2);
        let n3 = NodeId::from_u128(3);
        let n4 = NodeId::from_u128(4);

        let mut board = Board::empty(TemplateId::Beige);
        for (i, id) in [n1, n2, n3, n4].into_iter().enumerate() {
            board.nodes.push(sample_text_node(id, &format!("Card {i}"), vec![]));
        }
        board.steps = vec![vec![n1], vec![n2], vec![n3], vec![n4]];
        board.step_names = vec!["开场引入".into(), String::new(), "核心机制".into()];
        board.show_progress = true;

        // No chapters yet -> strictly no progress bar even when show_progress == true.
        assert!(!board.has_visible_progress());
        assert_eq!(board.playback_progress(0), None);

        // Add two chapters starting at step 1 and step 3 (step 0 is before chapter 1).
        let ch1 = ChapterId::from_u128(101);
        let ch2 = ChapterId::from_u128(102);
        board.chapters = vec![
            Chapter {
                id: ch1,
                title: "原理".into(),
                start_step: 1,
            },
            Chapter {
                id: ch2,
                title: "总结".into(),
                start_step: 3,
            },
        ];
        assert!(board.validate().is_ok());
        assert!(board.has_visible_progress());

        // Step 0 is before Chapter 1 -> no active title, both segments 0%.
        let s0 = board.playback_progress(0).unwrap();
        assert_eq!(s0.segments.len(), 2);
        assert_eq!(s0.active_title, None);
        assert_eq!(s0.segments[0].fill, 0.0);
        assert_eq!(s0.segments[1].fill, 0.0);

        // Step 1 -> first of 2 steps in Chapter 1 (50%).
        let s1 = board.playback_progress(1).unwrap();
        assert_eq!(s1.active_title.as_deref(), Some("原理"));
        assert_eq!(s1.active_index, Some(0));
        assert!((s1.segments[0].fill - 0.5).abs() < 1e-5);
        assert!(s1.segments[0].is_active);
        assert!(!s1.segments[1].is_active);

        // Step 3 -> Chapter 1 done (100%), Chapter 2 active (100%).
        let s3 = board.playback_progress(3).unwrap();
        assert_eq!(s3.active_title.as_deref(), Some("总结"));
        assert_eq!(s3.active_index, Some(1));
        assert!(s3.segments[0].is_done);
        assert_eq!(s3.segments[0].fill, 1.0);
        assert!(s3.segments[1].is_active);
        assert_eq!(s3.segments[1].fill, 1.0);

        // JSON round-trip preserves step_names, chapters, show_progress.
        let json = board.to_json_pretty().unwrap();
        let parsed = Board::from_json_str(&json).unwrap();
        assert_eq!(board, parsed);
    }

    #[test]
    fn card_surface_align_and_image_frame_are_backward_compatible_in_json() {
        // Legacy board JSON without `surface`, `align`, or `frame` must deserialize cleanly to defaults.
        let legacy_json = r##"{
          "version": 1,
          "template": "beige",
          "nodes": [
            {
              "id": "00000000-0000-0000-0000-000000000001",
              "x": 0, "y": 0, "w": 400,
              "kind": "text", "size": "m", "markdown": "# Legacy"
            },
            {
              "id": "00000000-0000-0000-0000-000000000002",
              "x": 500, "y": 0, "w": 420,
              "kind": "image", "markdown": "# Shot"
            }
          ],
          "edges": [],
          "steps": [
            ["00000000-0000-0000-0000-000000000001"],
            ["00000000-0000-0000-0000-000000000002"]
          ]
        }"##;
        let mut board = Board::from_json_str(legacy_json).expect("legacy json loads");
        assert!(matches!(
            board.nodes[0].content,
            NodeContent::Text {
                surface: CardSurface::Solid,
                align: TextAlign::Left,
                ..
            }
        ));
        assert!(matches!(
            board.nodes[1].content,
            NodeContent::Image {
                frame: ImageFrame::None,
                ..
            }
        ));

        // Default values are omitted on serialization.
        let default_json = board.to_json_pretty().unwrap();
        assert!(!default_json.contains("\"surface\""));
        assert!(!default_json.contains("\"align\""));
        assert!(!default_json.contains("\"frame\""));

        // Non-default values round-trip cleanly.
        if let NodeContent::Text { surface, align, .. } = &mut board.nodes[0].content {
            *surface = CardSurface::Callout;
            *align = TextAlign::Center;
        }
        if let NodeContent::Image { frame, .. } = &mut board.nodes[1].content {
            *frame = ImageFrame::Polaroid;
        }
        let custom_json = board.to_json_pretty().unwrap();
        assert!(custom_json.contains("\"surface\": \"callout\""));
        assert!(custom_json.contains("\"align\": \"center\""));
        assert!(custom_json.contains("\"frame\": \"polaroid\""));
        let decoded = Board::from_json_str(&custom_json).unwrap();
        assert_eq!(decoded, board);
    }

    #[test]
    fn stat_bar_and_stamp_cards_roundtrip_and_display_names() {
        let mut board = Board::empty(TemplateId::Beige);
        let id_stat = NodeId::from_u128(101);
        let id_bar = NodeId::from_u128(102);
        let id_stamp = NodeId::from_u128(103);
        board.nodes = vec![
            Node {
                id: id_stat,
                x: 0.0,
                y: 0.0,
                w: 260.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Stat {
                    label: "渲染帧率".into(),
                    value: "120 FPS".into(),
                    note: "原生 Metal".into(),
                },
            },
            Node {
                id: id_bar,
                x: 320.0,
                y: 0.0,
                w: 380.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::soft(),
                group_id: None,
                content: NodeContent::Bar {
                    title: "启动耗时对比".into(),
                    items: vec![
                        BarItem {
                            label: "Telluma".into(),
                            value: 180.0,
                            display: "180 ms".into(),
                        },
                        BarItem {
                            label: "Electron".into(),
                            value: 1400.0,
                            display: "1.4 s".into(),
                        },
                    ],
                },
            },
            Node {
                id: id_stamp,
                x: 760.0,
                y: 0.0,
                w: 160.0,
                min_h: 0.0,
                rotation: -4.0,
                style: StyleId::accent(),
                group_id: None,
                content: NodeContent::Stamp {
                    text: "已验证".into(),
                },
            },
        ];
        board.steps = vec![vec![id_stat], vec![id_bar], vec![id_stamp]];
        assert!(board.validate().is_ok());
        assert_eq!(board.nodes[0].display_name(), "120 FPS · 渲染帧率");
        assert_eq!(board.nodes[1].display_name(), "启动耗时对比");
        assert_eq!(board.nodes[2].display_name(), "已验证");

        let json = board.to_json_pretty().unwrap();
        assert!(json.contains("\"kind\": \"stat\""));
        assert!(json.contains("\"kind\": \"bar\""));
        assert!(json.contains("\"kind\": \"stamp\""));
        let decoded = Board::from_json_str(&json).unwrap();
        assert_eq!(decoded, board);
    }

    #[test]
    fn video_card_json_defaults_roundtrip_and_backward_compatibility() {
        // Minimal JSON with only `kind: "video"` deserializes cleanly to spec defaults.
        let minimal_json = r##"{
          "version": 1,
          "template": "beige",
          "nodes": [
            {
              "id": "00000000-0000-0000-0000-000000000010",
              "x": 100, "y": 200, "w": 560,
              "kind": "video"
            }
          ],
          "edges": [],
          "steps": [["00000000-0000-0000-0000-000000000010"]]
        }"##;
        let mut board = Board::from_json_str(minimal_json).expect("minimal video json loads");
        assert!(matches!(
            board.nodes[0].content,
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
                ref markdown,
            } if markdown.is_empty()
        ));
        assert_eq!(board.nodes[0].display_name(), "");

        // Default fields (`poster`, `duration_ms`, `frame`, `playback`, `speed`, `trim_*`, `muted`) are omitted on serialization.
        let default_json = board.to_json_pretty().unwrap();
        assert!(default_json.contains("\"kind\": \"video\""));
        assert!(!default_json.contains("\"poster\""));
        assert!(!default_json.contains("\"duration_ms\""));
        assert!(!default_json.contains("\"frame\""));
        assert!(!default_json.contains("\"playback\""));
        assert!(!default_json.contains("\"speed\""));
        assert!(!default_json.contains("\"trim_start_ms\""));
        assert!(!default_json.contains("\"trim_end_ms\""));
        assert!(!default_json.contains("\"muted\""));

        // Non-default values round-trip cleanly and derive display_name from markdown.
        board.nodes[0].content = NodeContent::Video {
            asset: Some("assets/abc123.mp4".into()),
            poster: Some("assets/def456.png".into()),
            duration_ms: 6000,
            frame: VideoFrame::Window,
            playback: VideoPlayback::Loop,
            speed: VideoSpeed::X1_5,
            trim_start_ms: 1200,
            trim_end_ms: 4800,
            muted: false,
            markdown: "# Attention 动画演示\n自动播放说明".into(),
        };
        assert_eq!(board.nodes[0].display_name(), "Attention 动画演示");

        let custom_json = board.to_json_pretty().unwrap();
        assert!(custom_json.contains("\"asset\": \"assets/abc123.mp4\""));
        assert!(custom_json.contains("\"poster\": \"assets/def456.png\""));
        assert!(custom_json.contains("\"duration_ms\": 6000"));
        assert!(custom_json.contains("\"frame\": \"window\""));
        assert!(custom_json.contains("\"playback\": \"loop\""));
        assert!(custom_json.contains("\"speed\": \"1.5x\""));
        assert!(custom_json.contains("\"trim_start_ms\": 1200"));
        assert!(custom_json.contains("\"trim_end_ms\": 4800"));
        assert!(custom_json.contains("\"muted\": false"));

        let decoded = Board::from_json_str(&custom_json).unwrap();
        assert_eq!(decoded, board);
    }
}
