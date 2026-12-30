//! Crisp Retina vector UI icons drawn natively with GPUI's [`PathBuilder`].

use std::path::Path;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Corners, Hsla, ImageFormat, LineCap, LineJoin, PathBuilder, PathStyle,
    Pixels, RenderImage, StrokeOptions, SvgRenderer, Window, canvas, point, prelude::*, px, rgb,
    size,
};

use crate::engine::aspect_fit_rect;
use crate::model::SignaturePlatform;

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

/// Render a crisp magnifying-glass search icon.
pub fn icon_search(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        let cx = 10.5_f32;
        let cy = 10.5_f32;
        let r = 5.8_f32;
        let steps = 20;
        for i in 0..=steps {
            let a = (i as f32 / steps as f32) * std::f32::consts::TAU;
            let p = norm(b, cx + r * a.cos(), cy + r * a.sin());
            if i == 0 {
                pb.move_to(p);
            } else {
                pb.line_to(p);
            }
        }
        pb.move_to(norm(b, 14.8, 14.8));
        pb.line_to(norm(b, 19.2, 19.2));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a minimalist speaker-notes / script page icon (rounded sheet with 3 horizontal lines).
pub fn icon_notes(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        // Clean sheet outline (5..19 x 4..20)
        pb.move_to(norm(b, 6.5, 4.5));
        pb.line_to(norm(b, 17.5, 4.5));
        pb.line_to(norm(b, 19.0, 6.0));
        pb.line_to(norm(b, 19.0, 18.0));
        pb.line_to(norm(b, 17.5, 19.5));
        pb.line_to(norm(b, 6.5, 19.5));
        pb.line_to(norm(b, 5.0, 18.0));
        pb.line_to(norm(b, 5.0, 6.0));
        pb.close();
        // 3 script lines
        pb.move_to(norm(b, 8.2, 9.0));
        pb.line_to(norm(b, 15.8, 9.0));
        pb.move_to(norm(b, 8.2, 12.2));
        pb.line_to(norm(b, 15.8, 12.2));
        pb.move_to(norm(b, 8.2, 15.4));
        pb.line_to(norm(b, 13.0, 15.4));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a clean `✓` confirmation checkmark icon.
pub fn icon_check(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.9);
        pb.move_to(norm(b, 5.0, 12.5));
        pb.line_to(norm(b, 9.8, 17.2));
        pb.line_to(norm(b, 19.2, 7.2));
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

/// Render a minimal segmented top chapter progress bar icon (play HUD toggle).
pub fn icon_chapter_progress(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.75);
        // Top segmented bar (3 chapters)
        pb.move_to(norm(b, 4.0, 8.0));
        pb.line_to(norm(b, 8.2, 8.0));
        pb.move_to(norm(b, 10.2, 8.0));
        pb.line_to(norm(b, 14.4, 8.0));
        pb.move_to(norm(b, 16.4, 8.0));
        pb.line_to(norm(b, 20.0, 8.0));
        // Subtle active chapter dot + title line below
        pb.move_to(norm(b, 4.3, 14.5));
        pb.line_to(norm(b, 4.5, 14.5));
        pb.move_to(norm(b, 7.6, 14.5));
        pb.line_to(norm(b, 14.6, 14.5));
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

/// Render a minimalist gear / settings icon (`⌘,`).
pub fn icon_settings(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder((size_px * 0.1).clamp(1.3, 1.8));
        // Outer ring (octagon approximation for clean gear body) + inner circle + 8 short teeth.
        let cx = 12.0_f32;
        let cy = 12.0_f32;
        let inner_r = 3.0_f32;
        let body_r = 6.6_f32;
        let tooth_r = 9.2_f32;

        // Inner circle
        let segs = 16;
        for i in 0..=segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let p = norm(b, cx + inner_r * a.cos(), cy + inner_r * a.sin());
            if i == 0 {
                pb.move_to(p);
            } else {
                pb.line_to(p);
            }
        }
        // Body circle
        for i in 0..=segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let p = norm(b, cx + body_r * a.cos(), cy + body_r * a.sin());
            if i == 0 {
                pb.move_to(p);
            } else {
                pb.line_to(p);
            }
        }
        // 8 evenly spaced gear teeth
        for k in 0..8 {
            let a = (k as f32 / 8.0) * std::f32::consts::TAU;
            pb.move_to(norm(b, cx + body_r * a.cos(), cy + body_r * a.sin()));
            pb.line_to(norm(b, cx + tooth_r * a.cos(), cy + tooth_r * a.sin()));
        }

        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a clean creator / signature badge icon.
pub fn icon_signature(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder((size_px * 0.1).clamp(1.3, 1.8));
        // Head circle
        let segs = 14;
        for i in 0..=segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let p = norm(b, 12.0 + 3.5 * a.cos(), 8.0 + 3.5 * a.sin());
            if i == 0 {
                pb.move_to(p);
            } else {
                pb.line_to(p);
            }
        }
        // Shoulders arc
        pb.move_to(norm(b, 5.0, 19.5));
        pb.curve_to(norm(b, 19.0, 19.5), norm(b, 12.0, 13.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a clean downward chevron (`⌄`) for dropdown triggers.
pub fn icon_chevron_down(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        pb.move_to(norm(b, 6.5, 9.5));
        pb.line_to(norm(b, 12.0, 15.0));
        pb.line_to(norm(b, 17.5, 9.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render a minimal upload arrow-tray icon for custom signature logos.
pub fn icon_upload(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 12.0, 15.5));
        pb.line_to(norm(b, 12.0, 6.0));
        pb.move_to(norm(b, 8.2, 9.8));
        pb.line_to(norm(b, 12.0, 6.0));
        pb.line_to(norm(b, 15.8, 9.8));
        pb.move_to(norm(b, 5.5, 18.0));
        pb.line_to(norm(b, 18.5, 18.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Settings tab icon: General (`通用`) — clean two-row SF-Symbols-style sliders.
pub fn icon_tab_general(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let s = f32::from(b.size.width) / 24.0;
        let mut pb = stroke_builder(1.65);

        // Top slider: track left & right of circular thumb at (9.0, 8.5), r=2.35
        pb.move_to(norm(b, 4.0, 8.5));
        pb.line_to(norm(b, 6.65, 8.5));
        pb.move_to(norm(b, 11.35, 8.5));
        pb.line_to(norm(b, 20.0, 8.5));
        push_circle(&mut pb, ox + 9.0 * s, oy + 8.5 * s, 2.35 * s);

        // Bottom slider: track left & right of circular thumb at (15.0, 15.5), r=2.35
        pb.move_to(norm(b, 4.0, 15.5));
        pb.line_to(norm(b, 12.65, 15.5));
        pb.move_to(norm(b, 17.35, 15.5));
        pb.line_to(norm(b, 20.0, 15.5));
        push_circle(&mut pb, ox + 15.0 * s, oy + 15.5 * s, 2.35 * s);

        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Settings tab icon: Signature (`署名`) — two minimal header lines + handwritten signature stroke.
pub fn icon_tab_signature(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Subtle name/label lines above
        pb.move_to(norm(b, 4.8, 6.2));
        pb.line_to(norm(b, 13.8, 6.2));
        pb.move_to(norm(b, 4.8, 10.0));
        pb.line_to(norm(b, 10.6, 10.0));
        // Expressive handwritten cursive signature curve
        pb.move_to(norm(b, 4.5, 18.8));
        pb.cubic_bezier_to(
            norm(b, 11.4, 13.0),
            norm(b, 7.2, 17.8),
            norm(b, 9.0, 13.0),
        );
        pb.cubic_bezier_to(
            norm(b, 14.3, 17.6),
            norm(b, 13.2, 13.0),
            norm(b, 12.1, 17.6),
        );
        pb.cubic_bezier_to(
            norm(b, 19.6, 15.2),
            norm(b, 16.0, 17.6),
            norm(b, 17.4, 15.8),
        );
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Settings tab icon: Playback (`播放`) — crisp outlined play-in-circle (`play.circle` style).
pub fn icon_tab_play(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let s = f32::from(b.size.width) / 24.0;
        let mut pb = stroke_builder(1.65);
        push_circle(&mut pb, ox + 12.0 * s, oy + 12.0 * s, 8.3 * s);
        // Optically centered outlined play triangle
        pb.move_to(norm(b, 10.0, 8.6));
        pb.line_to(norm(b, 15.8, 12.0));
        pb.line_to(norm(b, 10.0, 15.4));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Settings tab icon: Agent Integration (`Agent 接入`) — crisp SF-Symbols-style sparkles.
pub fn icon_tab_agent(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Primary 4-point sparkle centered around (10.5, 12.0)
        pb.move_to(norm(b, 10.5, 4.4));
        pb.curve_to(norm(b, 16.8, 12.0), norm(b, 11.4, 11.1));
        pb.curve_to(norm(b, 10.5, 19.6), norm(b, 11.4, 12.9));
        pb.curve_to(norm(b, 4.2, 12.0), norm(b, 9.6, 12.9));
        pb.curve_to(norm(b, 10.5, 4.4), norm(b, 9.6, 11.1));
        pb.close();

        // Secondary small top-right cross-sparkle at (18.0, 6.5)
        pb.move_to(norm(b, 18.0, 4.2));
        pb.line_to(norm(b, 18.0, 8.8));
        pb.move_to(norm(b, 15.7, 6.5));
        pb.line_to(norm(b, 20.3, 6.5));

        // Subtle accent dot at bottom-right (18.2, 17.5)
        pb.move_to(norm(b, 18.1, 17.5));
        pb.line_to(norm(b, 18.3, 17.5));

        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Decode a custom signature icon file on disk into a GPU [`RenderImage`].
pub fn decode_icon_file(path: &Path, svg_renderer: SvgRenderer) -> Option<Arc<RenderImage>> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let format = match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "bmp" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        "ico" => ImageFormat::Ico,
        "svg" => ImageFormat::Svg,
        _ => return None,
    };
    gpui::Image::from_bytes(format, bytes)
        .to_image_data(svg_renderer)
        .ok()
}

/// Paint a decoded custom signature logo with aspect-fit preservation inside a `size_px` square.
pub fn render_icon_image(img: Arc<RenderImage>, size_px: f32) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            let nat = img.size(0);
            let draw_bounds = if nat.width.0 > 0 && nat.height.0 > 0 {
                let (dx, dy, dw, dh) = aspect_fit_rect(
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                    nat.width.0 as f32,
                    nat.height.0 as f32,
                );
                Bounds::new(
                    point(
                        px(f32::from(bounds.origin.x) + dx),
                        px(f32::from(bounds.origin.y) + dy),
                    ),
                    size(px(dw), px(dh)),
                )
            } else {
                bounds
            };
            let _ = window.paint_image(
                draw_bounds,
                draw_bounds,
                Corners::all(px(3.0)),
                img.clone(),
                0,
                false,
            );
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Render an official-style built-in vector logo for a [`SignaturePlatform`] at `height_px`.
///
/// - `YouTube`: official YouTube Play Button (`#FF0000` curved squircle + centered white triangle).
/// - `X`: official X double-stroke mark on `#0F1419` rounded badge.
/// - Other built-in platforms use clean Retina vector marks in matching proportions.
pub fn icon_platform(platform: SignaturePlatform, height_px: f32) -> AnyElement {
    let width_px = match platform {
        SignaturePlatform::YouTube => (height_px * 1.40).round(),
        _ => height_px.round(),
    };

    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, (), window, _cx| {
            let ox = f32::from(b.origin.x);
            let oy = f32::from(b.origin.y);
            let w = f32::from(b.size.width);
            let h = f32::from(b.size.height);
            let white: Hsla = gpui::white();

            match platform {
                SignaturePlatform::YouTube => {
                    // Official YouTube Play Button silhouette in 28x20 coordinates.
                    let sx = w / 28.0;
                    let sy = h / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * sx), px(oy + y * sy));

                    let mut bg = PathBuilder::fill();
                    bg.move_to(pt(14.0, 0.4));
                    bg.cubic_bezier_to(pt(24.6, 1.4), pt(20.5, 0.4), pt(23.5, 0.7));
                    bg.cubic_bezier_to(pt(27.6, 10.0), pt(26.6, 2.5), pt(27.6, 5.4));
                    bg.cubic_bezier_to(pt(24.6, 18.6), pt(27.6, 14.6), pt(26.6, 17.5));
                    bg.cubic_bezier_to(pt(14.0, 19.6), pt(23.5, 19.3), pt(20.5, 19.6));
                    bg.cubic_bezier_to(pt(3.4, 18.6), pt(7.5, 19.6), pt(4.5, 19.3));
                    bg.cubic_bezier_to(pt(0.4, 10.0), pt(1.4, 17.5), pt(0.4, 14.6));
                    bg.cubic_bezier_to(pt(3.4, 1.4), pt(0.4, 5.4), pt(1.4, 2.5));
                    bg.cubic_bezier_to(pt(14.0, 0.4), pt(4.5, 0.7), pt(7.5, 0.4));
                    bg.close();
                    if let Ok(path) = bg.build() {
                        window.paint_path(path, Hsla::from(rgb(0xFF0000)));
                    }

                    // Optically centered crisp white play triangle.
                    let mut tri = PathBuilder::fill();
                    tri.add_polygon(&[pt(11.1, 5.8), pt(18.6, 10.0), pt(11.1, 14.2)], true);
                    if let Ok(path) = tri.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::X => {
                    // Official X brand badge (`#0F1419`) + authentic double-stroke X geometry.
                    let dark: Hsla = rgb(0x0F1419).into();
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, dark);

                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));

                    // Thin right-to-left diagonal slash (`/`)
                    let mut slash = PathBuilder::fill();
                    slash.add_polygon(
                        &[
                            pt(14.1, 4.4),
                            pt(15.7, 4.4),
                            pt(5.9, 15.6),
                            pt(4.3, 15.6),
                        ],
                        true,
                    );
                    if let Ok(path) = slash.build() {
                        window.paint_path(path, white);
                    }

                    // Bold left-to-right diagonal (`\`) outer white parallelogram
                    let mut outer = PathBuilder::fill();
                    outer.add_polygon(
                        &[
                            pt(4.3, 4.4),
                            pt(8.2, 4.4),
                            pt(15.8, 15.6),
                            pt(11.9, 15.6),
                        ],
                        true,
                    );
                    if let Ok(path) = outer.build() {
                        window.paint_path(path, white);
                    }

                    // Inner cutout matching X's official hollow stroke
                    let mut inner = PathBuilder::fill();
                    inner.add_polygon(
                        &[
                            pt(5.75, 5.5),
                            pt(7.25, 5.5),
                            pt(14.35, 14.5),
                            pt(12.85, 14.5),
                        ],
                        true,
                    );
                    if let Ok(path) = inner.build() {
                        window.paint_path(path, dark);
                    }
                }
                SignaturePlatform::Bilibili => {
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, rgb(0x00AEEC).into());
                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
                    let mut pb = stroke_builder((1.45 * s).max(1.1));
                    // Mini TV body
                    push_rounded_rect(&mut pb, ox + 4.2 * s, oy + 7.2 * s, 11.6 * s, 8.2 * s, 2.0 * s);
                    // Twin antennae
                    pb.move_to(pt(6.8, 4.7));
                    pb.line_to(pt(8.7, 7.2));
                    pb.move_to(pt(13.2, 4.7));
                    pb.line_to(pt(11.3, 7.2));
                    // Screen eyes
                    pb.move_to(pt(7.8, 10.4));
                    pb.line_to(pt(7.8, 12.1));
                    pb.move_to(pt(12.2, 10.4));
                    pb.line_to(pt(12.2, 12.1));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::Douyin => {
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, rgb(0x161823).into());
                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
                    let mut pb = stroke_builder((1.7 * s).max(1.2));
                    // Musical note loop + stem + upper hook
                    push_circle(&mut pb, ox + 8.6 * s, oy + 13.0 * s, 2.5 * s);
                    pb.move_to(pt(11.1, 13.0));
                    pb.line_to(pt(11.1, 4.8));
                    pb.cubic_bezier_to(pt(14.8, 8.2), pt(11.4, 7.0), pt(13.0, 8.2));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::Xiaohongshu => {
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, rgb(0xFF2442).into());
                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
                    let mut pb = stroke_builder((1.45 * s).max(1.1));
                    // Stylized little red book silhouette
                    push_rounded_rect(&mut pb, ox + 5.2 * s, oy + 4.4 * s, 9.6 * s, 11.2 * s, 1.8 * s);
                    pb.move_to(pt(7.6, 8.2));
                    pb.line_to(pt(12.4, 8.2));
                    pb.move_to(pt(7.6, 11.4));
                    pb.line_to(pt(11.2, 11.4));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::Website => {
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, rgb(0x1D1D1F).into());
                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
                    let mut pb = stroke_builder((1.35 * s).max(1.0));
                    push_circle(&mut pb, ox + 10.0 * s, oy + 10.0 * s, 5.4 * s);
                    pb.move_to(pt(4.7, 10.0));
                    pb.line_to(pt(15.3, 10.0));
                    pb.move_to(pt(10.0, 4.6));
                    pb.cubic_bezier_to(pt(10.0, 15.4), pt(12.8, 6.8), pt(12.8, 13.2));
                    pb.move_to(pt(10.0, 4.6));
                    pb.cubic_bezier_to(pt(10.0, 15.4), pt(7.2, 6.8), pt(7.2, 13.2));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::Email => {
                    paint_rounded_badge(window, ox, oy, w, h, h * 0.24, rgb(0x1D1D1F).into());
                    let s = w / 20.0;
                    let pt = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));
                    let mut pb = stroke_builder((1.4 * s).max(1.0));
                    push_rounded_rect(&mut pb, ox + 4.3 * s, oy + 6.0 * s, 11.4 * s, 8.0 * s, 1.4 * s);
                    pb.move_to(pt(4.8, 6.7));
                    pb.line_to(pt(10.0, 10.8));
                    pb.line_to(pt(15.2, 6.7));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, white);
                    }
                }
                SignaturePlatform::TextOnly | SignaturePlatform::Custom => {}
            }
        },
    )
    .w(px(width_px))
    .h(px(height_px))
    .flex_shrink_0()
    .into_any_element()
}

