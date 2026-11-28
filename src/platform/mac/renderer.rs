//! macOS CoreText + CoreGraphics offscreen surface & text rasterization backend.
//!
//! Renders world-space (`s = 1.0`) cards and labels once at Retina density (`2.0x` / `4.0x`)
//! into straight-alpha BGRA [`RenderImage`] textures so GPUI scales every card as a single
//! hardware-filtered Metal quad at 120 FPS with zero dual-renderer switching or glyph-atlas
//! thrashing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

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
use gpui::RenderImage;
use image::{Frame, RgbaImage};

use crate::engine::{Rect, aspect_fit_rect};

use crate::platform::common::{
    KAPPA, clamped_bitmap_dimensions, empty_render_image, inline_pill_geometry,
    premultiplied_rgba_to_straight_bgra, rotated_surface_padding, text_line_x_offset,
    underline_alpha_factor, utf8_to_utf16_offset,
};
use crate::platform::{
    BakedSurface, DrawOp, DrawTextAlign, RasterizedText, TextRasterSpec, TextSpanStyle,
};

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
        let line_x_off = text_line_x_offset(align, lw);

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
    let (pad_x, pad_y, tex_w, tex_h) = rotated_surface_padding(world_w, world_h, rotation_deg);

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
        let lw = line.get_typographic_bounds().width as f32;
        let line_x = (x + text_line_x_offset(align, lw)) as f64;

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
                            let pill = inline_pill_geometry(ascent, descent, x0, x1);
                            let pill_bottom = baseline_y - pill.y_below_baseline;
                            trace_rounded_rect(ctx, pill.x, pill_bottom, pill.w, pill.h, pill.radius);
                            ctx.fill_path();

                            let lw = pill.border_width;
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
                                pill.x + inset,
                                pill_bottom + inset,
                                (pill.w - lw).max(0.5),
                                (pill.h - lw).max(0.5),
                                (pill.radius - inset).max(0.0),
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
                        let ul_alpha = underline_alpha_factor(rgba);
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
    let (px_w, px_h, eff_scale_x, eff_scale_y) = clamped_bitmap_dimensions(world_w, world_h, scale);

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
    let font_size = font_size.max(1.0);
    let size_tenths = (font_size * 10.0).round() as u32;
    let weight_bucket = if mono {
        0
    } else if weight < 450.0 {
        0
    } else if weight < 560.0 {
        1
    } else if weight < 680.0 {
        2
    } else {
        3
    };

    thread_local! {
        static FONT_CACHE: RefCell<HashMap<(bool, u32, u8), CTFont>> =
            RefCell::new(HashMap::with_capacity(64));
    }

    if let Some(cached) = FONT_CACHE.with(|cache| {
        cache
            .borrow()
            .get(&(mono, size_tenths, weight_bucket))
            .cloned()
    }) {
        return cached;
    }

    let font = build_ct_font_uncached(mono, font_size, weight_bucket);
    FONT_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= 256 {
            map.clear();
        }
        map.insert((mono, size_tenths, weight_bucket), font.clone());
    });
    font
}

fn build_ct_font_uncached(mono: bool, font_size: f64, weight_bucket: u8) -> CTFont {
    if mono {
        if let Ok(menlo) = ct_font::new_from_name("Menlo", font_size) {
            return menlo;
        }
        return ct_font::new_ui_font_for_language(kCTFontUserFixedPitchFontType, font_size, None);
    }

    let base = ct_font::new_ui_font_for_language(kCTFontSystemFontType, font_size, None);
    if weight_bucket == 0 {
        return base;
    }

    let ct_weight: f64 = match weight_bucket {
        3 => 0.40,
        2 => 0.30,
        _ => 0.23,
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
