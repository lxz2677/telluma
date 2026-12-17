//! Pure GPU canvas rendering for board cards, free elements, edit overlays, and snap guides.
//!
//! Every card and label renders from a single unified world-space Retina texture source
//! ([`CardTextureCache`]) directly inside GPUI `canvas` paint layers — eliminating dual-renderer
//! popping, CoreText atlas thrashing, and Taffy flexbox subpixel jitter across all zoom levels.

use std::sync::Arc;

use gpui::{
    AnyElement, BorderStyle, Bounds, BoxShadow, Corners, Edges, FontWeight, Hsla, PaintQuad,
    PathBuilder, PathStyle, Pixels, RenderImage, StrokeOptions, Window, canvas, div, fill, point,
    prelude::*, px, size,
};

use crate::engine::{
    Camera, NodePlayVisual, Point2, Rect, ResizeHandle, SnapGuide, aspect_fit_rect,
};
use crate::model::{FreeContent, FreeElement, ShapeKind};
use crate::platform::{BakedSurface, RasterizedText};
use crate::theme::{Template, UiTheme};

use super::card_cache::{BakedCard, CardTextureCache, RasterTier};

/// Quarter-circle cubic-Bezier constant `4 * (sqrt(2) - 1) / 3`.
const KAPPA: f32 = 0.552_284_8;

/// Owned per-frame paint payload for one visible board card.
pub struct PaintableCard {
    pub world_x: f32,
    pub world_y: f32,
    pub opacity: f32,
    pub play_visual: Option<NodePlayVisual>,
    /// Smoothly animated focus-ring highlight intensity (`0.0` none, `0.35` dimmed, `1.0` current).
    pub highlight_strength: f32,
    /// Per-card play-mode focus ring color matched to this card's own hue.
    pub focus_ring: Hsla,
    /// Selected in edit mode (shows 2 screen px accent solid outline, 5 screen px outside).
    pub selected: bool,
    /// Currently being dragged in edit mode (adds lifted elevation shadow).
    pub dragging: bool,
    /// Optional 1-based playback step badge numeral texture (edit mode only).
    pub step_badge: Option<RasterizedText>,
    /// Optional edit-mode bottom-right video preview pill `(label_tex, is_previewing)`.
    /// Always `None` during playback mode.
    pub video_badge: Option<(RasterizedText, bool)>,
    /// Optional decoded user image or live video frame `(RenderImage, pixel_w, pixel_h)` painted directly over `image_slot`.
    pub image_overlay: Option<(Arc<RenderImage>, u32, u32)>,
    pub baked: BakedCard,
}

/// Compute the screen-space bounding rectangle of the edit-mode video preview pill
/// (`▶ 6.0s` / `⏸ 6.0s`) anchored cleanly in the bottom-right corner of the video media area.
///
/// Returns `None` when the video media slot is too small on screen to cleanly display the pill.
/// Shared by both GPU painting and pointer hit-testing so an invisible pill can never hijack clicks.
#[allow(clippy::too_many_arguments)]
pub fn video_preview_badge_screen_rect(
    card_world_x: f32,
    card_world_y: f32,
    card_world_w: f32,
    card_world_h: f32,
    rotation_deg: f32,
    media_slot: Rect,
    cam: Camera,
    label_world_w: f32,
    label_world_h: f32,
) -> Option<Rect> {
    let s = cam.s;
    let screen_w = media_slot.w * s;
    let screen_h = media_slot.h * s;
    if screen_w < 88.0 || screen_h < 56.0 {
        return None;
    }
    let pill_h = (22.0_f32).min((screen_h * 0.42).max(16.0));
    let target_text_h = pill_h * 0.56;
    let text_scale = target_text_h / label_world_h.max(1.0);
    let tw = label_world_w * text_scale;
    let pad_x = (pill_h * 0.38).clamp(6.0, 9.0);
    let pill_w = (tw + pad_x * 2.0).max(pill_h + 4.0);
    if screen_w < pill_w + 12.0 || screen_h < pill_h + 12.0 {
        return None;
    }
    let inset = (10.0 * s).clamp(6.0, 12.0);

    // Compute anchor in card-local world coordinates (bottom-right of media_slot), then rotate if tilted.
    let local_br_x = media_slot.right() - inset / s.max(0.05);
    let local_br_y = media_slot.bottom() - inset / s.max(0.05);
    let (anchor_wx, anchor_wy) = if rotation_deg.abs() > 0.01 {
        let cx = card_world_x + card_world_w * 0.5;
        let cy = card_world_y + card_world_h * 0.5;
        let lx = local_br_x - card_world_w * 0.5;
        let ly = local_br_y - card_world_h * 0.5;
        let (sin_a, cos_a) = rotation_deg.to_radians().sin_cos();
        (cx + lx * cos_a - ly * sin_a, cy + lx * sin_a + ly * cos_a)
    } else {
        (card_world_x + local_br_x, card_world_y + local_br_y)
    };
    let sp = cam.world_to_screen(Point2::new(anchor_wx, anchor_wy));
    Some(Rect::new(sp.x - pill_w, sp.y - pill_h, pill_w, pill_h))
}

