//! High-resolution offscreen Telluma board snapshot & thumbnail renderer (`16:10`).
//!
//! Renders a genuine, pure-canvas Retina snapshot directly through Telluma's own `CardPlan`
//! CoreText/CoreGraphics pipeline (`1200 × 750` PNG stored in `.telluma` archives—sharp enough
//! to drop directly onto a product website showcase—and `600 × 375` GPU `RenderImage` for the
//! Home window): real Markdown typography, Tree-sitter code highlighting, embedded user photos,
//! card surfaces & frames, micro-tilt rotations, soft drop shadows, dashed grouping frames with
//! title pills, Bezier edges with notched arrowheads & label pills, and foreground annotations.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{FontWeight, Hsla, RenderImage, Rgba};

use crate::engine::{
    AssetStore, EdgeGeometry, EdgePlayVisual, NodePlayVisual, PlayerState, Point2, Rect, Size2,
    compute_edges, highlight_code_lines,
};
use crate::i18n::Lang;
use crate::model::{Board, FreeContent, NodeContent, NodeId, ShapeKind};
use crate::platform::{
    DrawOp, DrawTextAlign, TextRasterSpec, measure_text_block, rasterize_surface,
    rasterize_surface_png,
};
use crate::theme::Template;

use super::card_cache::{STANDARD_RASTER_SCALE, plan_card_ops};

/// High-DPI archive cover thumbnail (`600 × 375` logical @ `2x` = `1200 × 750` Retina PNG, `16:10`).
const COVER_LOGICAL_W: f32 = 600.0;
const COVER_LOGICAL_H: f32 = 375.0;
const COVER_SCALE: f32 = 2.0;

/// Home-window live preview (`300 × 187.5` logical @ `2x` = `600 × 375` Retina `RenderImage`, `16:10`).
const HOME_LOGICAL_W: f32 = 300.0;
const HOME_LOGICAL_H: f32 = 187.5;
const HOME_SCALE: f32 = 2.0;

const FALLBACK_W: u32 = 1200;
const FALLBACK_H: u32 = 750;

/// Compute `(world_center_x, world_center_y, logical_scale)` for a `16:10` viewport `(vw, vh)`.
///
/// Short / compact boards render as a full overview; long horizontal or vertical infinite canvases
/// automatically frame their opening playback steps (`Step 1` + adjacent steps) at crisp readable
/// scale so real typography, code, and images stay sharp instead of shrinking to an unreadable sliver.
fn compute_snapshot_framing(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    vw: f32,
    vh: f32,
) -> Option<(f32, f32, f32)> {
    let full_bounds = Rect::union_all(
        node_rects
            .values()
            .copied()
            .chain(board.frees.iter().map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0)))),
    )?;

    let pad = (vw * 0.055).max(12.0);
    let avail_w = (vw - pad * 2.0).max(1.0);
    let avail_h = (vh - pad * 2.0).max(1.0);
    // Normalize scale thresholds relative to the canonical `600 × 375` logical reference frame.
    let ref_ratio = vw / COVER_LOGICAL_W;
    let min_full_scale = 0.145 * ref_ratio;
    let min_second_step_scale = 0.185 * ref_ratio;
    let min_opening_scale = 0.235 * ref_ratio;
    let max_cover_scale = 0.52 * ref_ratio;

    let fit_scale = |r: Rect| -> f32 {
        (avail_w / r.w.max(1.0))
            .min(avail_h / r.h.max(1.0))
            .min(max_cover_scale)
    };

    let full_scale = fit_scale(full_bounds);
    if full_scale >= min_full_scale {
        return Some((
            full_bounds.x + full_bounds.w * 0.5,
            full_bounds.y + full_bounds.h * 0.5,
            full_scale,
        ));
    }

    // Long canvas: greedily include opening playback steps while keeping real typography crisp.
    let mut focus: Option<Rect> = None;
    let mut included_steps = 0usize;
    for step in &board.steps {
        let Some(step_rect) =
            Rect::union_all(step.iter().filter_map(|id| node_rects.get(id).copied()))
        else {
            continue;
        };
        match focus {
            None => {
                focus = Some(step_rect);
                included_steps = 1;
            }
            Some(cur) => {
                let candidate = cur.union(step_rect);
                let threshold = if included_steps == 1 {
                    min_second_step_scale
                } else {
                    min_opening_scale
                };
                if fit_scale(candidate) >= threshold {
                    focus = Some(candidate);
                    included_steps += 1;
                } else {
                    break;
                }
            }
        }
    }

    let fb = focus.or_else(|| {
        node_rects
            .values()
            .copied()
            .min_by(|a, b| a.y.total_cmp(&b.y).then_with(|| a.x.total_cmp(&b.x)))
    })?;
    let scale = fit_scale(fb).clamp(0.16 * ref_ratio, max_cover_scale);
    Some((fb.x + fb.w * 0.5, fb.y + fb.h * 0.5, scale))
}

