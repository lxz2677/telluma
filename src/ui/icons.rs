//! Crisp Retina vector UI icons drawn natively with GPUI's [`PathBuilder`].

use gpui::{
    AnyElement, Bounds, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, StrokeOptions,
    Window, canvas, point, prelude::*, px,
};

/// Render a filled right-pointing play triangle optically centered inside `size_px`.
pub fn icon_play(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = PathBuilder::fill();
        // Normalized 24x24 coordinates shifted slightly right (+1.0) for optical centering.
        let p = |x: f32, y: f32| norm(b, x, y);
        pb.add_polygon(&[p(8.5, 5.5), p(19.5, 12.0), p(8.5, 18.5)], true);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a thin left chevron (`<`).
pub fn icon_chevron_left(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 14.5, 6.0));
        pb.line_to(norm(b, 8.5, 12.0));
        pb.line_to(norm(b, 14.5, 18.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a thin right chevron (`>`).
pub fn icon_chevron_right(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 9.5, 6.0));
        pb.line_to(norm(b, 15.5, 12.0));
        pb.line_to(norm(b, 9.5, 18.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a four-corner overview / fit-all frame icon.
pub fn icon_overview(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        // Top-left corner
        pb.move_to(norm(b, 4.5, 9.0));
        pb.line_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 9.0, 4.5));
        // Top-right corner
        pb.move_to(norm(b, 15.0, 4.5));
        pb.line_to(norm(b, 19.5, 4.5));
        pb.line_to(norm(b, 19.5, 9.0));
        // Bottom-right corner
        pb.move_to(norm(b, 19.5, 15.0));
        pb.line_to(norm(b, 19.5, 19.5));
        pb.line_to(norm(b, 15.0, 19.5));
        // Bottom-left corner
        pb.move_to(norm(b, 9.0, 19.5));
        pb.line_to(norm(b, 4.5, 19.5));
        pb.line_to(norm(b, 4.5, 15.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a minimal diagonal pencil icon (return to edit mode).
pub fn icon_pencil(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        // Pencil body + tip
        pb.move_to(norm(b, 16.5, 4.5));
        pb.line_to(norm(b, 19.5, 7.5));
        pb.line_to(norm(b, 8.5, 18.5));
        pb.line_to(norm(b, 4.5, 19.5));
        pb.line_to(norm(b, 5.5, 15.5));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

fn stroke_builder(width: f32) -> PathBuilder {
    PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

fn norm(bounds: Bounds<Pixels>, x24: f32, y24: f32) -> gpui::Point<Pixels> {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    point(px(ox + w * (x24 / 24.0)), px(oy + h * (y24 / 24.0)))
}

fn icon_canvas(
    size_px: f32,
    paint: impl 'static + FnOnce(Bounds<Pixels>, &mut Window),
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| paint(bounds, window),
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}
