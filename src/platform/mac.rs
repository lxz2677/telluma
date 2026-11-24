//! macOS native CoreText + CoreGraphics unified card & text surface baker.
//!
//! Renders world-space (`s = 1.0`) cards and labels once at Retina density (`2.0x` / `4.0x`)
//! into straight-alpha BGRA [`RenderImage`] textures so GPUI scales every card as a single
//! hardware-filtered Metal quad at 120 FPS with zero dual-renderer switching, zero glyph-atlas
//! thrashing, and zero subpixel flexbox jitter.

use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use core_foundation::attributed_string::CFMutableAttributedString;
use core_foundation::base::{CFRange, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_graphics::base::{
    kCGBitmapByteOrder32Little, kCGImageAlphaFirst, kCGImageAlphaLast,
    kCGImageAlphaPremultipliedLast, kCGRenderingIntentDefault,
};
use core_graphics::color::CGColor;
use core_graphics::color_space::CGColorSpace;
use core_graphics::context::{CGContext, CGLineCap, CGLineJoin, CGTextDrawingMode};
use core_graphics::data_provider::CGDataProvider;
use core_graphics::geometry::{CGAffineTransform, CGPoint, CGRect, CGSize};
use core_graphics::image::CGImage;
use core_graphics::path::CGPath;
use core_text::font::{
    self as ct_font, CTFont, kCTFontEmphasizedSystemFontType, kCTFontSystemFontType,
    kCTFontUserFixedPitchFontType,
};
use core_text::font_descriptor::{
    kCTFontItalicTrait, kCTFontTraitsAttribute, kCTFontWeightTrait,
};
use core_text::framesetter::CTFramesetter;
use core_text::line::CTLine;
use core_text::string_attributes::{kCTFontAttributeName, kCTForegroundColorAttributeName};
use gpui::{Hsla, RenderImage, Rgba, Window};
use image::{ColorType, Frame, ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use objc2::{AnyThread, MainThreadMarker};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSColor, NSColorSpace, NSCursor, NSFloatingWindowLevel, NSImage,
    NSNormalWindowLevel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_foundation::{CGFloat, CGPoint as OCGPoint, CGRect as OCGRect, CGSize as OCGSize};
use objc2_foundation::{
    NSData, NSLocale, NSNotification, NSNotificationCenter, NSOperationQueue, NSString,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::engine::{Rect, aspect_fit_rect};

use super::{
    BakedSurface, DrawOp, DrawTextAlign, RasterizedText, TextRasterSpec, TextSpanStyle,
    compute_max_16_9_rect,
};

/// Maximum pixel dimension allowed for a single baked GPU texture (safely within Metal limits).
const MAX_TEXTURE_DIM: usize = 4096;
/// Quarter-circle cubic-Bezier constant `4 * (sqrt(2) - 1) / 3` for smooth rounded rectangles.
const KAPPA: f64 = 0.552_284_749_8;

struct LaidOutText {
    base_font: CTFont,
    lines: Vec<CTLine>,
    /// `(u16_start, u16_end, fill_rgba, optional_pill_border_rgba)`.
    bg_ranges: Vec<(isize, isize, [f32; 4], Option<[f32; 4]>)>,
    strike_ranges: Vec<(isize, isize, [f32; 4])>,
    underline_ranges: Vec<(isize, isize, [f32; 4])>,
    world_w: f32,
    world_h: f32,
    line_height: f32,
}

/// Measure exact world-space `(width, height)` of a styled text block using CoreText.
pub fn measure_text_block(spec: &TextRasterSpec<'_>) -> (f32, f32) {
    let font_size = spec.font_size.max(1.0);
    let line_height = spec.line_height.max(font_size);

    if spec.text.is_empty() || spec.text.chars().all(|c| c == ' ' || c == '\t') {
        let w = spec.max_width.unwrap_or(font_size * 0.5).max(1.0);
        return (w, line_height.ceil().max(1.0));
    }

    match layout_text(
        spec.text,
        spec.mono,
        font_size,
        spec.font_weight,
        line_height,
        spec.color,
        spec.max_width,
        spec.spans,
    ) {
        Some(laid) => (laid.world_w, laid.world_h),
        None => (spec.max_width.unwrap_or(1.0), line_height.ceil().max(1.0)),
    }
}

/// Measure `(width, height)` AND exact per-line local bounding [`Rect`]s for queried UTF-8 byte ranges.
pub fn measure_text_block_with_span_rects(
    spec: &TextRasterSpec<'_>,
    query_ranges: &[std::ops::Range<usize>],
    align: DrawTextAlign,
) -> (f32, f32, Vec<(usize, Rect)>) {
    let font_size = spec.font_size.max(1.0);
    let line_height = spec.line_height.max(font_size);

    if spec.text.is_empty() || spec.text.chars().all(|c| c == ' ' || c == '\t') {
        let w = spec.max_width.unwrap_or(font_size * 0.5).max(1.0);
        return (w, line_height.ceil().max(1.0), Vec::new());
    }

    let Some(laid) = layout_text(
        spec.text,
        spec.mono,
        font_size,
        spec.font_weight,
        line_height,
        spec.color,
        spec.max_width,
        spec.spans,
    ) else {
        return (
            spec.max_width.unwrap_or(1.0),
            line_height.ceil().max(1.0),
            Vec::new(),
        );
    };

    if query_ranges.is_empty() {
        return (laid.world_w, laid.world_h, Vec::new());
    }

    let u16_queries: Vec<(usize, isize, isize)> = query_ranges
        .iter()
        .enumerate()
        .filter_map(|(q_idx, range)| {
            let s = range.start.min(spec.text.len());
            let e = range.end.min(spec.text.len());
            if s < e && spec.text.is_char_boundary(s) && spec.text.is_char_boundary(e) {
                let u0 = utf8_to_utf16_offset(spec.text, s);
                let u1 = utf8_to_utf16_offset(spec.text, e);
                (u1 > u0).then_some((q_idx, u0, u1))
            } else {
                None
            }
        })
        .collect();

    let mut rects = Vec::new();
    for (line_idx, line) in laid.lines.iter().enumerate() {
        let line_range = line.get_string_range();
        let line_start = line_range.location;
        let line_end = line_range.location + line_range.length;
        let top_y = line_idx as f32 * laid.line_height;
        let lw = line.get_typographic_bounds().width as f32;
        let line_x_off = match align {
            DrawTextAlign::Left => 0.0,
            DrawTextAlign::Center(box_w) => ((box_w - lw) * 0.5).max(0.0),
            DrawTextAlign::Right(box_w) => box_w - lw,
        };

        for &(q_idx, q_start, q_end) in &u16_queries {
            let s = q_start.max(line_start);
            let e = q_end.min(line_end);
            if s < e {
                let x0 = line_x_off + line.get_string_offset_for_string_index(s) as f32;
                let x1 = line_x_off + line.get_string_offset_for_string_index(e) as f32;
                if x1 > x0 {
                    rects.push((q_idx, Rect::new(x0, top_y, x1 - x0, laid.line_height)));
                }
            }
        }
    }

    (laid.world_w, laid.world_h, rects)
}

/// Bake a standalone world-space (`s = 1.0`) styled text block into a GPU-ready [`RenderImage`].
pub fn rasterize_text_block(spec: &TextRasterSpec<'_>) -> Option<RasterizedText> {
    let font_size = spec.font_size.max(1.0);
    let line_height = spec.line_height.max(font_size);
    let scale = spec.scale.clamp(1.0, 4.0);

    if spec.text.is_empty() || spec.text.chars().all(|c| c == ' ' || c == '\t') {
        let w = spec.max_width.unwrap_or(font_size * 0.5).max(2.0);
        let h = line_height.ceil().max(1.0);
        return Some(RasterizedText {
            world_w: w,
            world_h: h,
            image: empty_render_image(2, 2),
        });
    }

    let laid = layout_text(
        spec.text,
        spec.mono,
        font_size,
        spec.font_weight,
        line_height,
        spec.color,
        spec.max_width,
        spec.spans,
    )?;

    let (px_w, px_h, bytes) = render_bitmap(laid.world_w, laid.world_h, scale, |ctx| {
        draw_laid_out_text(ctx, &laid, 0.0, 0.0, laid.world_h, None, DrawTextAlign::Left);
    });

    let img = RgbaImage::from_raw(px_w as u32, px_h as u32, bytes)?;
    Some(RasterizedText {
        world_w: laid.world_w,
        world_h: laid.world_h,
        image: Arc::new(RenderImage::new(vec![Frame::new(img)])),
    })
}

/// Bake a list of [`DrawOp`]s into a single GPU-ready straight-alpha BGRA [`BakedSurface`].
pub fn rasterize_surface(
    world_w: f32,
    world_h: f32,
    rotation_deg: f32,
    scale: f32,
    ops: &[DrawOp],
) -> Option<BakedSurface> {
    let world_w = world_w.max(1.0);
    let world_h = world_h.max(1.0);
    let scale = scale.clamp(1.0, 4.0);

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

    let tex_w = world_w + pad_x * 2.0;
    let tex_h = world_h + pad_y * 2.0;

    let (px_w, px_h, bytes) = render_bitmap(tex_w, tex_h, scale, |ctx| {
        ctx.save();
        if rotation_deg.abs() > 0.01 {
            // CoreGraphics is y-up, so clockwise screen rotation `rotation_deg` is `-rad` in CG.
            ctx.translate((tex_w * 0.5) as f64, (tex_h * 0.5) as f64);
            ctx.rotate(-(rotation_deg as f64).to_radians());
            ctx.translate(-(world_w * 0.5) as f64, -(world_h * 0.5) as f64);
        }
        draw_surface_ops(ctx, world_h, ops);
        ctx.restore();
    });

    let img = RgbaImage::from_raw(px_w as u32, px_h as u32, bytes)?;
    Some(BakedSurface {
        pad_x,
        pad_y,
        tex_w,
        tex_h,
        image: Arc::new(RenderImage::new(vec![Frame::new(img)])),
    })
}

fn draw_surface_ops(ctx: &CGContext, world_h: f32, ops: &[DrawOp]) {
    for op in ops {
        match op {
            DrawOp::RoundedRect {
                x,
                y,
                w,
                h,
                radius,
                fill,
                stroke,
            } => {
                let cg_y = world_h - y - h;
                if let Some(rgba) = fill {
                    ctx.set_rgb_fill_color(
                        rgba[0] as f64,
                        rgba[1] as f64,
                        rgba[2] as f64,
                        rgba[3] as f64,
                    );
                    trace_rounded_rect(
                        ctx,
                        *x as f64,
                        cg_y as f64,
                        *w as f64,
                        *h as f64,
                        *radius as f64,
                    );
                    ctx.fill_path();
                }
                if let Some((rgba, line_w)) = stroke {
                    let inset = (*line_w * 0.5) as f64;
                    let sw = (*w as f64 - inset * 2.0).max(0.5);
                    let sh = (*h as f64 - inset * 2.0).max(0.5);
                    let sr = (*radius as f64 - inset).max(0.0);
                    ctx.set_rgb_stroke_color(
                        rgba[0] as f64,
                        rgba[1] as f64,
                        rgba[2] as f64,
                        rgba[3] as f64,
                    );
                    ctx.set_line_width(*line_w as f64);
                    trace_rounded_rect(ctx, *x as f64 + inset, cg_y as f64 + inset, sw, sh, sr);
                    ctx.stroke_path();
                }
            }
            DrawOp::DashedRoundedRect {
                x,
                y,
                w,
                h,
                radius,
                fill,
                stroke: (rgba, line_w),
                dash,
            } => {
                let cg_y = world_h - y - h;
                if let Some(f) = fill {
                    ctx.set_rgb_fill_color(f[0] as f64, f[1] as f64, f[2] as f64, f[3] as f64);
                    trace_rounded_rect(
                        ctx,
                        *x as f64,
                        cg_y as f64,
                        *w as f64,
                        *h as f64,
                        *radius as f64,
                    );
                    ctx.fill_path();
                }
                let inset = (*line_w * 0.5) as f64;
                let sw = (*w as f64 - inset * 2.0).max(0.5);
                let sh = (*h as f64 - inset * 2.0).max(0.5);
                let sr = (*radius as f64 - inset).max(0.0);
                ctx.save();
                ctx.set_rgb_stroke_color(
                    rgba[0] as f64,
                    rgba[1] as f64,
                    rgba[2] as f64,
                    rgba[3] as f64,
                );
                ctx.set_line_width(*line_w as f64);
                ctx.set_line_cap(CGLineCap::CGLineCapRound);
                ctx.set_line_dash(0.0, &[dash[0] as f64, dash[1] as f64]);
                trace_rounded_rect(ctx, *x as f64 + inset, cg_y as f64 + inset, sw, sh, sr);
                ctx.stroke_path();
                ctx.restore();
            }
            DrawOp::Ellipse {
                cx,
                cy,
                rx,
                ry,
                stroke_color,
                stroke_width,
            } => {
                let cg_cy = (world_h - cy) as f64;
                let rx = (*rx).max(0.5) as f64;
                let ry = (*ry).max(0.5) as f64;
                let kx = rx * KAPPA;
                let ky = ry * KAPPA;
                let cx = *cx as f64;
                ctx.save();
                ctx.set_rgb_stroke_color(
                    stroke_color[0] as f64,
                    stroke_color[1] as f64,
                    stroke_color[2] as f64,
                    stroke_color[3] as f64,
                );
                ctx.set_line_width(*stroke_width as f64);
                ctx.begin_path();
                ctx.move_to_point(cx + rx, cg_cy);
                ctx.add_curve_to_point(cx + rx, cg_cy + ky, cx + kx, cg_cy + ry, cx, cg_cy + ry);
                ctx.add_curve_to_point(cx - kx, cg_cy + ry, cx - rx, cg_cy + ky, cx - rx, cg_cy);
                ctx.add_curve_to_point(cx - rx, cg_cy - ky, cx - kx, cg_cy - ry, cx, cg_cy - ry);
                ctx.add_curve_to_point(cx + kx, cg_cy - ry, cx + rx, cg_cy - ky, cx + rx, cg_cy);
                ctx.close_path();
                ctx.stroke_path();
                ctx.restore();
            }
            DrawOp::HLine {
                x1,
                x2,
                y,
                color,
                width,
            } => {
                let cg_y = (world_h - y) as f64;
                ctx.set_rgb_stroke_color(
                    color[0] as f64,
                    color[1] as f64,
                    color[2] as f64,
                    color[3] as f64,
                );
                ctx.set_line_width(*width as f64);
                ctx.begin_path();
                ctx.move_to_point(*x1 as f64, cg_y);
                ctx.add_line_to_point(*x2 as f64, cg_y);
                ctx.stroke_path();
            }
            DrawOp::Polyline {
                points,
                color,
                width,
            } => {
                if points.len() < 2 {
                    continue;
                }
                ctx.save();
                ctx.set_rgb_stroke_color(
                    color[0] as f64,
                    color[1] as f64,
                    color[2] as f64,
                    color[3] as f64,
                );
                ctx.set_line_width(*width as f64);
                ctx.set_line_cap(CGLineCap::CGLineCapRound);
                ctx.set_line_join(CGLineJoin::CGLineJoinRound);
                ctx.begin_path();
                ctx.move_to_point(points[0].0 as f64, (world_h - points[0].1) as f64);
                for &(px_x, px_y) in &points[1..] {
                    ctx.add_line_to_point(px_x as f64, (world_h - px_y) as f64);
                }
                ctx.stroke_path();
                ctx.restore();
            }
            DrawOp::Polygon { points, fill } => {
                if points.len() < 3 {
                    continue;
                }
                ctx.set_rgb_fill_color(
                    fill[0] as f64,
                    fill[1] as f64,
                    fill[2] as f64,
                    fill[3] as f64,
                );
                ctx.begin_path();
                ctx.move_to_point(points[0].0 as f64, (world_h - points[0].1) as f64);
                for &(px_x, px_y) in &points[1..] {
                    ctx.add_line_to_point(px_x as f64, (world_h - px_y) as f64);
                }
                ctx.close_path();
                ctx.fill_path();
            }
            DrawOp::Image {
                x,
                y,
                w,
                h,
                radius,
                image,
            } => {
                let sz = image.size(0);
                let iw = sz.width.0.max(0) as usize;
                let ih = sz.height.0.max(0) as usize;
                if iw > 0
                    && ih > 0
                    && let Some(bytes) = image.as_bytes(0)
                    && bytes.len() >= iw * ih * 4
                {
                    let (dx, dy, dw, dh) = aspect_fit_rect(*w, *h, iw as f32, ih as f32);
                    let draw_x = (*x + dx) as f64;
                    let draw_cg_y = (world_h - (*y + dy) - dh) as f64;
                    let draw_w = dw.max(1.0) as f64;
                    let draw_h = dh.max(1.0) as f64;

                    // SAFETY: `bytes` remains borrowed for the synchronous `draw_image` call
                    // inside this block before `cg_img` and `provider` are dropped.
                    let provider = unsafe { CGDataProvider::from_slice(bytes) };
                    let cs = CGColorSpace::create_device_rgb();
                    let cg_img = CGImage::new(
                        iw,
                        ih,
                        8,
                        32,
                        iw * 4,
                        &cs,
                        kCGBitmapByteOrder32Little | kCGImageAlphaFirst,
                        &provider,
                        true,
                        kCGRenderingIntentDefault,
                    );
                    ctx.save();
                    trace_rounded_rect(ctx, draw_x, draw_cg_y, draw_w, draw_h, *radius as f64);
                    ctx.clip();
                    ctx.draw_image(
                        CGRect::new(&CGPoint::new(draw_x, draw_cg_y), &CGSize::new(draw_w, draw_h)),
                        &cg_img,
                    );
                    ctx.restore();
                }
            }
            DrawOp::EncodedImage {
                x,
                y,
                w,
                h,
                radius,
                bytes,
            } => {
                if let Ok(dyn_img) = image::load_from_memory(bytes) {
                    let rgba = dyn_img.to_rgba8();
                    let (iw, ih) = rgba.dimensions();
                    let raw = rgba.into_raw();
                    if iw > 0 && ih > 0 && raw.len() >= (iw * ih * 4) as usize {
                        let (dx, dy, dw, dh) = aspect_fit_rect(*w, *h, iw as f32, ih as f32);
                        let draw_x = (*x + dx) as f64;
                        let draw_cg_y = (world_h - (*y + dy) - dh) as f64;
                        let draw_w = dw.max(1.0) as f64;
                        let draw_h = dh.max(1.0) as f64;
                        // SAFETY: `raw` remains alive throughout the synchronous `draw_image` call.
                        let provider = unsafe { CGDataProvider::from_slice(&raw) };
                        let cs = CGColorSpace::create_device_rgb();
                        let cg_img = CGImage::new(
                            iw as usize,
                            ih as usize,
                            8,
                            32,
                            iw as usize * 4,
                            &cs,
                            kCGImageAlphaLast,
                            &provider,
                            true,
                            kCGRenderingIntentDefault,
                        );
                        ctx.save();
                        trace_rounded_rect(ctx, draw_x, draw_cg_y, draw_w, draw_h, *radius as f64);
                        ctx.clip();
                        ctx.draw_image(
                            CGRect::new(
                                &CGPoint::new(draw_x, draw_cg_y),
                                &CGSize::new(draw_w, draw_h),
                            ),
                            &cg_img,
                        );
                        ctx.restore();
                    }
                }
            }
            DrawOp::SubSurface {
                cx,
                cy,
                w,
                h,
                scale,
                rotation_deg,
                shadow,
                ops: sub_ops,
            } => {
                ctx.save();
                ctx.translate(*cx as f64, (world_h - *cy) as f64);
                if rotation_deg.abs() > 0.01 {
                    ctx.rotate(-(*rotation_deg as f64).to_radians());
                }
                ctx.scale(*scale as f64, *scale as f64);
                ctx.translate(-(*w * 0.5) as f64, -(*h * 0.5) as f64);
                if let Some((sh_rgba, dy, blur, radius)) = shadow {
                    ctx.save();
                    ctx.set_shadow_with_color(
                        CGSize::new(0.0, -(*dy as f64)),
                        *blur as f64,
                        &cg_color(*sh_rgba),
                    );
                    ctx.set_rgb_fill_color(
                        sh_rgba[0] as f64,
                        sh_rgba[1] as f64,
                        sh_rgba[2] as f64,
                        1.0,
                    );
                    // Inset by 1.5px so anti-aliased dark silhouette edges never bleed out around
                    // light borderless cards while still casting a smooth soft Gaussian shadow.
                    let inset = 1.5_f64;
                    trace_rounded_rect(
                        ctx,
                        inset,
                        inset,
                        (*w as f64 - inset * 2.0).max(1.0),
                        (*h as f64 - inset * 2.0).max(1.0),
                        (*radius as f64 - inset).max(0.0),
                    );
                    ctx.fill_path();
                    ctx.restore();
                }
                draw_surface_ops(ctx, *h, sub_ops);
                ctx.restore();
            }
            DrawOp::Text {
                x,
                y,
                max_width,
                clip_width,
                align,
                text,
                mono,
                font_size,
                font_weight,
                line_height,
                color,
                spans,
            } => {
                if text.is_empty() || text.chars().all(|c| c == ' ' || c == '\t') {
                    continue;
                }
                if let Some(laid) = layout_text(
                    text,
                    *mono,
                    (*font_size).max(1.0),
                    *font_weight,
                    (*line_height).max(*font_size),
                    *color,
                    *max_width,
                    spans,
                ) {
                    draw_laid_out_text(ctx, &laid, *x, *y, world_h, *clip_width, *align);
                }
            }
        }
    }
}

/// Bake a list of [`DrawOp`]s directly into a Retina PNG byte buffer (`world_w*scale × world_h*scale`).
pub fn rasterize_surface_png(
    world_w: f32,
    world_h: f32,
    scale: f32,
    ops: &[DrawOp],
) -> Option<Vec<u8>> {
    let baked = rasterize_surface(world_w, world_h, 0.0, scale, ops)?;
    let sz = baked.image.size(0);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    let bgra = baked.image.as_bytes(0)?;
    let mut rgba = bgra.to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let mut out = Vec::with_capacity((w * h) as usize / 4);
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(&rgba, w, h, ColorType::Rgba8.into())
        .ok()?;
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn layout_text(
    text: &str,
    mono: bool,
    font_size: f32,
    font_weight: f32,
    line_height: f32,
    color: [f32; 4],
    max_width: Option<f32>,
    spans: &[TextSpanStyle],
) -> Option<LaidOutText> {
    let base_font = build_ct_font(mono, font_size as f64, font_weight);
    let bold_font = if spans.iter().any(|s| s.bold) {
        Some(build_ct_font(
            mono,
            font_size as f64,
            if font_weight >= 500.0 {
                700.0
            } else {
                font_weight.max(600.0)
            },
        ))
    } else {
        None
    };
    let italic_font = if spans.iter().any(|s| s.italic) {
        base_font
            .clone_with_symbolic_traits(kCTFontItalicTrait, kCTFontItalicTrait)
            .or_else(|| Some(base_font.clone()))
    } else {
        None
    };

    let mut attr_str = CFMutableAttributedString::new();
    let cf_text = CFString::new(text);
    attr_str.replace_str(&cf_text, CFRange::init(0, 0));
    let total_utf16 = attr_str.char_len();
    if total_utf16 <= 0 {
        return None;
    }

    let full_range = CFRange::init(0, total_utf16);
    let base_color = cg_color(color);
    unsafe {
        attr_str.set_attribute(full_range, kCTFontAttributeName, &base_font);
        attr_str.set_attribute(full_range, kCTForegroundColorAttributeName, &base_color);
    }

    let mut bg_ranges: Vec<(isize, isize, [f32; 4], Option<[f32; 4]>)> = Vec::new();
    let mut strike_ranges: Vec<(isize, isize, [f32; 4])> = Vec::new();
    let mut underline_ranges: Vec<(isize, isize, [f32; 4])> = Vec::new();
    for span in spans {
        let start_b = span.byte_range.start.min(text.len());
        let end_b = span.byte_range.end.min(text.len());
        if start_b >= end_b || !text.is_char_boundary(start_b) || !text.is_char_boundary(end_b) {
            continue;
        }
        let u16_start = utf8_to_utf16_offset(text, start_b);
        let u16_end = utf8_to_utf16_offset(text, end_b);
        let u16_len = (u16_end - u16_start).max(0);
        if u16_len == 0 {
            continue;
        }
        let range = CFRange::init(u16_start, u16_len);

        if let Some(scale) = span.font_scale {
            let scaled_size = (font_size * scale).max(1.0) as f64;
            let scaled_weight = if span.bold {
                if font_weight >= 500.0 {
                    700.0
                } else {
                    font_weight.max(600.0)
                }
            } else {
                font_weight
            };
            let mut sf = build_ct_font(mono, scaled_size, scaled_weight);
            if span.italic
                && let Some(it) =
                    sf.clone_with_symbolic_traits(kCTFontItalicTrait, kCTFontItalicTrait)
            {
                sf = it;
            }
            unsafe {
                attr_str.set_attribute(range, kCTFontAttributeName, &sf);
            }
        } else if span.bold
            && let Some(bf) = &bold_font
        {
            unsafe {
                attr_str.set_attribute(range, kCTFontAttributeName, bf);
            }
        } else if span.italic
            && let Some(itf) = &italic_font
        {
            unsafe {
                attr_str.set_attribute(range, kCTFontAttributeName, itf);
            }
        }
        if let Some(c) = span.color {
            let cg = cg_color(c);
            unsafe {
                attr_str.set_attribute(range, kCTForegroundColorAttributeName, &cg);
            }
        }
        if let Some(bg) = span.background {
            bg_ranges.push((u16_start, u16_end, bg, span.border));
        }
        let deco_color = span.color.unwrap_or(color);
        if span.strikethrough {
            strike_ranges.push((u16_start, u16_end, deco_color));
        }
        if span.underline {
            underline_ranges.push((u16_start, u16_end, deco_color));
        }
    }

    let lines: Vec<CTLine> = match max_width {
        Some(max_w) => {
            let framesetter =
                CTFramesetter::new_with_attributed_string(attr_str.as_concrete_TypeRef() as _);
            let frame_rect = CGRect::new(
                &CGPoint::new(0.0, 0.0),
                &CGSize::new(max_w.max(8.0) as f64, 100_000.0),
            );
            let path = CGPath::from_rect(frame_rect, None);
            let frame = framesetter.create_frame(CFRange::init(0, 0), &path);
            frame.get_lines()
        }
        None => vec![CTLine::new_with_attributed_string(
            attr_str.as_concrete_TypeRef() as _,
        )],
    };

    if lines.is_empty() {
        return None;
    }

    let max_line_w = lines
        .iter()
        .map(|l| l.get_typographic_bounds().width as f32)
        .fold(0.0_f32, f32::max);

    let world_w = match max_width {
        Some(max_w) if lines.len() > 1 => max_w.max(max_line_w).ceil().max(1.0),
        Some(max_w) => max_line_w.min(max_w).ceil().max(1.0) + 1.0,
        None => (max_line_w + 2.0).ceil().max(1.0),
    };
    let world_h = (lines.len() as f32 * line_height).ceil().max(line_height);

    Some(LaidOutText {
        base_font,
        lines,
        bg_ranges,
        strike_ranges,
        underline_ranges,
        world_w,
        world_h,
        line_height,
    })
}

fn draw_laid_out_text(
    ctx: &CGContext,
    laid: &LaidOutText,
    x: f32,
    y_top: f32,
    surface_h: f32,
    clip_width: Option<f32>,
    align: DrawTextAlign,
) {
    let clipped = clip_width.is_some();
    if let Some(cw) = clip_width {
        ctx.save();
        let cg_bottom = (surface_h - y_top - laid.world_h - 4.0) as f64;
        ctx.clip_to_rect(CGRect::new(
            &CGPoint::new(x as f64, cg_bottom),
            &CGSize::new(cw.max(1.0) as f64, (laid.world_h + 8.0) as f64),
        ));
    }

    let ascent = laid.base_font.ascent() as f32;
    let descent = laid.base_font.descent() as f32;
    let half_leading = (laid.line_height - (ascent + descent)) * 0.5;

    for (idx, line) in laid.lines.iter().enumerate() {
        let baseline_from_top = y_top + idx as f32 * laid.line_height + half_leading + ascent;
        let baseline_y = (surface_h - baseline_from_top) as f64;

        let line_x = match align {
            DrawTextAlign::Left => x as f64,
            DrawTextAlign::Center(box_w) => {
                let lw = line.get_typographic_bounds().width as f32;
                (x + ((box_w - lw) * 0.5).max(0.0)) as f64
            }
            DrawTextAlign::Right(box_w) => {
                let lw = line.get_typographic_bounds().width as f32;
                (x + box_w - lw) as f64
            }
        };

        if !laid.bg_ranges.is_empty() {
            let line_range = line.get_string_range();
            let line_start = line_range.location;
            let line_end = line_range.location + line_range.length;
            for &(bg_start, bg_end, bg_rgba, border_rgba) in &laid.bg_ranges {
                let s = bg_start.max(line_start);
                let e = bg_end.min(line_end);
                if s < e {
                    let x0 = line_x + line.get_string_offset_for_string_index(s);
                    let x1 = line_x + line.get_string_offset_for_string_index(e);
                    if x1 > x0 {
                        ctx.set_rgb_fill_color(
                            bg_rgba[0] as f64,
                            bg_rgba[1] as f64,
                            bg_rgba[2] as f64,
                            bg_rgba[3] as f64,
                        );
                        if let Some(bd_rgba) = border_rgba {
                            let pad_x = (ascent as f64 * 0.28).clamp(4.0, 6.0);
                            let pill_x = x0 - pad_x;
                            let pill_bottom = baseline_y - (descent as f64 * 0.78) - 1.4;
                            let pill_h =
                                (ascent as f64 * 0.76 + descent as f64 * 0.78 + 2.8).max(12.0);
                            let pill_w = (x1 - x0) + pad_x * 2.0;
                            let radius = (pill_h * 0.28).clamp(4.5, 6.0);
                            trace_rounded_rect(ctx, pill_x, pill_bottom, pill_w, pill_h, radius);
                            ctx.fill_path();

                            let lw = 0.85_f64;
                            let inset = lw * 0.5;
                            ctx.set_rgb_stroke_color(
                                bd_rgba[0] as f64,
                                bd_rgba[1] as f64,
                                bd_rgba[2] as f64,
                                bd_rgba[3] as f64,
                            );
                            ctx.set_line_width(lw);
                            trace_rounded_rect(
                                ctx,
                                pill_x + inset,
                                pill_bottom + inset,
                                (pill_w - lw).max(0.5),
                                (pill_h - lw).max(0.5),
                                (radius - inset).max(0.0),
                            );
                            ctx.stroke_path();
                        } else {
                            trace_rounded_rect(
                                ctx,
                                x0 - 2.0,
                                baseline_y - descent as f64 - 1.0,
                                (x1 - x0) + 4.0,
                                (ascent + descent + 2.0) as f64,
                                3.0,
                            );
                            ctx.fill_path();
                        }
                    }
                }
            }
        }

        ctx.set_text_position(line_x, baseline_y);
        line.draw(ctx);

        if !laid.underline_ranges.is_empty() || !laid.strike_ranges.is_empty() {
            let line_range = line.get_string_range();
            let line_start = line_range.location;
            let line_end = line_range.location + line_range.length;
            let ul_y = baseline_y - (descent as f64 * 0.72).max(2.8);
            for &(u_start, u_end, rgba) in &laid.underline_ranges {
                let s = u_start.max(line_start);
                let e = u_end.min(line_end);
                if s < e {
                    let x0 = line_x + line.get_string_offset_for_string_index(s);
                    let x1 = line_x + line.get_string_offset_for_string_index(e);
                    if x1 > x0 {
                        let ul_alpha = if rgba[0] > 0.95 && rgba[1] > 0.95 && rgba[2] > 0.95 {
                            0.48
                        } else {
                            0.34
                        };
                        ctx.set_rgb_stroke_color(
                            rgba[0] as f64,
                            rgba[1] as f64,
                            rgba[2] as f64,
                            (rgba[3] as f64 * ul_alpha).clamp(0.0, 1.0),
                        );
                        ctx.set_line_width(1.0);
                        ctx.begin_path();
                        ctx.move_to_point(x0, ul_y);
                        ctx.add_line_to_point(x1, ul_y);
                        ctx.stroke_path();
                    }
                }
            }
            let st_y = baseline_y + ascent as f64 * 0.30;
            for &(s_start, s_end, rgba) in &laid.strike_ranges {
                let s = s_start.max(line_start);
                let e = s_end.min(line_end);
                if s < e {
                    let x0 = line_x + line.get_string_offset_for_string_index(s);
                    let x1 = line_x + line.get_string_offset_for_string_index(e);
                    if x1 > x0 {
                        ctx.set_rgb_stroke_color(
                            rgba[0] as f64,
                            rgba[1] as f64,
                            rgba[2] as f64,
                            (rgba[3] as f64 * 0.85).clamp(0.0, 1.0),
                        );
                        ctx.set_line_width(1.2);
                        ctx.begin_path();
                        ctx.move_to_point(x0, st_y);
                        ctx.add_line_to_point(x1, st_y);
                        ctx.stroke_path();
                    }
                }
            }
        }
    }

    if clipped {
        ctx.restore();
    }
}

fn render_bitmap(
    world_w: f32,
    world_h: f32,
    scale: f32,
    draw_fn: impl FnOnce(&CGContext),
) -> (usize, usize, Vec<u8>) {
    // Clamp texture size proportionally if huge so aspect ratio stays exact.
    let raw_w = (world_w * scale).ceil().max(1.0);
    let raw_h = (world_h * scale).ceil().max(1.0);
    let clamp_ratio = (MAX_TEXTURE_DIM as f32 / raw_w.max(raw_h)).min(1.0);
    let px_w = ((raw_w * clamp_ratio).round() as usize).clamp(1, MAX_TEXTURE_DIM);
    let px_h = ((raw_h * clamp_ratio).round() as usize).clamp(1, MAX_TEXTURE_DIM);
    let eff_scale_x = px_w as f64 / world_w as f64;
    let eff_scale_y = px_h as f64 / world_h as f64;

    let mut bytes = vec![0u8; px_w * px_h * 4];
    {
        let color_space = CGColorSpace::create_device_rgb();
        let ctx = CGContext::create_bitmap_context(
            Some(bytes.as_mut_ptr() as *mut _),
            px_w,
            px_h,
            8,
            px_w * 4,
            &color_space,
            kCGImageAlphaPremultipliedLast,
        );

        ctx.scale(eff_scale_x, eff_scale_y);
        ctx.set_text_drawing_mode(CGTextDrawingMode::CGTextFill);
        ctx.set_allows_antialiasing(true);
        ctx.set_should_antialias(true);
        ctx.set_allows_font_subpixel_positioning(true);
        ctx.set_should_subpixel_position_fonts(true);
        ctx.set_allows_font_subpixel_quantization(false);
        ctx.set_should_subpixel_quantize_fonts(false);
        // Disable LCD subpixel font smoothing on transparent/alpha-composited surfaces.
        ctx.set_allows_font_smoothing(false);
        ctx.set_should_smooth_fonts(false);
        ctx.set_text_matrix(&CGAffineTransform::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0));

        draw_fn(&ctx);
    }

    premultiplied_rgba_to_straight_bgra(&mut bytes);
    (px_w, px_h, bytes)
}

/// Trace a rounded rectangle path in CoreGraphics coordinates (`(x, y)` is bottom-left).
fn trace_rounded_rect(ctx: &CGContext, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.max(0.0).min(w * 0.5).min(h * 0.5);
    let k = r * KAPPA;
    let x2 = x + w;
    let y2 = y + h;

    ctx.begin_path();
    ctx.move_to_point(x + r, y);
    ctx.add_line_to_point(x2 - r, y);
    if r > 0.0 {
        ctx.add_curve_to_point(x2 - r + k, y, x2, y + r - k, x2, y + r);
    }
    ctx.add_line_to_point(x2, y2 - r);
    if r > 0.0 {
        ctx.add_curve_to_point(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    }
    ctx.add_line_to_point(x + r, y2);
    if r > 0.0 {
        ctx.add_curve_to_point(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    }
    ctx.add_line_to_point(x, y + r);
    if r > 0.0 {
        ctx.add_curve_to_point(x, y + r - k, x + r - k, y, x + r, y);
    }
    ctx.close_path();
}

fn build_ct_font(mono: bool, font_size: f64, weight: f32) -> CTFont {
    if mono {
        if let Ok(menlo) = ct_font::new_from_name("Menlo", font_size) {
            return menlo;
        }
        return ct_font::new_ui_font_for_language(kCTFontUserFixedPitchFontType, font_size, None);
    }

    let base = ct_font::new_ui_font_for_language(kCTFontSystemFontType, font_size, None);
    if weight < 450.0 {
        return base;
    }

    let ct_weight: f64 = if weight >= 680.0 {
        0.40
    } else if weight >= 560.0 {
        0.30
    } else {
        0.23
    };

    let traits_key = unsafe { CFString::wrap_under_get_rule(kCTFontWeightTrait) };
    let traits_dict = CFDictionary::from_CFType_pairs(&[(traits_key, CFNumber::from(ct_weight))]);
    let attrs_key = unsafe { CFString::wrap_under_get_rule(kCTFontTraitsAttribute) };
    let attrs_dict = CFDictionary::from_CFType_pairs(&[(attrs_key, traits_dict.as_CFType())]);

    if let Ok(weighted_desc) = base
        .copy_descriptor()
        .create_copy_with_attributes(attrs_dict.to_untyped())
    {
        return ct_font::new_from_descriptor(&weighted_desc, font_size);
    }

    ct_font::new_ui_font_for_language(kCTFontEmphasizedSystemFontType, font_size, None)
}

fn cg_color(rgba: [f32; 4]) -> CGColor {
    CGColor::rgb(
        rgba[0] as f64,
        rgba[1] as f64,
        rgba[2] as f64,
        rgba[3] as f64,
    )
}

fn utf8_to_utf16_offset(s: &str, byte_idx: usize) -> isize {
    s[..byte_idx].encode_utf16().count() as isize
}

fn premultiplied_rgba_to_straight_bgra(bytes: &mut [u8]) {
    for px in bytes.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a == 255 {
            px.swap(0, 2);
        } else {
            let inv_a = 255.0 / a as f32;
            let r = (px[0] as f32 * inv_a).round().min(255.0) as u8;
            let g = (px[1] as f32 * inv_a).round().min(255.0) as u8;
            let b = (px[2] as f32 * inv_a).round().min(255.0) as u8;
            px[0] = b;
            px[1] = g;
            px[2] = r;
        }
    }
}

fn empty_render_image(w: u32, h: u32) -> Arc<RenderImage> {
    let bytes = vec![0u8; (w * h * 4) as usize];
    let img = RgbaImage::from_raw(w, h, bytes).expect("empty image dimensions match");
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

/// Tracks balanced `NSCursor::hide()` / `NSCursor::unhide()` state for "播放时始终隐藏鼠标".
static CURSOR_ALWAYS_HIDDEN: AtomicBool = AtomicBool::new(false);

/// Read macOS's preferred UI language (`NSLocale.preferredLanguages`).
pub fn system_language() -> crate::i18n::Lang {
    let langs = NSLocale::preferredLanguages();
    if let Some(first) = langs.firstObject() {
        return crate::i18n::Lang::parse_locale_tag(&first.to_string());
    }
    crate::i18n::Lang::En
}

/// Read macOS's live system accent color (`NSColor.controlAccentColor`) converted into sRGB.
pub fn system_accent_color() -> Option<Hsla> {
    let accent = NSColor::controlAccentColor();
    let srgb_space = NSColorSpace::sRGBColorSpace();
    let srgb = accent.colorUsingColorSpace(&srgb_space)?;
    let mut r: CGFloat = 0.0;
    let mut g: CGFloat = 0.0;
    let mut b: CGFloat = 0.0;
    let mut a: CGFloat = 1.0;
    unsafe {
        srgb.getRed_green_blue_alpha(&mut r, &mut g, &mut b, &mut a);
    }
    if !(r.is_finite() && g.is_finite() && b.is_finite() && a.is_finite()) {
        return None;
    }
    let rgba = Rgba {
        r: (r as f32).clamp(0.0, 1.0),
        g: (g as f32).clamp(0.0, 1.0),
        b: (b as f32).clamp(0.0, 1.0),
        a: (a as f32).clamp(0.0, 1.0),
    };
    Some(rgba.into())
}

/// Subscribe to `NSSystemColorsDidChangeNotification` for live macOS accent-color updates.
pub fn install_system_accent_observer(on_change: impl Fn() + Send + Sync + 'static) {
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSSystemColorsDidChangeNotification");
    let queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
        on_change();
    });
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            Some(&queue),
            &block,
        )
    };
    // Kept alive for the full lifetime of the Telluma process.
    std::mem::forget(token);
}

/// Resize & center `window` on its current `NSScreen.visibleFrame` so its content area is the
/// largest exact `16:9` frame (`⌥⌘R`, `docs/macos-and-gpui.md`).
pub fn resize_window_to_max_16_9(window: &Window) -> Option<(u32, u32)> {
    let mtm = MainThreadMarker::new()?;
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let ns_view: &NSView = unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) };
    let ns_window = ns_view.window()?;

    // Never fight macOS native fullscreen.
    if ns_window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return None;
    }

    let screen = ns_window.screen().or_else(|| NSScreen::mainScreen(mtm))?;
    let visible = screen.visibleFrame();

    // Measure any non-content window chrome delta so the *content* rect is strictly 16:9.
    let probe = OCGRect::new(OCGPoint::new(0.0, 0.0), OCGSize::new(160.0, 90.0));
    let probe_frame = ns_window.frameRectForContentRect(probe);
    let chrome_w = (probe_frame.size.width - probe.size.width).max(0.0);
    let chrome_h = (probe_frame.size.height - probe.size.height).max(0.0);

    let avail_w = (visible.size.width - chrome_w).max(16.0);
    let avail_h = (visible.size.height - chrome_h).max(9.0);
    let (cx, cy, cw, ch) = compute_max_16_9_rect(
        visible.origin.x + chrome_w * 0.5,
        visible.origin.y + chrome_h * 0.5,
        avail_w,
        avail_h,
    );
    let content_rect = OCGRect::new(OCGPoint::new(cx, cy), OCGSize::new(cw, ch));
    let target_frame = ns_window.frameRectForContentRect(content_rect);

    // Defer `setFrame` to the next AppKit main-runloop turn (matching `gpui_macos`'s own `resize`)
    // so GPUI's current action borrow unwinds before `windowDidResize:` fires and resizes the Metal
    // drawable cleanly with zero black unrendered margin.
    struct MainThreadWindow(Retained<NSWindow>);
    unsafe impl Send for MainThreadWindow {}
    unsafe impl Sync for MainThreadWindow {}

    let win = MainThreadWindow(ns_window);
    let block = RcBlock::new(move || {
        win.0.setFrame_display_animate(target_frame, true, false);
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
    Some((cw as u32, ch as u32))
}

fn ns_window_from_gpui(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let ns_view: &NSView = unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) };
    ns_view.window()
}