/// Render all visible cards using zero-layout `inset_0` GPU `canvas` layers.
///
/// Consecutive cards sharing the same opacity (including all revealed cards at `1.0` and all
/// preview-all ghost cards at `0.32 * ghost`) batch into a single `canvas` layer for 120 FPS.
pub fn render_cards_layer(
    cards: Vec<PaintableCard>,
    cam: Camera,
    template: &Template,
    ui: &UiTheme,
) -> AnyElement {
    let ghost_outline = template.ghost_outline;
    let card_shadow = template.card_shadow;
    let accent = ui.accent;
    let badge_bg = ui.badge;

    let mut container = div().absolute().inset_0();
    let mut batch: Vec<PaintableCard> = Vec::with_capacity(cards.len());
    let mut batch_opacity: Option<f32> = None;

    let flush_batch =
        |cards_buf: &mut Vec<PaintableCard>, op_slot: &mut Option<f32>, parent: gpui::Div| {
            let Some(op) = op_slot.take() else {
                return parent;
            };
            if cards_buf.is_empty() {
                return parent;
            }
            let batch_cards = std::mem::take(cards_buf);
            let mut layer = canvas(
                |_, _, _| (),
                move |bounds, (), window, _cx| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    for card in &batch_cards {
                        paint_card_chrome_and_base(
                            ox,
                            oy,
                            cam,
                            card,
                            card.focus_ring,
                            ghost_outline,
                            card_shadow,
                            accent,
                            badge_bg,
                            window,
                        );
                    }
                },
            )
            .absolute()
            .inset_0();
            if op < 0.999 {
                layer = layer.opacity(op);
            }
            parent.child(layer)
        };

    for card in cards {
        let card_op = card.opacity.clamp(0.0, 1.0);
        if let Some(cur_op) = batch_opacity
            && (cur_op - card_op).abs() < 0.002
        {
            batch.push(card);
            continue;
        }
        container = flush_batch(&mut batch, &mut batch_opacity, container);
        batch_opacity = Some(card_op);
        batch.push(card);
    }

    container = flush_batch(&mut batch, &mut batch_opacity, container);
    container.into_any_element()
}

/// Owned paint payload for one background `Frame` free element.
struct PaintableFrame {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    selected: bool,
    fill: Hsla,
    border: Hsla,
    pill_border: Hsla,
    title: Option<RasterizedText>,
}

/// Render all visible background `Frame` free elements in GPU `canvas` layers.
pub fn render_frames_layer(
    frees: &[(&FreeElement, f32, bool)],
    editing_frame_id: Option<crate::model::FreeId>,
    cam: Camera,
    tier: RasterTier,
    template: &Template,
    accent: Hsla,
    cache: &mut CardTextureCache,
) -> AnyElement {
    let frames: Vec<PaintableFrame> = frees
        .iter()
        .filter_map(|(free, opacity, selected)| {
            if *opacity <= 0.005 {
                return None;
            }
            let FreeContent::Frame { title, style } = &free.content else {
                return None;
            };
            let fs = template.frame_style(style);
            let title_tex = if title.is_empty() || editing_frame_id == Some(free.id) {
                None
            } else {
                cache
                    .get_or_bake_label(
                        title,
                        false,
                        13.0,
                        FontWeight::MEDIUM,
                        1.35,
                        fs.label_text,
                        tier,
                    )
                    .cloned()
            };
            Some(PaintableFrame {
                x: free.x,
                y: free.y,
                w: free.w,
                h: free.h,
                opacity: opacity.clamp(0.0, 1.0),
                selected: *selected,
                fill: fs.fill,
                border: fs.border,
                pill_border: fs.pill_border,
                title: title_tex,
            })
        })
        .collect();

    let frame_radius = template.frame_radius;
    let pill_bg = template.canvas_bg;

    let mut container = div().absolute().inset_0();
    for frame in frames {
        let op = frame.opacity;
        let fill_color = frame.fill;
        let border_color = frame.border;
        let pill_border = frame.pill_border;
        container = container.child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _cx| {
                    let ox = f32::from(bounds.origin.x);
                    let oy = f32::from(bounds.origin.y);
                    let s = cam.s;
                    let sx = ox + frame.x * s + cam.tx;
                    let sy = oy + frame.y * s + cam.ty;
                    let sw = frame.w * s;
                    let sh = frame.h * s;

                    // 1. Dashed frame container painted first.
                    let rect = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                    window.paint_quad(PaintQuad {
                        bounds: rect,
                        corner_radii: Corners::all(px(frame_radius * s)),
                        background: fill_color.into(),
                        border_widths: Edges::all(px((1.5 * s).max(1.0))),
                        border_color: if frame.selected { accent } else { border_color },
                        border_style: BorderStyle::Dashed,
                    });

                    // Optional 2 screen px accent outer selection ring (`2 screen px` outside).
                    if frame.selected {
                        let offset = 2.0_f32;
                        let sel_bounds = Bounds::new(
                            point(px(sx - offset), px(sy - offset)),
                            size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
                        );
                        window.paint_quad(PaintQuad {
                            bounds: sel_bounds,
                            corner_radii: Corners::all(px(frame_radius * s + offset)),
                            background: gpui::transparent_black().into(),
                            border_widths: Edges::all(px(2.0)),
                            border_color: accent,
                            border_style: BorderStyle::Solid,
                        });
                    }

                    // 2. Opaque title pill painted above the border so dashes never cut through.
                    if let Some(title) = &frame.title {
                        let pad_x = 12.0 * s;
                        let pad_y = 4.0 * s;
                        let tw = title.world_w * s;
                        let th = title.world_h * s;
                        let pill_w = tw + pad_x * 2.0;
                        let pill_h = th + pad_y * 2.0;
                        let pill_x = sx + 24.0 * s;
                        let pill_y = sy - pill_h * 0.5;
                        let pill_bounds = Bounds::new(
                            point(px(pill_x), px(pill_y)),
                            size(px(pill_w), px(pill_h)),
                        );
                        window.paint_quad(PaintQuad {
                            bounds: pill_bounds,
                            corner_radii: Corners::all(px(pill_h * 0.5)),
                            background: pill_bg.into(),
                            border_widths: Edges::all(px((1.0 * s).max(0.75))),
                            border_color: if frame.selected { accent } else { pill_border },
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
                            title.image.clone(),
                            0,
                            false,
                        );
                    }
                },
            )
            .absolute()
            .inset_0()
            .opacity(op),
        );
    }

    container.into_any_element()
}

