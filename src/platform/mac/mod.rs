//! macOS native backend: CoreText/CoreGraphics renderer (`renderer`) + AppKit desktop shell (`shell`).

mod renderer;
mod shell;

pub use renderer::*;
pub use shell::*;
