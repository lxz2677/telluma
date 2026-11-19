//! OS-native platform abstraction layer.
//!
//! Isolates macOS CoreText / CoreGraphics / AppKit integrations behind clean Rust types
//! so future platforms (e.g. Windows) can drop in a sibling implementation without touching UI code.

use std::ops::Range;
use std::sync::Arc;

use gpui::RenderImage;

#[cfg(target_os = "macos")]
mod mac;

/// Styled span within a rasterized text block (UTF-8 byte range).
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpanStyle {
    pub byte_range: Range<usize>,
    /// Optional foreground RGBA override (`0.0..=1.0`).
    pub color: Option<[f32; 4]>,
    /// Optional inline background pill RGBA (`0.0..=1.0`, used for inline `` `code` ``).
    pub background: Option<[f32; 4]>,
    /// Render this span with Semibold weight.
    pub bold: bool,
}

/// Parameters for measuring or baking a world-space (`s = 1.0`) styled text block.
pub struct TextRasterSpec<'a> {
    pub text: &'a str,
    /// `true` for monospace (`Menlo`), `false` for system UI sans-serif.
    pub mono: bool,
    /// World font size in points (`s = 1.0`).
    pub font_size: f32,
    /// CSS-style weight (`400.0` Regular, `500.0` Medium, `600.0` Semibold, `700.0` Bold).
    pub font_weight: f32,
    /// World line height in points (`font_size * line_height_ratio`).
    pub line_height: f32,
    /// Base foreground RGBA (`0.0..=1.0`).
    pub color: [f32; 4],
    /// `Some(w)` wraps to world width `w`; `None` lays out as a single unwrapped line.
    pub max_width: Option<f32>,
    /// Optional inline styling spans (syntax highlights, bold, inline code).
    pub spans: &'a [TextSpanStyle],
    /// Pixel density multiplier (e.g. `2.0` for Retina, `4.0` for deep zoom).
    pub scale: f32,
}

/// GPU-ready Retina text texture with its world-space logical dimensions (`s = 1.0`).
#[derive(Clone)]
pub struct RasterizedText {
    pub world_w: f32,
    pub world_h: f32,
    pub image: Arc<RenderImage>,
}

/// Declarative 2D drawing primitive (top-left origin, y-down world coordinates) for baking
/// unified Retina card surfaces once at world scale `1.0`.
#[derive(Debug, Clone)]
pub enum DrawOp {
    /// Filled and/or stroked rounded rectangle.
    RoundedRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<[f32; 4]>,
        stroke: Option<([f32; 4], f32)>,
    },
    /// Horizontal divider line.
    HLine {
        x1: f32,
        x2: f32,
        y: f32,
        color: [f32; 4],
        width: f32,
    },
    /// Styled text block laid out by the native text engine (exact same metrics as [`measure_text_block`]).
    Text {
        x: f32,
        y: f32,
        /// `Some(w)` wraps to `w`; `None` renders as a single unwrapped line.
        max_width: Option<f32>,
        /// Optional horizontal clip box width starting at `x` (prevents long code lines overflowing).
        clip_width: Option<f32>,
        /// If `Some(right_x)`, right-align single-line text so its right edge lands at `right_x`.
        align_right_to: Option<f32>,
        text: String,
        mono: bool,
        font_size: f32,
        font_weight: f32,
        line_height: f32,
        color: [f32; 4],
        spans: Vec<TextSpanStyle>,
    },
}

/// GPU-ready Retina card surface baked in world coordinates (`s = 1.0`).
#[derive(Clone)]
pub struct BakedSurface {
    /// Extra transparent margin around the unrotated card rect (non-zero when `rotation != 0`).
    pub pad_x: f32,
    pub pad_y: f32,
    /// Total logical world size of the texture (`world_w + 2*pad_x`, `world_h + 2*pad_y`).
    pub tex_w: f32,
    pub tex_h: f32,
    pub image: Arc<RenderImage>,
}

/// Measure exact world-space `(width, height)` of a styled text block using the native text engine.
pub fn measure_text_block(spec: &TextRasterSpec<'_>) -> (f32, f32) {
    #[cfg(target_os = "macos")]
    {
        mac::measure_text_block(spec)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let h = spec.line_height.max(spec.font_size).ceil().max(1.0);
        let w = spec.max_width.unwrap_or(spec.font_size * spec.text.chars().count() as f32 * 0.6);
        (w.max(1.0), h)
    }
}

/// Rasterize a standalone styled text block into a GPU-ready straight-alpha BGRA [`RenderImage`].
pub fn rasterize_text_block(spec: &TextRasterSpec<'_>) -> Option<RasterizedText> {
    #[cfg(target_os = "macos")]
    {
        mac::rasterize_text_block(spec)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = spec;
        None
    }
}

/// Bake a list of [`DrawOp`]s into a single GPU-ready straight-alpha BGRA [`BakedSurface`].
///
/// Supports arbitrary `rotation_deg` around the card's center (positive = clockwise on screen),
/// automatically padding the texture bounds so rotated corners never clip.
pub fn rasterize_surface(
    world_w: f32,
    world_h: f32,
    rotation_deg: f32,
    scale: f32,
    ops: &[DrawOp],
) -> Option<BakedSurface> {
    #[cfg(target_os = "macos")]
    {
        mac::rasterize_surface(world_w, world_h, rotation_deg, scale, ops)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (world_w, world_h, rotation_deg, scale, ops);
        None
    }
}