fn paint_rounded_badge(
    window: &mut Window,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: Hsla,
) {
    let mut pb = PathBuilder::fill();
    push_rounded_rect(&mut pb, x, y, w, h, r);
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
    // Give dark monochrome platform badges (X, Douyin, Website, Email) a subtle luminous rim so
    // they stay legible over dark canvas & dark settings backgrounds without changing light mode.
    if color.l < 0.22 {
        let mut rim = stroke_builder(0.8);
        push_rounded_rect(&mut rim, x + 0.4, y + 0.4, (w - 0.8).max(1.0), (h - 0.8).max(1.0), r);
        if let Ok(path) = rim.build() {
            window.paint_path(path, gpui::white().opacity(0.18));
        }
    }
}

fn push_rounded_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    const KAPPA: f32 = 0.552_284_8;
    let r = r.min(w * 0.5).min(h * 0.5);
    let k = r * KAPPA;
    pb.move_to(point(px(x + r), px(y)));
    pb.line_to(point(px(x + w - r), px(y)));
    pb.cubic_bezier_to(
        point(px(x + w), px(y + r)),
        point(px(x + w - r + k), px(y)),
        point(px(x + w), px(y + r - k)),
    );
    pb.line_to(point(px(x + w), px(y + h - r)));
    pb.cubic_bezier_to(
        point(px(x + w - r), px(y + h)),
        point(px(x + w), px(y + h - r + k)),
        point(px(x + w - r + k), px(y + h)),
    );
    pb.line_to(point(px(x + r), px(y + h)));
    pb.cubic_bezier_to(
        point(px(x), px(y + h - r)),
        point(px(x + r - k), px(y + h)),
        point(px(x), px(y + h - r + k)),
    );
    pb.line_to(point(px(x), px(y + r)));
    pb.cubic_bezier_to(
        point(px(x + r), px(y)),
        point(px(x), px(y + r - k)),
        point(px(x + r - k), px(y)),
    );
    pb.close();
}

