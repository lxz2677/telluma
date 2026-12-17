//! Cross-platform geometry, text-decoration metrics, and pixel/PNG helpers shared across all OS backends.
//!
//! Contains zero OS-specific APIs so macOS (`CoreGraphics`/`AppKit`) and future backends
//! (e.g. Windows `Direct2D`/`DirectWrite`/`Win32`) produce identical layout, padding, and pixels.

use std::sync::Arc;

use gpui::RenderImage;
use image::{ColorType, Frame, ImageEncoder, RgbaImage, codecs::png::PngEncoder};

use super::DrawTextAlign;

/// Maximum pixel dimension allowed for a single baked GPU texture (safely within Metal / D3D limits).
pub const MAX_TEXTURE_DIM: usize = 4096;

/// Quarter-circle cubic-Bezier constant `4 * (sqrt(2) - 1) / 3` for smooth rounded rectangles & ellipses.
pub const KAPPA: f64 = 0.552_284_749_8;

/// Compute the largest exact integer-pixel `ratio_w:ratio_h` rectangle centered inside a screen's
/// usable area.
///
/// Floors to an integer multiple of `ratio_w × ratio_h` logical pixels so window recording tools
/// (OBS, Screen Studio) capture a mathematically exact aspect ratio with zero 1px rounding artifacts.
pub fn compute_max_aspect_rect(
    visible_x: f64,
    visible_y: f64,
    visible_w: f64,
    visible_h: f64,
    ratio_w: u32,
    ratio_h: u32,
) -> (f64, f64, f64, f64) {
    let rw = ratio_w.max(1) as f64;
    let rh = ratio_h.max(1) as f64;
    let k = (visible_w / rw)
        .floor()
        .min((visible_h / rh).floor())
        .max(1.0);
    let w = rw * k;
    let h = rh * k;
    let x = (visible_x + (visible_w - w) * 0.5).round();
    let y = (visible_y + (visible_h - h) * 0.5).round();
    (x, y, w, h)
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
    compute_max_aspect_rect(visible_x, visible_y, visible_w, visible_h, 16, 9)
}

/// Compute the largest exact integer-pixel `9:16` portrait rectangle centered inside a screen's
/// usable area.
///
/// Floors to an integer multiple of `9 × 16` logical pixels so vertical short-video recording tools
/// capture a mathematically exact `9:16` frame with zero 1px rounding artifacts.
pub fn compute_max_9_16_rect(
    visible_x: f64,
    visible_y: f64,
    visible_w: f64,
    visible_h: f64,
) -> (f64, f64, f64, f64) {
    compute_max_aspect_rect(visible_x, visible_y, visible_w, visible_h, 9, 16)
}

/// Compute top-down `(offset_x, offset_y_from_top, width, height)` for reframing the Presenter
/// window inside a display's usable bounds (`visible_w × visible_h`).
///
/// Backends translate `(offset_x, offset_y_from_top)` into their native screen coordinate space
/// (top-down directly on Win32; flipped vertically for bottom-up AppKit `visibleFrame`).
pub fn compute_presenter_reframe_rect(
    visible_w: f64,
    visible_h: f64,
    target_w: f64,
    target_h: f64,
    anchor_top_center: bool,
) -> (f64, f64, f64, f64) {
    let max_w = if anchor_top_center {
        (visible_w - 24.0).max(320.0)
    } else {
        (visible_w * 0.92).max(640.0).min(visible_w)
    };
    let max_h = if anchor_top_center {
        (visible_h - 24.0).max(104.0)
    } else {
        (visible_h * 0.90).max(460.0).min(visible_h)
    };
    let w = target_w.min(max_w).max(320.0);
    let h = target_h.min(max_h).max(104.0);
    let offset_x = ((visible_w - w) * 0.5).round();
    let offset_y_from_top = if anchor_top_center {
        8.0
    } else {
        ((visible_h - h) * 0.5).round()
    };
    (offset_x, offset_y_from_top, w, h)
}

