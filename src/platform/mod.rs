//! OS-native platform abstraction layer.
//!
//! Architecture:
//! - [`common`]: 100% cross-platform geometry, text-decoration metrics, and pixel/PNG helpers.
//! - [`icon`]: cross-platform Telluma brand icon vector recipe rendered via [`rasterize_surface_png`].
//! - `mac/` (and future `win/`): strictly OS-native rendering (`renderer`), desktop shell (`shell`),
//!   and native video probing/playback (`video`).
//!
//! Every other module (`model/`, `engine/`, `ui/`, `mcp/`) calls only this facade and contains
//! zero `#[cfg(target_os)]` platform branches.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use gpui::{Hsla, RenderImage, Window};

use crate::engine::{Rect, is_safe_link_url};

mod common;
mod icon;
#[cfg(target_os = "macos")]
mod mac;

pub use common::{
    compute_max_9_16_rect, compute_max_16_9_rect, compute_max_aspect_rect, decode_raster_image,
};
pub use icon::render_app_icon_png;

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
    /// `true` for monospace (`Menlo` on macOS, `Cascadia Mono`/`Consolas` on Windows), `false` for UI sans-serif.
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
    /// Raw encoded image bytes (PNG/JPEG/WebP/GIF/BMP) decoded via `image` and drawn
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

/// Whether the active platform provides real native text layout metrics (`CoreText` on macOS,
/// future `DirectWrite` on Windows). Callers such as MCP layout fall back to heuristic estimation
/// only when this returns `false`.
pub const fn has_native_text_metrics() -> bool {
    cfg!(target_os = "macos")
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
///
/// Cross-platform wrapper built directly on [`rasterize_surface`] + [`common::bgra_render_image_to_png`].
pub fn rasterize_surface_png(
    world_w: f32,
    world_h: f32,
    scale: f32,
    ops: &[DrawOp],
) -> Option<Vec<u8>> {
    let baked = rasterize_surface(world_w, world_h, 0.0, scale, ops)?;
    common::bgra_render_image_to_png(&baked.image)
}

/// Metadata and 95% end-frame poster PNG extracted from a local video file.
#[derive(Debug, Clone)]
pub struct ProbedVideo {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    pub poster_png: Vec<u8>,
}

/// Probe a local video file (`.mp4`, `.mov`, `.m4v`) for display dimensions, duration, and a
/// 95% end-frame PNG poster using the OS native media engine (`AVFoundation` on macOS).
pub fn probe_video_file(path: &Path) -> Result<ProbedVideo, String> {
    #[cfg(target_os = "macos")]
    {
        mac::probe_video_file(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err("当前平台暂不支持原生视频解析".into())
    }
}

/// Extract a single sRGB PNG poster frame at `time_ms` from a local video file.
pub fn extract_video_frame_png(path: &Path, time_ms: u32) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "macos")]
    {
        mac::extract_video_frame_png(path, time_ms)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, time_ms);
        Err("当前平台暂不支持原生视频帧提取".into())
    }
}

/// Cross-platform facade for real-time hardware-decoded video playback into GPUI [`RenderImage`]s.
pub struct VideoPlayer {
    #[cfg(target_os = "macos")]
    inner: mac::MacVideoPlayer,
    #[cfg(not(target_os = "macos"))]
    looped: bool,
    #[cfg(not(target_os = "macos"))]
    muted: bool,
    #[cfg(not(target_os = "macos"))]
    paused: bool,
}

impl VideoPlayer {
    /// Construct a video player directly from a cached local MP4/MOV/M4V file on disk.
    ///
    /// Does NOT delete `path` on [`Drop`] (callers own the cached temp file's lifetime).
    pub fn from_file(path: &Path, looped: bool, muted: bool) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            Ok(Self {
                inner: mac::MacVideoPlayer::from_file(path, looped, muted)?,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (path, looped, muted);
            Err("当前平台暂不支持原生视频播放".into())
        }
    }