/// Owned paint payload for one foreground free element (`Label` or `Shape`).
enum PaintableFgFree {
    Label {
        x: f32,
        y: f32,
        opacity: f32,
        selected: bool,
        text: RasterizedText,
    },
    Ellipse {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        opacity: f32,
        selected: bool,
    },
}

/// Render all visible foreground free elements (`Label` and `Shape`) in GPU `canvas` layers.
pub fn render_fg_frees_layer(
    frees: &[(&FreeElement, f32, bool)],
    cam: Camera,
    tier: RasterTier,
    template: &Template,
    accent: Hsla,
    cache: &mut CardTextureCache,
) -> AnyElement {
    let items: Vec<PaintableFgFree> = frees
        .iter()
        .filter_map(|(free, opacity, selected)| {
            if *opacity <= 0.005 {
                return None;
            }
            let op = opacity.clamp(0.0, 1.0);
            match &free.content {
                FreeContent::Frame { .. } => None,
                FreeContent::Label { text } => {
                    let baked = cache
                        .get_or_bake_label(
                            text,
                            false,
                            template.free_label_size,
                            FontWeight::SEMIBOLD,
                            1.3,
                            template.free_label_text,
                            tier,
                        )?
                        .clone();
                    Some(PaintableFgFree::Label {
                        x: free.x,
                        y: free.y,
                        opacity: op,
                        selected: *selected,
                        text: baked,
                    })
                }
                FreeContent::Shape {
                    shape: ShapeKind::Ellipse,
                } => Some(PaintableFgFree::Ellipse {
                    x: free.x,
                    y: free.y,
                    w: free.w,
                    h: free.h,
                    opacity: op,
                    selected: *selected,
                }),
            }
        })
        .collect();

    let shape_stroke = template.shape_stroke;
    let shape_stroke_w = template.shape_stroke_width;

    let mut container = div().absolute().inset_0();
    for item in items {
        match item {
            PaintableFgFree::Label {
                x,
                y,
                opacity,
                selected,
                text,
            } => {
                container = container.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _cx| {
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let s = cam.s;
                            let scale = f32::from(window.scale_factor()).max(1.0);
                            let snap = |v: f32| (v * scale).round() / scale;
                            let sx = snap(ox + x * s + cam.tx);
                            let sy = snap(oy + y * s + cam.ty);
                            let sw = snap(text.world_w * s).max(1.0);
                            let sh = snap(text.world_h * s).max(1.0);
                            let rect = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                            let _ = window.paint_image(
                                rect,
                                rect,
                                Corners::default(),
                                text.image.clone(),
                                0,
                                false,
                            );
                            if selected {
                                let offset = 2.0_f32;
                                let sel_bounds = Bounds::new(
                                    point(px(sx - offset), px(sy - offset)),
                                    size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
                                );
                                window.paint_quad(PaintQuad {
                                    bounds: sel_bounds,
                                    corner_radii: Corners::all(px(6.0)),
                                    background: gpui::transparent_black().into(),
                                    border_widths: Edges::all(px(2.0)),
                                    border_color: accent,
                                    border_style: BorderStyle::Solid,
                                });
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .opacity(opacity),
                );
            }
            PaintableFgFree::Ellipse {
                x,
                y,
                w,
                h,
                opacity,
                selected,
            } => {
                container = container.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _cx| {
                            let ox = f32::from(bounds.origin.x);
                            let oy = f32::from(bounds.origin.y);
                            let s = cam.s;
                            let sx = ox + x * s + cam.tx;
                            let sy = oy + y * s + cam.ty;
                            let sw = w * s;
                            let sh = h * s;
                            let rect = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                            let stroke_w = (shape_stroke_w * s).max(1.0);
                            paint_ellipse(rect, stroke_w, shape_stroke.opacity(opacity), window);
                            if selected {
                                let offset = 2.0_f32;
                                let sel_bounds = Bounds::new(
                                    point(px(sx - offset), px(sy - offset)),
                                    size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
                                );
                                window.paint_quad(PaintQuad {
                                    bounds: sel_bounds,
                                    corner_radii: Corners::all(px(6.0)),
                                    background: gpui::transparent_black().into(),
                                    border_widths: Edges::all(px(2.0)),
                                    border_color: accent,
                                    border_style: BorderStyle::Solid,
                                });
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            }
        }
    }

    container.into_any_element()
}

/// Render `#FF2D55` 1 screen px alignment and equal-spacing snap guides during edit-mode drag.
pub fn render_snap_guides_layer(guides: Vec<SnapGuide>, cam: Camera, color: Hsla) -> AnyElement {
    if guides.is_empty() {
        return div().absolute().inset_0().into_any_element();
    }
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let s = cam.s;
            let cap_len = 10.0_f32;
            let cap_half = cap_len * 0.5;

            for guide in &guides {
                match *guide {
                    SnapGuide::Vertical { x, y1, y2 } => {
                        let sx = ox + x * s + cam.tx;
                        let sy1 = oy + y1 * s + cam.ty;
                        let sy2 = oy + y2 * s + cam.ty;
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(sx - 0.5), px(sy1.min(sy2))),
                                size(px(1.0), px((sy2 - sy1).abs().max(1.0))),
                            ),
                            color,
                        ));
                    }
                    SnapGuide::Horizontal { y, x1, x2 } => {
                        let sy = oy + y * s + cam.ty;
                        let sx1 = ox + x1 * s + cam.tx;
                        let sx2 = ox + x2 * s + cam.tx;
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(sx1.min(sx2)), px(sy - 0.5)),
                                size(px((sx2 - sx1).abs().max(1.0)), px(1.0)),
                            ),
                            color,
                        ));
                    }
                    SnapGuide::SpacingX { x1, x2, y } => {
                        let sx1 = ox + x1 * s + cam.tx;
                        let sx2 = ox + x2 * s + cam.tx;
                        let left = sx1.min(sx2);
                        let right = sx1.max(sx2);
                        let sy = oy + y * s + cam.ty;
                        // Horizontal span line + crisp left/right end-caps (`|———|`).
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(left), px(sy - 0.5)),
                                size(px((right - left).max(1.0)), px(1.0)),
                            ),
                            color,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(left - 0.5), px(sy - cap_half)),
                                size(px(1.0), px(cap_len)),
                            ),
                            color,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(right - 0.5), px(sy - cap_half)),
                                size(px(1.0), px(cap_len)),
                            ),
                            color,
                        ));
                    }
                    SnapGuide::SpacingY { y1, y2, x } => {
                        let sy1 = oy + y1 * s + cam.ty;
                        let sy2 = oy + y2 * s + cam.ty;
                        let top = sy1.min(sy2);
                        let bot = sy1.max(sy2);
                        let sx = ox + x * s + cam.tx;
                        // Vertical span line + crisp top/bottom end-caps.
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(sx - 0.5), px(top)),
                                size(px(1.0), px((bot - top).max(1.0))),
                            ),
                            color,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(sx - cap_half), px(top - 0.5)),
                                size(px(cap_len), px(1.0)),
                            ),
                            color,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(sx - cap_half), px(bot - 0.5)),
                                size(px(cap_len), px(1.0)),
                            ),
                            color,
                        ));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Render visible node connection ports (zoom-adaptive white circles with accent ring).