/// Align left edges icon (left axis bar + two uneven horizontal bars).
pub fn icon_align_left(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 4.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 7.5 * s, oy + 6.5 * s, 12.0 * s, 4.2 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 7.5 * s, oy + 13.3 * s, 8.2 * s, 4.2 * s, 1.3 * s, color);
    })
}

/// Align horizontal centers icon (vertical center axis + two centered horizontal bars).
pub fn icon_align_center_h(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 12.0, 4.0));
        pb.line_to(norm(b, 12.0, 20.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 5.0 * s, oy + 6.5 * s, 14.0 * s, 4.2 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 7.2 * s, oy + 13.3 * s, 9.6 * s, 4.2 * s, 1.3 * s, color);
    })
}

/// Align right edges icon (right axis bar + two uneven horizontal bars).
pub fn icon_align_right(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 19.5, 4.5));
        pb.line_to(norm(b, 19.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 4.5 * s, oy + 6.5 * s, 12.0 * s, 4.2 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 8.3 * s, oy + 13.3 * s, 8.2 * s, 4.2 * s, 1.3 * s, color);
    })
}

/// Align top edges icon (top axis bar + two uneven vertical bars).
pub fn icon_align_top(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 19.5, 4.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 6.5 * s, oy + 7.5 * s, 4.2 * s, 12.0 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 13.3 * s, oy + 7.5 * s, 4.2 * s, 8.2 * s, 1.3 * s, color);
    })
}

