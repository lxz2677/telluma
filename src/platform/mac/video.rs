//! macOS native AVFoundation + CoreMedia + CoreVideo video probing and hardware playback backend.
//!
//! Zero FFmpeg dependency: uses Apple's built-in `AVURLAsset` / `AVAssetImageGenerator` for
//! headless probing + 95% end-frame poster extraction, and `AVPlayer` + `AVPlayerItemVideoOutput`
//! (`kCVPixelFormatType_32BGRA`) for real-time VideoToolbox-accelerated frame streaming into GPUI
//! [`RenderImage`] textures.

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send};
use objc2_core_foundation::{
    CGAffineTransform as OCGAffineTransform, CGPoint as OCGPoint, CGRect as OCGRect,
    CGSize as OCGSize,
};
use objc2_foundation::NSString;
use uuid::Uuid;

use crate::platform::ProbedVideo;
use crate::platform::common::{
    bgra_pixels_to_render_image, encode_rgba8_to_png, premultiplied_rgba_to_straight_bgra,
    unpremultiply_rgba_in_place,
};

/// Maximum poster PNG width in pixels (caps 4K videos so embedded `.telluma` posters stay lean).
const MAX_POSTER_WIDTH: usize = 1920;

/// CoreMedia `CMTimeFlags` bitmasks (`<CoreMedia/CMTime.h>`).
const K_CM_TIME_FLAGS_VALID: u32 = 1 << 0;
const K_CM_TIME_FLAGS_POSITIVE_INFINITY: u32 = 1 << 2;
const K_CM_TIME_FLAGS_NEGATIVE_INFINITY: u32 = 1 << 3;
const K_CM_TIME_FLAGS_INDEFINITE: u32 = 1 << 4;

/// CoreVideo pixel format `'BGRA'` (`kCVPixelFormatType_32BGRA`).
const K_CV_PIXEL_FORMAT_TYPE_32BGRA: u32 = u32::from_be_bytes(*b"BGRA");
/// CoreVideo read-only lock flag (`kCVPixelBufferLock_ReadOnly`).
const K_CV_PIXEL_BUFFER_LOCK_READ_ONLY: u64 = 1;
/// AVPlayer `AVPlayerActionAtItemEndPause` (= 1): pause cleanly on the final frame at EOF.
const AV_PLAYER_ACTION_AT_ITEM_END_PAUSE: isize = 1;
/// AVPlayerItem `AVPlayerItemStatusFailed` (= 2): decoding or loading failed permanently.
const AV_PLAYER_ITEM_STATUS_FAILED: isize = 2;
/// CoreGraphics `kCGImageAlphaPremultipliedLast` (= 1).
const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;
/// CoreGraphics `kCGInterpolationHigh` (= 3).
const K_CG_INTERPOLATION_HIGH: i32 = 3;

/// CoreMedia `CMTime` value (`<CoreMedia/CMTime.h>`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

impl CMTime {
    const fn zero() -> Self {
        Self {
            value: 0,
            timescale: 600,
            flags: K_CM_TIME_FLAGS_VALID,
            epoch: 0,
        }
    }

    const fn positive_infinity() -> Self {
        Self {
            value: 0,
            timescale: 0,
            flags: K_CM_TIME_FLAGS_VALID | K_CM_TIME_FLAGS_POSITIVE_INFINITY,
            epoch: 0,
        }
    }

    const fn is_numeric(self) -> bool {
        (self.flags & K_CM_TIME_FLAGS_VALID) != 0
            && (self.flags
                & (K_CM_TIME_FLAGS_POSITIVE_INFINITY
                    | K_CM_TIME_FLAGS_NEGATIVE_INFINITY
                    | K_CM_TIME_FLAGS_INDEFINITE))
                == 0
    }
}

// SAFETY: `CMTime` layout and `@encode(CMTime)` (`{?=qiIq}`) match Apple's `<CoreMedia/CMTime.h>`.
unsafe impl Encode for CMTime {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[
            i64::ENCODING,
            i32::ENCODING,
            u32::ENCODING,
            i64::ENCODING,
        ],
    );
}

unsafe impl RefEncode for CMTime {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

/// Opaque CoreGraphics `CGImage` marker matching `@encode(CGImageRef)` (`^{CGImage=}`).
#[repr(C)]
struct CGImageOpaque {
    _private: [u8; 0],
}

unsafe impl RefEncode for CGImageOpaque {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// Opaque CoreVideo `CVBuffer` / `CVPixelBuffer` marker matching `@encode(CVPixelBufferRef)` (`^{__CVBuffer=}`).
#[repr(C)]
struct CVBufferOpaque {
    _private: [u8; 0],
}

unsafe impl RefEncode for CVBufferOpaque {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CVBuffer", &[]));
}

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: *const AnyObject;
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMTimeMakeWithSeconds(seconds: f64, preferred_timescale: i32) -> CMTime;
    fn CMTimeGetSeconds(time: CMTime) -> f64;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: *const AnyObject;
    fn CVPixelBufferLockBaseAddress(pixel_buffer: *mut c_void, lock_flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(pixel_buffer: *mut c_void, lock_flags: u64) -> i32;
    fn CVPixelBufferGetWidth(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetBytesPerRow(pixel_buffer: *mut c_void) -> usize;
    fn CVPixelBufferGetBaseAddress(pixel_buffer: *mut c_void) -> *const u8;
    fn CVBufferRelease(buffer: *mut c_void);
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
    fn CGImageRelease(image: *mut c_void);
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut c_void;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextSetInterpolationQuality(c: *mut c_void, quality: i32);
    fn CGContextDrawImage(c: *mut c_void, rect: OCGRect, image: *mut c_void);
    fn CGContextRelease(c: *mut c_void);
}

/// RAII guard for CoreGraphics `CGImageRef` (`CF_RETURNS_RETAINED`).
struct OwnedCGImage(*mut c_void);

impl Drop for OwnedCGImage {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CGImageRelease(self.0) };
        }
    }
}

/// RAII guard for CoreVideo `CVPixelBufferRef` (`CF_RETURNS_RETAINED`).
struct OwnedPixelBuffer(*mut c_void);

impl Drop for OwnedPixelBuffer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CVBufferRelease(self.0) };
        }
    }
}

