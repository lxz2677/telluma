//! Fast, cross-platform PNG thumbnail generator (`480 × 300`) for `.telluma` archives.
//!
//! Renders a crisp architectural minimap of the board (canvas background, grouping frames,
//! directed edges, and styled card blocks) directly in pure Rust using `image` — <1ms per save,
//! zero GPU readback, and 100% identical output on macOS and Windows.

use std::collections::HashMap;
use std::io::Cursor;

use gpui::{Hsla, Rgba};
use image::{ImageFormat, Rgba as Px, RgbaImage};

use crate::engine::{EdgeGeometry, Rect, compute_edges, estimate_node_height};
use crate::model::{Board, FreeContent, NodeContent, NodeId};
use crate::theme::Template;

const THUMB_W: u32 = 480;
const THUMB_H: u32 = 300;

/// Render a `480 × 300` PNG minimap directly from a [`Board`] using pure-logic height estimation
/// (used by the Home window so every recent-file thumbnail always matches the active Light/Dark theme).
pub fn render_board_thumbnail_estimated_png(board: &Board, template: &Template) -> Option<Vec<u8>> {
    let node_rects: HashMap<NodeId, Rect> = board
        .nodes
        .iter()
        .map(|node| {
            let h = estimate_node_height(node, None);
            (node.id, Rect::new(node.x, node.y, node.w.max(1.0), h.max(1.0)))
        })
        .collect();
    let edges = compute_edges(board, &node_rects);
    render_board_thumbnail_png(board, &node_rects, &edges, template)
}

/// Render a `480 × 300` PNG overview thumbnail of `board` for storage inside `.telluma`.
pub fn render_board_thumbnail_png(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    edges: &[EdgeGeometry],
    template: &Template,
) -> Option<Vec<u8>> {
    let bg = hsla_px(template.canvas_bg);
    let mut img = RgbaImage::from_pixel(THUMB_W, THUMB_H, bg);

    // Subtle dot grid so empty boards still look unmistakably like a Telluma canvas.
    let dot = blend_px(bg, hsla_px(template.dot_color));
    for y in (12..THUMB_H).step_by(20) {
        for x in (12..THUMB_W).step_by(20) {
            img.put_pixel(x, y, dot);
        }
    }

    let bounds = Rect::union_all(
        node_rects
            .values()
            .copied()
            .chain(board.frees.iter().map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0)))),
    );

    if let Some(b) = bounds {
        let pad = 28.0_f32;
        let avail_w = (THUMB_W as f32 - pad * 2.0).max(1.0);
        let avail_h = (THUMB_H as f32 - pad * 2.0).max(1.0);
        let scale = (avail_w / b.w.max(1.0)).min(avail_h / b.h.max(1.0)).min(0.6);
        let cx = b.x + b.w * 0.5;
        let cy = b.y + b.h * 0.5;
        let to_px = |wx: f32, wy: f32| -> (f32, f32) {
            (
                THUMB_W as f32 * 0.5 + (wx - cx) * scale,
                THUMB_H as f32 * 0.5 + (wy - cy) * scale,
            )
        };

        // 1. Background grouping frames.
        for free in &board.frees {
            if let FreeContent::Frame { style, .. } = &free.content {
                let fs = template.frame_style(style);
                let frame_fill = blend_px(bg, hsla_px(fs.fill));
                let frame_border = blend_px(bg, hsla_px(fs.border));
                let (x, y) = to_px(free.x, free.y);
                let w = (free.w * scale).max(4.0);
                let h = (free.h * scale).max(4.0);
                fill_rect(&mut img, x, y, w, h, frame_fill);
                stroke_rect(&mut img, x, y, w, h, frame_border);
            }
        }

        // 2. Directed edges.
        let edge_px = blend_px(bg, hsla_px(template.edge));
        for geo in edges {
            for seg in geo.samples.windows(2) {
                let (x0, y0) = to_px(seg[0].x, seg[0].y);
                let (x1, y1) = to_px(seg[1].x, seg[1].y);
                draw_line(&mut img, x0, y0, x1, y1, edge_px);
            }
        }

        // 3. Board cards in their real style colors with subtle text bars.
        for node in &board.nodes {
            let Some(&rect) = node_rects.get(&node.id) else {
                continue;
            };
            let (x, y) = to_px(rect.x, rect.y);
            let w = (rect.w * scale).max(8.0);
            let h = (rect.h * scale).max(6.0);

            let (fill_c, border_c, text_c) = match &node.content {
                NodeContent::Code { .. } => (
                    hsla_px(template.code_theme.outer_bg),
                    hsla_px(template.code_theme.header_divider),
                    hsla_px(template.code_theme.title_color),
                ),
                _ => {
                    let st = template.card_style(&node.style);
                    (
                        hsla_px(st.bg),
                        st.border
                            .map(hsla_px)
                            .unwrap_or_else(|| blend_px(bg, hsla_px(template.frame_border))),
                        hsla_px(st.text),
                    )
                }
            };

            fill_rect(&mut img, x, y, w, h, fill_c);
            stroke_rect(&mut img, x, y, w, h, border_c);

            // Subtle mini title/body stripes inside larger cards for visual fidelity.
            if w >= 22.0 && h >= 14.0 {
                let inset = (w * 0.12).clamp(3.0, 8.0);
                let bar_c = mix_px(fill_c, text_c, 0.38);
                let title_w = (w - inset * 2.0) * 0.65;
                fill_rect(&mut img, x + inset, y + inset, title_w, 3.0, bar_c);
                if h >= 24.0 {
                    let body_c = mix_px(fill_c, text_c, 0.2);
                    fill_rect(
                        &mut img,
                        x + inset,
                        y + inset + 6.0,
                        (w - inset * 2.0) * 0.85,
                        2.0,
                        body_c,
                    );
                }
            }
        }
    }

    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .ok()?;
    Some(out)
}

