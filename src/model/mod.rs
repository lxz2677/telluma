//! Core data models (lowest layer; no business logic or GPUI dependency).

pub mod board;
pub mod markdown;
#[cfg(any(test, debug_assertions))]
pub mod sample;
pub mod types;

pub use board::{
    BOARD_VERSION, Board, CanvasSignature, Edge, EdgeId, FreeContent, FreeElement, FreeId,
    LoadError, Node, NodeContent, NodeId, ValidationError,
};
pub use markdown::{
    MarkdownBlock, MarkdownLineKind, classify_markdown_line, markdown_display_name,
    markdown_list_item_count, parse_card_markdown,
};
pub use types::{CodeLang, Corner, CropRect, ShapeKind, Side, StyleId, TemplateId, TextSize};