fn file_url_for_path(path: &Path) -> Result<Retained<AnyObject>, String> {
    let path_str = path
        .to_str()
        .ok_or_else(|| "视频文件路径包含无法解码的 UTF-8 字符".to_string())?;
    let ns_path = NSString::from_str(path_str);
    let nsurl_cls = AnyClass::get(c"NSURL").ok_or_else(|| "NSURL 类不可用".to_string())?;
    let url: Option<Retained<AnyObject>> =
        unsafe { msg_send![nsurl_cls, fileURLWithPath: &*ns_path] };
    url.ok_or_else(|| format!("无法为视频路径创建 NSURL: {path_str}"))
}

fn transformed_dimensions(size: OCGSize, t: OCGAffineTransform) -> (u32, u32) {
    let w = size.width.abs();
    let h = size.height.abs();
    if w <= 0.0 || h <= 0.0 {
        return (0, 0);
    }
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in corners {
        let tx = t.a * x + t.c * y + t.tx;
        let ty = t.b * x + t.d * y + t.ty;
        min_x = min_x.min(tx);
        max_x = max_x.max(tx);
        min_y = min_y.min(ty);
        max_y = max_y.max(ty);
    }
    let rw = (max_x - min_x).abs();
    let rh = (max_y - min_y).abs();
    (rw.round().max(1.0) as u32, rh.round().max(1.0) as u32)
}

fn create_srgb_color_space() -> *mut c_void {
    unsafe {
        let srgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        if !srgb.is_null() {
            srgb
        } else {
            CGColorSpaceCreateDeviceRGB()
        }
    }
}

fn render_cg_image_to_premul_rgba(
    cg_image: *mut c_void,
) -> Result<(u32, u32, usize, usize, Vec<u8>), String> {
    let raw_w = unsafe { CGImageGetWidth(cg_image) };
    let raw_h = unsafe { CGImageGetHeight(cg_image) };
    if raw_w == 0 || raw_h == 0 {
        return Err("提取的视频封面帧尺寸为空".to_string());
    }

    let (out_w, out_h) = if raw_w > MAX_POSTER_WIDTH {
        let scale = MAX_POSTER_WIDTH as f64 / raw_w as f64;
        (
            MAX_POSTER_WIDTH,
            ((raw_h as f64 * scale).round() as usize).max(1),
        )
    } else {
        (raw_w, raw_h)
    };

    let bytes_per_row = out_w.saturating_mul(4);
    let mut rgba = vec![0u8; bytes_per_row.saturating_mul(out_h)];

    let color_space = create_srgb_color_space();
    if color_space.is_null() {
        return Err("无法创建 CGColorSpace".to_string());
    }
    let ctx = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr() as *mut c_void,
            out_w,
            out_h,
            8,
            bytes_per_row,
            color_space,
            K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST,
        )
    };
    unsafe { CGColorSpaceRelease(color_space) };
    if ctx.is_null() {
        return Err("无法创建 CGBitmapContext 渲染视频封面".to_string());
    }

    unsafe {
        CGContextSetInterpolationQuality(ctx, K_CG_INTERPOLATION_HIGH);
        CGContextDrawImage(
            ctx,
            OCGRect::new(
                OCGPoint::new(0.0, 0.0),
                OCGSize::new(out_w as f64, out_h as f64),
            ),
            cg_image,
        );
        CGContextRelease(ctx);
    }

    Ok((raw_w as u32, raw_h as u32, out_w, out_h, rgba))
}

fn render_cg_image_to_png(cg_image: *mut c_void) -> Result<(u32, u32, Vec<u8>), String> {
    let (raw_w, raw_h, out_w, out_h, mut rgba) = render_cg_image_to_premul_rgba(cg_image)?;
    unpremultiply_rgba_in_place(&mut rgba);
    let png = encode_rgba8_to_png(&rgba, out_w as u32, out_h as u32)
        .ok_or_else(|| "视频封面 PNG 编码失败".to_string())?;
    Ok((raw_w, raw_h, png))
}

fn render_cg_image_to_render_image(cg_image: *mut c_void) -> Option<Arc<RenderImage>> {
    let (_, _, out_w, out_h, mut rgba) = render_cg_image_to_premul_rgba(cg_image).ok()?;
    premultiplied_rgba_to_straight_bgra(&mut rgba);
    bgra_pixels_to_render_image(out_w as u32, out_h as u32, rgba)
}

fn copy_cg_image_at(img_gen: &AnyObject, time: CMTime) -> Option<OwnedCGImage> {
    let mut err_ptr: *mut AnyObject = std::ptr::null_mut();
    let raw: *mut CGImageOpaque = unsafe {
        msg_send![
            img_gen,
            copyCGImageAtTime: time,
            actualTime: std::ptr::null_mut::<CMTime>(),
            error: &mut err_ptr
        ]
    };
    if raw.is_null() {
        None
    } else {
        Some(OwnedCGImage(raw.cast()))
    }
}