/// Compute extra transparent padding and total logical texture dimensions needed so a rotated
/// `(world_w × world_h)` surface never clips its corners.
pub fn rotated_surface_padding(world_w: f32, world_h: f32, rotation_deg: f32) -> (f32, f32, f32, f32) {
    let (pad_x, pad_y) = if rotation_deg.abs() > 0.01 {
        let rad = rotation_deg.to_radians();
        let cos = rad.cos().abs();
        let sin = rad.sin().abs();
        let rot_w = world_w * cos + world_h * sin;
        let rot_h = world_w * sin + world_h * cos;
        (
            ((rot_w - world_w) * 0.5).ceil() + 2.0,
            ((rot_h - world_h) * 0.5).ceil() + 2.0,
        )
    } else {
        (0.0, 0.0)
    };
    (pad_x, pad_y, world_w + pad_x * 2.0, world_h + pad_y * 2.0)
}

/// Clamp logical `(world_w × world_h)` at `scale` into GPU-safe pixel dimensions (`<= MAX_TEXTURE_DIM`)
/// while preserving exact aspect ratio, returning `(px_w, px_h, eff_scale_x, eff_scale_y)`.
pub fn clamped_bitmap_dimensions(world_w: f32, world_h: f32, scale: f32) -> (usize, usize, f64, f64) {
    let raw_w = ((world_w as f64 * scale as f64) - 1e-4).ceil().max(1.0);
    let raw_h = ((world_h as f64 * scale as f64) - 1e-4).ceil().max(1.0);
    let clamp_ratio = (MAX_TEXTURE_DIM as f64 / raw_w.max(raw_h)).min(1.0);
    let px_w = ((raw_w * clamp_ratio).round() as usize).clamp(1, MAX_TEXTURE_DIM);
    let px_h = ((raw_h * clamp_ratio).round() as usize).clamp(1, MAX_TEXTURE_DIM);
    let eff_scale_x = px_w as f64 / world_w as f64;
    let eff_scale_y = px_h as f64 / world_h as f64;
    (px_w, px_h, eff_scale_x, eff_scale_y)
}

/// Convert a UTF-8 byte index into a UTF-16 code-unit offset (shared by CoreText & DirectWrite).
pub fn utf8_to_utf16_offset(s: &str, byte_idx: usize) -> isize {
    s[..byte_idx].encode_utf16().count() as isize
}

/// Compute horizontal line offset relative to box `x` for [`DrawTextAlign`].
pub fn text_line_x_offset(align: DrawTextAlign, line_w: f32) -> f32 {
    match align {
        DrawTextAlign::Left => 0.0,
        DrawTextAlign::Center(box_w) => ((box_w - line_w) * 0.5).max(0.0),
        DrawTextAlign::Right(box_w) => box_w - line_w,
    }
}

/// Inline rounded pill-badge geometry relative to baseline (`y_below_baseline` is distance below baseline).
#[derive(Debug, Clone, Copy)]
pub struct InlinePillGeometry {
    pub x: f64,
    pub y_below_baseline: f64,
    pub w: f64,
    pub h: f64,
    pub radius: f64,
    pub border_width: f64,
}

/// Compute shared visual metrics for an inline bordered URL pill badge spanning `[x0, x1]`.
pub fn inline_pill_geometry(ascent: f32, descent: f32, x0: f64, x1: f64) -> InlinePillGeometry {
    let pad_x = (ascent as f64 * 0.28).clamp(4.0, 6.0);
    let h = (ascent as f64 * 0.76 + descent as f64 * 0.78 + 2.8).max(12.0);
    InlinePillGeometry {
        x: x0 - pad_x,
        y_below_baseline: (descent as f64 * 0.78) + 1.4,
        w: (x1 - x0) + pad_x * 2.0,
        h,
        radius: (h * 0.28).clamp(4.5, 6.0),
        border_width: 0.85,
    }
}

/// Underline stroke opacity multiplier (brighter on pure-white links over dark surfaces).
pub fn underline_alpha_factor(rgba: [f32; 4]) -> f64 {
    if rgba[0] > 0.95 && rgba[1] > 0.95 && rgba[2] > 0.95 {
        0.48
    } else {
        0.34
    }
}