    /// Construct a video player from embedded MP4/MOV/M4V bytes.
    pub fn from_bytes(bytes: &[u8], ext: &str, looped: bool, muted: bool) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            Ok(Self {
                inner: mac::MacVideoPlayer::from_bytes(bytes, ext, looped, muted)?,
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (bytes, ext, looped, muted);
            Err("当前平台暂不支持原生视频播放".into())
        }
    }

    /// Decode frame 0 into a GPUI [`RenderImage`] (sRGB, capped to 1920px wide) so play-mode
    /// step reveals display frame 0 during the fade-in lead-in instead of flashing the end poster.
    pub fn first_frame(&self) -> Option<Arc<RenderImage>> {
        #[cfg(target_os = "macos")]
        {
            self.inner.first_frame()
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    /// Seek cleanly to frame 0 and start playback.
    pub fn play_from_start(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.inner.play_from_start();
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.paused = false;
        }
    }

    /// Pause or resume video playback.
    pub fn set_paused(&mut self, paused: bool) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_paused(paused);
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.paused = paused;
        }
    }

    pub fn is_paused(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_paused()
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.paused
        }
    }

    pub fn set_looped(&mut self, looped: bool) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_looped(looped);
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.looped = looped;
        }
    }

    pub fn is_looped(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_looped()
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.looped
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_muted(muted);
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.muted = muted;
        }
    }

    pub fn is_muted(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.is_muted()
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.muted
        }
    }

    pub fn set_rate(&mut self, rate: f32) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_rate(rate);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = rate;
        }
    }

    pub fn set_trim(&mut self, trim_start_ms: u32, trim_end_ms: u32) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_trim(trim_start_ms, trim_end_ms);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (trim_start_ms, trim_end_ms);
        }
    }

    pub fn seek_paused_to_ms(&mut self, time_ms: u32, exact: bool) -> Option<Arc<RenderImage>> {
        #[cfg(target_os = "macos")]
        {
            self.inner.seek_paused_to_ms(time_ms, exact)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (time_ms, exact);
            self.paused = true;
            None
        }
    }

    pub fn current_time_ms(&self) -> u32 {
        #[cfg(target_os = "macos")]
        {
            self.inner.current_time_ms()
        }
        #[cfg(not(target_os = "macos"))]
        {
            0
        }
    }

    pub fn has_ended(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            self.inner.has_ended()
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    /// Poll for a newly decoded video frame at the current presentation host time.
    pub fn poll_frame(&mut self) -> Option<Arc<RenderImage>> {
        #[cfg(target_os = "macos")]
        {
            self.inner.poll_frame()
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }
}

const STALE_VIDEO_TEMP_MAX_AGE_SECS: u64 = 24 * 60 * 60;

#[cfg(unix)]
fn is_process_alive(pid: u32) -> bool {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let rc = unsafe { kill(pid as i32, 0) };
    if rc == 0 {
        return true;
    }
    // ESRCH (3) means the process is gone; EPERM means it is still alive under another user.
    std::io::Error::last_os_error().raw_os_error() != Some(3)
}

#[cfg(not(unix))]
fn is_process_alive(_pid: u32) -> bool {
    true
}

fn should_remove_stale_video_temp(
    file_name: &str,
    current_pid: u32,
    age_secs: u64,
    is_pid_alive: impl Fn(u32) -> bool,
) -> bool {
    let Some(rest) = file_name.strip_prefix("telluma-video-") else {
        return false;
    };
    if let Some((pid_str, _)) = rest.split_once('-')
        && let Ok(pid) = pid_str.parse::<u32>()
    {
        if pid == current_pid {
            return false;
        }
        return !is_pid_alive(pid) || age_secs >= STALE_VIDEO_TEMP_MAX_AGE_SECS;
    }
    age_secs >= STALE_VIDEO_TEMP_MAX_AGE_SECS
}

/// Remove leftover `telluma-video-*` temp files in `$TMPDIR` whose owning PID is no longer alive
/// (or that are older than 24 hours). Called once on app startup.
pub fn cleanup_stale_video_temp_files() {
    let temp_dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&temp_dir) else {
        return;
    };
    let current_pid = std::process::id();
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !name.starts_with("telluma-video-") {
            continue;
        }
        let age_secs = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| now.duration_since(t).ok())
            .map_or(0, |d| d.as_secs());
        if should_remove_stale_video_temp(&name, current_pid, age_secs, is_process_alive) {
            let _ = std::fs::remove_file(&path);
        }
    }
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

