//! Pure GPU canvas rendering for directed cubic-Bezier edges, arrowheads, and label pills.
//!
//! Curves, notched terracotta arrowheads, and Retina-cached label pills are all painted in
//! lightweight `inset_0` GPU `canvas` layers (zero Taffy flexbox divs) for 120 FPS zoom smoothness.

use gpui::{
    AnyElement, BorderStyle, Bounds, Corners, Edges, FontWeight, Hsla, LineCap, PaintQuad,
    PathBuilder, PathStyle, Pixels, StrokeOptions, Window, canvas, div, point, prelude::*, px,
    size,
};

use crate::engine::{Camera, EdgeGeometry, Point2};
use crate::platform::RasterizedText;
use crate::theme::Template;

use super::card_cache::{CardTextureCache, RasterTier};

/// Default world-space stroke width of an edge curve (`docs/play-mode.md`).
pub const EDGE_STROKE_WIDTH: f32 = 2.5;

/// Parameters describing how to render one edge on the current frame.
pub struct EdgeRenderSpec<'a> {
    pub geometry: &'a EdgeGeometry,
    pub label: &'a str,
    pub color: Hsla,
    pub stroke_width: f32,
    /// Optional translucent halo drawn behind the curve when selected in edit mode.
    pub selected_glow: Option<Hsla>,
    /// Render the curve as a delicate dashed stroke (used for unrevealed ghost edges while holding `F`).
    pub dashed: bool,
    /// Curve draw-in progress in `0.0..=1.0`.
    pub draw_progress: f32,
    /// Arrowhead opacity in `0.0..=1.0`.
    pub arrow_opacity: f32,
    /// Label pill opacity in `0.0..=1.0`.
    pub label_opacity: f32,
}

/// Owned paint payload for an edge stroke + arrowhead.
struct PaintableEdgeStroke {
    geometry: EdgeGeometry,
    color: Hsla,
    stroke_width: f32,
    selected_glow: Option<Hsla>,
    dashed: bool,
    draw_progress: f32,
    arrow_opacity: f32,
}

/// Owned paint payload for one edge label pill.
struct PaintableEdgeLabel {
    center: Point2,
    opacity: f32,
    label: RasterizedText,
}

/// Render all visible edge curves, arrowheads, and label pills in GPU `canvas` layers.
pub fn render_edges_layer(
    specs: &[EdgeRenderSpec<'_>],
    cam: Camera,
    tier: RasterTier,
    template: &Template,
    cache: &mut CardTextureCache,
) -> AnyElement {
    let mut strokes = Vec::with_capacity(specs.len());
    let mut opaque_labels = Vec::new();
    let mut fading_labels = Vec::new();

    for spec in specs {
        if spec.draw_progress > 0.0 || spec.arrow_opacity > 0.0 {
            strokes.push(PaintableEdgeStroke {
                geometry: spec.geometry.clone(),
                color: spec.color,
                stroke_width: spec.stroke_width,
                selected_glow: spec.selected_glow,
                dashed: spec.dashed,
                draw_progress: spec.draw_progress.clamp(0.0, 1.0),
                arrow_opacity: spec.arrow_opacity.clamp(0.0, 1.0),
            });
        }
        if !spec.label.is_empty() && spec.label_opacity > 0.01 {
            if let Some(tex) = cache
                .get_or_bake_label(
                    spec.label,
                    false,
                    14.0,
                    FontWeight::MEDIUM,
                    1.35,
                    template.frame_label_text,
                    tier,
                )
                .cloned()
            {
                let op = spec.label_opacity.clamp(0.0, 1.0);
                let item = PaintableEdgeLabel {
                    center: spec.geometry.label_center,
                    opacity: op,
                    label: tex,
                };
                if op >= 0.999 {
                    opaque_labels.push(item);
                } else {
                    fading_labels.push(item);
                }
            }
        }
    }

    let pill_bg = template.canvas_bg;
    let pill_border = template.label_border;

    let mut container = div().absolute().inset_0().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _cx| {
                for edge in &strokes {
                    paint_edge_stroke_and_arrow(bounds, cam, edge, window);
                }
                for label in &opaque_labels {
                    paint_edge_label(bounds, cam, label, pill_bg, pill_border, window);
                }
            },
        )
        .absolute()
        .inset_0(),
    );

    // Batch consecutive fading labels that share the same opacity (e.g. all preview-all ghost
    // labels) into one `canvas` layer instead of allocating a separate element per edge.
    let mut fade_batch: Vec<PaintableEdgeLabel> = Vec::new();
    let mut fade_op: Option<f32> = None;
    let flush_fade =
        |buf: &mut Vec<PaintableEdgeLabel>, op_slot: &mut Option<f32>, parent: gpui::Div| {
            let Some(op) = op_slot.take() else {
                return parent;
            };
            if buf.is_empty() {
                return parent;
            }
            let batch = std::mem::take(buf);
            parent.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _cx| {
                        for label in &batch {
                            paint_edge_label(bounds, cam, label, pill_bg, pill_border, window);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .opacity(op),
            )
        };

    for label in fading_labels {
        let op = label.opacity;
        if let Some(cur) = fade_op
            && (cur - op).abs() < 0.002
        {
            fade_batch.push(label);
            continue;
        }
        container = flush_fade(&mut fade_batch, &mut fade_op, container);
        fade_op = Some(op);
        fade_batch.push(label);
    }
    container = flush_fade(&mut fade_batch, &mut fade_op, container);

    container.into_any_element()
}

