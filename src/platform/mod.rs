//! OS-native platform abstraction layer.
//!
//! Isolates macOS CoreText / CoreGraphics / AppKit integrations behind clean Rust types
//! so future platforms (e.g. Windows) can drop in a sibling implementation without touching UI code.

use std::ops::Range;
use std::sync::Arc;

use gpui::{Hsla, RenderImage, Window};

use crate::engine::{Rect, is_safe_link_url};

#[cfg(target_os = "macos")]
mod mac;

/// Styled span within a rasterized text block (UTF-8 byte range).
#[derive(Debug, Clone, PartialEq)]
pub struct TextSpanStyle {
    pub byte_range: Range<usize>,
    /// Optional foreground RGBA override (`0.0..=1.0`).
    pub color: Option<[f32; 4]>,
    /// Optional inline background fill RGBA (`0.0..=1.0`, used for `` `code` ``, `==mark==`, and bare-link pills).
    pub background: Option<[f32; 4]>,
    /// Optional inline rounded-badge border RGBA (`0.0..=1.0`); when set, paints a sleek pill badge
    /// fitted strictly to the span's own bounds (used for shortened bare-URL chips).
    pub border: Option<[f32; 4]>,
    /// Optional font-size multiplier relative to the block's base `font_size` (e.g. `0.90` for pills, `0.76` for `↗`).
    pub font_scale: Option<f32>,
    /// Render this span with Semibold weight.
    pub bold: bool,
    /// Render this span in italic slant (`*italic*`).
    pub italic: bool,
    /// Render a horizontal strikethrough line across this span (`~~strike~~`).
    pub strikethrough: bool,
    /// Render a subtle underline beneath this span (explicit Markdown links).
    pub underline: bool,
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

/// Horizontal alignment mode for [`DrawOp::Text`] within its layout box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawTextAlign {
    /// Align each line flush to `x`.
    Left,
    /// Center each line horizontally inside `[x, x + box_width]`.
    Center(f32),
    /// Right-align each line horizontally inside `[x, x + box_width]`.
    Right(f32),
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
    /// Filled and/or dashed-stroked rounded rectangle (e.g. grouping frames in snapshots).
    DashedRoundedRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<[f32; 4]>,
        stroke: ([f32; 4], f32),
        dash: [f32; 2],
    },
    /// Stroked ellipse outline (e.g. foreground ellipse annotations in snapshots).
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stroke_color: [f32; 4],
        stroke_width: f32,
    },
    /// Horizontal divider line.
    HLine {
        x1: f32,
        x2: f32,
        y: f32,
        color: [f32; 4],
        width: f32,
    },
    /// Anti-aliased stroked polyline with rounded caps and joins.
    Polyline {
        points: Vec<(f32, f32)>,
        color: [f32; 4],
        width: f32,
    },
    /// Anti-aliased filled polygon (e.g. notched edge arrowheads).
    Polygon {
        points: Vec<(f32, f32)>,
        fill: [f32; 4],
    },
    /// Embedded straight-alpha BGRA8 image drawn with aspect-fit and rounded-corner clipping
    /// (used when baking rotated image cards into a unified Retina texture).
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        image: Arc<RenderImage>,
    },
    /// Raw encoded image bytes (PNG/JPEG/WebP/GIF/BMP) decoded natively via OS ImageIO and drawn
    /// with aspect-fit + rounded-corner clipping (used by offscreen board snapshot rendering).
    EncodedImage {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        bytes: Arc<[u8]>,
    },
    /// Nested local-coordinate surface transformed cleanly into place with optional soft Gaussian
    /// drop shadow `(rgba, dy_down, blur, corner_radius)` — lets offscreen board snapshots render
    /// exact `CardPlan` draw ops at arbitrary zoom & rotation with zero coordinate drift.
    SubSurface {
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        scale: f32,
        rotation_deg: f32,
        shadow: Option<([f32; 4], f32, f32, f32)>,
        ops: Vec<DrawOp>,
    },
    /// Styled text block laid out by the native text engine (exact same metrics as [`measure_text_block`]).
    Text {
        x: f32,
        y: f32,
        /// `Some(w)` wraps to `w`; `None` renders as a single unwrapped line.
        max_width: Option<f32>,
        /// Optional horizontal clip box width starting at `x` (prevents long code lines overflowing).
        clip_width: Option<f32>,
        /// Horizontal alignment inside `[x, x + box_width]`.
        align: DrawTextAlign,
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
        let w = spec
            .max_width
            .unwrap_or(spec.font_size * spec.text.chars().count() as f32 * 0.6);
        (w.max(1.0), h)
    }
}

