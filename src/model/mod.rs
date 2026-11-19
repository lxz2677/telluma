//! Core data models (lowest layer; no business logic or GPUI dependency).

pub mod board;
#[cfg(any(test, debug_assertions))]
pub mod sample;
pub mod types;

pub use board::{
    BOARD_VERSION, Board, CanvasSignature, Edge, EdgeId, FreeContent, FreeElement, FreeId,
    LoadError, Node, NodeContent, NodeId, ValidationError,
};
pub use types::{CodeLang, Corner, CropRect, ShapeKind, Side, StyleId, TemplateId, TextSize};