/// Aspect ratio for [`PreviewMode::Step`] offscreen playback previews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewAspect {
    /// Standard `16:9` landscape playback frame (default).
    #[default]
    Landscape16By9,
    /// Vertical `9:16` portrait playback frame (short-video / mobile framing).
    Portrait9By16,
}

impl PreviewAspect {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Landscape16By9 => "16:9",
            Self::Portrait9By16 => "9:16",
        }
    }
}

/// Framing mode for offscreen high-resolution previews (`render_board_preview_png`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewMode {
    /// Fit the entire board cleanly (`16:10`), ideal for inspecting spatial layout, arrows & density.
    Overview,
    /// Exact `16:9` or `9:16` playback camera framing for a specific 0-based `step_index`, computed
    /// through Telluma's real `PlayerState::target_camera`.
    Step {
        step_index: usize,
        /// When `true`, renders all cards at that step's camera; when `false` (default), hides
        /// unrevealed steps just like live playback.
        show_all: bool,
        /// Playback frame aspect ratio (`16:9` default or `9:16` portrait).
        aspect: PreviewAspect,
    },
}

/// Output of [`render_board_preview_png`].
pub struct BoardPreviewPng {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn compute_full_overview_framing(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    vw: f32,
    vh: f32,
) -> Option<(f32, f32, f32)> {
    let full_bounds = Rect::union_all(
        node_rects
            .values()
            .copied()
            .chain(board.frees.iter().map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0)))),
    )?;
    let pad = (vw * 0.055).max(20.0);
    let avail_w = (vw - pad * 2.0).max(1.0);
    let avail_h = (vh - pad * 2.0).max(1.0);
    let scale = (avail_w / full_bounds.w.max(1.0))
        .min(avail_h / full_bounds.h.max(1.0))
        .min(1.0);
    Some((
        full_bounds.x + full_bounds.w * 0.5,
        full_bounds.y + full_bounds.h * 0.5,
        scale,
    ))
}

/// Render an offscreen real-canvas PNG preview of `board` for MCP visual self-inspection or
/// high-resolution PNG export (`Overview` 16:10 or playback `Step` 16:9 / 9:16).
pub fn render_board_preview_png(
    board: &Board,
    assets: &AssetStore,
    template: &Template,
    mode: PreviewMode,
    pixel_width: u32,
) -> Option<BoardPreviewPng> {
    let (px_w, px_h, raster_scale, vw, vh) = match mode {
        PreviewMode::Step {
            aspect: PreviewAspect::Portrait9By16,
            ..
        } => {
            // Snap to nearest multiple of 9 in [360, 1440] so height is an exact integer 9:16
            // multiple (e.g. 720×1280, 1080×1920, 1440×2560).
            let snapped_w = ((pixel_width.clamp(360, 1440) + 4) / 9) * 9;
            let snapped_h = (snapped_w / 9) * 16;
            let scale = (snapped_w as f32 / 720.0).max(1.0);
            let (logical_w, logical_h) = if snapped_w >= 720 {
                (720.0_f32, 1280.0_f32)
            } else {
                (snapped_w as f32, snapped_h as f32)
            };
            (snapped_w, snapped_h, scale, logical_w, logical_h)
        }
        PreviewMode::Step {
            aspect: PreviewAspect::Landscape16By9,
            ..
        } => {
            let w = pixel_width.clamp(640, 2560);
            let h = ((w as f32 * 9.0 / 16.0).round() as u32).max(360);
            let scale = (w as f32 / 1280.0).max(1.0);
            (w, h, scale, w as f32 / scale, h as f32 / scale)
        }
        PreviewMode::Overview => {
            let w = pixel_width.clamp(640, 2560);
            let h = ((w as f32 * 10.0 / 16.0).round() as u32).max(400);
            let scale = (w as f32 / 1280.0).max(1.0);
            (w, h, scale, w as f32 / scale, h as f32 / scale)
        }
    };

    let image_dims = assets.image_dimensions();
    let node_rects: HashMap<NodeId, Rect> = board
        .nodes
        .iter()
        .map(|node| {
            let plan = plan_card_ops(node, template, None, &image_dims, Lang::Zh);
            (
                node.id,
                Rect::new(node.x, node.y, plan.world_w.max(1.0), plan.world_h.max(1.0)),
            )
        })
        .collect();
    let edges = compute_edges(board, &node_rects);

    let (framing, player_state) = match mode {
        PreviewMode::Overview => (compute_full_overview_framing(board, &node_rects, vw, vh), None),
        PreviewMode::Step {
            step_index,
            show_all,
            ..
        } => {
            if let Some(player) = PlayerState::start(board, step_index) {
                let cam = player.target_camera(board, &node_rects, Size2::new(vw, vh));
                let center = cam.screen_to_world(Point2::new(vw * 0.5, vh * 0.5));
                (
                    Some((center.x, center.y, cam.s)),
                    (!show_all).then_some(player),
                )
            } else {
                (compute_full_overview_framing(board, &node_rects, vw, vh), None)
            }
        }
    };

    let ops = build_snapshot_ops(
        board,
        &node_rects,
        &edges,
        assets,
        &image_dims,
        template,
        vw,
        vh,
        framing,
        player_state.as_ref(),
    );
    let png = rasterize_surface_png(vw, vh, raster_scale, &ops)
        .or_else(|| render_software_fallback_png(board, &node_rects, template))?;
    let (actual_w, actual_h) = crate::engine::sniff_image_dimensions(&png).unwrap_or((px_w, px_h));
    Some(BoardPreviewPng {
        png,
        width: actual_w,
        height: actual_h,
    })
}