/// Probe a local video file (`.mp4` / `.mov` / `.m4v`) using native macOS AVFoundation:
/// reads natural display dimensions (accounting for `preferredTransform`), duration in ms,
/// and extracts a crisp PNG poster from the 95% end-frame (falling back to 0.0s if needed).
///
/// Works 100% headless with no AppKit/window dependency (safe for both GUI and `Telluma --mcp`).
pub fn probe_video_file(path: &Path) -> Result<ProbedVideo, String> {
    if !path.is_file() {
        return Err(format!("视频文件不存在: {}", path.display()));
    }

    autoreleasepool(|_| {
        let url = file_url_for_path(path)?;
        let asset_cls =
            AnyClass::get(c"AVURLAsset").ok_or_else(|| "AVURLAsset 类不可用".to_string())?;
        let asset: Option<Retained<AnyObject>> = unsafe {
            msg_send![
                asset_cls,
                URLAssetWithURL: &*url,
                options: std::ptr::null::<AnyObject>()
            ]
        };
        let asset = asset.ok_or_else(|| format!("无法加载视频资源: {}", path.display()))?;

        // 1. Duration
        let duration: CMTime = unsafe { msg_send![&*asset, duration] };
        let dur_secs = if duration.is_numeric() {
            let s = unsafe { CMTimeGetSeconds(duration) };
            if s.is_finite() && s > 0.0 { s } else { 0.0 }
        } else {
            0.0
        };
        let duration_ms = (dur_secs * 1000.0).round().clamp(0.0, u32::MAX as f64) as u32;

        // 2. Natural video track dimensions (applying preferredTransform for rotated clips).
        let video_media_type = unsafe { AVMediaTypeVideo };
        let tracks: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*asset, tracksWithMediaType: video_media_type] };
        let tracks = tracks.ok_or_else(|| "无法读取视频轨道列表".to_string())?;
        let track_count: usize = unsafe { msg_send![&*tracks, count] };
        if track_count == 0 {
            return Err(format!("文件中未找到视频轨道: {}", path.display()));
        }
        let track: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*tracks, objectAtIndex: 0usize] };
        let track = track.ok_or_else(|| "无法获取主视频轨道".to_string())?;
        let natural_size: OCGSize = unsafe { msg_send![&*track, naturalSize] };
        let preferred_transform: OCGAffineTransform =
            unsafe { msg_send![&*track, preferredTransform] };
        let (mut width, mut height) = transformed_dimensions(natural_size, preferred_transform);

        // 3. Extract 95% end-frame poster via AVAssetImageGenerator.
        let gen_cls = AnyClass::get(c"AVAssetImageGenerator")
            .ok_or_else(|| "AVAssetImageGenerator 类不可用".to_string())?;
        let img_gen: Option<Retained<AnyObject>> =
            unsafe { msg_send![gen_cls, assetImageGeneratorWithAsset: &*asset] };
        let img_gen = img_gen.ok_or_else(|| "无法创建 AVAssetImageGenerator".to_string())?;

        unsafe {
            let _: () = msg_send![&*img_gen, setAppliesPreferredTrackTransform: true];
            // First try exact-frame extraction at 95% duration so animations show their settled state.
            let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: CMTime::zero()];
            let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: CMTime::zero()];
        }

        let target_secs = if dur_secs > 0.05 {
            (dur_secs * 0.95).clamp(0.0, (dur_secs - 0.02).max(0.0))
        } else {
            0.0
        };
        let target_time = unsafe { CMTimeMakeWithSeconds(target_secs, 600) };

        let cg_image = copy_cg_image_at(&img_gen, target_time)
            .or_else(|| {
                // Retry at 95% with generous tolerance in case of sparse keyframes or quirky tail frames.
                unsafe {
                    let inf = CMTime::positive_infinity();
                    let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: inf];
                    let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: inf];
                }
                copy_cg_image_at(&img_gen, target_time)
            })
            .or_else(|| copy_cg_image_at(&img_gen, CMTime::zero()))
            .ok_or_else(|| format!("无法从视频提取封面帧: {}", path.display()))?;

        let (frame_w, frame_h, poster_png) = render_cg_image_to_png(cg_image.0)?;
        if width == 0 || height == 0 {
            width = frame_w;
            height = frame_h;
        }

        Ok(ProbedVideo {
            width,
            height,
            duration_ms,
            poster_png,
        })
    })
}

/// Extract a single sRGB PNG frame at `time_ms` from a local video file via AVFoundation.
///
/// Works 100% headless (no AppKit/window dependency). Used to refresh trimmed video posters.
pub fn extract_video_frame_png(path: &Path, time_ms: u32) -> Result<Vec<u8>, String> {
    if !path.is_file() {
        return Err(format!("视频文件不存在: {}", path.display()));
    }

    autoreleasepool(|_| {
        let url = file_url_for_path(path)?;
        let asset_cls =
            AnyClass::get(c"AVURLAsset").ok_or_else(|| "AVURLAsset 类不可用".to_string())?;
        let asset: Option<Retained<AnyObject>> = unsafe {
            msg_send![
                asset_cls,
                URLAssetWithURL: &*url,
                options: std::ptr::null::<AnyObject>()
            ]
        };
        let asset = asset.ok_or_else(|| format!("无法加载视频资源: {}", path.display()))?;

        let duration: CMTime = unsafe { msg_send![&*asset, duration] };
        let dur_secs = if duration.is_numeric() {
            let s = unsafe { CMTimeGetSeconds(duration) };
            if s.is_finite() && s > 0.0 { s } else { 0.0 }
        } else {
            0.0
        };
        let req_secs = (time_ms as f64 / 1000.0).clamp(0.0, (dur_secs - 0.02).max(0.0));
        let target_time = unsafe { CMTimeMakeWithSeconds(req_secs, 600) };

        let gen_cls = AnyClass::get(c"AVAssetImageGenerator")
            .ok_or_else(|| "AVAssetImageGenerator 类不可用".to_string())?;
        let img_gen: Option<Retained<AnyObject>> =
            unsafe { msg_send![gen_cls, assetImageGeneratorWithAsset: &*asset] };
        let img_gen = img_gen.ok_or_else(|| "无法创建 AVAssetImageGenerator".to_string())?;

        unsafe {
            let _: () = msg_send![&*img_gen, setAppliesPreferredTrackTransform: true];
            let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: CMTime::zero()];
            let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: CMTime::zero()];
        }

        let cg_image = copy_cg_image_at(&img_gen, target_time)
            .or_else(|| {
                unsafe {
                    let inf = CMTime::positive_infinity();
                    let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: inf];
                    let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: inf];
                }
                copy_cg_image_at(&img_gen, target_time)
            })
            .or_else(|| copy_cg_image_at(&img_gen, CMTime::zero()))
            .ok_or_else(|| format!("无法从视频提取指定时间帧: {}", path.display()))?;

        let (_, _, poster_png) = render_cg_image_to_png(cg_image.0)?;
        Ok(poster_png)
    })
}

/// Resolve concrete `(start_s, end_s)` playback bounds against natural duration `dur_s`.
fn effective_trim_bounds_secs(dur_s: f64, trim_start_ms: u32, trim_end_ms: u32) -> (f64, f64) {
    if !dur_s.is_finite() || dur_s <= 0.0 {
        return (0.0, 0.0);
    }
    let min_span = 0.2_f64.min(dur_s);
    let start_s = (trim_start_ms as f64 / 1000.0).clamp(0.0, (dur_s - min_span).max(0.0));
    let raw_end_s = if trim_end_ms == 0 {
        dur_s
    } else {
        (trim_end_ms as f64 / 1000.0).min(dur_s)
    };
    let end_s = raw_end_s.max((start_s + min_span).min(dur_s)).min(dur_s);
    (start_s, end_s)
}