/// Resize and center `window` on its current screen so its **content area** (excluding any window
/// chrome) is the largest exact `9:16` portrait frame fitting inside the usable display area.
///
/// Returns `Some((content_w, content_h))` on success, or `None` if unsupported or in fullscreen.
pub fn resize_window_to_max_9_16(window: &Window) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        mac::resize_window_to_max_9_16(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

/// Configure native Presenter window attributes:
/// - `stealth`: when `true`, excludes the window from OS screen capture & screen sharing
///   (`NSWindowSharingNone` on macOS, `WDA_EXCLUDEFROMCAPTURE` on Windows);
/// - `floating`: when `true`, pins the window above normal and fullscreen playback windows.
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

/// Whether the active platform opens the Presenter window with `show: false` and reveals it
/// after native stealth/floating/fullscreen-auxiliary flags have been configured.
pub const fn presenter_window_defers_show() -> bool {
    cfg!(target_os = "macos")
}

/// Defer ordering the Presenter panel front without activating it, skipping if `closed` is set.
/// For key-focus activation (e.g. live note editing), callers should use GPUI's native
/// `window.activate_window()` directly.
pub fn order_front_presenter_window_deferred(window: &Window, closed: Arc<AtomicBool>) {
    #[cfg(target_os = "macos")]
    {
        mac::order_front_presenter_window_deferred(window, closed);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, closed);
    }
}

/// RAII subscription handle for OS display configuration changes (display plug/unplug and
/// Mirror ⇄ Extended toggles). Dropping the guard unsubscribes automatically.
pub struct ScreenParametersObserver {
    #[cfg(target_os = "macos")]
    _inner: mac::ScreenParametersObserver,
}

/// Subscribe to OS screen-parameter changes (`NSApplicationDidChangeScreenParametersNotification`
/// on macOS). The listener is unregistered automatically when the returned guard is dropped.
pub fn observe_screen_parameters(
    on_change: impl Fn() + Send + Sync + 'static,
) -> ScreenParametersObserver {
    #[cfg(target_os = "macos")]
    {
        ScreenParametersObserver {
            _inner: mac::observe_screen_parameters(on_change),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_change;
        ScreenParametersObserver {}
    }
}

/// Returns `true` when `window` is currently displayed on a hardware-mirrored screen
/// (e.g. a mirrored HDMI / AirPlay projector where OS capture-stealth flags cannot hide windows
/// from the audience).
pub fn is_window_on_mirrored_display(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        mac::is_window_on_mirrored_display(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        false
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

/// Returns `true` when the OS pointer is currently directly over `window` (and not occluded by
/// another window such as the floating Presenter window, Settings, or another app).
pub fn is_cursor_over_window(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        mac::is_cursor_over_window(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        true
    }
}

/// Open (or focus & hot-reload) a `.telluma` board file in the desktop Telluma app.
pub fn open_file_in_telluma(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        mac::open_file_in_telluma(path);
    }
    #[cfg(not(target_os = "macos"))]
    {
        open_file_in_browser(path);
    }
}

/// Spawn a detached OS-native helper to wait for the current process to exit, atomically swap the
/// installed application with `staged_app`, clean up `staging_root`, and optionally relaunch.
pub fn launch_staged_update_installer(
    staged_app: &Path,
    staging_root: &Path,
    target_app: &Path,
    relaunch: bool,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::launch_staged_update_installer(staged_app, staging_root, target_app, relaunch)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (staged_app, staging_root, target_app, relaunch);
        Err("In-place update installation is not yet implemented for this platform.".into())
    }
}

/// Open a local file (such as an exported HTML deck) in the OS default handler / browser.
pub fn open_file_in_browser(path: &Path) {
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

/// Live speech-recognition status reported by the OS-native streaming recognizer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechStatus {
    /// Requesting permissions or initializing the audio engine.
    Starting,
    /// Actively capturing microphone audio and streaming partial transcripts.
    Listening { on_device: bool },
    /// Microphone or speech-recognition permission was denied / restricted by the OS.
    PermissionDenied,
    /// App binary lacks required macOS `Info.plist` privacy usage descriptions (e.g. raw `cargo run`).
    MissingUsageDescription,
    /// Speech recognition is unavailable on this device or locale.
    Unavailable(String),
    /// Non-recoverable runtime error from the speech backend.
    Error(String),
}

/// Asynchronous event emitted by an active [`SpeechSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechEvent {
    /// Partial or final recognized text for the current utterance.
    Transcript { text: String, is_final: bool },
    /// Lifecycle / permission / availability status update.
    Status(SpeechStatus),
}