/// Directly render a real-canvas Retina GPU [`RenderImage`] thumbnail (`600 × 375`, `16:10`)
/// for the Home window, matching active Light/Dark mode with zero PNG encode/decode roundtrip.
pub fn render_board_thumbnail_image(
    board: &Board,
    assets: &AssetStore,
    template: &Template,
) -> Option<Arc<RenderImage>> {
    let image_dims = assets.image_dimensions();
    let node_rects: HashMap<NodeId, Rect> = board
        .nodes
        .iter()
        .map(|node| {
            let plan = plan_card_ops(node, template, None, &image_dims, Lang::Zh);
            (
                node.id,
                Rect::new(node.x, node.y, plan.world_w.max(1.0), plan.world_h.max(1.0)),
            )
        })
        .collect();
    let edges = compute_edges(board, &node_rects);
    let framing = compute_snapshot_framing(board, &node_rects, HOME_LOGICAL_W, HOME_LOGICAL_H);
    let ops = build_snapshot_ops(
        board,
        &node_rects,
        &edges,
        assets,
        &image_dims,
        template,
        HOME_LOGICAL_W,
        HOME_LOGICAL_H,
        framing,
        None,
    );
    rasterize_surface(HOME_LOGICAL_W, HOME_LOGICAL_H, 0.0, HOME_SCALE, &ops)
        .map(|surface| surface.image)
}

/// Render a high-resolution `1200 × 750` (`16:10`) Retina PNG snapshot of `board` for storage
/// inside `.telluma` archives (and ready for direct extraction onto product showcase websites).
pub fn render_board_thumbnail_png(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    edges: &[EdgeGeometry],
    assets: &AssetStore,
    template: &Template,
) -> Option<Vec<u8>> {
    let image_dims = assets.image_dimensions();
    let framing = compute_snapshot_framing(board, node_rects, COVER_LOGICAL_W, COVER_LOGICAL_H);
    let ops = build_snapshot_ops(
        board,
        node_rects,
        edges,
        assets,
        &image_dims,
        template,
        COVER_LOGICAL_W,
        COVER_LOGICAL_H,
        framing,
        None,
    );
    if let Some(png) = rasterize_surface_png(COVER_LOGICAL_W, COVER_LOGICAL_H, COVER_SCALE, &ops) {
        return Some(png);
    }
    render_software_fallback_png(board, node_rects, template)
}

