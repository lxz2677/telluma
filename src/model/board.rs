//! Pure board data model (no GPUI dependency).
//!
//! All coordinates and sizes are in world units (logical pixels at camera scale `s = 1.0`).
//! Actual card heights are derived from text layout measurement at runtime and are not persisted.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::types::{CodeLang, Corner, CropRect, ShapeKind, Side, StyleId, TemplateId, TextSize};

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
    /// Kind-specific node payload.
    #[serde(flatten)]
    pub content: NodeContent,
}

/// Kind-specific payload for a [`Node`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeContent {
    /// Text card; may contain both `body` and `items` simultaneously.
    Text {
        #[serde(default)]
        size: TextSize,
        #[serde(default)]
        tag: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        items: Vec<String>,
        /// Strictly ascending pause-point indices, each `< items.len()`.
        #[serde(default)]
        breaks: Vec<usize>,
    },
    /// Sticky note card.
    Sticky {
        #[serde(default)]
        tag: String,
        #[serde(default)]
        title: String,
    },
    /// Image card.
    Image {
        /// Package-relative image path (e.g. `assets/<hash>.png`), or `None` for a placeholder.
        #[serde(default)]
        asset: Option<String>,
        /// Optional normalized crop rectangle.
        #[serde(default)]
        crop: Option<CropRect>,
        #[serde(default)]
        caption: String,
        #[serde(default)]
        sub: String,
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
        /// Strictly ascending pause-point line indices, each `< line_count`.
        #[serde(default)]
        breaks: Vec<usize>,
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

    /// Pause-point indices for this node (always empty for sticky notes and images).
    pub fn breaks(&self) -> &[usize] {
        match &self.content {
            NodeContent::Text { breaks, .. } | NodeContent::Code { breaks, .. } => breaks,
            NodeContent::Sticky { .. } | NodeContent::Image { .. } => &[],
        }
    }

    /// Number of revealable items inside this node (list items for text cards, lines for code).
    pub fn item_count(&self) -> usize {
        match &self.content {
            NodeContent::Text { items, .. } => items.len(),
            NodeContent::Code { code, .. } => {
                if code.is_empty() {
                    0
                } else {
                    code.split('\n').count()
                }
            }
            NodeContent::Sticky { .. } | NodeContent::Image { .. } => 0,
        }
    }

    /// Extra key presses required to fully reveal this node's internal items.
    pub fn presses(&self) -> usize {
        self.breaks().len()
    }

    /// 1-based reveal group number for `item_index`.
    ///
    /// Formula: `group(i) = 1 + |{ b in breaks : 0 < b <= i }|`.
    pub fn group_of_item(&self, item_index: usize) -> usize {
        1 + self
            .breaks()
            .iter()
            .filter(|&&b| b > 0 && b <= item_index)
            .count()
    }

    /// Derived display label shown in the playback order panel (not persisted).
    ///
    /// Uses the first line of `title` for text/sticky cards, `file` (falling back to `title`)
    /// for code blocks, and the first line of `caption` for images.
    pub fn display_name(&self) -> &str {
        match &self.content {
            NodeContent::Text { title, .. } | NodeContent::Sticky { title, .. } => {
                first_line(title)
            }
            NodeContent::Code { file, title, .. } => {
                let name = first_line(file);
                if name.is_empty() {
                    first_line(title)
                } else {
                    name
                }
            }
            NodeContent::Image { caption, .. } => first_line(caption),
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
    /// Grouping frame with a corner title badge.
    Frame {
        #[serde(default)]
        title: String,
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
    UnsortedOrDuplicateBreaks { node_id: NodeId },
    BreakOutOfBounds {
        node_id: NodeId,
        break_index: usize,
        item_count: usize,
    },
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
            Self::UnsortedOrDuplicateBreaks { node_id } => {
                write!(f, "节点 {node_id} 的停顿点未严格递增或存在重复")
            }
            Self::BreakOutOfBounds {
                node_id,
                break_index,
                item_count,
            } => write!(
                f,
                "节点 {node_id} 的停顿点 {break_index} 超出条目数 {item_count}"
            ),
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

    /// Look up an edge by ID.
    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// Return the 0-based playback step index (`rank`) containing `id`.
    pub fn rank(&self, id: NodeId) -> Option<usize> {
        self.steps.iter().position(|group| group.contains(&id))
    }

    /// Total extra key presses required across all nodes in `step_index`.
    pub fn step_presses(&self, step_index: usize) -> usize {
        let Some(group) = self.steps.get(step_index) else {
            return 0;
        };
        group
            .iter()
            .filter_map(|&id| self.node(id))
            .map(Node::presses)
            .sum()
    }

    /// Verify that the board satisfies all structural invariants.
    pub fn validate(&self) -> Result<(), ValidationError> {
        // 1. Unique node IDs and valid pause-point lists.
        let mut node_ids = HashSet::with_capacity(self.nodes.len());
        for node in &self.nodes {
            if !node_ids.insert(node.id) {
                return Err(ValidationError::DuplicateNodeId(node.id));
            }
            let breaks = node.breaks();
            let item_count = node.item_count();
            for pair in breaks.windows(2) {
                if pair[0] >= pair[1] {
                    return Err(ValidationError::UnsortedOrDuplicateBreaks { node_id: node.id });
                }
            }
            for &b in breaks {
                if b >= item_count {
                    return Err(ValidationError::BreakOutOfBounds {
                        node_id: node.id,
                        break_index: b,
                        item_count,
                    });
                }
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

        // 4. `steps` partitions `nodes` with no empty steps.
        let mut seen_in_steps = HashSet::with_capacity(self.nodes.len());
        for (step_index, group) in self.steps.iter().enumerate() {
            if group.is_empty() {
                return Err(ValidationError::EmptyStep { step_index });
            }
            for &node_id in group {
                if !node_ids.contains(&node_id) {
                    return Err(ValidationError::UnknownNodeInStep {
                        step_index,
                        node_id,
                    });
                }
                if !seen_in_steps.insert(node_id) {
                    return Err(ValidationError::DuplicateNodeInSteps(node_id));
                }
            }
        }
        for node in &self.nodes {
            if !seen_in_steps.contains(&node.id) {
                return Err(ValidationError::NodeMissingFromSteps(node.id));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_text_node(id: NodeId, title: &str, items: Vec<&str>, breaks: Vec<usize>) -> Node {
        Node {
            id,
            x: 100.0,
            y: 200.0,
            w: 400.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            content: NodeContent::Text {
                size: TextSize::M,
                tag: "大脑".into(),
                title: title.into(),
                body: String::new(),
                items: items.into_iter().map(String::from).collect(),
                breaks,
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
            vec![1, 2],
        ));
        board.nodes.push(Node {
            id: n2,
            x: 600.0,
            y: 200.0,
            w: 460.0,
            min_h: 200.0,
            rotation: 0.0,
            style: StyleId::default_slot(), // Effective style for code nodes must still resolve to Dark.
            content: NodeContent::Code {
                lang: CodeLang::Python,
                code: "line1\nline2\nline3".into(),
                title: "写成代码".into(),
                file: "agent.py".into(),
                line_numbers: true,
                breaks: vec![0, 2],
            },
        });
        board.frees.push(FreeElement {
            id: f1,
            x: 0.0,
            y: 0.0,
            w: 500.0,
            h: 400.0,
            content: FreeContent::Frame {
                title: "拼图".into(),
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
        assert_eq!(board.step_presses(0), 4);

        let node1 = board.node(n1).unwrap();
        assert_eq!(node1.display_name(), "AI Agent");
        assert_eq!(node1.group_of_item(0), 1);
        assert_eq!(node1.group_of_item(1), 2);
        assert_eq!(node1.group_of_item(2), 3);

        let node2 = board.node(n2).unwrap();
        assert_eq!(node2.effective_style(), StyleId::DARK_ID);
        assert_eq!(node2.display_name(), "agent.py");
        assert_eq!(node2.item_count(), 3);
        // For breaks = [0, 2], 0 is excluded by `0 < b <= i`, so items 0..=1 are group 1 and item 2 is group 2.
        assert_eq!(node2.group_of_item(0), 1);
        assert_eq!(node2.group_of_item(1), 1);
        assert_eq!(node2.group_of_item(2), 2);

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
        board
            .nodes
            .push(sample_text_node(n1, "A", vec![], vec![]));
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
        board
            .nodes
            .push(sample_text_node(n2, "B", vec![], vec![]));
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

        // Out-of-bounds break index.
        board.edges.pop();
        board.nodes[0] = sample_text_node(n1, "A", vec!["only one"], vec![1]);
        assert_eq!(
            board.validate(),
            Err(ValidationError::BreakOutOfBounds {
                node_id: n1,
                break_index: 1,
                item_count: 1,
            })
        );
    }
}
