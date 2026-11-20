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

/// Render a playback-order list icon (3 stepped bars with small leading dots).
pub fn icon_list_order(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        for y in [7.0_f32, 12.0, 17.0] {
            pb.move_to(norm(b, 5.0, y));
            pb.line_to(norm(b, 5.2, y));
            pb.move_to(norm(b, 9.5, y));
            pb.line_to(norm(b, 19.0, y));
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a clean `×` close / collapse icon.
pub fn icon_close(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 6.5, 6.5));
        pb.line_to(norm(b, 17.5, 17.5));
        pb.move_to(norm(b, 17.5, 6.5));
        pb.line_to(norm(b, 6.5, 17.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a subtle 6-dot vertical drag grip handle.
pub fn icon_grip(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(2.0);
        for y in [7.5_f32, 12.0, 16.5] {
            for x in [9.5_f32, 14.5] {
                pb.move_to(norm(b, x, y));
                pb.line_to(norm(b, x + 0.1, y));
            }
        }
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

/// Render a crisp curved undo arrow icon.
pub fn icon_undo(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Arrowhead pointing left-up
        pb.move_to(norm(b, 9.0, 6.0));
        pb.line_to(norm(b, 5.0, 10.0));
        pb.line_to(norm(b, 9.0, 14.0));
        // Curved shaft wrapping right and down
        pb.move_to(norm(b, 5.5, 10.0));
        pb.line_to(norm(b, 14.0, 10.0));
        pb.cubic_bezier_to(
            norm(b, 14.0, 18.0),
            norm(b, 19.5, 10.0),
            norm(b, 19.5, 18.0),
        );
        pb.line_to(norm(b, 11.5, 18.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a crisp curved redo arrow icon (mirror of undo).
pub fn icon_redo(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Arrowhead pointing right-up
        pb.move_to(norm(b, 15.0, 6.0));
        pb.line_to(norm(b, 19.0, 10.0));
        pb.line_to(norm(b, 15.0, 14.0));
        // Curved shaft wrapping left and down
        pb.move_to(norm(b, 18.5, 10.0));
        pb.line_to(norm(b, 10.0, 10.0));
        pb.cubic_bezier_to(
            norm(b, 10.0, 18.0),
            norm(b, 4.5, 10.0),
            norm(b, 4.5, 18.0),
        );
        pb.line_to(norm(b, 12.5, 18.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a crisp minus (`-`) icon.
pub fn icon_minus(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 6.5, 12.0));
        pb.line_to(norm(b, 17.5, 12.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a crisp plus (`+`) icon.
pub fn icon_plus(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 6.5, 12.0));
        pb.line_to(norm(b, 17.5, 12.0));
        pb.move_to(norm(b, 12.0, 6.5));
        pb.line_to(norm(b, 12.0, 17.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a selection arrow cursor icon (`V`).
pub fn icon_cursor(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        pb.move_to(norm(b, 6.0, 4.5));
        pb.line_to(norm(b, 6.0, 18.5));
        pb.line_to(norm(b, 10.2, 14.5));
        pb.line_to(norm(b, 13.5, 20.0));
        pb.line_to(norm(b, 15.8, 18.8));
        pb.line_to(norm(b, 12.5, 13.5));
        pb.line_to(norm(b, 18.0, 13.5));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a text-card icon (`T` — rounded card with text lines).
pub fn icon_text_card(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        // Card outline
        pb.move_to(norm(b, 5.5, 5.0));
        pb.line_to(norm(b, 18.5, 5.0));
        pb.line_to(norm(b, 18.5, 19.0));
        pb.line_to(norm(b, 5.5, 19.0));
        pb.close();
        // Text lines inside
        pb.move_to(norm(b, 8.5, 9.5));
        pb.line_to(norm(b, 15.5, 9.5));
        pb.move_to(norm(b, 8.5, 13.0));
        pb.line_to(norm(b, 14.0, 13.0));
        pb.move_to(norm(b, 8.5, 16.0));
        pb.line_to(norm(b, 12.0, 16.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render an image-card icon (`I` — landscape frame + mountain).
pub fn icon_image(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 5.5));
        pb.line_to(norm(b, 19.5, 5.5));
        pb.line_to(norm(b, 19.5, 18.5));
        pb.line_to(norm(b, 4.5, 18.5));
        pb.close();
        pb.move_to(norm(b, 5.0, 16.5));
        pb.line_to(norm(b, 10.0, 11.5));
        pb.line_to(norm(b, 13.5, 15.0));
        pb.line_to(norm(b, 16.0, 12.5));
        pb.line_to(norm(b, 19.0, 16.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a code-card icon (`C` — `< / >`).
pub fn icon_code(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Left `<`
        pb.move_to(norm(b, 8.5, 7.5));
        pb.line_to(norm(b, 4.0, 12.0));
        pb.line_to(norm(b, 8.5, 16.5));
        // Right `>`
        pb.move_to(norm(b, 15.5, 7.5));
        pb.line_to(norm(b, 20.0, 12.0));
        pb.line_to(norm(b, 15.5, 16.5));
        // Slash `/`
        pb.move_to(norm(b, 13.5, 6.5));
        pb.line_to(norm(b, 10.5, 17.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a sticky-note icon (`S` — folded corner square).
pub fn icon_sticky(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 5.0, 5.0));
        pb.line_to(norm(b, 19.0, 5.0));
        pb.line_to(norm(b, 19.0, 14.0));
        pb.line_to(norm(b, 14.0, 19.0));
        pb.line_to(norm(b, 5.0, 19.0));
        pb.close();
        // Folded corner flap
        pb.move_to(norm(b, 14.0, 19.0));
        pb.line_to(norm(b, 14.0, 14.0));
        pb.line_to(norm(b, 19.0, 14.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a free-text label icon (`T`).
pub fn icon_type(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.7);
        pb.move_to(norm(b, 5.5, 6.5));
        pb.line_to(norm(b, 18.5, 6.5));
        pb.move_to(norm(b, 12.0, 6.5));
        pb.line_to(norm(b, 12.0, 18.5));
        pb.move_to(norm(b, 9.0, 18.5));
        pb.line_to(norm(b, 15.0, 18.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a dashed grouping-frame icon.
pub fn icon_frame(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55).dash_array(&[px(3.2), px(2.4)]);
        pb.move_to(norm(b, 4.5, 5.5));
        pb.line_to(norm(b, 19.5, 5.5));
        pb.line_to(norm(b, 19.5, 18.5));
        pb.line_to(norm(b, 4.5, 18.5));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render an ellipse shape icon.
pub fn icon_ellipse(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        let k = 0.552_284_8_f32;
        let rx = 7.5_f32;
        let ry = 5.5_f32;
        let cx = 12.0_f32;
        let cy = 12.0_f32;
        pb.move_to(norm(b, cx, cy - ry));
        pb.cubic_bezier_to(
            norm(b, cx + rx, cy),
            norm(b, cx + rx * k, cy - ry),
            norm(b, cx + rx, cy - ry * k),
        );
        pb.cubic_bezier_to(
            norm(b, cx, cy + ry),
            norm(b, cx + rx, cy + ry * k),
            norm(b, cx + rx * k, cy + ry),
        );
        pb.cubic_bezier_to(
            norm(b, cx - rx, cy),
            norm(b, cx - rx * k, cy + ry),
            norm(b, cx - rx, cy + ry * k),
        );
        pb.cubic_bezier_to(
            norm(b, cx, cy - ry),
            norm(b, cx - rx, cy - ry * k),
            norm(b, cx - rx * k, cy - ry),
        );
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a minimal trash-bin delete icon.
pub fn icon_trash(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Lid bar + handle
        pb.move_to(norm(b, 4.5, 7.0));
        pb.line_to(norm(b, 19.5, 7.0));
        pb.move_to(norm(b, 9.5, 7.0));
        pb.line_to(norm(b, 9.5, 5.0));
        pb.line_to(norm(b, 14.5, 5.0));
        pb.line_to(norm(b, 14.5, 7.0));
        // Bin body
        pb.move_to(norm(b, 6.5, 7.0));
        pb.line_to(norm(b, 7.5, 19.0));
        pb.line_to(norm(b, 16.5, 19.0));
        pb.line_to(norm(b, 17.5, 7.0));
        // Inner vertical lines
        pb.move_to(norm(b, 10.2, 10.5));
        pb.line_to(norm(b, 10.5, 16.0));
        pb.move_to(norm(b, 13.8, 10.5));
        pb.line_to(norm(b, 13.5, 16.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a bidirectional horizontal swap/reverse arrows icon.
pub fn icon_reverse(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Top arrow pointing right
        pb.move_to(norm(b, 5.0, 9.0));
        pb.line_to(norm(b, 18.5, 9.0));
        pb.move_to(norm(b, 15.0, 5.8));
        pb.line_to(norm(b, 18.5, 9.0));
        pb.line_to(norm(b, 15.0, 12.2));
        // Bottom arrow pointing left
        pb.move_to(norm(b, 19.0, 15.5));
        pb.line_to(norm(b, 5.5, 15.5));
        pb.move_to(norm(b, 9.0, 12.3));
        pb.line_to(norm(b, 5.5, 15.5));
        pb.line_to(norm(b, 9.0, 18.7));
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