#[allow(clippy::too_many_arguments)]
fn build_snapshot_ops(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    edges: &[EdgeGeometry],
    assets: &AssetStore,
    image_dims: &HashMap<String, (u32, u32)>,
    template: &Template,
    vw: f32,
    vh: f32,
    framing: Option<(f32, f32, f32)>,
    player_filter: Option<&PlayerState>,
) -> Vec<DrawOp> {
    let mut ops = Vec::with_capacity(128 + board.nodes.len() * 2 + edges.len() * 3);

    // 0. Canvas background.
    ops.push(DrawOp::RoundedRect {
        x: 0.0,
        y: 0.0,
        w: vw,
        h: vh,
        radius: 0.0,
        fill: Some(hsla_rgba(template.canvas_bg)),
        stroke: None,
    });

    let Some((cx, cy, scale)) = framing else {
        push_dot_grid(&mut ops, vw, vh, 14.0, 0.0, 0.0, template.dot_color);
        return ops;
    };

    // Subtle world-aligned Telluma dot grid (coarsened cleanly when zoomed far out to avoid moiré).
    let mut dot_step = 24.0 * scale;
    while dot_step < 10.0 {
        dot_step *= 2.0;
    }
    let off_x = (vw * 0.5 - cx * scale).rem_euclid(dot_step);
    let off_y = (vh * 0.5 - cy * scale).rem_euclid(dot_step);
    push_dot_grid(&mut ops, vw, vh, dot_step, off_x, off_y, template.dot_color);

    let to_pt = |wx: f32, wy: f32| -> (f32, f32) {
        (vw * 0.5 + (wx - cx) * scale, vh * 0.5 + (wy - cy) * scale)
    };
    let margin = 40.0_f32;
    let is_visible_rect = |x: f32, y: f32, w: f32, h: f32| -> bool {
        x + w >= -margin && x <= vw + margin && y + h >= -margin && y <= vh + margin
    };

    // 1. Background grouping frames (dashed rounded outline + real title pill).
    for free in &board.frees {
        if let Some(player) = player_filter
            && !player.is_free_revealed(board, node_rects, free.id)
        {
            continue;
        }
        if let FreeContent::Frame { title, style } = &free.content {
            let (x, y) = to_pt(free.x, free.y);
            let w = (free.w * scale).max(6.0);
            let h = (free.h * scale).max(6.0);
            if !is_visible_rect(x, y, w, h) {
                continue;
            }
            let fs = template.frame_style(style);
            let r = (template.frame_radius * scale).max(4.0);
            let sw = (1.5 * scale).max(0.85);
            ops.push(DrawOp::DashedRoundedRect {
                x,
                y,
                w,
                h,
                radius: r,
                fill: Some(hsla_rgba(fs.fill)),
                stroke: (hsla_rgba(fs.border), sw),
                dash: [(6.0 * scale).max(3.0), (4.0 * scale).max(2.0)],
            });

            if !title.is_empty() {
                let font_sz = (13.0 * scale).max(3.5);
                let lh = font_sz * 1.35;
                let fg = hsla_rgba(fs.label_text);
                let (tw, th) = measure_text_block(&TextRasterSpec {
                    text: title,
                    mono: false,
                    font_size: font_sz,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: lh,
                    color: fg,
                    max_width: None,
                    spans: &[],
                    scale: STANDARD_RASTER_SCALE,
                });
                let px_pad = (12.0 * scale).max(3.5);
                let py_pad = (4.0 * scale).max(1.5);
                let pill_w = tw + px_pad * 2.0;
                let pill_h = th + py_pad * 2.0;
                let pill_x = x + 24.0 * scale;
                let pill_y = y - pill_h * 0.5;
                ops.push(DrawOp::RoundedRect {
                    x: pill_x,
                    y: pill_y,
                    w: pill_w,
                    h: pill_h,
                    radius: pill_h * 0.5,
                    fill: Some(hsla_rgba(template.canvas_bg)),
                    stroke: Some((hsla_rgba(fs.pill_border), (1.0 * scale).max(0.6))),
                });
                ops.push(DrawOp::Text {
                    x: pill_x + px_pad,
                    y: pill_y + py_pad,
                    max_width: None,
                    clip_width: None,
                    align: DrawTextAlign::Left,
                    text: title.clone(),
                    mono: false,
                    font_size: font_sz,
                    font_weight: FontWeight::MEDIUM.0,
                    line_height: lh,
                    color: fg,
                    spans: Vec::new(),
                });
            }
        }
    }

    // 2. Real cards rendered via Telluma's exact `plan_card_ops` + soft Gaussian drop shadow.
    let card_shadow_rgba = hsla_rgba(if template.mode.is_dark() {
        gpui::black().opacity(0.32)
    } else {
        template.card_shadow.opacity(0.95)
    });

    for node in &board.nodes {
        if let Some(player) = player_filter
            && player.node_visual(board, node.id) == NodePlayVisual::Hidden
        {
            continue;
        }
        let Some(&rect) = node_rects.get(&node.id) else {
            continue;
        };
        let (sx, sy) = to_pt(rect.x, rect.y);
        let sw = rect.w * scale;
        let sh = rect.h * scale;
        if !is_visible_rect(sx, sy, sw, sh) {
            continue;
        }

        let code_lines = match &node.content {
            NodeContent::Code { lang, code, .. } => Some(highlight_code_lines(*lang, code)),
            _ => None,
        };
        let mut plan = plan_card_ops(node, template, code_lines.as_deref(), image_dims, Lang::Zh);

        // Embed real user photo bytes for `Image` cards and poster PNG bytes for `Video` cards.
        let media_asset_key = match &node.content {
            NodeContent::Image {
                asset: Some(key), ..
            }
            | NodeContent::Video {
                poster: Some(key), ..
            } => Some(key.as_str()),
            _ => None,
        };
        if let Some(key) = media_asset_key
            && let (Some((slot, slot_r)), Some(raw)) = (plan.image_slot, assets.get(key))
        {
            plan.ops.push(DrawOp::EncodedImage {
                x: slot.x,
                y: slot.y,
                w: slot.w,
                h: slot.h,
                radius: slot_r,
                bytes: Arc::from(raw),
            });
        }

        let scx = sx + sw * 0.5;
        let scy = sy + sh * 0.5;
        let shadow = plan.has_opaque_surface.then_some((
            card_shadow_rgba,
            (8.0 * scale).max(1.5),
            (20.0 * scale).max(3.5),
            plan.corner_radius,
        ));
        ops.push(DrawOp::SubSurface {
            cx: scx,
            cy: scy,
            w: plan.world_w,
            h: plan.world_h,
            scale,
            rotation_deg: plan.rotation,
            shadow,
            ops: plan.ops,
        });
    }

    // 3. Smooth anti-aliased Bezier edges + notched arrowheads + real edge label pills.
    let edge_w = (2.2 * scale).max(1.1);
    for geo in edges {
        let edge_vis = player_filter.and_then(|player| {
            board
                .edge(geo.edge_id)
                .map(|edge| player.edge_visual(board, edge))
        });
        if edge_vis == Some(EdgePlayVisual::Hidden) {
            continue;
        }
        let edge_rgba = hsla_rgba(if edge_vis == Some(EdgePlayVisual::Highlighted) {
            template.highlight
        } else {
            template.edge
        });
        let pts: Vec<(f32, f32)> = geo.samples.iter().map(|p| to_pt(p.x, p.y)).collect();
        let any_vis = pts
            .iter()
            .any(|&(x, y)| x >= -margin && x <= vw + margin && y >= -margin && y <= vh + margin);
        if !any_vis {
            continue;
        }
        ops.push(DrawOp::Polyline {
            points: pts,
            color: edge_rgba,
            width: edge_w,
        });
        let arrow_pts: Vec<(f32, f32)> = geo.arrow.iter().map(|p| to_pt(p.x, p.y)).collect();
        ops.push(DrawOp::Polygon {
            points: arrow_pts,
            fill: edge_rgba,
        });

        if let Some(edge) = board.edge(geo.edge_id)
            && !edge.label.is_empty()
        {
            let (lx, ly) = to_pt(geo.label_center.x, geo.label_center.y);
            let font_sz = (14.0 * scale).max(3.5);
            let lh = font_sz * 1.35;
            let fg = hsla_rgba(template.frame_label_text);
            let (tw, th) = measure_text_block(&TextRasterSpec {
                text: &edge.label,
                mono: false,
                font_size: font_sz,
                font_weight: FontWeight::MEDIUM.0,
                line_height: lh,
                color: fg,
                max_width: None,
                spans: &[],
                scale: STANDARD_RASTER_SCALE,
            });
            let px_pad = (11.0 * scale).max(3.0);
            let py_pad = (4.5 * scale).max(1.5);
            let pill_w = tw + px_pad * 2.0;
            let pill_h = th + py_pad * 2.0;
            ops.push(DrawOp::RoundedRect {
                x: lx - pill_w * 0.5,
                y: ly - pill_h * 0.5,
                w: pill_w,
                h: pill_h,
                radius: pill_h * 0.5,
                fill: Some(hsla_rgba(template.canvas_bg)),
                stroke: Some((hsla_rgba(template.label_border), (1.0 * scale).max(0.6))),
            });
            ops.push(DrawOp::Text {
                x: lx - tw * 0.5,
                y: ly - th * 0.5,
                max_width: None,
                clip_width: None,
                align: DrawTextAlign::Left,
                text: edge.label.clone(),
                mono: false,
                font_size: font_sz,
                font_weight: FontWeight::MEDIUM.0,
                line_height: lh,
                color: fg,
                spans: Vec::new(),
            });
        }
    }

    // 4. Foreground free annotations (labels & ellipses).
    for free in &board.frees {
        if let Some(player) = player_filter
            && !player.is_free_revealed(board, node_rects, free.id)
        {
            continue;
        }
        match &free.content {
            FreeContent::Label { text } if !text.is_empty() => {
                let (x, y) = to_pt(free.x, free.y);
                if !is_visible_rect(x, y, 200.0 * scale, 50.0 * scale) {
                    continue;
                }
                let font_sz = (template.free_label_size * scale).max(4.5);
                ops.push(DrawOp::Text {
                    x,
                    y,
                    max_width: None,
                    clip_width: None,
                    align: DrawTextAlign::Left,
                    text: text.clone(),
                    mono: false,
                    font_size: font_sz,
                    font_weight: FontWeight::SEMIBOLD.0,
                    line_height: font_sz * 1.3,
                    color: hsla_rgba(template.free_label_text),
                    spans: Vec::new(),
                });
            }
            FreeContent::Shape {
                shape: ShapeKind::Ellipse,
            } => {
                let (x, y) = to_pt(free.x, free.y);
                let w = (free.w * scale).max(4.0);
                let h = (free.h * scale).max(4.0);
                if !is_visible_rect(x, y, w, h) {
                    continue;
                }
                ops.push(DrawOp::Ellipse {
                    cx: x + w * 0.5,
                    cy: y + h * 0.5,
                    rx: w * 0.5,
                    ry: h * 0.5,
                    stroke_color: hsla_rgba(template.shape_stroke),
                    stroke_width: (template.shape_stroke_width * scale).max(1.0),
                });
            }
            _ => {}
        }
    }

    ops
}