/// Maximum wall-clock seconds to keep `seek_pending` active before falling back to live `cur_s`.
/// Prevents short trimmed clips (especially at 2× speed) from wedging past `end_s` if a main-thread
/// hitch skips the landing window.
const SEEK_PENDING_DEADLINE_SECS: f64 = 0.35;

/// Evaluate end-of-item / trim-end detection and `seek_pending` transition cleanly.
///
/// While an asynchronous `seekToTime:start` is still in flight (`seek_pending == true`), stale
/// `currentTime` values near the end of the clip MUST NOT be misclassified as end-of-item,
/// while `seek_elapsed_s >= SEEK_PENDING_DEADLINE_SECS` guarantees a short 2× clip can never wedge.
fn evaluate_trim_eof_state(
    seek_pending: &mut bool,
    seek_elapsed_s: f64,
    cur_s: f64,
    start_s: f64,
    end_s: f64,
    dur_s: f64,
    rate: f32,
) -> bool {
    if !dur_s.is_finite()
        || !cur_s.is_finite()
        || !start_s.is_finite()
        || !end_s.is_finite()
        || end_s - start_s <= 0.05
    {
        return false;
    }
    if *seek_pending {
        let span = end_s - start_s;
        let landed = if span <= 0.25 {
            cur_s >= start_s - 0.05 && cur_s < end_s - 0.02
        } else {
            cur_s < (end_s - 0.1).max(start_s + 0.05)
        };
        if landed {
            *seek_pending = false;
            return false;
        }
        if seek_elapsed_s >= SEEK_PENDING_DEADLINE_SECS {
            *seek_pending = false;
        } else {
            return false;
        }
    }
    let trimmed_end = end_s < dur_s - 0.04;
    if trimmed_end {
        cur_s >= end_s - 0.03
    } else {
        cur_s >= end_s - 0.03 && (rate == 0.0 || cur_s >= end_s - 0.01)
    }
}

/// Hardware-accelerated macOS `AVPlayer` + `AVPlayerItemVideoOutput` decoder streaming
/// `kCVPixelFormatType_32BGRA` frames into GPUI [`RenderImage`] textures.
pub struct MacVideoPlayer {
    player: Retained<AnyObject>,
    player_item: Retained<AnyObject>,
    video_output: Retained<AnyObject>,
    /// Present only for standalone `from_bytes` players that own & delete their temp file on `Drop`.
    owned_temp_path: Option<PathBuf>,
    looped: bool,
    muted: bool,
    rate: f32,
    trim_start_ms: u32,
    trim_end_ms: u32,
    paused: bool,
    ended: bool,
    /// Guard against asynchronous `seekToTime` reporting stale end-of-item timestamps on the next poll.
    seek_pending: bool,
    /// Host timestamp (`CACurrentMediaTime`) when `seek_pending` was armed.
    seek_started_host_s: f64,
}

impl MacVideoPlayer {
    /// Create a new native video player directly from a cached local video file on disk.
    ///
    /// Does NOT delete `path` on [`Drop`] (callers manage shared temp file lifetimes).
    /// Starts paused until [`play_from_start`] or `set_paused(false)` is called.
    pub fn from_file(path: &Path, looped: bool, muted: bool) -> Result<Self, String> {
        if !path.is_file() {
            return Err(format!("视频文件不存在: {}", path.display()));
        }
        Self::from_path_inner(path, None, looped, muted)
    }