/// Cross-platform handle to an active OS-native streaming speech recognition session.
///
/// Dropping this handle stops microphone capture and cancels in-flight recognition cleanly.
pub struct SpeechSession {
    #[cfg(target_os = "macos")]
    inner: mac::SpeechSession,
}

impl SpeechSession {
    /// Reset recognition context on step transitions (clearing old-step partial transcripts
    /// and updating contextual vocabulary hints) without interrupting the microphone stream.
    pub fn reset_utterance(&self, contextual_hints: Vec<String>) {
        #[cfg(target_os = "macos")]
        {
            self.inner.reset_utterance(contextual_hints);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = contextual_hints;
        }
    }

    /// Switch recognition locale (e.g. `"zh-CN"` / `"en-US"`) and refresh contextual hints.
    pub fn set_locale(&self, locale_id: &str, contextual_hints: Vec<String>) {
        #[cfg(target_os = "macos")]
        {
            self.inner.set_locale(locale_id, contextual_hints);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (locale_id, contextual_hints);
        }
    }

    /// Explicitly stop capturing audio and cancel recognition immediately.
    pub fn stop(&self) {
        #[cfg(target_os = "macos")]
        {
            self.inner.stop();
        }
    }
}

/// Start an OS-native real-time streaming speech recognition session for `locale_id`.
pub fn start_speech_recognition(
    locale_id: &str,
    contextual_hints: Vec<String>,
    on_event: impl Fn(SpeechEvent) + Send + Sync + 'static,
) -> SpeechSession {
    #[cfg(target_os = "macos")]
    {
        SpeechSession {
            inner: mac::SpeechSession::start(locale_id, contextual_hints, on_event),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (locale_id, contextual_hints);
        on_event(SpeechEvent::Status(SpeechStatus::Unavailable(
            "Native speech recognition is only supported on macOS".to_string(),
        )));
        SpeechSession {}
    }
}

/// Open a validated external URL (`http://`, `https://`, or `mailto:`) in the OS default browser.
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
    fn rasterizes_chinese_wrapped_text_and_matches_measure() {
        if !has_native_text_metrics() {
            return;
        }
        let text = "AI Agent 是怎么工作的？\n从一个问题开始，拆成三块。";
        let spans = [TextSpanStyle {
            byte_range: 0..8,
            color: Some([0.8, 0.4, 0.2, 1.0]),
            background: Some([0.9, 0.9, 0.85, 1.0]),
            border: None,
            font_scale: None,
            bold: true,
            italic: false,
            strikethrough: false,
            underline: true,
        }];
        let spec = TextRasterSpec {
            text,
            mono: false,
            font_size: 24.0,
            font_weight: 600.0,
            line_height: 30.0,
            color: [0.1, 0.1, 0.1, 1.0],
            max_width: Some(260.0),
            spans: &spans,
            scale: 2.0,
        };
        let (mw, mh) = measure_text_block(&spec);
        let (sw, sh, link_rects) =
            measure_text_block_with_span_rects(&spec, &[0..8], DrawTextAlign::Left);
        assert_eq!((mw, mh), (sw, sh));
        assert_eq!(link_rects.len(), 1);
        assert!(link_rects[0].1.w > 20.0 && link_rects[0].1.h >= 24.0);
        let out = rasterize_text_block(&spec).expect("should rasterize Chinese wrapped text");

        assert_eq!((mw, mh), (out.world_w, out.world_h));
        assert!(out.world_h >= 60.0);
        let raw = out.image.as_bytes(0).expect("frame 0 bytes");
        assert!(raw.chunks_exact(4).any(|px| px[3] > 200));
    }

    #[test]
    fn rasterizes_upright_and_rotated_card_surfaces() {
        if !has_native_text_metrics() {
            return;
        }
        let ops = vec![
            DrawOp::RoundedRect {
                x: 0.0,
                y: 0.0,
                w: 340.0,
                h: 210.0,
                radius: 14.0,
                fill: Some([0.97, 0.95, 0.87, 1.0]),
                stroke: Some(([0.88, 0.84, 0.72, 1.0], 1.0)),
            },
            DrawOp::Text {
                x: 24.0,
                y: 24.0,
                max_width: Some(292.0),
                clip_width: None,
                align: DrawTextAlign::Left,
                text: "聊天机器人只会回答，Agent 为什么能把事做完？".into(),
                mono: false,
                font_size: 20.0,
                font_weight: 500.0,
                line_height: 28.0,
                color: [0.15, 0.15, 0.14, 1.0],
                spans: Vec::new(),
            },
        ];

        let upright = rasterize_surface(340.0, 210.0, 0.0, 2.0, &ops).expect("upright card");
        assert_eq!(upright.pad_x, 0.0);
        assert_eq!(upright.pad_y, 0.0);
        assert_eq!(upright.tex_w, 340.0);
        assert_eq!(upright.tex_h, 210.0);

        let rotated = rasterize_surface(340.0, 210.0, -2.5, 2.0, &ops).expect("rotated sticky");
        assert!(rotated.pad_x > 2.0 && rotated.pad_y > 2.0);
        assert!(rotated.tex_w > 340.0 && rotated.tex_h > 210.0);
        let raw = rotated.image.as_bytes(0).expect("rotated bytes");
        assert!(raw.chunks_exact(4).any(|px| px[3] > 240));
    }

    #[test]
    fn renders_telluma_app_icon_png() {
        if !has_native_text_metrics() {
            return;
        }
        let png = render_app_icon_png(512).expect("icon png should render");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 2_000, "unexpectedly tiny icon png: {} bytes", png.len());
    }

    #[test]
    fn rasterizes_bare_link_pill_badge_with_scaled_arrow_cleanly() {
        if !has_native_text_metrics() {
            return;
        }
        let text = "教程：x.\u{2060}com/\u{2060}telluma_app\u{2060}\u{202F}\u{2060}↗";
        let pill_start = "教程：".len();
        let arrow_start = text.find('↗').unwrap();
        let arrow_end = arrow_start + '↗'.len_utf8();
        let spans = [
            TextSpanStyle {
                byte_range: pill_start..text.len(),
                color: Some([0.35, 0.27, 0.50, 1.0]),
                background: Some([0.35, 0.27, 0.50, 0.085]),
                border: Some([0.35, 0.27, 0.50, 0.18]),
                font_scale: Some(0.90),
                bold: false,
                italic: false,
                strikethrough: false,
                underline: false,
            },
            TextSpanStyle {
                byte_range: arrow_start..arrow_end,
                color: Some([0.35, 0.27, 0.50, 0.68]),
                background: None,
                border: None,
                font_scale: Some(0.76),
                bold: false,
                italic: false,
                strikethrough: false,
                underline: false,
            },
        ];
        let spec = TextRasterSpec {
            text,
            mono: false,
            font_size: 18.0,
            font_weight: 500.0,
            line_height: 27.0,
            color: [0.21, 0.18, 0.26, 1.0],
            max_width: Some(360.0),
            spans: &spans,
            scale: 2.0,
        };
        let (w, h, rects) = measure_text_block_with_span_rects(
            &spec,
            &[pill_start..text.len()],
            DrawTextAlign::Left,
        );
        // Entire pill stays on one single line at normal card width.
        assert_eq!(rects.len(), 1);
        assert!(h <= 28.0 && w > 120.0);
        assert!(rects[0].1.w > 100.0);
        let out = rasterize_text_block(&spec).expect("should rasterize pill text block");
        let raw = out.image.as_bytes(0).expect("frame 0 bytes");
        assert!(raw.chunks_exact(4).any(|px| px[3] > 200));

        // Even at a very narrow width, native text layout wraps safely without panicking.
        let narrow = TextRasterSpec {
            max_width: Some(90.0),
            ..spec
        };
        assert!(rasterize_text_block(&narrow).is_some());
    }

    #[test]
    fn stale_video_temp_cleanup_policy_protects_live_and_current_processes() {
        let cur_pid = 4242;
        let day = STALE_VIDEO_TEMP_MAX_AGE_SECS;
        // Unrelated files are never removed.
        assert!(!should_remove_stale_video_temp("other.mp4", cur_pid, day * 2, |_| false));
        // Current process files are never removed regardless of age.
        assert!(!should_remove_stale_video_temp(
            "telluma-video-4242-w1-abcdef.mp4",
            cur_pid,
            day * 2,
            |_| true,
        ));
        // Dead PID files are removed immediately.
        assert!(should_remove_stale_video_temp(
            "telluma-video-9999-w1-abcdef.mp4",
            cur_pid,
            10,
            |pid| pid == cur_pid,
        ));
        // Live other-PID files are preserved while fresh, removed past 24h.
        assert!(!should_remove_stale_video_temp(
            "telluma-video-8888-w1-abcdef.mp4",
            cur_pid,
            100,
            |_| true,
        ));
        assert!(should_remove_stale_video_temp(
            "telluma-video-8888-w1-abcdef.mp4",
            cur_pid,
            day,
            |_| true,
        ));
        // Legacy UUID-only filenames (no PID prefix) are removed past 24h.
        assert!(!should_remove_stale_video_temp(
            "telluma-video-550e8400-e29b-41d4-a716-446655440000.mp4",
            cur_pid,
            100,
            |_| false,
        ));
        assert!(should_remove_stale_video_temp(
            "telluma-video-550e8400-e29b-41d4-a716-446655440000.mp4",
            cur_pid,
            day,
            |_| false,
        ));
    }

    #[test]
    fn probes_and_initializes_native_video_backend_on_real_mp4() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let mp4_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/guide/attention-zh.mp4");
        assert!(mp4_path.is_file(), "guide MP4 asset missing: {}", mp4_path.display());

        let probed = probe_video_file(&mp4_path).expect("probe_video_file should succeed on MP4");
        assert!(probed.width > 0 && probed.height > 0);
        assert!(
            probed.duration_ms >= 2_000,
            "unexpected duration_ms: {}",
            probed.duration_ms
        );
        assert!(
            probed.poster_png.starts_with(b"\x89PNG\r\n\x1a\n"),
            "poster must be a valid PNG"
        );
        assert_eq!(
            crate::engine::sniff_image_dimensions(&probed.poster_png),
            Some((probed.width.min(1920), probed.height))
        );
        assert!(
            probed.poster_png.len() > 5_000,
            "poster PNG unexpectedly small: {} bytes",
            probed.poster_png.len()
        );

        // Verify VideoPlayer lifecycle (load from file + bytes, first_frame, controls, poll_frame, clean drop).
        let mut player =
            VideoPlayer::from_file(&mp4_path, false, true).expect("create VideoPlayer from file");
        assert!(player.is_paused());
        assert!(!player.is_looped());
        assert!(player.is_muted());
        assert!(!player.has_ended());
        assert!(player.first_frame().is_some(), "first_frame should decode frame 0");

        player.play_from_start();
        assert!(!player.is_paused());
        player.set_muted(false);
        assert!(!player.is_muted());
        player.set_looped(true);
        assert!(player.is_looped());
        let _ = player.poll_frame();
        player.set_paused(true);
        assert!(player.is_paused());
        drop(player);

        let bytes = std::fs::read(&mp4_path).expect("read test mp4");
        let bytes_player =
            VideoPlayer::from_bytes(&bytes, "mp4", false, true).expect("create VideoPlayer from bytes");
        assert!(bytes_player.is_paused());
        drop(bytes_player);
    }
}