/// Convert premultiplied RGBA8 bitmap bytes in-place into straight-alpha RGBA8 format.
pub fn unpremultiply_rgba_in_place(bytes: &mut [u8]) {
    for px in bytes.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            let a_u32 = a as u32;
            let half = a_u32 >> 1;
            px[0] = ((px[0] as u32 * 255 + half) / a_u32).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + half) / a_u32).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + half) / a_u32).min(255) as u8;
        }
    }
}

/// Convert premultiplied RGBA8 bitmap bytes in-place into GPUI's straight-alpha BGRA8 format.
pub fn premultiplied_rgba_to_straight_bgra(bytes: &mut [u8]) {
    for px in bytes.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a == 255 {
            px.swap(0, 2);
        } else {
            let a_u32 = a as u32;
            let half = a_u32 >> 1;
            let r = ((px[0] as u32 * 255 + half) / a_u32).min(255) as u8;
            let g = ((px[1] as u32 * 255 + half) / a_u32).min(255) as u8;
            let b = ((px[2] as u32 * 255 + half) / a_u32).min(255) as u8;
            px[0] = b;
            px[1] = g;
            px[2] = r;
        }
    }
}

/// Decode an encoded raster image (PNG/JPEG/WebP/GIF/BMP) into a GPUI straight-alpha BGRA
/// [`RenderImage`] and return `(image, width, height)`.
pub fn decode_raster_image(bytes: &[u8]) -> Option<(Arc<RenderImage>, u32, u32)> {
    let mut rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    for px in rgba.as_mut().chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Some((Arc::new(RenderImage::new(vec![Frame::new(rgba)])), w, h))
}

/// Build an empty transparent GPUI [`RenderImage`] of size `w × h`.
pub fn empty_render_image(w: u32, h: u32) -> Arc<RenderImage> {
    let bytes = vec![0u8; (w * h * 4) as usize];
    let img = RgbaImage::from_raw(w, h, bytes).expect("empty image dimensions match");
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

/// Wrap tightly packed straight-alpha BGRA8 pixel bytes (`w * h * 4`) into a GPUI [`RenderImage`].
pub fn bgra_pixels_to_render_image(w: u32, h: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    if w == 0 || h == 0 {
        return None;
    }
    let img = RgbaImage::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(img)])))
}

/// Encode straight-alpha RGBA8 pixel bytes (`w * h * 4`) into a standard PNG byte buffer.
pub fn encode_rgba8_to_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) {
        return None;
    }
    let mut out = Vec::with_capacity((w * h) as usize / 4);
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(rgba, w, h, ColorType::Rgba8.into())
        .ok()?;
    Some(out)
}