/// Align vertical centers icon (horizontal center axis + two centered vertical bars).
pub fn icon_align_center_v(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.0, 12.0));
        pb.line_to(norm(b, 20.0, 12.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 6.5 * s, oy + 5.0 * s, 4.2 * s, 14.0 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 13.3 * s, oy + 7.2 * s, 4.2 * s, 9.6 * s, 1.3 * s, color);
    })
}

/// Align bottom edges icon (bottom axis bar + two uneven vertical bars).
pub fn icon_align_bottom(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 19.5));
        pb.line_to(norm(b, 19.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 6.5 * s, oy + 4.5 * s, 4.2 * s, 12.0 * s, 1.3 * s, color);
        paint_rounded_badge(window, ox + 13.3 * s, oy + 8.3 * s, 4.2 * s, 8.2 * s, 1.3 * s, color);
    })
}

/// Equal horizontal spacing distribution icon (left & right boundary guides + centered pill).
pub fn icon_distribute_h(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 4.5, 19.5));
        pb.move_to(norm(b, 19.5, 4.5));
        pb.line_to(norm(b, 19.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 9.7 * s, oy + 6.5 * s, 4.6 * s, 11.0 * s, 1.4 * s, color);
    })
}

/// Equal vertical spacing distribution icon (top & bottom boundary guides + centered pill).
pub fn icon_distribute_v(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.55);
        pb.move_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 19.5, 4.5));
        pb.move_to(norm(b, 4.5, 19.5));
        pb.line_to(norm(b, 19.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        paint_rounded_badge(window, ox + 6.5 * s, oy + 9.7 * s, 11.0 * s, 4.6 * s, 1.4 * s, color);
    })
}

