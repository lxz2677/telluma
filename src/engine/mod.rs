//! Pure-logic board engine (depends only on `model`; no GPUI dependency).

pub mod camera;
pub mod geometry;
pub mod highlight;
pub mod history;
pub mod ops;
pub mod player;

pub use camera::{
    Camera, CameraTransition, CubicBezier, DotGridParams, MAX_ZOOM, MIN_ZOOM, Point2, Rect, Size2,
};
pub use geometry::{
    EDGE_SAMPLES, EdgeGeometry, ResolvedSide, compute_edges, nearest_node_for_free,
    node_rects_from_min_h,
};
pub use highlight::{
    CodeSpan, CodeTokenKind, InlineSpan, InlineStyle, InlineText, highlight_code,
    highlight_code_lines, parse_inline_markup,
};
pub use history::{History, MAX_HISTORY_LEN};
pub use ops::BoardStore;
pub use player::{EdgePlayVisual, EscapeOutcome, NodePlayVisual, PlayerState};
