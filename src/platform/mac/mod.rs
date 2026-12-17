//! macOS native backend: CoreText/CoreGraphics renderer (`renderer`), AppKit desktop shell (`shell`),
//! and AVFoundation video probing & playback (`video`).

mod renderer;
mod shell;
mod video;

pub use renderer::*;
pub use shell::*;
pub use video::*;