fn hsla_px(color: Hsla) -> Px<u8> {
    let rgba: Rgba = color.into();
    Px([
        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    ])
}

fn blend_px(bg: Px<u8>, fg: Px<u8>) -> Px<u8> {
    let a = fg[3] as f32 / 255.0;
    let inv = 1.0 - a;
    Px([
        (fg[0] as f32 * a + bg[0] as f32 * inv).round() as u8,
        (fg[1] as f32 * a + bg[1] as f32 * inv).round() as u8,
        (fg[2] as f32 * a + bg[2] as f32 * inv).round() as u8,
        255,
    ])
}

fn mix_px(a: Px<u8>, b: Px<u8>, t: f32) -> Px<u8> {
    let inv = 1.0 - t;
    Px([
        (a[0] as f32 * inv + b[0] as f32 * t).round() as u8,
        (a[1] as f32 * inv + b[1] as f32 * t).round() as u8,
        (a[2] as f32 * inv + b[2] as f32 * t).round() as u8,
        255,
    ])
}

fn fill_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, color: Px<u8>) {
    let x0 = (x.round() as i32).clamp(0, THUMB_W as i32) as u32;
    let y0 = (y.round() as i32).clamp(0, THUMB_H as i32) as u32;
    let x1 = ((x + w).round() as i32).clamp(0, THUMB_W as i32) as u32;
    let y1 = ((y + h).round() as i32).clamp(0, THUMB_H as i32) as u32;
    for py in y0..y1 {
        for px_x in x0..x1 {
            img.put_pixel(px_x, py, color);
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, color: Px<u8>) {
    let x0 = (x.round() as i32).clamp(0, (THUMB_W - 1) as i32) as u32;
    let y0 = (y.round() as i32).clamp(0, (THUMB_H - 1) as i32) as u32;
    let x1 = ((x + w).round() as i32).clamp(0, (THUMB_W - 1) as i32) as u32;
    let y1 = ((y + h).round() as i32).clamp(0, (THUMB_H - 1) as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for px_x in x0..=x1 {
        img.put_pixel(px_x, y0, color);
        img.put_pixel(px_x, y1, color);
    }
    for py in y0..=y1 {
        img.put_pixel(x0, py, color);
        img.put_pixel(x1, py, color);
    }
}

fn draw_line(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, color: Px<u8>) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps = dx.abs().max(dy.abs()).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = (x0 + dx * t).round() as i32;
        let y = (y0 + dy * t).round() as i32;
        if x >= 0 && x < THUMB_W as i32 && y >= 0 && y < THUMB_H as i32 {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}