fn push_dot_grid(
    ops: &mut Vec<DrawOp>,
    vw: f32,
    vh: f32,
    step: f32,
    off_x: f32,
    off_y: f32,
    dot_color: Hsla,
) {
    let dot_rgba = hsla_rgba(dot_color.opacity(0.65));
    let d = (step * 0.095).clamp(1.1, 1.8);
    let r = d * 0.5;
    let mut y = off_y;
    while y < vh {
        let mut x = off_x;
        while x < vw {
            ops.push(DrawOp::RoundedRect {
                x: x - r,
                y: y - r,
                w: d,
                h: d,
                radius: r,
                fill: Some(dot_rgba),
                stroke: None,
            });
            x += step;
        }
        y += step;
    }
}

fn hsla_rgba(color: Hsla) -> [f32; 4] {
    let rgba: Rgba = color.into();
    [rgba.r, rgba.g, rgba.b, rgba.a]
}

fn render_software_fallback_png(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    template: &Template,
) -> Option<Vec<u8>> {
    use image::{ImageFormat, Rgba as Px, RgbaImage};
    use std::io::Cursor;

    let to_px_col = |c: Hsla| -> Px<u8> {
        let r: Rgba = c.into();
        Px([
            (r.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (r.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (r.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (r.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ])
    };
    let mut img = RgbaImage::from_pixel(FALLBACK_W, FALLBACK_H, to_px_col(template.canvas_bg));
    if let Some((cx, cy, lscale)) =
        compute_snapshot_framing(board, node_rects, COVER_LOGICAL_W, COVER_LOGICAL_H)
    {
        let s = lscale * COVER_SCALE;
        for node in &board.nodes {
            if let Some(&r) = node_rects.get(&node.id) {
                let x0 = ((FALLBACK_W as f32 * 0.5 + (r.x - cx) * s).round() as i32)
                    .clamp(0, FALLBACK_W as i32) as u32;
                let y0 = ((FALLBACK_H as f32 * 0.5 + (r.y - cy) * s).round() as i32)
                    .clamp(0, FALLBACK_H as i32) as u32;
                let x1 = ((FALLBACK_W as f32 * 0.5 + (r.right() - cx) * s).round() as i32)
                    .clamp(0, FALLBACK_W as i32) as u32;
                let y1 = ((FALLBACK_H as f32 * 0.5 + (r.bottom() - cy) * s).round() as i32)
                    .clamp(0, FALLBACK_H as i32) as u32;
                let col = to_px_col(template.card_style(&node.style).bg);
                for py in y0..y1 {
                    for px_x in x0..x1 {
                        img.put_pixel(px_x, py, col);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::sniff_image_dimensions;
    use crate::model::{CardSurface, Node, StyleId, TemplateId, TextAlign, TextSize};

    #[test]
    fn long_vertical_board_frames_opening_steps_and_renders_hd_1200x750_cover_png() {
        let mut board = Board::empty(TemplateId::Beige);
        let mut rects = HashMap::new();
        for i in 0..17u128 {
            let id = NodeId::from_u128(i + 1);
            let y = i as f32 * 400.0;
            board.nodes.push(Node {
                id,
                x: 0.0,
                y,
                w: 480.0,
                min_h: 260.0,
                rotation: 0.0,
                style: if i == 0 {
                    StyleId::soft()
                } else {
                    StyleId::default_slot()
                },
                group_id: None,
                content: NodeContent::Text {
                    size: if i == 0 { TextSize::L } else { TextSize::M },
                    surface: CardSurface::Solid,
                    align: TextAlign::Left,
                    markdown: format!("> STEP {}\n# 第 {} 步核心要点\n- 真实排版与中文渲染", i + 1, i + 1),
                },
            });
            board.steps.push(vec![id]);
            rects.insert(id, Rect::new(0.0, y, 480.0, 260.0));
        }

        let (cx, cy, scale) =
            compute_snapshot_framing(&board, &rects, COVER_LOGICAL_W, COVER_LOGICAL_H)
                .expect("framing");
        assert!(scale >= 0.18, "expected crisp cover scale, got {scale}");
        assert!(cy < 1200.0, "expected focus near opening steps, got cy={cy}");
        assert!((cx - 240.0).abs() < 1.0);

        let edges = compute_edges(&board, &rects);
        let assets = AssetStore::new();
        let png = render_board_thumbnail_png(&board, &rects, &edges, &assets, &Template::beige())
            .expect("HD Retina PNG cover");
        assert_eq!(sniff_image_dimensions(&png), Some((1200, 750)));
    }

    #[test]
    fn thumbnail_renders_video_poster_for_seamless_and_window_frames() {
        use image::{ImageFormat, Rgba as Px, RgbaImage};
        use std::io::Cursor;

        let mut poster_img = RgbaImage::from_pixel(320, 180, Px([32, 140, 220, 255]));
        poster_img.put_pixel(10, 10, Px([240, 80, 40, 255]));
        let mut poster_png = Vec::new();
        poster_img
            .write_to(&mut Cursor::new(&mut poster_png), ImageFormat::Png)
            .unwrap();

        let mut assets = AssetStore::new();
        let poster_key = assets.insert_bytes(poster_png, "png");
        let video_key = assets.insert_bytes(vec![0u8; 32], "mp4");

        let mut board = Board::empty(TemplateId::Beige);
        let n1 = NodeId::from_u128(101);
        let n2 = NodeId::from_u128(102);
        board.nodes.push(Node {
            id: n1,
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(video_key.clone()),
                poster: Some(poster_key.clone()),
                duration_ms: 6_000,
                frame: crate::model::VideoFrame::Seamless,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: String::new(),
            },
        });
        board.nodes.push(Node {
            id: n2,
            x: 620.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: -2.5,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(video_key),
                poster: Some(poster_key),
                duration_ms: 8_500,
                frame: crate::model::VideoFrame::Window,
                playback: crate::model::VideoPlayback::Loop,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: false,
                markdown: "# Screen Demo".into(),
            },
        });
        board.steps = vec![vec![n1], vec![n2]];

        let preview = render_board_preview_png(
            &board,
            &assets,
            &Template::beige(),
            PreviewMode::Overview,
            1280,
        )
        .expect("video overview preview");
        assert!(preview.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(preview.width, 1280);
    }
}