/// Closed padlock icon (locked together / group active).
pub fn icon_lock(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.65);
        // Body rounded rect
        push_rounded_rect(&mut pb, ox + 5.5 * s, oy + 10.5 * s, 13.0 * s, 9.0 * s, 2.2 * s);
        // Closed top shackle arch
        pb.move_to(norm(b, 8.2, 10.5));
        pb.line_to(norm(b, 8.2, 7.6));
        pb.cubic_bezier_to(
            norm(b, 15.8, 7.6),
            norm(b, 8.2, 3.8),
            norm(b, 15.8, 3.8),
        );
        pb.line_to(norm(b, 15.8, 10.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Open padlock icon (unlocked — click to lock selected items together).
pub fn icon_unlock(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.65);
        // Body rounded rect
        push_rounded_rect(&mut pb, ox + 5.5 * s, oy + 10.5 * s, 13.0 * s, 9.0 * s, 2.2 * s);
        // Open top shackle arch (right leg lifted cleanly)
        pb.move_to(norm(b, 8.2, 10.5));
        pb.line_to(norm(b, 8.2, 7.4));
        pb.cubic_bezier_to(
            norm(b, 15.8, 6.6),
            norm(b, 8.2, 3.6),
            norm(b, 14.5, 3.6),
        );
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Sun icon (`24×24` viewBox) for switching from Dark mode back to Light mode.
pub fn icon_sun(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let s = f32::from(b.size.width) / 24.0;
        let mut pb = stroke_builder((1.65 * s).max(1.2));
        push_circle(&mut pb, ox + 12.0 * s, oy + 12.0 * s, 4.0 * s);
        for i in 0..8 {
            let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
            let (sin_a, cos_a) = angle.sin_cos();
            let x0 = 12.0 + cos_a * 6.8;
            let y0 = 12.0 + sin_a * 6.8;
            let x1 = 12.0 + cos_a * 9.2;
            let y1 = 12.0 + sin_a * 9.2;
            pb.move_to(norm(b, x0, y0));
            pb.line_to(norm(b, x1, y1));
        }
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Crescent moon icon (`24×24` viewBox) for switching from Light mode to Dark mode.
pub fn icon_moon(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let mut pb = stroke_builder((1.65 * s).max(1.2));
        pb.move_to(norm(b, 19.6, 13.9));
        pb.cubic_bezier_to(
            norm(b, 10.6, 19.6),
            norm(b, 18.0, 17.8),
            norm(b, 14.5, 20.1),
        );
        pb.cubic_bezier_to(
            norm(b, 4.4, 12.6),
            norm(b, 6.7, 19.1),
            norm(b, 4.0, 16.0),
        );
        pb.cubic_bezier_to(
            norm(b, 10.1, 4.4),
            norm(b, 4.8, 8.7),
            norm(b, 7.0, 5.6),
        );
        pb.cubic_bezier_to(
            norm(b, 12.2, 11.8),
            norm(b, 9.1, 7.6),
            norm(b, 10.0, 10.1),
        );
        pb.cubic_bezier_to(
            norm(b, 19.6, 13.9),
            norm(b, 14.3, 13.5),
            norm(b, 17.0, 14.5),
        );
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Render the Telluma brand emblem (`52×52` viewBox): a hollow starting node connected by a
/// graceful narrative curve to a glowing solid destination node ("把一件事讲清楚").
pub fn icon_telluma_logo(size_px: f32, stroke_color: Hsla, node_fill: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let s = f32::from(b.size.width) / 52.0;
        let p = |x: f32, y: f32| point(px(ox + x * s), px(oy + y * s));

        // 1. Soft luminous halo behind the illuminated destination node ("Luma").
        let mut halo = PathBuilder::fill();
        push_circle(&mut halo, ox + 35.5 * s, oy + 34.5 * s, 11.4 * s);
        if let Ok(path) = halo.build() {
            window.paint_path(path, node_fill.opacity(0.22));
        }

        // 2. Starting node (hollow circle) + curved narrative connector.
        let stroke_w = (3.25 * s).max(1.5);
        let mut stroke = stroke_builder(stroke_w);
        push_circle(&mut stroke, ox + 17.5 * s, oy + 17.5 * s, 7.8 * s);
        stroke.move_to(p(23.5, 22.8));
        stroke.cubic_bezier_to(p(30.6, 28.8), p(27.4, 24.4), p(29.4, 26.4));
        if let Ok(path) = stroke.build() {
            window.paint_path(path, stroke_color);
        }

        // 3. Illuminated destination node (solid warm canvas-cream circle).
        let mut dot = PathBuilder::fill();
        push_circle(&mut dot, ox + 35.5 * s, oy + 34.5 * s, 8.2 * s);
        if let Ok(path) = dot.build() {
            window.paint_path(path, node_fill);
        }
    })
}

/// Presenter console icon (wide screen with slide preview on left and speaker-note lines on right).
pub fn icon_presenter(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.6);
        push_rounded_rect(&mut pb, ox + 3.0 * s, oy + 4.5 * s, 18.0 * s, 12.5 * s, 2.2 * s);
        // Divider between slide preview and notes column
        pb.move_to(norm(b, 12.5, 7.2));
        pb.line_to(norm(b, 12.5, 14.3));
        // Two note lines on the right
        pb.move_to(norm(b, 15.0, 9.0));
        pb.line_to(norm(b, 18.5, 9.0));
        pb.move_to(norm(b, 15.0, 12.2));
        pb.line_to(norm(b, 17.8, 12.2));
        // Minimal stand base
        pb.move_to(norm(b, 9.2, 20.0));
        pb.line_to(norm(b, 14.8, 20.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Eye-with-slash stealth icon (hidden from macOS screen recording / sharing).
pub fn icon_eye_off(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Upper and lower eye arcs
        pb.move_to(norm(b, 3.2, 12.0));
        pb.cubic_bezier_to(
            norm(b, 20.8, 12.0),
            norm(b, 7.2, 6.2),
            norm(b, 16.8, 6.2),
        );
        pb.move_to(norm(b, 3.2, 12.0));
        pb.cubic_bezier_to(
            norm(b, 20.8, 12.0),
            norm(b, 7.2, 17.8),
            norm(b, 16.8, 17.8),
        );
        // Diagonal stealth slash
        pb.move_to(norm(b, 4.5, 4.5));
        pb.line_to(norm(b, 19.5, 19.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Open eye icon (visible to screen recording / sharing).
pub fn icon_eye(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.6);
        pb.move_to(norm(b, 3.2, 12.0));
        pb.cubic_bezier_to(
            norm(b, 20.8, 12.0),
            norm(b, 7.2, 6.2),
            norm(b, 16.8, 6.2),
        );
        pb.move_to(norm(b, 3.2, 12.0));
        pb.cubic_bezier_to(
            norm(b, 20.8, 12.0),
            norm(b, 7.2, 17.8),
            norm(b, 16.8, 17.8),
        );
        push_circle(&mut pb, ox + 12.0 * s, oy + 12.0 * s, 2.5 * s);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Compact prompter bar layout icon (slim top strip).
pub fn icon_layout_compact(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.6);
        push_rounded_rect(&mut pb, ox + 3.5 * s, oy + 7.5 * s, 17.0 * s, 9.0 * s, 2.2 * s);
        pb.move_to(norm(b, 7.0, 11.0));
        pb.line_to(norm(b, 17.0, 11.0));
        pb.move_to(norm(b, 7.0, 13.8));
        pb.line_to(norm(b, 13.5, 13.8));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Full dual-pane presenter console layout icon (left stacked previews + right notes pane).
pub fn icon_layout_full(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.6);
        push_rounded_rect(&mut pb, ox + 3.5 * s, oy + 4.5 * s, 17.0 * s, 15.0 * s, 2.2 * s);
        pb.move_to(norm(b, 12.0, 4.5));
        pb.line_to(norm(b, 12.0, 19.5));
        pb.move_to(norm(b, 3.5, 13.2));
        pb.line_to(norm(b, 12.0, 13.2));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Minimal two-bar pause icon (for presenter timer).
pub fn icon_pause(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.9);
        pb.move_to(norm(b, 8.8, 6.2));
        pb.line_to(norm(b, 8.8, 17.8));
        pb.move_to(norm(b, 15.2, 6.2));
        pb.line_to(norm(b, 15.2, 17.8));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Circular counter-clockwise reset arrow icon (for presenter timer reset).
pub fn icon_reset(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Almost-complete circular arc ending at top-left
        pb.move_to(norm(b, 6.2, 8.2));
        pb.cubic_bezier_to(
            norm(b, 18.8, 12.0),
            norm(b, 9.8, 3.6),
            norm(b, 18.8, 5.4),
        );
        pb.cubic_bezier_to(
            norm(b, 6.0, 16.0),
            norm(b, 18.8, 18.8),
            norm(b, 9.4, 20.2),
        );
        // Arrowhead at top-left
        pb.move_to(norm(b, 5.6, 5.0));
        pb.line_to(norm(b, 6.0, 8.6));
        pb.line_to(norm(b, 9.6, 8.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Filled rounded card icon (`CardSurface::Solid`).
pub fn icon_surface_solid(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = PathBuilder::fill();
        push_rounded_rect(&mut pb, ox + 4.5 * s, oy + 5.5 * s, 15.0 * s, 13.0 * s, 2.8 * s);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Hollow stroked card icon (`CardSurface::Outline`).
pub fn icon_surface_outline(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.7);
        push_rounded_rect(&mut pb, ox + 4.5 * s, oy + 5.5 * s, 15.0 * s, 13.0 * s, 2.8 * s);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Bare frameless typography `T` icon (`CardSurface::Plain`).
pub fn icon_surface_plain(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.8);
        pb.move_to(norm(b, 5.8, 6.5));
        pb.line_to(norm(b, 18.2, 6.5));
        pb.move_to(norm(b, 12.0, 6.5));
        pb.line_to(norm(b, 12.0, 18.2));
        pb.move_to(norm(b, 9.2, 18.2));
        pb.line_to(norm(b, 14.8, 18.2));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Soft matte tinted highlight card icon: subtle tinted fill + two crisp text lines (`CardSurface::Callout`).
pub fn icon_surface_callout(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut fill = PathBuilder::fill();
        push_rounded_rect(&mut fill, ox + 4.5 * s, oy + 5.5 * s, 15.0 * s, 13.0 * s, 2.8 * s);
        if let Ok(path) = fill.build() {
            window.paint_path(path, color.opacity(0.22));
        }
        let mut lines = stroke_builder(1.55);
        lines.move_to(norm(b, 7.5, 10.0));
        lines.line_to(norm(b, 16.5, 10.0));
        lines.move_to(norm(b, 7.5, 14.0));
        lines.line_to(norm(b, 13.8, 14.0));
        if let Ok(path) = lines.build() {
            window.paint_path(path, color);
        }
    })
}

/// Center-aligned text lines icon (`TextAlign::Center` toggle).
pub fn icon_align_text_center(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        pb.move_to(norm(b, 4.5, 7.0));
        pb.line_to(norm(b, 19.5, 7.0));
        pb.move_to(norm(b, 7.2, 12.0));
        pb.line_to(norm(b, 16.8, 12.0));
        pb.move_to(norm(b, 5.5, 17.0));
        pb.line_to(norm(b, 18.5, 17.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Standard clean image frame icon (`ImageFrame::None`).
pub fn icon_frame_none(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.6);
        push_rounded_rect(&mut pb, ox + 4.5 * s, oy + 5.5 * s, 15.0 * s, 13.0 * s, 2.4 * s);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// macOS minimal window frame icon (`ImageFrame::Window`).
pub fn icon_frame_window(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.55);
        push_rounded_rect(&mut pb, ox + 4.0 * s, oy + 5.0 * s, 16.0 * s, 14.0 * s, 2.4 * s);
        pb.move_to(norm(b, 4.0, 9.6));
        pb.line_to(norm(b, 20.0, 9.6));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
        let mut dots = PathBuilder::fill();
        for dx in [6.8_f32, 9.3, 11.8] {
            push_circle(&mut dots, ox + dx * s, oy + 7.3 * s, 0.85 * s);
        }
        if let Ok(path) = dots.build() {
            window.paint_path(path, color);
        }
    })
}

/// Polaroid instant-photo frame icon (`ImageFrame::Polaroid`).
pub fn icon_frame_polaroid(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut pb = stroke_builder(1.55);
        push_rounded_rect(&mut pb, ox + 5.0 * s, oy + 3.8 * s, 14.0 * s, 16.4 * s, 1.8 * s);
        pb.move_to(norm(b, 5.0, 14.8));
        pb.line_to(norm(b, 19.0, 14.8));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Micro-tilt card icon (subtly tilted card silhouette for 1-click rotation toggle).
pub fn icon_tilt(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        // 13 x 11 rectangle rotated by -16 degrees around (12, 12)
        let angle = (-16.0_f32).to_radians();
        let (sin_a, cos_a) = angle.sin_cos();
        let rot = |lx: f32, ly: f32| {
            let x = 12.0 + lx * cos_a - ly * sin_a;
            let y = 12.0 + lx * sin_a + ly * cos_a;
            norm(b, x, y)
        };
        let hw = 6.2_f32;
        let hh = 5.0_f32;
        let mut pb = stroke_builder(1.65);
        pb.move_to(rot(-hw, -hh));
        pb.line_to(rot(hw, -hh));
        pb.line_to(rot(hw, hh));
        pb.line_to(rot(-hw, hh));
        pb.close();
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Widgets / More Cards icon (3 bento tiles + a crisp `+` in the bottom-right slot).
pub fn icon_widgets_plus(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Top-left tile (4.5..10.2, 4.5..10.2)
        for (x0, y0) in [(4.5_f32, 4.5_f32), (13.8, 4.5), (4.5, 13.8)] {
            let x1 = x0 + 5.7;
            let y1 = y0 + 5.7;
            pb.move_to(norm(b, x0 + 1.0, y0));
            pb.line_to(norm(b, x1 - 1.0, y0));
            pb.line_to(norm(b, x1, y0 + 1.0));
            pb.line_to(norm(b, x1, y1 - 1.0));
            pb.line_to(norm(b, x1 - 1.0, y1));
            pb.line_to(norm(b, x0 + 1.0, y1));
            pb.line_to(norm(b, x0, y1 - 1.0));
            pb.line_to(norm(b, x0, y0 + 1.0));
            pb.close();
        }
        // Bottom-right `+`
        pb.move_to(norm(b, 16.65, 13.8));
        pb.line_to(norm(b, 16.65, 19.5));
        pb.move_to(norm(b, 13.8, 16.65));
        pb.line_to(norm(b, 19.5, 16.65));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Metric / Stat hero number card icon (eyebrow + big metric glyph + subtle footnote).
pub fn icon_widget_stat(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Card outline
        pb.move_to(norm(b, 5.5, 4.0));
        pb.line_to(norm(b, 18.5, 4.0));
        pb.line_to(norm(b, 20.0, 5.5));
        pb.line_to(norm(b, 20.0, 18.5));
        pb.line_to(norm(b, 18.5, 20.0));
        pb.line_to(norm(b, 5.5, 20.0));
        pb.line_to(norm(b, 4.0, 18.5));
        pb.line_to(norm(b, 4.0, 5.5));
        pb.close();
        // Eyebrow line
        pb.move_to(norm(b, 7.2, 7.6));
        pb.line_to(norm(b, 12.2, 7.6));
        // Hero metric `#` / bold figure strokes ("42" abstracted cleanly as crisp tall bar + accent dot)
        pb.move_to(norm(b, 7.6, 15.8));
        pb.line_to(norm(b, 7.6, 10.6));
        pb.move_to(norm(b, 11.2, 11.4));
        pb.line_to(norm(b, 15.8, 11.4));
        pb.line_to(norm(b, 15.8, 13.6));
        pb.line_to(norm(b, 11.2, 13.6));
        pb.line_to(norm(b, 11.2, 15.8));
        pb.line_to(norm(b, 16.2, 15.8));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Minimal horizontal comparison bar card icon (3 proportional bars).
pub fn icon_widget_bar(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(2.1);
        pb.move_to(norm(b, 4.5, 7.0));
        pb.line_to(norm(b, 19.5, 7.0));
        pb.move_to(norm(b, 4.5, 12.0));
        pb.line_to(norm(b, 15.2, 12.0));
        pb.move_to(norm(b, 4.5, 17.0));
        pb.line_to(norm(b, 10.8, 17.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Micro-tilted stamp badge / sticker pill icon.
pub fn icon_widget_stamp(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let angle = (-12.0_f32).to_radians();
        let (sin_a, cos_a) = angle.sin_cos();
        let rot = |lx: f32, ly: f32| {
            let x = 12.0 + lx * cos_a - ly * sin_a;
            let y = 12.0 + lx * sin_a + ly * cos_a;
            norm(b, x, y)
        };
        let mut pb = stroke_builder(1.6);
        // Rotated pill capsule (hw = 8.0, hh = 4.2)
        pb.move_to(rot(-5.0, -4.2));
        pb.line_to(rot(5.0, -4.2));
        pb.line_to(rot(7.8, -2.2));
        pb.line_to(rot(8.2, 0.0));
        pb.line_to(rot(7.8, 2.2));
        pb.line_to(rot(5.0, 4.2));
        pb.line_to(rot(-5.0, 4.2));
        pb.line_to(rot(-7.8, 2.2));
        pb.line_to(rot(-8.2, 0.0));
        pb.line_to(rot(-7.8, -2.2));
        pb.close();
        // Centered text dash inside pill
        pb.move_to(rot(-4.0, 0.0));
        pb.line_to(rot(4.0, 0.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Clean video frame icon with centered play triangle (used in `+` widget popover & Replace Video).
pub fn icon_widget_video(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let s = f32::from(b.size.width) / 24.0;
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let mut frame = stroke_builder(1.6);
        push_rounded_rect(&mut frame, ox + 3.5 * s, oy + 5.2 * s, 17.0 * s, 13.6 * s, 2.6 * s);
        if let Ok(path) = frame.build() {
            window.paint_path(path, color);
        }
        let mut tri = PathBuilder::fill();
        tri.add_polygon(&[norm(b, 10.2, 9.0), norm(b, 15.8, 12.0), norm(b, 10.2, 15.0)], true);
        if let Ok(path) = tri.build() {
            window.paint_path(path, color);
        }
    })
}

/// Borderless corner-bracket icon for `VideoFrame::Seamless`.
pub fn icon_video_frame_seamless(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Subtle 4 open rounded corners representing frameless canvas fusion.
        pb.move_to(norm(b, 4.5, 9.2));
        pb.line_to(norm(b, 4.5, 6.2));
        pb.line_to(norm(b, 6.2, 4.5));
        pb.line_to(norm(b, 9.2, 4.5));

        pb.move_to(norm(b, 14.8, 4.5));
        pb.line_to(norm(b, 17.8, 4.5));
        pb.line_to(norm(b, 19.5, 6.2));
        pb.line_to(norm(b, 19.5, 9.2));

        pb.move_to(norm(b, 19.5, 14.8));
        pb.line_to(norm(b, 19.5, 17.8));
        pb.line_to(norm(b, 17.8, 19.5));
        pb.line_to(norm(b, 14.8, 19.5));

        pb.move_to(norm(b, 9.2, 19.5));
        pb.line_to(norm(b, 6.2, 19.5));
        pb.line_to(norm(b, 4.5, 17.8));
        pb.line_to(norm(b, 4.5, 14.8));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Play-once-and-hold icon (`→|`) for `VideoPlayback::Hold`.
pub fn icon_video_hold(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Right arrow shaft + head
        pb.move_to(norm(b, 4.5, 12.0));
        pb.line_to(norm(b, 14.8, 12.0));
        pb.move_to(norm(b, 11.2, 8.2));
        pb.line_to(norm(b, 15.0, 12.0));
        pb.line_to(norm(b, 11.2, 15.8));
        // End-frame vertical hold bar
        pb.move_to(norm(b, 18.8, 6.8));
        pb.line_to(norm(b, 18.8, 17.2));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Seamless repeat/loop arrows icon for `VideoPlayback::Loop`.
pub fn icon_video_loop(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Top path going right
        pb.move_to(norm(b, 4.8, 11.2));
        pb.line_to(norm(b, 4.8, 9.2));
        pb.line_to(norm(b, 6.8, 7.2));
        pb.line_to(norm(b, 18.2, 7.2));
        pb.move_to(norm(b, 15.5, 4.6));
        pb.line_to(norm(b, 18.4, 7.2));
        pb.line_to(norm(b, 15.5, 9.8));
        // Bottom path going left
        pb.move_to(norm(b, 19.2, 12.8));
        pb.line_to(norm(b, 19.2, 14.8));
        pb.line_to(norm(b, 17.2, 16.8));
        pb.line_to(norm(b, 5.8, 16.8));
        pb.move_to(norm(b, 8.5, 14.2));
        pb.line_to(norm(b, 5.6, 16.8));
        pb.line_to(norm(b, 8.5, 19.4));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Crisp microphone icon for Presenter voice-follow mode.
pub fn icon_mic(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Capsule body (rounded vertical pill centered at x=12, y=4..14)
        pb.move_to(norm(b, 9.2, 6.8));
        pb.curve_to(norm(b, 14.8, 6.8), norm(b, 12.0, 3.4));
        pb.line_to(norm(b, 14.8, 11.4));
        pb.curve_to(norm(b, 9.2, 11.4), norm(b, 12.0, 14.8));
        pb.close();
        // Cradle U-arc around lower half
        pb.move_to(norm(b, 6.2, 11.2));
        pb.curve_to(norm(b, 17.8, 11.2), norm(b, 12.0, 19.6));
        // Stand stem + base
        pb.move_to(norm(b, 12.0, 16.6));
        pb.line_to(norm(b, 12.0, 20.4));
        pb.move_to(norm(b, 8.6, 20.4));
        pb.line_to(norm(b, 15.4, 20.4));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Speaker-with-waves unmuted audio icon.
pub fn icon_volume_on(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Speaker body
        pb.move_to(norm(b, 4.5, 9.6));
        pb.line_to(norm(b, 8.0, 9.6));
        pb.line_to(norm(b, 12.4, 6.0));
        pb.line_to(norm(b, 12.4, 18.0));
        pb.line_to(norm(b, 8.0, 14.4));
        pb.line_to(norm(b, 4.5, 14.4));
        pb.close();
        // Inner wave
        pb.move_to(norm(b, 15.4, 9.2));
        pb.curve_to(norm(b, 15.4, 14.8), norm(b, 17.4, 12.0));
        // Outer wave
        pb.move_to(norm(b, 17.8, 6.8));
        pb.curve_to(norm(b, 17.8, 17.2), norm(b, 21.0, 12.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Muted speaker-with-cross icon.
pub fn icon_volume_off(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.6);
        // Speaker body
        pb.move_to(norm(b, 4.5, 9.6));
        pb.line_to(norm(b, 8.0, 9.6));
        pb.line_to(norm(b, 12.4, 6.0));
        pb.line_to(norm(b, 12.4, 18.0));
        pb.line_to(norm(b, 8.0, 14.4));
        pb.line_to(norm(b, 4.5, 14.4));
        pb.close();
        // Small crisp X on the right
        pb.move_to(norm(b, 15.6, 9.5));
        pb.line_to(norm(b, 20.0, 14.5));
        pb.move_to(norm(b, 20.0, 9.5));
        pb.line_to(norm(b, 15.6, 14.5));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Minimalist video trim brackets icon (`|===|`) representing start/end clip trimming.
pub fn icon_video_trim(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let mut pb = stroke_builder(1.65);
        // Left trim bracket `[`
        pb.move_to(norm(b, 8.2, 6.0));
        pb.line_to(norm(b, 5.2, 6.0));
        pb.line_to(norm(b, 5.2, 18.0));
        pb.line_to(norm(b, 8.2, 18.0));
        // Right trim bracket `]`
        pb.move_to(norm(b, 15.8, 6.0));
        pb.line_to(norm(b, 18.8, 6.0));
        pb.line_to(norm(b, 18.8, 18.0));
        pb.line_to(norm(b, 15.8, 18.0));
        // Center clip bar
        pb.move_to(norm(b, 9.2, 12.0));
        pb.line_to(norm(b, 14.8, 12.0));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    })
}

/// Minimalist palette icon for the top-right canvas template switcher button.
pub fn icon_palette(size_px: f32, color: Hsla) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        // Outer palette silhouette (open bottom-right thumb notch)
        let mut pb = stroke_builder(1.55);
        let cx = 12.0_f32;
        let cy = 12.0_f32;
        let r = 8.4_f32;
        // Trace circle from 35° to 335° (leaving a smooth palette cutout at bottom-right)
        let steps = 28;
        let start_deg = 38.0_f32;
        let end_deg = 338.0_f32;
        for i in 0..=steps {
            let deg = start_deg + (end_deg - start_deg) * (i as f32 / steps as f32);
            let rad = deg.to_radians();
            let p = norm(b, cx + r * rad.cos(), cy + r * rad.sin());
            if i == 0 {
                pb.move_to(p);
            } else {
                pb.line_to(p);
            }
        }
        // Smooth inward palette notch closing back to start
        let notch_mid = norm(b, 16.0, 14.2);
        let start_rad = start_deg.to_radians();
        let start_pt = norm(b, cx + r * start_rad.cos(), cy + r * start_rad.sin());
        pb.line_to(notch_mid);
        pb.line_to(start_pt);
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }

        // Three crisp paint dots inside the palette
        let mut dots = PathBuilder::fill();
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        let dot_r = (w * (1.25 / 24.0)).max(1.0);
        for (dx, dy) in [(8.8_f32, 9.6_f32), (13.6, 8.2), (8.4, 14.4)] {
            push_circle(&mut dots, ox + w * (dx / 24.0), oy + h * (dy / 24.0), dot_r);
        }
        if let Ok(path) = dots.build() {
            window.paint_path(path, color);
        }
    })
}

/// Crisp diagonally-split dual-tone circular template swatch (top-left surface + bottom-right accent).
pub fn icon_template_swatch(
    size_px: f32,
    surface_color: Hsla,
    accent_color: Hsla,
    border_color: Hsla,
) -> AnyElement {
    icon_canvas(size_px, move |b, window| {
        let ox = f32::from(b.origin.x);
        let oy = f32::from(b.origin.y);
        let w = f32::from(b.size.width);
        let h = f32::from(b.size.height);
        let cx = ox + w * 0.5;
        let cy = oy + h * 0.5;
        let r = (w.min(h) * 0.5 - 0.8).max(2.0);

        // 1. Full circle filled with `surface_color`
        let mut bg = PathBuilder::fill();
        push_circle(&mut bg, cx, cy, r);
        if let Ok(path) = bg.build() {
            window.paint_path(path, surface_color);
        }

        // 2. Bottom-right diagonal half (-45° to +135° in screen Y-down coordinates) filled with `accent_color`
        let mut half = PathBuilder::fill();
        let steps = 24;
        let start = -std::f32::consts::FRAC_PI_4;
        let end = 3.0 * std::f32::consts::FRAC_PI_4;
        for i in 0..=steps {
            let a = start + (end - start) * (i as f32 / steps as f32);
            let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
            if i == 0 {
                half.move_to(pt);
            } else {
                half.line_to(pt);
            }
        }
        half.close();
        if let Ok(path) = half.build() {
            window.paint_path(path, accent_color);
        }

        // 3. Subtle 1px crisp outer hairline
        let mut ring = stroke_builder(1.0);
        push_circle(&mut ring, cx, cy, r);
        if let Ok(path) = ring.build() {
            window.paint_path(path, border_color);
        }
    })
}

fn push_circle(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    const KAPPA: f32 = 0.552_284_8;
    let k = r * KAPPA;
    pb.move_to(point(px(cx + r), px(cy)));
    pb.cubic_bezier_to(
        point(px(cx), px(cy + r)),
        point(px(cx + r), px(cy + k)),
        point(px(cx + k), px(cy + r)),
    );
    pb.cubic_bezier_to(
        point(px(cx - r), px(cy)),
        point(px(cx - k), px(cy + r)),
        point(px(cx - r), px(cy + k)),
    );
    pb.cubic_bezier_to(
        point(px(cx), px(cy - r)),
        point(px(cx - r), px(cy - k)),
        point(px(cx - k), px(cy - r)),
    );
    pb.cubic_bezier_to(
        point(px(cx + r), px(cy)),
        point(px(cx + k), px(cy - r)),
        point(px(cx + r), px(cy - k)),
    );
    pb.close();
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
