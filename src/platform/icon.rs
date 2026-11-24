//! Cross-platform Telluma brand app icon vector recipe.
//!
//! Expresses the icon purely in terms of [`DrawOp`] primitives and renders through
//! [`super::rasterize_surface_png`], so macOS (`.icns` / Dock) and future platforms
//! (Windows `.ico` / taskbar) share one single source of truth with zero duplicated drawing code.

use super::{DrawOp, rasterize_surface_png};

/// Build the declarative [`DrawOp`] list for Telluma's `dim × dim` square brand icon.
///
/// Matches Apple's macOS icon grid (`~9.8%` transparent outer margin, `22.5%` squircle radius,
/// soft shadow, vibrant `#007AFF` blue squircle, and Telluma's hollow-node → curve → illuminated
/// warm-cream destination-node emblem).
pub fn build_app_icon_ops(dim: usize) -> Vec<DrawOp> {
    let wf = dim.clamp(64, 1024) as f32;
    let pad = wf * 0.098;
    let side = wf - pad * 2.0;
    let r = side * 0.225;

    let mut ops = Vec::with_capacity(8);

    // 1. Subtle drop shadow + vibrant Telluma accent blue squircle (`#007AFF`).
    ops.push(DrawOp::RoundedRect {
        x: pad,
        y: pad + wf * 0.018,
        w: side,
        h: side,
        radius: r,
        fill: Some([0.0, 0.24, 0.60, 0.24]),
        stroke: None,
    });
    ops.push(DrawOp::RoundedRect {
        x: pad,
        y: pad,
        w: side,
        h: side,
        radius: r,
        fill: Some([0.0, 122.0 / 255.0, 1.0, 1.0]),
        stroke: None,
    });

    // Subtle crisp inner highlight rim (offset outward by `rim_w/2` so centered stroke matches grid).
    let rim_w = (wf * 0.006).max(1.0);
    let rim_inset = wf * 0.004 - rim_w * 0.5;
    ops.push(DrawOp::RoundedRect {
        x: pad + rim_inset,
        y: pad + rim_inset,
        w: side - rim_inset * 2.0,
        h: side - rim_inset * 2.0,
        radius: (r - rim_inset).max(0.0),
        fill: None,
        stroke: Some(([1.0, 1.0, 1.0, 0.20], rim_w)),
    });

    // 2. Telluma emblem in 52×52 logical space centered inside the squircle (`~64%` of squircle).
    let mark_size = side * 0.64;
    let ox = pad + (side - mark_size) * 0.5;
    let oy = pad + (side - mark_size) * 0.5;
    let s = mark_size / 52.0;

    // Warm Telluma cream (`#faf9f5`) luminous halo behind destination node ("Luma").
    let cream = [250.0 / 255.0, 249.0 / 255.0, 245.0 / 255.0];
    let halo_r = 11.4 * s;
    ops.push(DrawOp::RoundedRect {
        x: ox + 35.5 * s - halo_r,
        y: oy + 34.5 * s - halo_r,
        w: halo_r * 2.0,
        h: halo_r * 2.0,
        radius: halo_r,
        fill: Some([cream[0], cream[1], cream[2], 0.24]),
        stroke: None,
    });

    // Hollow starting node (compensate for `DrawOp::RoundedRect` inner-half stroke inset so
    // stroke centerline sits at exact radius `7.8 * s`).
    let stroke_w = 3.3 * s;
    let start_outer_r = 7.8 * s + stroke_w * 0.5;
    ops.push(DrawOp::RoundedRect {
        x: ox + 17.5 * s - start_outer_r,
        y: oy + 17.5 * s - start_outer_r,
        w: start_outer_r * 2.0,
        h: start_outer_r * 2.0,
        radius: start_outer_r,
        fill: None,
        stroke: Some(([1.0, 1.0, 1.0, 0.94], stroke_w)),
    });

    // Curved narrative connector sampled finely into a round-capped polyline.
    let p0 = (ox + 23.5 * s, oy + 22.8 * s);
    let p1 = (ox + 27.4 * s, oy + 24.4 * s);
    let p2 = (ox + 29.4 * s, oy + 26.4 * s);
    let p3 = (ox + 30.6 * s, oy + 28.8 * s);
    let steps = 24usize;
    let mut curve_pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.0
            + 3.0 * u * u * t * p1.0
            + 3.0 * u * t * t * p2.0
            + t * t * t * p3.0;
        let y = u * u * u * p0.1
            + 3.0 * u * u * t * p1.1
            + 3.0 * u * t * t * p2.1
            + t * t * t * p3.1;
        curve_pts.push((x, y));
    }
    ops.push(DrawOp::Polyline {
        points: curve_pts,
        color: [1.0, 1.0, 1.0, 0.94],
        width: stroke_w,
    });

    // Solid illuminated destination node (warm Telluma cream `#faf9f5`).
    let dst_r = 8.2 * s;
    ops.push(DrawOp::RoundedRect {
        x: ox + 35.5 * s - dst_r,
        y: oy + 34.5 * s - dst_r,
        w: dst_r * 2.0,
        h: dst_r * 2.0,
        radius: dst_r,
        fill: Some([cream[0], cream[1], cream[2], 1.0]),
        stroke: None,
    });

    ops
}

/// Render Telluma's `dim × dim` square brand app icon as PNG bytes using the active platform backend.
pub fn render_app_icon_png(dim: usize) -> Option<Vec<u8>> {
    let w = dim.clamp(64, 1024) as f32;
    let ops = build_app_icon_ops(dim);
    rasterize_surface_png(w, w, 1.0, &ops)
}