/// Apply native macOS screen-capture stealth (`NSWindowSharingNone`) and floating window level
/// to the independent Presenter window.
pub fn configure_presenter_window(window: &Window, stealth: bool, floating: bool) {
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return;
    };
    ns_window.setSharingType(if stealth {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
    ns_window.setHidesOnDeactivate(false);
    ns_window.setLevel(if floating {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    });
    ns_window.setCollectionBehavior(if floating {
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
    } else {
        NSWindowCollectionBehavior::FullScreenAuxiliary
    });
}

/// Resize and reposition the Presenter window on its current `NSScreen.visibleFrame` when toggling
/// between Compact (top-center near camera) and Full (centered console) layouts.
pub fn reframe_presenter_window(
    window: &Window,
    target_w: f64,
    target_h: f64,
    anchor_top_center: bool,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return;
    };
    if ns_window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let Some(screen) = ns_window.screen().or_else(|| NSScreen::mainScreen(mtm)) else {
        return;
    };
    let visible = screen.visibleFrame();
    let max_w = if anchor_top_center {
        (visible.size.width - 24.0).max(320.0)
    } else {
        (visible.size.width * 0.92).max(640.0).min(visible.size.width)
    };
    let max_h = if anchor_top_center {
        (visible.size.height - 24.0).max(104.0)
    } else {
        (visible.size.height * 0.90).max(460.0).min(visible.size.height)
    };
    let w = target_w.min(max_w).max(320.0);
    let h = target_h.min(max_h).max(104.0);
    let x = (visible.origin.x + (visible.size.width - w) * 0.5).round();
    // AppKit screen coordinates are bottom-up: `visible.origin.y + visible.size.height` is the top edge.
    let y = if anchor_top_center {
        (visible.origin.y + visible.size.height - h - 8.0).round()
    } else {
        (visible.origin.y + (visible.size.height - h) * 0.5).round()
    };
    let target_frame = OCGRect::new(OCGPoint::new(x, y), OCGSize::new(w, h));

    struct MainThreadWindow(Retained<NSWindow>);
    unsafe impl Send for MainThreadWindow {}
    unsafe impl Sync for MainThreadWindow {}

    let win = MainThreadWindow(ns_window);
    let block = RcBlock::new(move || {
        win.0.setFrame_display_animate(target_frame, true, false);
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
}

/// Render Telluma's `dim × dim` macOS Dock / app icon as a crisp Retina PNG using CoreGraphics.
///
/// Matches Apple's macOS icon grid (~9.8% transparent outer margin, `22.5%` squircle corner radius,
/// soft shadow, vibrant `#007AFF` blue squircle, and Telluma's hollow-node → curve → illuminated
/// warm-cream destination-node emblem).
pub fn render_telluma_app_icon_png(dim: usize) -> Option<Vec<u8>> {
    let w = dim.clamp(64, 1024);
    let bytes_per_row = w * 4;
    let color_space = CGColorSpace::create_device_rgb();
    let mut ctx = CGContext::create_bitmap_context(
        None,
        w,
        w,
        8,
        bytes_per_row,
        &color_space,
        kCGImageAlphaPremultipliedLast,
    );

    // Flip to y-down top-left coordinates matching our UI icon geometry.
    ctx.translate(0.0, w as f64);
    ctx.scale(1.0, -1.0);
    ctx.set_allows_antialiasing(true);
    ctx.set_should_antialias(true);

    let wf = w as f64;
    let pad = wf * 0.098;
    let side = wf - pad * 2.0;
    let r = side * 0.225;

    // 1. Subtle macOS Dock drop shadow + vibrant Telluma accent blue squircle (`#007AFF`).
    ctx.save();
    trace_rounded_rect(&ctx, pad, pad + wf * 0.018, side, side, r);
    ctx.set_rgb_fill_color(0.0, 0.24, 0.60, 0.24);
    ctx.fill_path();
    ctx.restore();

    trace_rounded_rect(&ctx, pad, pad, side, side, r);
    ctx.set_rgb_fill_color(0.0, 122.0 / 255.0, 1.0, 1.0);
    ctx.fill_path();

    // Subtle crisp inner highlight rim.
    ctx.set_rgb_stroke_color(1.0, 1.0, 1.0, 0.20);
    ctx.set_line_width((wf * 0.006).max(1.0));
    trace_rounded_rect(
        &ctx,
        pad + wf * 0.004,
        pad + wf * 0.004,
        side - wf * 0.008,
        side - wf * 0.008,
        r - wf * 0.004,
    );
    ctx.stroke_path();

    // 2. Telluma emblem in 52×52 logical space centered inside the squircle (`~64%` of squircle).
    let mark_size = side * 0.64;
    let ox = pad + (side - mark_size) * 0.5;
    let oy = pad + (side - mark_size) * 0.5;
    let s = mark_size / 52.0;
    let pt = |x: f64, y: f64| CGPoint::new(ox + x * s, oy + y * s);

    // Warm Telluma cream (`#faf9f5`) luminous halo behind destination node ("Luma").
    let cream = (250.0 / 255.0, 249.0 / 255.0, 245.0 / 255.0);
    trace_circle(&ctx, ox + 35.5 * s, oy + 34.5 * s, 11.4 * s);
    ctx.set_rgb_fill_color(cream.0, cream.1, cream.2, 0.24);
    ctx.fill_path();

    // Hollow starting node + curved narrative connector.
    ctx.set_rgb_stroke_color(1.0, 1.0, 1.0, 0.94);
    ctx.set_line_width(3.3 * s);
    ctx.set_line_cap(core_graphics::context::CGLineCap::CGLineCapRound);
    trace_circle(&ctx, ox + 17.5 * s, oy + 17.5 * s, 7.8 * s);
    ctx.stroke_path();

    let c_start = pt(23.5, 22.8);
    let c1 = pt(27.4, 24.4);
    let c2 = pt(29.4, 26.4);
    let c_end = pt(30.6, 28.8);
    ctx.begin_path();
    ctx.move_to_point(c_start.x, c_start.y);
    ctx.add_curve_to_point(c1.x, c1.y, c2.x, c2.y, c_end.x, c_end.y);
    ctx.stroke_path();

    // Solid illuminated destination node (warm Telluma beige `#faf9f5`).
    trace_circle(&ctx, ox + 35.5 * s, oy + 34.5 * s, 8.2 * s);
    ctx.set_rgb_fill_color(cream.0, cream.1, cream.2, 1.0);
    ctx.fill_path();

    // Unpremultiply RGBA for standard PNG encoding.
    let raw = ctx.data();
    let mut rgba = vec![0u8; w * w * 4];
    for (src, dst) in raw.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        let a = src[3];
        if a == 0 {
            dst.copy_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let af = a as f32 / 255.0;
            dst[0] = ((src[0] as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[1] = ((src[1] as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[2] = ((src[2] as f32 / af).round().clamp(0.0, 255.0)) as u8;
            dst[3] = a;
        }
    }

    let mut png_bytes = Vec::with_capacity(w * w / 4);
    let encoder = PngEncoder::new(&mut png_bytes);
    encoder
        .write_image(&rgba, w as u32, w as u32, ColorType::Rgba8.into())
        .ok()?;
    Some(png_bytes)
}

fn trace_circle(ctx: &CGContext, cx: f64, cy: f64, r: f64) {
    trace_rounded_rect(ctx, cx - r, cy - r, r * 2.0, r * 2.0, r);
}

/// Set the macOS Dock & ⌘Tab app-switcher icon to Telluma's brand logo (replaces generic `EXEC`).
pub fn install_app_icon() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(png) = render_telluma_app_icon_png(512) else {
        return;
    };
    let data = NSData::with_bytes(&png);
    let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    unsafe {
        app.setApplicationIconImage(Some(&img));
    }
}

/// Hide the macOS mouse cursor until the pointer moves (used on keyboard playback flip).
pub fn hide_cursor_until_mouse_moves() {
    NSCursor::setHiddenUntilMouseMoves(true);
}

/// Balance-guarded hide/unhide of the macOS mouse cursor (used when "播放时始终隐藏鼠标" is on).
pub fn set_cursor_always_hidden(hidden: bool) {
    if hidden {
        if !CURSOR_ALWAYS_HIDDEN.swap(true, Ordering::SeqCst) {
            NSCursor::hide();
        }
    } else if CURSOR_ALWAYS_HIDDEN.swap(false, Ordering::SeqCst) {
        NSCursor::unhide();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::TextSpanStyle;

    #[test]
    fn rasterizes_chinese_wrapped_text_and_matches_measure() {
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
    fn reads_macos_system_accent_color_in_valid_srgb_range() {
        let accent = system_accent_color().expect("macOS NSColor.controlAccentColor should resolve");
        assert!(accent.h.is_finite() && accent.s.is_finite() && accent.l.is_finite());
        assert!(accent.a > 0.9);
    }

    #[test]
    fn renders_telluma_app_icon_png() {
        let png = render_telluma_app_icon_png(512).expect("icon png should render");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 2_000, "unexpectedly tiny icon png: {} bytes", png.len());
    }

    #[test]
    fn rasterizes_bare_link_pill_badge_with_scaled_arrow_cleanly() {
        let text = "教程：x.\u{2060}com/\u{2060}RayAlwaysDay1\u{2060}\u{202F}\u{2060}↗";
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

        // Even at a very narrow width, CoreText wraps safely without panicking.
        let narrow = TextRasterSpec {
            max_width: Some(90.0),
            ..spec
        };
        assert!(rasterize_text_block(&narrow).is_some());
    }
}