fn sample_at_arc_length(geo: &EdgeGeometry, dist: f32) -> Point2 {
    if dist <= 0.0 {
        return geo.samples[0];
    }
    let last = geo.samples.len() - 1;
    if dist >= geo.cum_lengths[last] {
        return geo.samples[last];
    }
    let idx = geo
        .cum_lengths
        .partition_point(|&l| l < dist)
        .clamp(1, last);
    let l0 = geo.cum_lengths[idx - 1];
    let l1 = geo.cum_lengths[idx];
    let t = if (l1 - l0).abs() > f32::EPSILON {
        ((dist - l0) / (l1 - l0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let a = geo.samples[idx - 1];
    let b = geo.samples[idx];
    Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn to_screen(bounds: Bounds<Pixels>, cam: Camera, world: Point2) -> gpui::Point<Pixels> {
    let p = cam.world_to_screen(world);
    point(bounds.origin.x + px(p.x), bounds.origin.y + px(p.y))
}

fn paint_edge_stroke_and_arrow(
    bounds: Bounds<Pixels>,
    cam: Camera,
    edge: &PaintableEdgeStroke,
    window: &mut Window,
) {
    let stroke_px = (edge.stroke_width * cam.s).max(0.8);

    // 1. Curve stroke (dashed when pending ghost, full cubic Bezier when complete, trimmed polyline during draw-in).
    if edge.draw_progress > 0.0 {
        let build_curve = |line_width: f32| {
            let mut builder = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width,
                line_cap: LineCap::Round,
                ..Default::default()
            }));
            if edge.dashed {
                let total = edge.geometry.total_length();
                if total > f32::EPSILON {
                    let dash_w = (5.5 / cam.s.max(0.08)).clamp(8.0, 26.0);
                    let gap_w = (5.0 / cam.s.max(0.08)).clamp(7.0, 22.0);
                    let stride = dash_w + gap_w;
                    let max_d = total * edge.draw_progress;
                    let mut d = 0.0_f32;
                    while d < max_d {
                        let d_end = (d + dash_w).min(max_d);
                        let p0 = sample_at_arc_length(&edge.geometry, d);
                        let p1 = sample_at_arc_length(&edge.geometry, d_end);
                        builder.move_to(to_screen(bounds, cam, p0));
                        builder.line_to(to_screen(bounds, cam, p1));
                        d += stride;
                    }
                }
            } else if edge.draw_progress >= 1.0 {
                let s = to_screen(bounds, cam, edge.geometry.start);
                let c1 = to_screen(bounds, cam, edge.geometry.ctrl1);
                let c2 = to_screen(bounds, cam, edge.geometry.ctrl2);
                let e = to_screen(bounds, cam, edge.geometry.end);
                builder.move_to(s);
                builder.cubic_bezier_to(e, c1, c2);
            } else {
                let pts = edge.geometry.trimmed_polyline(edge.draw_progress);
                if pts.len() >= 2 {
                    builder.move_to(to_screen(bounds, cam, pts[0]));
                    for &pt in &pts[1..] {
                        builder.line_to(to_screen(bounds, cam, pt));
                    }
                }
            }
            builder.build().ok()
        };

        // Optional translucent selection halo behind the main curve.
        if let Some(glow) = edge.selected_glow
            && let Some(path) = build_curve(stroke_px + 8.0)
        {
            window.paint_path(path, glow);
        }
        if let Some(path) = build_curve(stroke_px) {
            window.paint_path(path, edge.color);
        }
    }

    // 2. Filled notched arrowhead polygon.
    if edge.arrow_opacity > 0.01 {
        let mut arrow_builder = PathBuilder::fill();
        let verts = [
            to_screen(bounds, cam, edge.geometry.arrow[0]),
            to_screen(bounds, cam, edge.geometry.arrow[1]),
            to_screen(bounds, cam, edge.geometry.arrow[2]),
            to_screen(bounds, cam, edge.geometry.arrow[3]),
        ];
        arrow_builder.add_polygon(&verts, true);
        if let Ok(path) = arrow_builder.build() {
            window.paint_path(path, edge.color.opacity(edge.arrow_opacity));
        }
    }
}

fn paint_edge_label(
    bounds: Bounds<Pixels>,
    cam: Camera,
    edge: &PaintableEdgeLabel,
    pill_bg: Hsla,
    pill_border: Hsla,
    window: &mut Window,
) {
    let s = cam.s;
    let center = cam.world_to_screen(edge.center);
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let pad_x = 12.0 * s;
    let pad_y = 5.0 * s;
    let tw = edge.label.world_w * s;
    let th = edge.label.world_h * s;
    let pill_w = tw + pad_x * 2.0;
    let pill_h = th + pad_y * 2.0;
    let pill_x = ox + center.x - pill_w * 0.5;
    let pill_y = oy + center.y - pill_h * 0.5;

    let pill_bounds = Bounds::new(point(px(pill_x), px(pill_y)), size(px(pill_w), px(pill_h)));
    window.paint_quad(PaintQuad {
        bounds: pill_bounds,
        corner_radii: Corners::all(px(pill_h * 0.5)),
        background: pill_bg.into(),
        border_widths: Edges::all(px((1.0 * s).max(0.75))),
        border_color: pill_border,
        border_style: BorderStyle::Solid,
    });
    let text_bounds = Bounds::new(
        point(px(pill_x + pad_x), px(pill_y + pad_y)),
        size(px(tw), px(th)),
    );
    let _ = window.paint_image(
        text_bounds,
        text_bounds,
        Corners::default(),
        edge.label.image.clone(),
        0,
        false,
    );
}