/// Encode a straight-alpha BGRA8 [`RenderImage`] (frame 0) directly into a standard RGBA8 PNG buffer.
pub fn bgra_render_image_to_png(image: &RenderImage) -> Option<Vec<u8>> {
    let sz = image.size(0);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    let bgra = image.as_bytes(0)?;
    let mut rgba = bgra.to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    encode_rgba8_to_png(&rgba, w, h)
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

    #[test]
    fn compute_max_9_16_rect_fits_and_centers_exact_ratio_across_display_shapes() {
        // 16:10 MacBook 14" usable area (1512x944) -> height-limited exact 9:16 (531x944).
        let (x, y, w, h) = compute_max_9_16_rect(0.0, 40.0, 1512.0, 944.0);
        assert_eq!((w as u32, h as u32), (531, 944));
        assert_eq!(w as u32 * 16, h as u32 * 9);
        assert_eq!(x, 491.0);
        assert_eq!(y, 40.0);
        assert!(x >= 0.0 && x + w <= 1512.0);
        assert!(y >= 40.0 && y + h <= 40.0 + 944.0);

        // Ultrawide / 4K usable area (3440x1415) -> height-limited exact 9:16 (792x1408).
        let (ux, uy, uw, uh) = compute_max_9_16_rect(0.0, 25.0, 3440.0, 1415.0);
        assert_eq!((uw as u32, uh as u32), (792, 1408));
        assert_eq!(uw as u32 * 16, uh as u32 * 9);
        assert_eq!(ux, 1324.0);
        assert_eq!(uy, 29.0);
        assert!(ux >= 0.0 && ux + uw <= 3440.0);
        assert!(uy >= 25.0 && uy + uh <= 25.0 + 1415.0);

        // Vertical display (1080x1895, menu bar/dock trimmed) -> height-limited exact 9:16 (1062x1888).
        let (vx, vy, vw, vh) = compute_max_9_16_rect(0.0, 0.0, 1080.0, 1895.0);
        assert_eq!((vw as u32, vh as u32), (1062, 1888));
        assert_eq!(vw as u32 * 16, vh as u32 * 9);
        assert_eq!(vx, 9.0);
        assert_eq!(vy, 4.0);
        assert!(vx >= 0.0 && vx + vw <= 1080.0);
        assert!(vy >= 0.0 && vy + vh <= 1895.0);

        // Tall narrow vertical display (1080x2200) -> width-limited exact 9:16 (1080x1920).
        let (tx, ty, tw, th) = compute_max_9_16_rect(0.0, 0.0, 1080.0, 2200.0);
        assert_eq!((tw as u32, th as u32), (1080, 1920));
        assert_eq!(tw as u32 * 16, th as u32 * 9);
        assert_eq!(tx, 0.0);
        assert_eq!(ty, 140.0);
    }

    #[test]
    fn compute_presenter_reframe_rect_anchors_compact_and_full_cleanly() {
        let (cx, cy, cw, ch) = compute_presenter_reframe_rect(1512.0, 944.0, 680.0, 118.0, true);
        assert_eq!((cw, ch), (680.0, 118.0));
        assert_eq!(cx, 416.0);
        assert_eq!(cy, 8.0);

        let (fx, fy, fw, fh) = compute_presenter_reframe_rect(1512.0, 944.0, 1100.0, 720.0, false);
        assert_eq!((fw, fh), (1100.0, 720.0));
        assert_eq!(fx, 206.0);
        assert_eq!(fy, 112.0);
    }

    #[test]
    fn rotated_padding_clamped_dims_and_pixel_swizzle_behave_accurately() {
        let (px, py, tw, th) = rotated_surface_padding(340.0, 210.0, 0.0);
        assert_eq!((px, py, tw, th), (0.0, 0.0, 340.0, 210.0));

        let (rpx, rpy, rtw, rth) = rotated_surface_padding(340.0, 210.0, -2.5);
        assert!(rpx > 2.0 && rpy > 2.0);
        assert_eq!(rtw, 340.0 + rpx * 2.0);
        assert_eq!(rth, 210.0 + rpy * 2.0);

        let (pw, ph, sx, sy) = clamped_bitmap_dimensions(3000.0, 1500.0, 2.0);
        assert_eq!(pw, MAX_TEXTURE_DIM);
        assert_eq!(ph, 2048);
        assert!((sx - sy).abs() < 0.01);

        // Premultiplied RGBA `(r=100, g=50, b=0, a=128)` -> straight BGRA `(b=0, g=100, r=199, a=128)`
        let mut buf = [100u8, 50, 0, 128, 10, 20, 30, 255, 99, 88, 77, 0];
        premultiplied_rgba_to_straight_bgra(&mut buf);
        assert_eq!(&buf[0..4], &[0, 100, 199, 128]);
        assert_eq!(&buf[4..8], &[30, 20, 10, 255]);
        assert_eq!(&buf[8..12], &[0, 0, 0, 0]);

        assert_eq!(utf8_to_utf16_offset("A中😀", "A中".len()), 2);
        assert_eq!(utf8_to_utf16_offset("A中😀", "A中😀".len()), 4);
    }

    #[test]
    fn clamped_bitmap_dimensions_avoids_f32_ulp_ceil_drift_for_exact_9_16_scales() {
        for target_w in (360usize..=1440).step_by(9) {
            let scale = target_w as f32 / 720.0_f32;
            let (px_w, px_h, _, _) = clamped_bitmap_dimensions(720.0, 1280.0, scale);
            assert_eq!(
                px_w, target_w,
                "expected exact width {target_w} for scale {scale}, got {px_w}"
            );
            assert_eq!(
                px_w * 16,
                px_h * 9,
                "expected exact 9:16 bitmap for target_w={target_w}, got {px_w}x{px_h}"
            );
        }
    }
}