/// Measure world-space `(width, height)` AND local bounding [`Rect`]s for queried UTF-8 byte ranges
/// (e.g. clickable Markdown links, split cleanly across wrapped lines and aligned with `align`).
pub fn measure_text_block_with_span_rects(
    spec: &TextRasterSpec<'_>,
    query_ranges: &[Range<usize>],
    align: DrawTextAlign,
) -> (f32, f32, Vec<(usize, Rect)>) {
    #[cfg(target_os = "macos")]
    {
        mac::measure_text_block_with_span_rects(spec, query_ranges, align)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (query_ranges, align);
        let (w, h) = measure_text_block(spec);
        (w, h, Vec::new())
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

/// Bake a list of [`DrawOp`]s directly into a Retina PNG byte buffer (`world_w*scale × world_h*scale`).
pub fn rasterize_surface_png(
    world_w: f32,
    world_h: f32,
    scale: f32,
    ops: &[DrawOp],
) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        mac::rasterize_surface_png(world_w, world_h, scale, ops)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (world_w, world_h, scale, ops);
        None
    }
}

/// Compute the largest exact integer-pixel `16:9` rectangle centered inside a screen's usable area.
///
/// Floors to an integer multiple of `16 × 9` logical pixels so window recording tools (OBS, Screen
/// Studio) capture a mathematically exact `16:9` frame with zero 1px rounding artifacts.
pub fn compute_max_16_9_rect(
    visible_x: f64,
    visible_y: f64,
    visible_w: f64,
    visible_h: f64,
) -> (f64, f64, f64, f64) {
    let k = (visible_w / 16.0)
        .floor()
        .min((visible_h / 9.0).floor())
        .max(1.0);
    let w = 16.0 * k;
    let h = 9.0 * k;
    let x = (visible_x + (visible_w - w) * 0.5).round();
    let y = (visible_y + (visible_h - h) * 0.5).round();
    (x, y, w, h)
}

/// Detect the operating system's preferred UI language (`NSLocale.preferredLanguages` on macOS,
/// POSIX locale env vars on other platforms).
pub fn system_language() -> crate::i18n::Lang {
    #[cfg(target_os = "macos")]
    {
        mac::system_language()
    }
    #[cfg(not(target_os = "macos"))]
    {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(var)
                && !val.trim().is_empty()
            {
                return crate::i18n::Lang::parse_locale_tag(&val);
            }
        }
        crate::i18n::Lang::En
    }
}

