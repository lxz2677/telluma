//! macOS native backend: CoreText/CoreGraphics renderer (`renderer`), AppKit desktop shell (`shell`),
//! AVFoundation video probing & playback (`video`), and native speech recognition (`speech`).

mod renderer;
mod shell;
mod speech;
mod video;

pub use renderer::*;
pub use shell::*;
pub use speech::*;
pub use video::*;