    /// Create a new native video player from in-memory MP4/MOV/M4V bytes.
    ///
    /// Writes bytes to a unique temporary file (cleaned up automatically on [`Drop`]) so
    /// `AVPlayer` can stream with zero full-file decode overhead. Starts paused until
    /// [`play_from_start`] or `set_paused(false)` is called.
    pub fn from_bytes(bytes: &[u8], ext: &str, looped: bool, muted: bool) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("视频数据为空".to_string());
        }

        let clean_ext: String = ext
            .trim()
            .trim_start_matches('.')
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .take(8)
            .collect();
        let ext_final = if clean_ext.is_empty() {
            "mp4"
        } else {
            clean_ext.as_str()
        };

        let temp_path = std::env::temp_dir().join(format!(
            "telluma-video-{}-{}.{ext_final}",
            std::process::id(),
            Uuid::new_v4()
        ));
        fs::write(&temp_path, bytes)
            .map_err(|e| format!("无法写入视频播放临时文件: {e}"))?;

        let init_result = Self::from_path_inner(&temp_path, Some(temp_path.clone()), looped, muted);
        if init_result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        init_result
    }

    fn from_path_inner(
        path: &Path,
        owned_temp_path: Option<PathBuf>,
        looped: bool,
        muted: bool,
    ) -> Result<Self, String> {
        autoreleasepool(|_| -> Result<Self, String> {
            let url = file_url_for_path(path)?;

            // Build AVPlayerItem
            let item_cls = AnyClass::get(c"AVPlayerItem")
                .ok_or_else(|| "AVPlayerItem 类不可用".to_string())?;
            let player_item: Option<Retained<AnyObject>> =
                unsafe { msg_send![item_cls, playerItemWithURL: &*url] };
            let player_item =
                player_item.ok_or_else(|| "无法创建 AVPlayerItem".to_string())?;

            // Build pixelBufferAttributes = @{ kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA) }
            let ns_num_cls =
                AnyClass::get(c"NSNumber").ok_or_else(|| "NSNumber 类不可用".to_string())?;
            let fmt_num: Option<Retained<AnyObject>> = unsafe {
                msg_send![ns_num_cls, numberWithUnsignedInt: K_CV_PIXEL_FORMAT_TYPE_32BGRA]
            };
            let fmt_num = fmt_num.ok_or_else(|| "无法创建像素格式 NSNumber".to_string())?;

            let ns_dict_cls = AnyClass::get(c"NSDictionary")
                .ok_or_else(|| "NSDictionary 类不可用".to_string())?;
            let fmt_key = unsafe { kCVPixelBufferPixelFormatTypeKey };
            let attrs: Option<Retained<AnyObject>> = unsafe {
                msg_send![ns_dict_cls, dictionaryWithObject: &*fmt_num, forKey: fmt_key]
            };
            let attrs = attrs.ok_or_else(|| "无法创建像素缓冲属性字典".to_string())?;

            // Build AVPlayerItemVideoOutput & attach to AVPlayerItem
            let output_cls = AnyClass::get(c"AVPlayerItemVideoOutput")
                .ok_or_else(|| "AVPlayerItemVideoOutput 类不可用".to_string())?;
            let alloc: Allocated<AnyObject> = unsafe { msg_send![output_cls, alloc] };
            let video_output: Option<Retained<AnyObject>> =
                unsafe { msg_send![alloc, initWithPixelBufferAttributes: &*attrs] };
            let video_output =
                video_output.ok_or_else(|| "无法创建 AVPlayerItemVideoOutput".to_string())?;
            unsafe {
                let _: () = msg_send![&*player_item, addOutput: &*video_output];
            }

            // Build AVPlayer configured to pause cleanly at end of item
            let player_cls =
                AnyClass::get(c"AVPlayer").ok_or_else(|| "AVPlayer 类不可用".to_string())?;
            let player: Option<Retained<AnyObject>> =
                unsafe { msg_send![player_cls, playerWithPlayerItem: &*player_item] };
            let player = player.ok_or_else(|| "无法创建 AVPlayer".to_string())?;
            unsafe {
                let _: () =
                    msg_send![&*player, setActionAtItemEnd: AV_PLAYER_ACTION_AT_ITEM_END_PAUSE];
                let _: () = msg_send![&*player, setMuted: muted];
            }

            Ok(Self {
                player,
                player_item,
                video_output,
                owned_temp_path,
                looped,
                muted,
                rate: 1.0,
                trim_start_ms: 0,
                trim_end_ms: 0,
                paused: true,
                ended: false,
                seek_pending: false,
                seek_started_host_s: 0.0,
            })
        })
    }

    fn natural_duration_secs(&self) -> f64 {
        let dur: CMTime = unsafe { msg_send![&*self.player_item, duration] };
        if dur.is_numeric() {
            let s = unsafe { CMTimeGetSeconds(dur) };
            if s.is_finite() && s > 0.0 {
                return s;
            }
        }
        let asset: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.player_item, asset] };
        if let Some(asset) = asset {
            let adur: CMTime = unsafe { msg_send![&*asset, duration] };
            if adur.is_numeric() {
                let s = unsafe { CMTimeGetSeconds(adur) };
                if s.is_finite() && s > 0.0 {
                    return s;
                }
            }
        }
        0.0
    }

    /// Decode a frame at `time_ms` via `AVAssetImageGenerator` into an sRGB GPUI [`RenderImage`]
    /// (capped to `MAX_POSTER_WIDTH`). Pass `exact = false` during interactive trim scrubbing for
    /// fast keyframe-friendly previews, and `exact = true` for final frame-accurate landing.
    pub fn frame_at_ms(&self, time_ms: u32, exact: bool) -> Option<Arc<RenderImage>> {
        autoreleasepool(|_| {
            let asset: Option<Retained<AnyObject>> =
                unsafe { msg_send![&*self.player_item, asset] };
            let asset = asset?;
            let gen_cls = AnyClass::get(c"AVAssetImageGenerator")?;
            let img_gen: Option<Retained<AnyObject>> =
                unsafe { msg_send![gen_cls, assetImageGeneratorWithAsset: &*asset] };
            let img_gen = img_gen?;
            let tol = if exact {
                CMTime::zero()
            } else {
                unsafe { CMTimeMakeWithSeconds(0.15, 600) }
            };
            unsafe {
                let _: () = msg_send![&*img_gen, setAppliesPreferredTrackTransform: true];
                let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: tol];
                let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: tol];
            }
            let target_time = if time_ms == 0 {
                CMTime::zero()
            } else {
                let dur_s = self.natural_duration_secs();
                let clamped = if dur_s > 0.0 {
                    (time_ms as f64 / 1000.0).clamp(0.0, (dur_s - 0.02).max(0.0))
                } else {
                    time_ms as f64 / 1000.0
                };
                unsafe { CMTimeMakeWithSeconds(clamped, 600) }
            };
            let cg_image = copy_cg_image_at(&img_gen, target_time)
                .or_else(|| {
                    unsafe {
                        let inf = CMTime::positive_infinity();
                        let _: () = msg_send![&*img_gen, setRequestedTimeToleranceBefore: inf];
                        let _: () = msg_send![&*img_gen, setRequestedTimeToleranceAfter: inf];
                    }
                    copy_cg_image_at(&img_gen, target_time)
                })
                .or_else(|| copy_cg_image_at(&img_gen, CMTime::zero()))?;
            render_cg_image_to_render_image(cg_image.0)
        })
    }

    /// Extract the effective start frame (`trim_start_ms`, clamped to duration) so play-mode step
    /// reveals display the real start frame during the 200ms fade-in lead-in instead of flashing
    /// the 95% end-frame poster.
    pub fn first_frame(&self) -> Option<Arc<RenderImage>> {
        let dur_s = self.natural_duration_secs();
        let start_ms = if dur_s > 0.0 {
            let (start_s, _) =
                effective_trim_bounds_secs(dur_s, self.trim_start_ms, self.trim_end_ms);
            (start_s * 1000.0).round().clamp(0.0, u32::MAX as f64) as u32
        } else {
            self.trim_start_ms
        };
        self.frame_at_ms(start_ms, true)
    }

    /// Pause playback, seek to `time_ms`, and return a decoded preview frame for trim scrubbing.
    pub fn seek_paused_to_ms(&mut self, time_ms: u32, exact: bool) -> Option<Arc<RenderImage>> {
        self.paused = true;
        self.ended = false;
        self.seek_pending = false;
        let dur_s = self.natural_duration_secs();
        let clamped_s = if dur_s > 0.0 {
            (time_ms as f64 / 1000.0).clamp(0.0, (dur_s - 0.02).max(0.0))
        } else {
            time_ms as f64 / 1000.0
        };
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![&*self.player, pause];
            let t = CMTimeMakeWithSeconds(clamped_s, 600);
            let tol = if exact {
                CMTime::zero()
            } else {
                CMTimeMakeWithSeconds(0.15, 600)
            };
            let _: () = msg_send![
                &*self.player,
                seekToTime: t,
                toleranceBefore: tol,
                toleranceAfter: tol
            ];
        });
        self.frame_at_ms(time_ms, exact)
    }

    /// Current playback head timestamp in milliseconds.
    pub fn current_time_ms(&self) -> u32 {
        if self.seek_pending {
            return self.trim_start_ms;
        }
        autoreleasepool(|_| {
            let cur: CMTime = unsafe { msg_send![&*self.player_item, currentTime] };
            if cur.is_numeric() {
                let s = unsafe { CMTimeGetSeconds(cur) };
                if s.is_finite() && s >= 0.0 {
                    return (s * 1000.0).round().clamp(0.0, u32::MAX as f64) as u32;
                }
            }
            self.trim_start_ms
        })
    }

    /// Seek cleanly to the clamped effective trim start and start playback at `rate`.
    pub fn play_from_start(&mut self) {
        self.paused = false;
        self.ended = false;
        self.seek_pending = true;
        self.seek_started_host_s = unsafe { CACurrentMediaTime() };
        let dur_s = self.natural_duration_secs();
        let start_secs = if dur_s > 0.0 {
            effective_trim_bounds_secs(dur_s, self.trim_start_ms, self.trim_end_ms).0
        } else {
            self.trim_start_ms as f64 / 1000.0
        };
        let rate = self.rate;
        autoreleasepool(|_| unsafe {
            let zero = CMTime::zero();
            let target = if start_secs > 0.0 {
                CMTimeMakeWithSeconds(start_secs, 600)
            } else {
                zero
            };
            let _: () = msg_send![&*self.player, pause];
            let _: () = msg_send![
                &*self.player,
                seekToTime: target,
                toleranceBefore: zero,
                toleranceAfter: zero
            ];
            let _: () = msg_send![&*self.player, setRate: rate];
        });
    }

    /// Pause or resume playback at the configured `rate`. Resuming an ended clip replays from `trim_start_ms`.
    pub fn set_paused(&mut self, paused: bool) {
        if paused {
            self.paused = true;
            autoreleasepool(|_| unsafe {
                let _: () = msg_send![&*self.player, pause];
            });
        } else if self.ended {
            self.play_from_start();
        } else {
            let dur_s = self.natural_duration_secs();
            let (start_s, end_s) =
                effective_trim_bounds_secs(dur_s, self.trim_start_ms, self.trim_end_ms);
            let cur_s = self.current_time_ms() as f64 / 1000.0;
            if dur_s > 0.0 && (cur_s < start_s - 0.05 || cur_s >= end_s - 0.04) {
                self.play_from_start();
                return;
            }
            self.paused = false;
            let rate = self.rate;
            autoreleasepool(|_| unsafe {
                let _: () = msg_send![&*self.player, setRate: rate];
            });
        }
    }

    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_looped(&mut self, looped: bool) {
        self.looped = looped;
        if looped && self.ended && !self.paused {
            self.play_from_start();
        }
    }

    pub const fn is_looped(&self) -> bool {
        self.looped
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![&*self.player, setMuted: muted];
        });
    }

    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn set_rate(&mut self, rate: f32) {
        let clamped = if rate.is_finite() {
            rate.clamp(0.25, 4.0)
        } else {
            1.0
        };
        self.rate = clamped;
        if !self.paused && !self.ended {
            autoreleasepool(|_| unsafe {
                let _: () = msg_send![&*self.player, setRate: clamped];
            });
        }
    }

    #[cfg(test)]
    pub const fn rate(&self) -> f32 {
        self.rate
    }

    pub fn set_trim(&mut self, trim_start_ms: u32, trim_end_ms: u32) {
        self.trim_start_ms = trim_start_ms;
        self.trim_end_ms = trim_end_ms;
        if !self.paused && !self.ended {
            let dur_s = self.natural_duration_secs();
            let (start_s, end_s) =
                effective_trim_bounds_secs(dur_s, self.trim_start_ms, self.trim_end_ms);
            let cur_s = self.current_time_ms() as f64 / 1000.0;
            if dur_s > 0.0 && (cur_s < start_s - 0.05 || cur_s >= end_s - 0.03) {
                self.play_from_start();
            }
        }
    }

    pub const fn has_ended(&self) -> bool {
        self.ended
    }

    /// Poll `AVPlayerItemVideoOutput` for a newly decoded video frame at the current display time.
    ///
    /// Copies `CVPixelBuffer` BGRA pixels cleanly (handling arbitrary `bytes_per_row` stride
    /// padding) into a GPUI straight-alpha BGRA [`RenderImage`]. Also detects end-of-item / trim-end
    /// and either seamlessly loops or holds the final frame depending on [`Self::is_looped`].
    pub fn poll_frame(&mut self) -> Option<Arc<RenderImage>> {
        autoreleasepool(|_| {
            // Stop spinning the render loop immediately if AVPlayerItem fails to load/decode.
            let status: isize = unsafe { msg_send![&*self.player_item, status] };
            if status == AV_PLAYER_ITEM_STATUS_FAILED {
                self.ended = true;
                self.paused = true;
                self.seek_pending = false;
                return None;
            }

            let host_time = unsafe { CACurrentMediaTime() };
            let item_time: CMTime =
                unsafe { msg_send![&*self.video_output, itemTimeForHostTime: host_time] };

            let mut frame = None;
            if item_time.is_numeric() {
                let has_new: bool = unsafe {
                    msg_send![&*self.video_output, hasNewPixelBufferForItemTime: item_time]
                };
                if has_new {
                    let raw_pb: *mut CVBufferOpaque = unsafe {
                        msg_send![
                            &*self.video_output,
                            copyPixelBufferForItemTime: item_time,
                            itemTimeForDisplay: std::ptr::null_mut::<CMTime>()
                        ]
                    };
                    if !raw_pb.is_null() {
                        let pb = OwnedPixelBuffer(raw_pb.cast());
                        frame = pixel_buffer_to_render_image(pb.0);
                    }
                }
            }

            // Detect end-of-item / trim-end cleanly for Loop vs Hold behavior.
            if !self.paused && !self.ended {
                let dur: CMTime = unsafe { msg_send![&*self.player_item, duration] };
                let cur: CMTime = unsafe { msg_send![&*self.player_item, currentTime] };
                let player_rate: f32 = unsafe { msg_send![&*self.player, rate] };
                if dur.is_numeric() && cur.is_numeric() {
                    let dur_s = unsafe { CMTimeGetSeconds(dur) };
                    let cur_s = unsafe { CMTimeGetSeconds(cur) };
                    let (start_s, end_s) =
                        effective_trim_bounds_secs(dur_s, self.trim_start_ms, self.trim_end_ms);
                    let seek_elapsed_s = (host_time - self.seek_started_host_s).max(0.0);
                    if evaluate_trim_eof_state(
                        &mut self.seek_pending,
                        seek_elapsed_s,
                        cur_s,
                        start_s,
                        end_s,
                        dur_s,
                        player_rate,
                    ) {
                        if self.looped {
                            self.seek_pending = true;
                            self.seek_started_host_s = host_time;
                            let zero = CMTime::zero();
                            let target = if start_s > 0.0 {
                                unsafe { CMTimeMakeWithSeconds(start_s, 600) }
                            } else {
                                zero
                            };
                            let rate = self.rate;
                            unsafe {
                                let _: () = msg_send![&*self.player, pause];
                                let _: () = msg_send![
                                    &*self.player,
                                    seekToTime: target,
                                    toleranceBefore: zero,
                                    toleranceAfter: zero
                                ];
                                let _: () = msg_send![&*self.player, setRate: rate];
                            }
                        } else {
                            unsafe {
                                let _: () = msg_send![&*self.player, pause];
                            }
                            // Clamp visible frame back to `end_s` if a hitch overshot the trimmed tail.
                            if end_s < dur_s - 0.04 && cur_s > end_s + 0.02 {
                                let end_ms =
                                    (end_s * 1000.0).round().clamp(0.0, u32::MAX as f64) as u32;
                                if let Some(clamped_frame) = self.frame_at_ms(end_ms, true) {
                                    frame = Some(clamped_frame);
                                }
                            }
                            self.ended = true;
                        }
                    }
                }
            }

            frame
        })
    }
}

