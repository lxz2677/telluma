//! Visual theme definitions split strictly into two layers:
//! - [`ui`]: fixed neutral App Chrome tokens + macOS system accent color;
//! - [`template`]: per-board canvas template palette, typography, metrics, and motion timings.

mod presets;
pub mod template;
pub mod ui;

use gpui::{Hsla, rgb};

pub use template::{
    CardStyleDef, CodeColors, CodeTheme, FontStack, FrameStyleDef, ImageMetrics, MotionTokens,
    ProgressBarTheme, ResolvedSurfaceStyle, StickyMetrics, Template, TextMetrics,
    TextPresetMetrics,
};
pub use ui::UiTheme;

/// Convert a `0xRRGGBB` hex literal to an opaque [`Hsla`].
pub(crate) fn hex(color: u32) -> Hsla {
    rgb(color).into()
}

/// Convert a `0xRRGGBB` hex literal + opacity (`0.0..=1.0`) to [`Hsla`].
pub(crate) fn hex_alpha(color: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(color)).opacity(alpha)
}