///
/// Each tuple is `(world_pos, is_hovered)`.
pub fn render_ports_layer(
    ports: Vec<(Point2, bool)>,
    cam: Camera,
    accent: Hsla,
) -> AnyElement {
    if ports.is_empty() {
        return div().absolute().inset_0().into_any_element();
    }
    let base_d = crate::engine::port_diameter_screen_px(cam.s);
    let stroke = (1.4 + (base_d - 6.5) * (0.6 / 5.5)).clamp(1.4, 2.0);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            for &(world_pos, hovered) in &ports {
                let p = cam.world_to_screen(world_pos);
                let d = if hovered { base_d + 2.0 } else { base_d };
                let r = d * 0.5;
                let rect = Bounds::new(
                    point(px(ox + p.x - r), px(oy + p.y - r)),
                    size(px(d), px(d)),
                );
                window.paint_quad(PaintQuad {
                    bounds: rect,
                    corner_radii: Corners::all(px(r)),
                    background: if hovered { accent } else { gpui::white() }.into(),
                    border_widths: Edges::all(px(stroke)),
                    border_color: if hovered { gpui::white() } else { accent },
                    border_style: BorderStyle::Solid,
                });
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Render a subtle, zero-flicker GPU resize handle directly on the hovered or actively-dragged
/// border edge (rounded capsule pill) or corner (crisp accent dot with white halo).
///
/// Shown only on hover / active resize so selected cards remain uncluttered at rest.
pub fn render_resize_affordance_layer(
    world_rect: Rect,
    rotation_deg: f32,
    handle: ResizeHandle,
    active: bool,
    cam: Camera,
    accent: Hsla,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let sr = cam.world_rect_to_screen(world_rect);
            let ring_out = 2.0_f32;
            let cx = sr.x + sr.w * 0.5;
            let cy = sr.y + sr.h * 0.5;

            let (lx, ly) = match handle {
                ResizeHandle::North => (0.0, -(sr.h * 0.5 + ring_out)),
                ResizeHandle::South => (0.0, sr.h * 0.5 + ring_out),
                ResizeHandle::West => (-(sr.w * 0.5 + ring_out), 0.0),
                ResizeHandle::East => (sr.w * 0.5 + ring_out, 0.0),
                ResizeHandle::NorthWest => (-(sr.w * 0.5 + ring_out), -(sr.h * 0.5 + ring_out)),
                ResizeHandle::NorthEast => (sr.w * 0.5 + ring_out, -(sr.h * 0.5 + ring_out)),
                ResizeHandle::SouthEast => (sr.w * 0.5 + ring_out, sr.h * 0.5 + ring_out),
                ResizeHandle::SouthWest => (-(sr.w * 0.5 + ring_out), sr.h * 0.5 + ring_out),
            };

            let (px_c, py_c) = if rotation_deg.abs() > 0.01 {
                let (sin_a, cos_a) = rotation_deg.to_radians().sin_cos();
                (
                    ox + cx + lx * cos_a - ly * sin_a,
                    oy + cy + lx * sin_a + ly * cos_a,
                )
            } else {
                (ox + cx + lx, oy + cy + ly)
            };

            let (w, h, radius, border_w) = match handle {
                ResizeHandle::North | ResizeHandle::South => {
                    let len = (32.0_f32).min(sr.w * 0.45).max(14.0) + if active { 6.0 } else { 0.0 };
                    let thick = if active { 7.0 } else { 6.0 };
                    (len, thick, thick * 0.5, 1.5)
                }
                ResizeHandle::West | ResizeHandle::East => {
                    let len = (32.0_f32).min(sr.h * 0.45).max(14.0) + if active { 6.0 } else { 0.0 };
                    let thick = if active { 7.0 } else { 6.0 };
                    (thick, len, thick * 0.5, 1.5)
                }
                ResizeHandle::NorthWest
                | ResizeHandle::NorthEast
                | ResizeHandle::SouthEast
                | ResizeHandle::SouthWest => {
                    let d = if active { 12.0 } else { 10.5 };
                    (d, d, d * 0.5, 2.0)
                }
            };

            let rect = Bounds::new(
                point(px(px_c - w * 0.5), px(py_c - h * 0.5)),
                size(px(w), px(h)),
            );
            window.paint_quad(PaintQuad {
                bounds: rect,
                corner_radii: Corners::all(px(radius)),
                background: accent.into(),
                border_widths: Edges::all(px(border_w)),
                border_color: gpui::white(),
                border_style: BorderStyle::Solid,
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Render the dashed accent preview wire while dragging from a connection port, plus an optional
/// `2px` dashed target highlight around the hovered destination node (`docs/edit-mode.md`).
pub fn render_wire_preview_layer(
    from_world: Point2,
    to_screen: Point2,
    target_node: Option<(Rect, f32, f32)>,
    cam: Camera,
    accent: Hsla,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let s = cam.s;

            // 1. Optional dashed target highlight around hovered destination node.
            if let Some((rect, rotation, corner_radius)) = target_node {
                let sx = ox + rect.x * s + cam.tx;
                let sy = oy + rect.y * s + cam.ty;
                let sw = rect.w * s;
                let sh = rect.h * s;
                let offset = 4.0_f32;
                let r = corner_radius * s;
                if rotation.abs() <= 0.01 {
                    let target_bounds = Bounds::new(
                        point(px(sx - offset), px(sy - offset)),
                        size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
                    );
                    window.paint_quad(PaintQuad {
                        bounds: target_bounds,
                        corner_radii: Corners::all(px(r + offset)),
                        background: gpui::transparent_black().into(),
                        border_widths: Edges::all(px(2.0)),
                        border_color: accent,
                        border_style: BorderStyle::Dashed,
                    });
                } else {
                    let card_bounds = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                    paint_rotated_rounded_rect_stroke(
                        card_bounds,
                        r,
                        rotation,
                        offset,
                        2.0,
                        accent,
                        Some([6.0, 4.0]),
                        window,
                    );
                }
            }

            // 2. Dashed accent wire (`2.5px`, dash `8 / 6`) from source port to pointer.
            let from_sp = cam.world_to_screen(from_world);
            let p0 = point(px(ox + from_sp.x), px(oy + from_sp.y));
            let p1 = point(px(ox + to_screen.x), px(oy + to_screen.y));
            let mut pb = PathBuilder::default()
                .with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: 2.5,
                    line_cap: gpui::LineCap::Round,
                    ..Default::default()
                }))
                .dash_array(&[px(8.0), px(6.0)]);
            pb.move_to(p0);
            pb.line_to(p1);
            if let Ok(path) = pb.build() {
                window.paint_path(path, accent);
            }

            // 3. Filled accent dot at the wire tip.
            let tip_r = 4.5_f32;
            let tip_bounds = Bounds::new(
                point(px(ox + to_screen.x - tip_r), px(oy + to_screen.y - tip_r)),
                size(px(tip_r * 2.0), px(tip_r * 2.0)),
            );
            window.paint_quad(PaintQuad {
                corner_radii: Corners::all(px(tip_r)),
                ..fill(tip_bounds, accent)
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Render the translucent accent marquee selection box (`Shift + drag empty`) in screen space.
pub fn render_marquee_layer(rect_screen: Rect, accent: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let quad_bounds = Bounds::new(
                point(px(ox + rect_screen.x), px(oy + rect_screen.y)),
                size(px(rect_screen.w.max(1.0)), px(rect_screen.h.max(1.0))),
            );
            window.paint_quad(PaintQuad {
                bounds: quad_bounds,
                corner_radii: Corners::all(px(2.0)),
                background: accent.opacity(0.10).into(),
                border_widths: Edges::all(px(1.5)),
                border_color: accent.opacity(0.85),
                border_style: BorderStyle::Solid,
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn paint_card_chrome_and_base(
    ox: f32,
    oy: f32,
    cam: Camera,
    card: &PaintableCard,
    highlight: Hsla,
    ghost_outline: Hsla,
    card_shadow: Hsla,
    accent: Hsla,
    badge_bg: Hsla,
    window: &mut Window,
) {
    let s = cam.s;
    let sx = ox + card.world_x * s + cam.tx;
    let sy = oy + card.world_y * s + cam.ty;
    let sw = card.baked.world_w * s;
    let sh = card.baked.world_h * s;
    let card_bounds = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
    let radius = card.baked.corner_radius * s;
    let is_rotated = card.baked.rotation.abs() > 0.01;

    // 1. Focus ring, drag lift shadow, and playback drop shadow painted behind the card texture.
    //    Suppressed on `CardSurface::Plain` / `CardSurface::Callout` text cards and seamless video
    //    cards so frameless typography and callout strips never collide with an outer focus ring.
    let hl = if card.baked.suppress_box_chrome {
        0.0
    } else {
        card.highlight_strength.clamp(0.0, 1.0)
    };
    let is_peeking = card.play_visual == Some(NodePlayVisual::Peeking);
    if !is_rotated && !card.baked.suppress_box_chrome {
        let mut shadows = Vec::with_capacity(2);
        if card.dragging {
            shadows.push(BoxShadow {
                color: card_shadow.opacity(1.6),
                offset: point(px(0.0), px(18.0 * s)),
                blur_radius: px(40.0 * s),
                spread_radius: px(0.0),
                inset: false,
            });
        }
        let shadow_alpha = if is_peeking {
            1.0
        } else {
            ((hl - 0.35) / 0.65).clamp(0.0, 1.0)
        };
        if shadow_alpha > 0.01 {
            shadows.push(BoxShadow {
                color: card_shadow.opacity(shadow_alpha),
                offset: point(px(0.0), px(12.0 * s)),
                blur_radius: px(32.0 * s),
                spread_radius: px(0.0),
                inset: false,
            });
        }
        if !shadows.is_empty() {
            window.paint_drop_shadows(card_bounds, Corners::all(px(radius)), &shadows);
        }
        // Hollow bordered quad for the focus ring: GPUI splits hollow bordered quads into 4 thin
        // border strips instead of shading the full card interior twice with `BoxShadow`.
        if hl > 0.01 {
            let outset = 5.0 * s;
            let ring_w = (2.0 * s).max(1.25);
            let ring_bounds = Bounds::new(
                point(px(sx - outset), px(sy - outset)),
                size(px(sw + outset * 2.0), px(sh + outset * 2.0)),
            );
            window.paint_quad(PaintQuad {
                bounds: ring_bounds,
                corner_radii: Corners::all(px(radius + outset)),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(ring_w)),
                border_color: highlight.opacity(hl),
                border_style: BorderStyle::Solid,
            });
        }
    } else if hl > 0.01 {
        paint_rotated_rounded_rect_stroke(
            card_bounds,
            radius,
            card.baked.rotation,
            4.0 * s,
            (2.0 * s).max(1.5),
            highlight.opacity(hl),
            None,
            window,
        );
    }

    // 2. Unified Retina card texture (skipped for upright frameless `VideoFrame::Seamless` cards).
    if let Some(full) = &card.baked.full {
        paint_surface(ox, oy, cam, card.world_x, card.world_y, full, window);
    }

    // 2b. Real embedded user image or live video frame painted directly via GPUI GPU texture.
    if let (Some((slot, slot_radius)), Some((img, iw, ih))) =
        (card.baked.image_slot, &card.image_overlay)
    {
        let slot_x = sx + slot.x * s;
        let slot_y = sy + slot.y * s;
        let slot_w = (slot.w * s).max(1.0);
        let slot_h = (slot.h * s).max(1.0);
        let (dx, dy, dw, dh) = aspect_fit_rect(slot_w, slot_h, *iw as f32, *ih as f32);
        let draw_bounds = Bounds::new(
            point(px(slot_x + dx), px(slot_y + dy)),
            size(px(dw.max(1.0)), px(dh.max(1.0))),
        );
        let _ = window.paint_image(
            draw_bounds,
            draw_bounds,
            Corners::all(px(slot_radius * s)),
            img.clone(),
            0,
            false,
        );
    }

    // 2c. Edit-mode translucent dark video preview pill (`▶ 6.0s` / `⏸ 6.0s`) at bottom-right of media.
    if let (Some((badge_tex, is_previewing)), Some((media_slot, _))) =
        (&card.video_badge, card.baked.media_slot)
        && let Some(pill) = video_preview_badge_screen_rect(
            card.world_x,
            card.world_y,
            card.baked.world_w,
            card.baked.world_h,
            card.baked.rotation,
            media_slot,
            cam,
            badge_tex.world_w,
            badge_tex.world_h,
        )
    {
        let pill_bounds = Bounds::new(
            point(px(ox + pill.x), px(oy + pill.y)),
            size(px(pill.w), px(pill.h)),
        );
        let pill_bg = if *is_previewing {
            accent.opacity(0.88)
        } else {
            gpui::black().opacity(0.64)
        };
        let pill_border = if *is_previewing {
            gpui::white().opacity(0.32)
        } else {
            gpui::white().opacity(0.18)
        };
        window.paint_quad(PaintQuad {
            bounds: pill_bounds,
            corner_radii: Corners::all(px(pill.h * 0.5)),
            background: pill_bg.into(),
            border_widths: Edges::all(px(1.0)),
            border_color: pill_border,
            border_style: BorderStyle::Solid,
        });

        let target_h = pill.h * 0.56;
        let text_scale = target_h / badge_tex.world_h.max(1.0);
        let tw = badge_tex.world_w * text_scale;
        let th = badge_tex.world_h * text_scale;
        let text_bounds = Bounds::new(
            point(
                px(ox + pill.x + (pill.w - tw) * 0.5),
                px(oy + pill.y + (pill.h - th) * 0.5),
            ),
            size(px(tw), px(th)),
        );
        let _ = window.paint_image(
            text_bounds,
            text_bounds,
            Corners::default(),
            badge_tex.image.clone(),
            0,
            false,
        );
    }

    // 3. Edit-mode selection outline: 2 screen px accent solid, snug 2 screen px outside.
    if card.selected {
        let offset = 2.0_f32;
        if !is_rotated {
            let sel_bounds = Bounds::new(
                point(px(sx - offset), px(sy - offset)),
                size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
            );
            window.paint_quad(PaintQuad {
                bounds: sel_bounds,
                corner_radii: Corners::all(px(radius + offset)),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(2.0)),
                border_color: accent,
                border_style: BorderStyle::Solid,
            });
        } else {
            paint_rotated_rounded_rect_stroke(
                card_bounds,
                radius,
                card.baked.rotation,
                offset,
                2.0,
                accent,
                None,
                window,
            );
        }
    }

    // 4. Playback peeking dashed outer outline, or ghost dashed contour during long-press `F`.
    if is_peeking {
        let offset = 6.0 * s;
        let stroke_w = (2.0 * s).max(1.5);
        if !is_rotated {
            let outline_bounds = Bounds::new(
                point(px(sx - offset), px(sy - offset)),
                size(px(sw + offset * 2.0), px(sh + offset * 2.0)),
            );
            window.paint_quad(PaintQuad {
                bounds: outline_bounds,
                corner_radii: Corners::all(px(radius + offset)),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(stroke_w)),
                border_color: highlight,
                border_style: BorderStyle::Dashed,
            });
        } else {
            paint_rotated_rounded_rect_stroke(
                card_bounds,
                radius,
                card.baked.rotation,
                offset,
                stroke_w,
                highlight,
                Some([6.0 * s, 4.0 * s]),
                window,
            );
        }
    } else if card.play_visual == Some(NodePlayVisual::Ghost) {
        let stroke_w = (1.5_f32).max(1.25 * s);
        if !is_rotated {
            window.paint_quad(PaintQuad {
                bounds: card_bounds,
                corner_radii: Corners::all(px(radius)),
                background: gpui::transparent_black().into(),
                border_widths: Edges::all(px(stroke_w)),
                border_color: ghost_outline,
                border_style: BorderStyle::Dashed,
            });
        } else {
            paint_rotated_rounded_rect_stroke(
                card_bounds,
                radius,
                card.baked.rotation,
                0.0,
                stroke_w,
                ghost_outline,
                Some([6.0 * s, 4.0 * s]),
                window,
            );
        }
    }

    // 5. Edit-mode playback step badge at top-left corner (`clamp(36 * s, 16, 28)` screen px).
    if let Some(badge_tex) = &card.step_badge {
        let d = (36.0 * s).clamp(16.0, 28.0);
        let border_w = (d / 14.0).max(1.5);
        let (tl_x, tl_y) = if is_rotated {
            let cx = sx + sw * 0.5;
            let cy = sy + sh * 0.5;
            let (sin_a, cos_a) = card.baked.rotation.to_radians().sin_cos();
            let lx = -sw * 0.5;
            let ly = -sh * 0.5;
            (cx + lx * cos_a - ly * sin_a, cy + lx * sin_a + ly * cos_a)
        } else {
            (sx, sy)
        };
        // Scale the pre-baked numeral cleanly to fit `0.58 * d` target font size; expand into a
        // pill automatically when a card is visited across multiple steps (e.g. `1·3·5`).
        let target_h = d * 0.58;
        let text_scale = target_h / badge_tex.world_h.max(1.0);
        let tw = badge_tex.world_w * text_scale;
        let th = badge_tex.world_h * text_scale;
        let badge_w = (tw + d * 0.56).max(d);
        let badge_left = tl_x - 0.30 * d - d * 0.5;
        let badge_cy = tl_y - 0.30 * d;
        let badge_cx = badge_left + badge_w * 0.5;
        let badge_bounds = Bounds::new(
            point(px(badge_left), px(badge_cy - d * 0.5)),
            size(px(badge_w), px(d)),
        );
        window.paint_quad(PaintQuad {
            bounds: badge_bounds,
            corner_radii: Corners::all(px(d * 0.5)),
            background: if card.selected { accent } else { badge_bg }.into(),
            border_widths: Edges::all(px(border_w)),
            border_color: gpui::white(),
            border_style: BorderStyle::Solid,
        });

        let text_bounds = Bounds::new(
            point(px(badge_cx - tw * 0.5), px(badge_cy - th * 0.5)),
            size(px(tw), px(th)),
        );
        let _ = window.paint_image(
            text_bounds,
            text_bounds,
            Corners::default(),
            badge_tex.image.clone(),
            0,
            false,
        );
    }
}

fn paint_surface(
    ox: f32,
    oy: f32,
    cam: Camera,
    world_x: f32,
    world_y: f32,
    surface: &BakedSurface,
    window: &mut Window,
) {
    let s = cam.s;
    let scale = f32::from(window.scale_factor()).max(1.0);
    let snap = |v: f32| (v * scale).round() / scale;
    let x = snap(ox + (world_x - surface.pad_x) * s + cam.tx);
    let y = snap(oy + (world_y - surface.pad_y) * s + cam.ty);
    let w = snap(surface.tex_w * s).max(1.0);
    let h = snap(surface.tex_h * s).max(1.0);
    let rect = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let _ = window.paint_image(
        rect,
        rect,
        Corners::default(),
        surface.image.clone(),
        0,
        false,
    );
}

/// Stroke a rounded rectangle rotated clockwise by `rotation_deg` around `bounds`' center.
#[allow(clippy::too_many_arguments)]
fn paint_rotated_rounded_rect_stroke(
    bounds: Bounds<Pixels>,
    radius: f32,
    rotation_deg: f32,
    outset: f32,
    stroke_width: f32,
    color: Hsla,
    dash: Option<[f32; 2]>,
    window: &mut Window,
) {
    let bx = f32::from(bounds.origin.x);
    let by = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);
    let cx = bx + bw * 0.5;
    let cy = by + bh * 0.5;
    let hw = bw * 0.5 + outset;
    let hh = bh * 0.5 + outset;
    let r = (radius + outset).max(0.0).min(hw).min(hh);
    let k = r * KAPPA;

    let rad = rotation_deg.to_radians();
    let (sin_a, cos_a) = rad.sin_cos();
    let rot = |lx: f32, ly: f32| -> gpui::Point<Pixels> {
        point(
            px(cx + lx * cos_a - ly * sin_a),
            px(cy + lx * sin_a + ly * cos_a),
        )
    };

    let mut builder = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: stroke_width,
        ..Default::default()
    }));
    if let Some([d, g]) = dash {
        builder = builder.dash_array(&[px(d.max(2.0)), px(g.max(2.0))]);
    }

    builder.move_to(rot(-hw + r, -hh));
    builder.line_to(rot(hw - r, -hh));
    if r > 0.0 {
        builder.cubic_bezier_to(
            rot(hw, -hh + r),
            rot(hw - r + k, -hh),
            rot(hw, -hh + r - k),
        );
    }
    builder.line_to(rot(hw, hh - r));
    if r > 0.0 {
        builder.cubic_bezier_to(rot(hw - r, hh), rot(hw, hh - r + k), rot(hw - r + k, hh));
    }
    builder.line_to(rot(-hw + r, hh));
    if r > 0.0 {
        builder.cubic_bezier_to(
            rot(-hw, hh - r),
            rot(-hw + r - k, hh),
            rot(-hw, hh - r + k),
        );
    }
    builder.line_to(rot(-hw, -hh + r));
    if r > 0.0 {
        builder.cubic_bezier_to(
            rot(-hw + r, -hh),
            rot(-hw, -hh + r - k),
            rot(-hw + r - k, -hh),
        );
    }
    builder.close();

    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// Paint a stroked ellipse inside `bounds` using 4 exact cubic-Bezier quadrants.
fn paint_ellipse(bounds: Bounds<Pixels>, stroke_width: f32, color: Hsla, window: &mut Window) {
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 1.0 || h <= 1.0 {
        return;
    }

    let cx = ox + w * 0.5;
    let cy = oy + h * 0.5;
    let rx = (w * 0.5 - stroke_width * 0.5).max(0.5);
    let ry = (h * 0.5 - stroke_width * 0.5).max(0.5);
    let kx = rx * KAPPA;
    let ky = ry * KAPPA;

    let mut builder = PathBuilder::stroke(px(stroke_width));
    builder.move_to(point(px(cx), px(cy - ry)));
    builder.cubic_bezier_to(
        point(px(cx + rx), px(cy)),
        point(px(cx + kx), px(cy - ry)),
        point(px(cx + rx), px(cy - ky)),
    );
    builder.cubic_bezier_to(
        point(px(cx), px(cy + ry)),
        point(px(cx + rx), px(cy + ky)),
        point(px(cx + kx), px(cy + ry)),
    );
    builder.cubic_bezier_to(
        point(px(cx - rx), px(cy)),
        point(px(cx - kx), px(cy + ry)),
        point(px(cx - rx), px(cy + ky)),
    );
    builder.cubic_bezier_to(
        point(px(cx), px(cy - ry)),
        point(px(cx - rx), px(cy - ky)),
        point(px(cx - kx), px(cy - ry)),
    );
    builder.close();

    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_preview_badge_hidden_when_zoomed_out_and_visible_at_normal_zoom() {
        let slot = Rect::new(0.0, 0.0, 560.0, 315.0);
        // Zoomed out to 15%: 84x47 screen px (< 88x56 threshold) -> hidden for both paint & hit-test.
        let cam_far = Camera { tx: 0.0, ty: 0.0, s: 0.15 };
        assert!(
            video_preview_badge_screen_rect(0.0, 0.0, 560.0, 315.0, 0.0, slot, cam_far, 42.0, 14.0)
                .is_none()
        );
        // At 100% zoom: 560x315 screen px -> visible bottom-right pill.
        let cam_near = Camera { tx: 0.0, ty: 0.0, s: 1.0 };
        let pill = video_preview_badge_screen_rect(
            0.0,
            0.0,
            560.0,
            315.0,
            0.0,
            slot,
            cam_near,
            42.0,
            14.0,
        )
        .expect("pill should be visible at 100% zoom");
        assert!(pill.w > 30.0 && pill.h >= 16.0);
        assert!(pill.right() <= 560.0 && pill.bottom() <= 315.0);
    }
}