impl Drop for MacVideoPlayer {
    fn drop(&mut self) {
        autoreleasepool(|_| unsafe {
            let _: () = msg_send![&*self.player, pause];
            let _: () = msg_send![&*self.player_item, removeOutput: &*self.video_output];
            let _: () =
                msg_send![&*self.player, replaceCurrentItemWithPlayerItem: std::ptr::null::<AnyObject>()];
        });
        if let Some(path) = &self.owned_temp_path {
            let _ = fs::remove_file(path);
        }
    }
}

fn pixel_buffer_to_render_image(pb: *mut c_void) -> Option<Arc<RenderImage>> {
    let lock_status = unsafe { CVPixelBufferLockBaseAddress(pb, K_CV_PIXEL_BUFFER_LOCK_READ_ONLY) };
    if lock_status != 0 {
        return None;
    }

    let result = (|| {
        let w = unsafe { CVPixelBufferGetWidth(pb) };
        let h = unsafe { CVPixelBufferGetHeight(pb) };
        let stride = unsafe { CVPixelBufferGetBytesPerRow(pb) };
        let base = unsafe { CVPixelBufferGetBaseAddress(pb) };
        let row_bytes = w.checked_mul(4)?;
        if w == 0 || h == 0 || base.is_null() || stride < row_bytes {
            return None;
        }

        let total = row_bytes.checked_mul(h)?;
        let mut pixels = vec![0u8; total];
        if stride == row_bytes {
            let src = unsafe { std::slice::from_raw_parts(base, total) };
            pixels.copy_from_slice(src);
        } else {
            for y in 0..h {
                let src_row = unsafe { std::slice::from_raw_parts(base.add(y * stride), row_bytes) };
                let dst_off = y * row_bytes;
                pixels[dst_off..dst_off + row_bytes].copy_from_slice(src_row);
            }
        }
        bgra_pixels_to_render_image(w as u32, h as u32, pixels)
    })();

    unsafe {
        CVPixelBufferUnlockBaseAddress(pb, K_CV_PIXEL_BUFFER_LOCK_READ_ONLY);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        fn CVPixelBufferCreate(
            allocator: *const c_void,
            width: usize,
            height: usize,
            pixel_format_type: u32,
            pixel_buffer_attributes: *const c_void,
            pixel_buffer_out: *mut *mut c_void,
        ) -> i32;
    }

    #[test]
    fn transformed_dimensions_handles_rotations() {
        let sz = OCGSize::new(1920.0, 1080.0);
        // Identity (0 deg)
        let id = OCGAffineTransform {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        };
        assert_eq!(transformed_dimensions(sz, id), (1920, 1080));

        // 90 deg clockwise (portrait phone video stored landscape)
        let rot90 = OCGAffineTransform {
            a: 0.0,
            b: 1.0,
            c: -1.0,
            d: 0.0,
            tx: 1080.0,
            ty: 0.0,
        };
        assert_eq!(transformed_dimensions(sz, rot90), (1080, 1920));

        // 180 deg
        let rot180 = OCGAffineTransform {
            a: -1.0,
            b: 0.0,
            c: 0.0,
            d: -1.0,
            tx: 1920.0,
            ty: 1080.0,
        };
        assert_eq!(transformed_dimensions(sz, rot180), (1920, 1080));

        // 270 deg
        let rot270 = OCGAffineTransform {
            a: 0.0,
            b: -1.0,
            c: 1.0,
            d: 0.0,
            tx: 0.0,
            ty: 1920.0,
        };
        assert_eq!(transformed_dimensions(sz, rot270), (1080, 1920));
    }

    #[test]
    fn pixel_buffer_to_render_image_strips_row_stride_padding_cleanly() {
        // Odd width 13x7 forces CoreVideo row stride > 13*4=52 (typically 64 bytes/row).
        let w = 13usize;
        let h = 7usize;
        let mut raw_pb: *mut c_void = std::ptr::null_mut();
        let rc = unsafe {
            CVPixelBufferCreate(
                std::ptr::null(),
                w,
                h,
                K_CV_PIXEL_FORMAT_TYPE_32BGRA,
                std::ptr::null(),
                &mut raw_pb,
            )
        };
        assert_eq!(rc, 0);
        assert!(!raw_pb.is_null());
        let pb = OwnedPixelBuffer(raw_pb);

        // Fill each pixel with deterministic BGRA pattern `(x*17, y*31, 0xAA, 0xFF)`.
        unsafe {
            assert_eq!(CVPixelBufferLockBaseAddress(pb.0, 0), 0);
            let stride = CVPixelBufferGetBytesPerRow(pb.0);
            assert!(stride >= w * 4);
            let base = CVPixelBufferGetBaseAddress(pb.0) as *mut u8;
            for y in 0..h {
                for x in 0..w {
                    let off = y * stride + x * 4;
                    *base.add(off) = (x * 17) as u8;
                    *base.add(off + 1) = (y * 31) as u8;
                    *base.add(off + 2) = 0xAA;
                    *base.add(off + 3) = 0xFF;
                }
            }
            CVPixelBufferUnlockBaseAddress(pb.0, 0);
        }

        let img = pixel_buffer_to_render_image(pb.0).expect("convert CVPixelBuffer to RenderImage");
        let sz = img.size(0);
        assert_eq!((sz.width.0, sz.height.0), (w as i32, h as i32));
        let bytes = img.as_bytes(0).expect("packed BGRA bytes");
        assert_eq!(bytes.len(), w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let off = (y * w + x) * 4;
                assert_eq!(
                    &bytes[off..off + 4],
                    &[(x * 17) as u8, (y * 31) as u8, 0xAA, 0xFF]
                );
            }
        }
    }

    #[test]
    fn evaluate_eof_state_handles_seek_pending_replay_and_loop_race() {
        let mut seek_pending = true;
        // Immediately after Replay or Loop seekToTime:0, AVPlayer may still report EOF timestamp.
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.05, 6.0, 0.0, 6.0, 6.0, 1.0));
        assert!(seek_pending, "seek_pending must stay true while cur_s is still at EOF");
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.10, 5.98, 0.0, 6.0, 6.0, 0.0));
        assert!(seek_pending);

        // Once the async seek lands near start, seek_pending clears cleanly without triggering EOF.
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.12, 0.02, 0.0, 6.0, 6.0, 1.0));
        assert!(!seek_pending);

        // Normal mid-clip playback does not trigger EOF.
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.5, 3.0, 0.0, 6.0, 6.0, 1.0));

        // Genuine end-of-item triggers EOF once seek_pending is false.
        assert!(evaluate_trim_eof_state(&mut seek_pending, 0.5, 5.995, 0.0, 6.0, 6.0, 1.0));
        assert!(evaluate_trim_eof_state(&mut seek_pending, 0.5, 5.98, 0.0, 6.0, 6.0, 0.0));

        // Trimmed end triggers EOF while AVPlayer is still actively running at >0 rate.
        let mut trimmed_seek = true;
        assert!(!evaluate_trim_eof_state(&mut trimmed_seek, 0.05, 4.5, 1.0, 4.5, 6.0, 1.5));
        assert!(trimmed_seek);
        assert!(!evaluate_trim_eof_state(&mut trimmed_seek, 0.08, 1.02, 1.0, 4.5, 6.0, 1.5));
        assert!(!trimmed_seek);
        assert!(!evaluate_trim_eof_state(&mut trimmed_seek, 0.2, 3.0, 1.0, 4.5, 6.0, 1.5));
        assert!(evaluate_trim_eof_state(&mut trimmed_seek, 0.3, 4.48, 1.0, 4.5, 6.0, 1.5));

        // Short 2x trimmed clip never wedges permanently if a hitch skips past the landing window.
        let mut short_seek = true;
        assert!(!evaluate_trim_eof_state(&mut short_seek, 0.10, 1.28, 1.0, 1.3, 6.0, 2.0));
        assert!(short_seek);
        assert!(evaluate_trim_eof_state(&mut short_seek, 0.40, 1.29, 1.0, 1.3, 6.0, 2.0));
        assert!(!short_seek);

        // Guard against NaN / tiny durations.
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.5, f64::NAN, 0.0, 6.0, 6.0, 1.0));
        assert!(!evaluate_trim_eof_state(&mut seek_pending, 0.5, 0.02, 0.0, 0.02, 0.02, 0.0));
    }

    #[test]
    fn mac_video_player_cleans_up_owned_temp_and_preserves_shared_file() {
        let mp4_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/guide/attention-zh.mp4");
        assert!(mp4_path.is_file(), "guide MP4 asset missing: {}", mp4_path.display());

        // `from_file` must NOT delete the shared source file on Drop, and must yield frame 0.
        let mut file_player =
            MacVideoPlayer::from_file(&mp4_path, false, true).expect("create player from file");
        assert!(file_player.owned_temp_path.is_none());
        file_player.set_rate(1.5);
        assert_eq!(file_player.rate(), 1.5);
        file_player.set_trim(500, 2200);
        let frame0 = file_player
            .first_frame()
            .expect("first_frame should decode trimmed start frame");
        assert!(frame0.size(0).width.0 > 0 && frame0.size(0).height.0 > 0);
        let scrubbed = file_player
            .seek_paused_to_ms(1200, false)
            .expect("seek_paused_to_ms should decode scrub preview frame");
        assert!(scrubbed.size(0).width.0 > 0 && scrubbed.size(0).height.0 > 0);
        let poster_png =
            extract_video_frame_png(&mp4_path, 1800).expect("extract trimmed poster PNG");
        assert!(poster_png.starts_with(b"\x89PNG\r\n\x1a\n"));
        drop(file_player);
        assert!(mp4_path.is_file(), "from_file must not delete caller-managed file on Drop");

        // `from_bytes` writes an owned temp file and deletes it cleanly on Drop.
        let bytes = fs::read(&mp4_path).expect("read test mp4");
        let player = MacVideoPlayer::from_bytes(&bytes, "mp4", false, true).expect("create player");
        let temp_path = player
            .owned_temp_path
            .clone()
            .expect("from_bytes must track owned temp path");
        assert!(temp_path.is_file(), "temp video file should exist while player is alive");
        drop(player);
        assert!(!temp_path.exists(), "temp video file must be deleted on Drop");
    }
}