/// Read the operating system's current accent color (`NSColor.controlAccentColor` on macOS).
/// Returns `None` when unavailable so callers fall back cleanly to `#007AFF`.
pub fn system_accent_color() -> Option<Hsla> {
    #[cfg(target_os = "macos")]
    {
        mac::system_accent_color()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Register a process-lifetime listener invoked whenever the OS accent color changes
/// (`NSSystemColorsDidChangeNotification` on macOS).
pub fn install_system_accent_observer(on_change: impl Fn() + Send + Sync + 'static) {
    #[cfg(target_os = "macos")]
    {
        mac::install_system_accent_observer(on_change);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_change;
    }
}

/// Resize and center `window` on its current screen so its **content area** (excluding any window
/// chrome) is the largest exact `16:9` frame fitting inside the usable display area (`⌥⌘R`).
///
/// Returns `Some((content_w, content_h))` on success, or `None` if unsupported or in fullscreen.
pub fn resize_window_to_max_16_9(window: &Window) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        mac::resize_window_to_max_16_9(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

/// Configure native Presenter window attributes:
/// - `stealth`: when `true`, excludes the window from OS screen capture & screen sharing
///   (`NSWindowSharingNone` on macOS) so OBS / QuickTime / Zoom / Tencent Meeting never record it;
/// - `floating`: when `true`, pins the window above normal and fullscreen playback windows
///   (`NSFloatingWindowLevel` + `CanJoinAllSpaces | FullScreenAuxiliary`).
pub fn configure_presenter_window(window: &Window, stealth: bool, floating: bool) {
    #[cfg(target_os = "macos")]
    {
        mac::configure_presenter_window(window, stealth, floating);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, stealth, floating);
    }
}

/// Smoothly resize and reposition the Presenter window on its current display when toggling
/// between Compact (top-center near camera) and Full (centered dual-screen console) modes.
pub fn reframe_presenter_window(
    window: &Window,
    target_w: f64,
    target_h: f64,
    anchor_top_center: bool,
) {
    #[cfg(target_os = "macos")]
    {
        mac::reframe_presenter_window(window, target_w, target_h, anchor_top_center);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, target_w, target_h, anchor_top_center);
    }
}

/// Render Telluma's `dim × dim` square brand app icon as PNG bytes.
pub fn render_app_icon_png(dim: usize) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        mac::render_telluma_app_icon_png(dim)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = dim;
        None
    }
}

/// Set the OS Dock / taskbar application icon to Telluma's brand emblem at runtime.
pub fn install_app_icon() {
    #[cfg(target_os = "macos")]
    {
        mac::install_app_icon();
    }
}

/// Temporarily hide the OS mouse cursor until the pointer moves (`NSCursor.setHiddenUntilMouseMoves`).
pub fn hide_cursor_until_mouse_moves() {
    #[cfg(target_os = "macos")]
    {
        mac::hide_cursor_until_mouse_moves();
    }
}

/// Balance-guarded hide/unhide of the OS mouse cursor for "播放时始终隐藏鼠标".
pub fn set_cursor_always_hidden(hidden: bool) {
    #[cfg(target_os = "macos")]
    {
        mac::set_cursor_always_hidden(hidden);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = hidden;
    }
}

/// 在系统默认浏览器中打开指定本地 HTML 文件（跨平台封装）。
pub fn open_file_in_browser(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// 在系统默认浏览器中打开经过安全协议校验的外链（仅允许 `http://`、`https://`、`mailto:`）。
pub fn open_url(url: &str) {
    if !is_safe_link_url(url) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_max_16_9_rect_fits_and_centers_exact_ratio_across_display_shapes() {
        // 16:10 MacBook Pro usable area (1512x944) -> width-limited exact 16:9 (1504x846).
        let (x, y, w, h) = compute_max_16_9_rect(0.0, 40.0, 1512.0, 944.0);
        assert_eq!((w as u32, h as u32), (1504, 846));
        assert_eq!(w as u32 * 9, h as u32 * 16);
        assert_eq!(x, 4.0);
        assert_eq!(y, 89.0);

        // Ultrawide 3440x1415 -> height-limited exact 16:9 (2512x1413).
        let (ux, uy, uw, uh) = compute_max_16_9_rect(0.0, 25.0, 3440.0, 1415.0);
        assert_eq!((uw as u32, uh as u32), (2512, 1413));
        assert_eq!(uw as u32 * 9, uh as u32 * 16);
        assert!(ux > 0.0 && uy >= 25.0);

        // Portrait 1080x1895 -> width-limited exact 16:9 (1072x603).
        let (_, _, pw, ph) = compute_max_16_9_rect(0.0, 0.0, 1080.0, 1895.0);
        assert_eq!((pw as u32, ph as u32), (1072, 603));
        assert_eq!(pw as u32 * 9, ph as u32 * 16);
    }
}
