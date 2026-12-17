//! In-place borderless canvas text editing overlay for cards, free elements, and edge labels.
//!
//! `Text`, `Sticky`, and `Image` cards all share the exact same single-field borderless
//! live-styled Markdown editor (Bear/Obsidian Live Preview style).

use std::sync::Arc;

use gpui::{
    AnyElement, App, Bounds, BoxShadow, Corners, Entity, Font, FontWeight, Hsla, MouseButton,
    MouseDownEvent, RenderImage, SharedString, Subscription, TextRun, Window, canvas, div, point,
    prelude::*, px, size,
};

use crate::engine::{Camera, EdgeGeometry, Rect, aspect_fit_rect};
use crate::model::{
    Board, EdgeId, FreeContent, FreeId, ImageFrame, Node, NodeContent, NodeId, StyleId, VideoFrame,
    stat_value_font_size,
};
use crate::theme::{Template, UiTheme};

use super::text_field::{EnterMode, MarkdownLiveTheme, TextField, TextFieldConfig};

/// Identifies which canvas entity is currently being edited inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    Node(NodeId),
    Free(FreeId),
    Edge(EdgeId),
}

/// Live `TextField` entities owned by an active inline editing session.
pub enum InlineEditFields {
    /// Unified single borderless Markdown editor shared by `Text`, `Sticky`, and `Image` cards.
    MarkdownCard {
        node_id: NodeId,
        markdown: Entity<TextField>,
    },
    Code {
        node_id: NodeId,
        title: Entity<TextField>,
        file: Entity<TextField>,
        code: Entity<TextField>,
    },
    Stat {
        node_id: NodeId,
        label: Entity<TextField>,
        value: Entity<TextField>,
        note: Entity<TextField>,
    },
    Bar {
        node_id: NodeId,
        title: Entity<TextField>,
        items: Entity<TextField>,
    },
    Stamp {
        node_id: NodeId,
        text: Entity<TextField>,
    },
    FreeLabel {
        free_id: FreeId,
        text: Entity<TextField>,
    },
    FreeFrame {
        free_id: FreeId,
        title: Entity<TextField>,
    },
    EdgeLabel {
        edge_id: EdgeId,
        label: Entity<TextField>,
    },
}

/// Active inline editing session owned by `CanvasView`.
///
/// Dropping this struct automatically unsubscribes all `TextField` event listeners.
pub struct InlineEditSession {
    pub fields: InlineEditFields,
    pub subscriptions: Vec<Subscription>,
}

impl InlineEditSession {
    pub fn target(&self) -> EditTarget {
        match &self.fields {
            InlineEditFields::MarkdownCard { node_id, .. }
            | InlineEditFields::Code { node_id, .. }
            | InlineEditFields::Stat { node_id, .. }
            | InlineEditFields::Bar { node_id, .. }
            | InlineEditFields::Stamp { node_id, .. } => EditTarget::Node(*node_id),
            InlineEditFields::FreeLabel { free_id, .. }
            | InlineEditFields::FreeFrame { free_id, .. } => EditTarget::Free(*free_id),
            InlineEditFields::EdgeLabel { edge_id, .. } => EditTarget::Edge(*edge_id),
        }
    }

    pub fn editing_node_id(&self) -> Option<NodeId> {
        match self.target() {
            EditTarget::Node(id) => Some(id),
            _ => None,
        }
    }

    pub fn editing_edge_id(&self) -> Option<EdgeId> {
        match self.target() {
            EditTarget::Edge(id) => Some(id),
            _ => None,
        }
    }

    /// Synchronize scaled font sizes & wrap widths whenever camera zoom changes mid-edit.
    pub fn sync_scale(&self, board: &Board, cam: Camera, template: &Template, cx: &mut App) {
        let s = cam.s;
        match &self.fields {
            InlineEditFields::MarkdownCard { node_id, markdown } => {
                let Some(node) = board.node(*node_id) else {
                    return;
                };
                let Some((inner_w_world, md_theme)) =
                    markdown_card_metrics(node, s, template)
                else {
                    return;
                };
                markdown.update(cx, |f, _| {
                    f.sync_metrics(md_theme.body_size_px, Some(inner_w_world * s), Some(md_theme));
                });
            }
            InlineEditFields::Code {
                title, file, code, ..
            } => {
                let ct = &template.code_theme;
                // Code lines never soft-wrap (matching `plan_code_card`), so shrinking the canvas
                // scales the card proportionally instead of collapsing lines into a tall tower.
                title.update(cx, |f, _| f.sync_metrics(ct.title_size * s, None, None));
                file.update(cx, |f, _| f.sync_metrics(ct.file_size * s, None, None));
                code.update(cx, |f, _| f.sync_metrics(ct.font_size * s, None, None));
            }
            InlineEditFields::Stat {
                node_id,
                label,
                value,
                note,
            } => {
                let Some(node) = board.node(*node_id) else {
                    return;
                };
                let inner_w = (node.w - 52.0).max(60.0) * s;
                let val_text = value.read(cx).text().to_string();
                let val_sz = stat_value_font_size(&val_text, node.w);
                label.update(cx, |f, _| f.sync_metrics(13.0 * s, Some(inner_w), None));
                value.update(cx, |f, _| f.sync_metrics(val_sz * s, Some(inner_w), None));
                note.update(cx, |f, _| f.sync_metrics(13.5 * s, Some(inner_w), None));
            }
            InlineEditFields::Bar {
                node_id,
                title,
                items,
            } => {
                let Some(node) = board.node(*node_id) else {
                    return;
                };
                let inner_w = (node.w - 48.0).max(80.0) * s;
                title.update(cx, |f, _| f.sync_metrics(16.0 * s, Some(inner_w), None));
                items.update(cx, |f, _| f.sync_metrics(13.5 * s, Some(inner_w), None));
            }
            InlineEditFields::Stamp { node_id, text } => {
                let Some(node) = board.node(*node_id) else {
                    return;
                };
                let inner_w = (node.w - 36.0).max(40.0) * s;
                text.update(cx, |f, _| f.sync_metrics(14.5 * s, Some(inner_w), None));
            }
            InlineEditFields::FreeLabel { text, .. } => {
                text.update(cx, |f, _| {
                    f.sync_metrics(template.free_label_size * s, Some(420.0 * s), None);
                });
            }
            InlineEditFields::FreeFrame { title, .. } => {
                title.update(cx, |f, _| f.sync_metrics(13.0 * s, None, None));
            }
            InlineEditFields::EdgeLabel { label, .. } => {
                label.update(cx, |f, _| {
                    f.sync_metrics((14.0 * s).max(1.0), None, None);
                });
            }
        }
    }
}

/// Compute `(inner_wrap_width_world, MarkdownLiveTheme)` for any Markdown-backed card
/// (`Text`, `Sticky`, or `Image`), matching `card_cache.rs` metrics 1-to-1.
pub fn markdown_card_metrics(
    node: &Node,
    scale: f32,
    template: &Template,
) -> Option<(f32, MarkdownLiveTheme)> {
    let style = template.card_style(&node.style);
    let tm = &template.text_metrics;
    let is_accent = style.id.as_str() == StyleId::ACCENT_ID;
    let is_dark = style.bg.l < 0.45;
    let list_marker_color = if is_accent {
        style.text.opacity(0.85)
    } else {
        style.tag
    };
    let syntax_color = if is_accent {
        gpui::white().opacity(0.45)
    } else if is_dark {
        gpui::white().opacity(0.32)
    } else {
        style.tag.opacity(0.55)
    };

    match &node.content {
        NodeContent::Text { size, surface, .. } => {
            let surf = template.resolve_text_surface(&node.style, *surface);
            let preset = tm.preset(*size);
            let (pad_l, pad_r, _) = surface.paddings(preset.padding);
            let inner_w = (node.w - pad_l - pad_r).max(20.0);
            let h2_size = (preset.title_size * 0.78).max(preset.body_size + 1.5);
            let h3_size = (preset.title_size * 0.64).max(preset.body_size + 1.0);
            let text_syntax_color = if surf.is_accent_solid {
                gpui::white().opacity(0.45)
            } else if surf.is_dark_surface {
                gpui::white().opacity(0.32)
            } else {
                surf.tag.opacity(0.55)
            };
            Some((
                inner_w,
                MarkdownLiveTheme {
                    tag_size_px: tm.tag_size * scale,
                    title_size_px: preset.title_size * scale,
                    title_weight: FontWeight::SEMIBOLD,
                    h2_size_px: h2_size * scale,
                    h3_size_px: h3_size * scale,
                    body_size_px: preset.body_size * scale,
                    title_line_height: tm.title_line_height,
                    body_line_height: tm.body_line_height,
                    list_line_height: tm.list_line_height,
                    tag_color: surf.tag,
                    title_color: surf.text,
                    body_color: surf.body,
                    syntax_color: text_syntax_color,
                    list_marker_color: surf.list_marker,
                    block_gap_px: tm.block_gap * scale,
                    list_item_gap_px: tm.list_item_gap * scale,
                    list_sub_indent_px: (tm.list_number_width + tm.list_number_gap) * scale,
                },
            ))
        }
        NodeContent::Sticky { .. } => {
            let m = &template.sticky_metrics;
            let inner_w = (node.w - m.padding * 2.0).max(20.0);
            let h2_size = (m.title_size * 0.78).max(17.5);
            let h3_size = (m.title_size * 0.64).max(17.0);
            Some((
                inner_w,
                MarkdownLiveTheme {
                    tag_size_px: tm.tag_size * scale,
                    title_size_px: m.title_size * scale,
                    title_weight: FontWeight::SEMIBOLD,
                    h2_size_px: h2_size * scale,
                    h3_size_px: h3_size * scale,
                    body_size_px: 16.0 * scale,
                    title_line_height: m.title_line_height,
                    body_line_height: 1.5,
                    list_line_height: 1.45,
                    tag_color: style.tag,
                    title_color: style.text,
                    body_color: style.body,
                    syntax_color,
                    list_marker_color,
                    block_gap_px: m.block_gap * scale,
                    list_item_gap_px: 6.0 * scale,
                    list_sub_indent_px: (tm.list_number_width + tm.list_number_gap) * scale,
                },
            ))
        }
        NodeContent::Image { frame, .. } => {
            let m = &template.image_metrics;
            let (pad_x, _, _, _, _) = frame.geometry(m.padding, style.radius, m.image_radius, true);
            let inner_w = (node.w - pad_x * 2.0 - 12.0).max(20.0);
            let h2_size = (m.caption_size * 0.78).max(m.sub_size + 1.5);
            let h3_size = (m.caption_size * 0.64).max(m.sub_size + 1.0);
            Some((
                inner_w,
                MarkdownLiveTheme {
                    tag_size_px: tm.tag_size * scale,
                    title_size_px: m.caption_size * scale,
                    title_weight: FontWeight::SEMIBOLD,
                    h2_size_px: h2_size * scale,
                    h3_size_px: h3_size * scale,
                    body_size_px: m.sub_size * scale,
                    title_line_height: 1.35,
                    body_line_height: 1.4,
                    list_line_height: 1.4,
                    tag_color: style.tag,
                    title_color: style.text,
                    body_color: style.body,
                    syntax_color,
                    list_marker_color,
                    block_gap_px: 5.0 * scale,
                    list_item_gap_px: 4.0 * scale,
                    list_sub_indent_px: 22.0 * scale,
                },
            ))
        }
        NodeContent::Video { frame, .. } if *frame != VideoFrame::Seamless => {
            let m = &template.image_metrics;
            let (pad_x, _, _, _, _) = frame.geometry(m.padding, style.radius, m.image_radius, true);
            let inner_w = (node.w - pad_x * 2.0 - 12.0).max(20.0);
            let h2_size = (m.caption_size * 0.78).max(m.sub_size + 1.5);
            let h3_size = (m.caption_size * 0.64).max(m.sub_size + 1.0);
            Some((
                inner_w,
                MarkdownLiveTheme {
                    tag_size_px: tm.tag_size * scale,
                    title_size_px: m.caption_size * scale,
                    title_weight: FontWeight::SEMIBOLD,
                    h2_size_px: h2_size * scale,
                    h3_size_px: h3_size * scale,
                    body_size_px: m.sub_size * scale,
                    title_line_height: 1.35,
                    body_line_height: 1.4,
                    list_line_height: 1.4,
                    tag_color: style.tag,
                    title_color: style.text,
                    body_color: style.body,
                    syntax_color,
                    list_marker_color,
                    block_gap_px: 5.0 * scale,
                    list_item_gap_px: 4.0 * scale,
                    list_sub_indent_px: 22.0 * scale,
                },
            ))
        }
        NodeContent::Code { .. }
        | NodeContent::Stat { .. }
        | NodeContent::Bar { .. }
        | NodeContent::Stamp { .. }
        | NodeContent::Video { .. } => None,
    }
}

/// Build a clean borderless inline-editing [`TextFieldConfig`].
#[allow(clippy::too_many_arguments)]
pub fn make_inline_field_config(
    placeholder: &'static str,
    multiline: bool,
    enter_mode: EnterMode,
    tab_spaces: Option<usize>,
    font_family: &'static str,
    font_size_px: f32,
    font_weight: FontWeight,
    line_height_ratio: f32,
    text_color: Hsla,
    is_dark_bg: bool,
    accent: Hsla,
    wrap_width_px: Option<f32>,
    markdown_theme: Option<MarkdownLiveTheme>,
) -> TextFieldConfig {
    let placeholder_color = if is_dark_bg {
        gpui::white().opacity(0.34)
    } else {
        text_color.opacity(0.36)
    };

    TextFieldConfig {
        placeholder: placeholder.into(),
        multiline,
        enter_mode,
        tab_spaces,
        font_family,
        font_size_px: font_size_px.max(1.0),
        font_weight,
        line_height_ratio,
        text_color,
        placeholder_color,
        accent_color: accent,
        borderless: true,
        field_bg: gpui::transparent_black(),
        field_border: gpui::transparent_black(),
        wrap_width_px: wrap_width_px.map(|w| w.max(8.0)),
        markdown_theme,
    }
}

/// Render the borderless inline-editing overlay for the currently edited element.
#[allow(clippy::too_many_arguments)]
pub fn render_inline_editor(
    session: &InlineEditSession,
    board: &Board,
    node_rects: &std::collections::HashMap<NodeId, Rect>,
    edges: &[EdgeGeometry],
    active_image: Option<(Arc<RenderImage>, u32, u32, f32)>,
    cam: Camera,
    template: &Template,
    ui: &UiTheme,
    lang: crate::i18n::Lang,
    window: &mut Window,
    cx: &App,
) -> Option<AnyElement> {
    let s = cam.s;
    let accent = ui.accent;

    let card_shadow = vec![
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(8.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.11),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(26.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    match &session.fields {
        InlineEditFields::MarkdownCard { node_id, markdown } => {
            let node = board.node(*node_id)?;
            let style = template.card_style(&node.style);
            let rect = node_rects
                .get(node_id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(120.0)));
            let sr = cam.world_rect_to_screen(rect);

            match &node.content {
                NodeContent::Text { size, surface, .. } => {
                    let surf = template.resolve_text_surface(&node.style, *surface);
                    let (pad_l, pad_r, pad_y) =
                        surface.paddings(template.text_metrics.preset(*size).padding);
                    let edit_bg = surf.bg.unwrap_or_else(|| template.canvas_bg.opacity(0.94));
                    let shell = div()
                        .id("inline-edit-text-card")
                        .absolute()
                        .left(px(sr.x))
                        .top(px(sr.y))
                        .w(px(sr.w))
                        .min_h(px(sr.h))
                        .pl(px(pad_l * s))
                        .pr(px(pad_r * s))
                        .py(px(pad_y * s))
                        .rounded(px(surf.radius * s))
                        .bg(edit_bg)
                        .border_2()
                        .border_color(accent)
                        .shadow(card_shadow)
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        });
                    Some(shell.child(markdown.clone()).into_any_element())
                }
                NodeContent::Sticky { .. } => {
                    let pad = template.sticky_metrics.padding * s;
                    Some(
                        div()
                            .id("inline-edit-sticky-card")
                            .absolute()
                            .left(px(sr.x))
                            .top(px(sr.y))
                            .w(px(sr.w))
                            .min_h(px(sr.h))
                            .p(px(pad))
                            .rounded(px(style.radius * s))
                            .bg(style.bg)
                            .border_2()
                            .border_color(accent)
                            .shadow(card_shadow)
                            .overflow_hidden()
                            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(markdown.clone())
                            .into_any_element(),
                    )
                }
                NodeContent::Image { frame, .. } => {
                    let m = &template.image_metrics;
                    let (pad_x_w, _, bottom_pad_w, outer_radius_w, img_radius_w) =
                        frame.geometry(m.padding, style.radius, m.image_radius, true);
                    let pad_x = pad_x_w * s;
                    let top_inner_pad = if *frame == ImageFrame::Window {
                        10.0 * s
                    } else {
                        pad_x
                    };
                    let bottom_pad = bottom_pad_w * s;
                    let slot_world_h = active_image
                        .as_ref()
                        .map_or(m.image_height, |(_, _, _, h)| *h);
                    let img_radius = img_radius_w * s;
                    let img_box = if let Some((img, iw, ih, _)) = active_image {
                        div()
                            .w_full()
                            .h(px(slot_world_h * s))
                            .rounded(px(img_radius))
                            .overflow_hidden()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, (), window, _cx| {
                                        let bw = f32::from(bounds.size.width).max(1.0);
                                        let bh = f32::from(bounds.size.height).max(1.0);
                                        let (dx, dy, dw, dh) =
                                            aspect_fit_rect(bw, bh, iw as f32, ih as f32);
                                        let draw_bounds = Bounds::new(
                                            point(
                                                bounds.origin.x + px(dx),
                                                bounds.origin.y + px(dy),
                                            ),
                                            size(px(dw.max(1.0)), px(dh.max(1.0))),
                                        );
                                        let _ = window.paint_image(
                                            draw_bounds,
                                            draw_bounds,
                                            Corners::all(px(img_radius)),
                                            img.clone(),
                                            0,
                                            false,
                                        );
                                    },
                                )
                                .size_full(),
                            )
                    } else {
                        div()
                            .w_full()
                            .h(px(slot_world_h * s))
                            .rounded(px(img_radius))
                            .bg(m.placeholder_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px((13.0 * s).max(1.0)))
                            .text_color(template.card_style(&StyleId::default_slot()).tag)
                            .child(lang.inline_image_placeholder())
                    };
                    let mut shell = div()
                        .id("inline-edit-image-card")
                        .absolute()
                        .left(px(sr.x))
                        .top(px(sr.y))
                        .w(px(sr.w))
                        .min_h(px(sr.h))
                        .rounded(px(outer_radius_w * s))
                        .bg(style.bg)
                        .border_2()
                        .border_color(accent)
                        .shadow(card_shadow)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        });
                    if *frame == ImageFrame::Window {
                        let divider = style.border.unwrap_or_else(|| style.text.opacity(0.14));
                        let dot_sz = (9.0 * s).max(3.0);
                        shell = shell.child(
                            div()
                                .w_full()
                                .h(px(ImageFrame::WINDOW_HEADER_H * s))
                                .px(px(12.0 * s))
                                .border_b_1()
                                .border_color(divider)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0 * s))
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0xFF5F57)).opacity(0.85)),
                                )
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0xFEBC2E)).opacity(0.85)),
                                )
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0x28C840)).opacity(0.85)),
                                ),
                        );
                    }
                    Some(
                        shell
                            .child(
                                div()
                                    .px(px(pad_x))
                                    .pt(px(top_inner_pad))
                                    .pb(px(bottom_pad))
                                    .flex()
                                    .flex_col()
                                    .gap(px(m.block_gap * s))
                                    .child(img_box)
                                    .child(div().px(px(6.0 * s)).child(markdown.clone())),
                            )
                            .into_any_element(),
                    )
                }
                NodeContent::Video { frame, .. } if *frame != VideoFrame::Seamless => {
                    let m = &template.image_metrics;
                    let (pad_x_w, _, bottom_pad_w, outer_radius_w, media_radius_w) =
                        frame.geometry(m.padding, style.radius, m.image_radius, true);
                    let pad_x = pad_x_w * s;
                    let top_inner_pad = if *frame == VideoFrame::Window {
                        10.0 * s
                    } else {
                        pad_x
                    };
                    let bottom_pad = bottom_pad_w * s;
                    let default_video_h = ((node.w - pad_x_w * 2.0).max(20.0) * 9.0 / 16.0).clamp(160.0, 420.0);
                    let slot_world_h = active_image
                        .as_ref()
                        .map_or(default_video_h, |(_, _, _, h)| *h);
                    let media_radius = media_radius_w * s;
                    let media_box = if let Some((img, iw, ih, _)) = active_image {
                        div()
                            .w_full()
                            .h(px(slot_world_h * s))
                            .rounded(px(media_radius))
                            .overflow_hidden()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |bounds, (), window, _cx| {
                                        let bw = f32::from(bounds.size.width).max(1.0);
                                        let bh = f32::from(bounds.size.height).max(1.0);
                                        let (dx, dy, dw, dh) =
                                            aspect_fit_rect(bw, bh, iw as f32, ih as f32);
                                        let draw_bounds = Bounds::new(
                                            point(
                                                bounds.origin.x + px(dx),
                                                bounds.origin.y + px(dy),
                                            ),
                                            size(px(dw.max(1.0)), px(dh.max(1.0))),
                                        );
                                        let _ = window.paint_image(
                                            draw_bounds,
                                            draw_bounds,
                                            Corners::all(px(media_radius)),
                                            img.clone(),
                                            0,
                                            false,
                                        );
                                    },
                                )
                                .size_full(),
                            )
                    } else {
                        div()
                            .w_full()
                            .h(px(slot_world_h * s))
                            .rounded(px(media_radius))
                            .bg(m.placeholder_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px((13.0 * s).max(1.0)))
                            .text_color(template.card_style(&StyleId::default_slot()).tag)
                            .child(lang.inline_video_placeholder())
                    };
                    let mut shell = div()
                        .id("inline-edit-video-card")
                        .absolute()
                        .left(px(sr.x))
                        .top(px(sr.y))
                        .w(px(sr.w))
                        .min_h(px(sr.h))
                        .rounded(px(outer_radius_w * s))
                        .bg(style.bg)
                        .border_2()
                        .border_color(accent)
                        .shadow(card_shadow)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        });
                    if *frame == VideoFrame::Window {
                        let divider = style.border.unwrap_or_else(|| style.text.opacity(0.14));
                        let dot_sz = (9.0 * s).max(3.0);
                        shell = shell.child(
                            div()
                                .w_full()
                                .h(px(VideoFrame::WINDOW_HEADER_H * s))
                                .px(px(12.0 * s))
                                .border_b_1()
                                .border_color(divider)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0 * s))
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0xFF5F57)).opacity(0.85)),
                                )
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0xFEBC2E)).opacity(0.85)),
                                )
                                .child(
                                    div()
                                        .w(px(dot_sz))
                                        .h(px(dot_sz))
                                        .rounded_full()
                                        .bg(gpui::Hsla::from(gpui::rgb(0x28C840)).opacity(0.85)),
                                ),
                        );
                    }
                    Some(
                        shell
                            .child(
                                div()
                                    .px(px(pad_x))
                                    .pt(px(top_inner_pad))
                                    .pb(px(bottom_pad))
                                    .flex()
                                    .flex_col()
                                    .gap(px(m.block_gap * s))
                                    .child(media_box)
                                    .child(div().px(px(6.0 * s)).child(markdown.clone())),
                            )
                            .into_any_element(),
                    )
                }
                NodeContent::Code { .. }
                | NodeContent::Stat { .. }
                | NodeContent::Bar { .. }
                | NodeContent::Stamp { .. }
                | NodeContent::Video { .. } => None,
            }
        }
        InlineEditFields::Stat {
            node_id,
            label,
            value,
            note,
        } => {
            let node = board.node(*node_id)?;
            let style = template.card_style(&node.style);
            let rect = node_rects
                .get(node_id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(130.0)));
            let sr = cam.world_rect_to_screen(rect);
            Some(
                div()
                    .id("inline-edit-stat-card")
                    .absolute()
                    .left(px(sr.x))
                    .top(px(sr.y))
                    .w(px(sr.w))
                    .min_h(px(sr.h))
                    .px(px(26.0 * s))
                    .py(px(22.0 * s))
                    .rounded(px(style.radius * s))
                    .bg(style.bg)
                    .border_2()
                    .border_color(accent)
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(8.0 * s))
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(label.clone())
                    .child(value.clone())
                    .child(div().pt(px(2.0 * s)).child(note.clone()))
                    .into_any_element(),
            )
        }
        InlineEditFields::Bar {
            node_id,
            title,
            items,
        } => {
            let node = board.node(*node_id)?;
            let style = template.card_style(&node.style);
            let rect = node_rects
                .get(node_id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(160.0)));
            let sr = cam.world_rect_to_screen(rect);
            let divider = style.border.unwrap_or_else(|| style.text.opacity(0.14));
            Some(
                div()
                    .id("inline-edit-bar-card")
                    .absolute()
                    .left(px(sr.x))
                    .top(px(sr.y))
                    .w(px(sr.w))
                    .min_h(px(sr.h))
                    .px(px(24.0 * s))
                    .py(px(22.0 * s))
                    .rounded(px(style.radius * s))
                    .bg(style.bg)
                    .border_2()
                    .border_color(accent)
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(10.0 * s))
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(title.clone())
                    .child(div().h(px(1.0)).w_full().bg(divider))
                    .child(items.clone())
                    .into_any_element(),
            )
        }
        InlineEditFields::Stamp { node_id, text } => {
            let node = board.node(*node_id)?;
            let style = template.card_style(&node.style);
            let rect = node_rects
                .get(node_id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(38.0)));
            let sr = cam.world_rect_to_screen(rect);
            let pill_r = (sr.h * 0.5).min(22.0 * s);
            Some(
                div()
                    .id("inline-edit-stamp-card")
                    .absolute()
                    .left(px(sr.x))
                    .top(px(sr.y))
                    .w(px(sr.w))
                    .min_h(px(sr.h))
                    .px(px(18.0 * s))
                    .py(px(9.5 * s))
                    .rounded(px(pill_r))
                    .bg(style.bg)
                    .border_2()
                    .border_color(accent)
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(text.clone())
                    .into_any_element(),
            )
        }
        InlineEditFields::Code {
            node_id,
            title,
            file,
            code,
        } => {
            let node = board.node(*node_id)?;
            let NodeContent::Code { lang, .. } = &node.content else {
                return None;
            };
            let ct = &template.code_theme;
            let rect = node_rects
                .get(node_id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(160.0)));
            let sr = cam.world_rect_to_screen(rect);

            Some(
                div()
                    .id("inline-edit-code-card")
                    .absolute()
                    .left(px(sr.x))
                    .top(px(sr.y))
                    .w(px(sr.w))
                    .min_h(px(sr.h))
                    .rounded(px(ct.outer_radius * s))
                    .bg(ct.outer_bg)
                    .border_2()
                    .border_color(accent)
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .h(px(ct.header_height * s))
                            .px(px(ct.header_pad_x * s))
                            .border_b_1()
                            .border_color(ct.header_divider)
                            .overflow_hidden()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0 * s))
                            .child(
                                div()
                                    .w(px(130.0 * s))
                                    .overflow_hidden()
                                    .child(title.clone()),
                            )
                            .child(div().flex_1().overflow_hidden().child(file.clone()))
                            .child(
                                div()
                                    .text_size(px((ct.lang_size * s).max(1.0)))
                                    .text_color(ct.lang_color)
                                    .child(lang.display_name()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .m(px(ct.code_margin * s))
                            .px(px(ct.code_pad_x * s))
                            .py(px(ct.code_pad_y * s))
                            .rounded(px(ct.code_radius * s))
                            .bg(ct.code_bg)
                            .overflow_hidden()
                            .child(code.clone()),
                    )
                    .into_any_element(),
            )
        }
        InlineEditFields::FreeLabel { free_id, text } => {
            let free = board.free(*free_id)?;
            let sp = cam.world_to_screen(crate::engine::Point2::new(free.x, free.y));
            let font_px = (template.free_label_size * s).max(1.0);
            let live_str = text.read(cx).text();
            let max_line_w = if live_str.is_empty() {
                measure_line_width_px(
                    lang.inline_label_fallback(),
                    template.fonts.sans,
                    font_px,
                    FontWeight::MEDIUM,
                    window,
                )
            } else {
                live_str
                    .split('\n')
                    .map(|line| {
                        measure_line_width_px(
                            line,
                            template.fonts.sans,
                            font_px,
                            FontWeight::MEDIUM,
                            window,
                        )
                    })
                    .fold(0.0_f32, f32::max)
            };
            let box_w = (max_line_w + 18.0 * s).clamp((120.0 * s).max(20.0), (440.0 * s).max(60.0));
            Some(
                div()
                    .id("inline-edit-free-label")
                    .absolute()
                    .left(px(sp.x - 4.0 * s))
                    .top(px(sp.y - 2.0 * s))
                    .w(px(box_w))
                    .px(px(4.0 * s))
                    .py(px(1.0 * s))
                    .rounded(px(6.0 * s))
                    .border_1()
                    .border_color(accent.opacity(0.6))
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(text.clone())
                    .into_any_element(),
            )
        }
        InlineEditFields::FreeFrame { free_id, title } => {
            let free = board.free(*free_id)?;
            let FreeContent::Frame { .. } = &free.content else {
                return None;
            };
            let sp = cam.world_to_screen(crate::engine::Point2::new(free.x + 24.0, free.y));
            let font_px = (13.0 * s).max(1.0);
            let pad_x = 12.0 * s;
            let pad_y = 4.0 * s;
            let live_title = title.read(cx).text();
            let sample = if live_title.is_empty() {
                lang.inline_frame_fallback()
            } else {
                live_title
            };
            let text_w =
                measure_line_width_px(sample, template.fonts.sans, font_px, FontWeight::MEDIUM, window);
            let pill_w = (text_w + pad_x * 2.0 + 12.0 * s).max(96.0 * s);
            let pill_h = (font_px * 1.35 + pad_y * 2.0).max(16.0);
            Some(
                div()
                    .id("inline-edit-free-frame")
                    .absolute()
                    .left(px(sp.x))
                    .top(px(sp.y - pill_h * 0.5))
                    .w(px(pill_w))
                    .rounded(px(pill_h * 0.5))
                    .bg(template.canvas_bg)
                    .border_1()
                    .border_color(accent)
                    .px(px(pad_x))
                    .py(px(pad_y))
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(title.clone())
                    .into_any_element(),
            )
        }
        InlineEditFields::EdgeLabel { edge_id, label } => {
            let geo = edges.iter().find(|g| g.edge_id == *edge_id)?;
            let sp = cam.world_to_screen(geo.label_center);
            let font_px = (14.0 * s).max(1.0);
            let pad_x = 12.0 * s;
            let pad_y = 4.0 * s;
            let live_label = label.read(cx).text();
            let sample = if live_label.is_empty() {
                lang.inline_edge_fallback()
            } else {
                live_label
            };
            let text_w =
                measure_line_width_px(sample, template.fonts.sans, font_px, FontWeight::MEDIUM, window);
            let pill_w = (text_w + pad_x * 2.0 + 14.0 * s).max(96.0 * s);
            let pill_h = (font_px * 1.35 + pad_y * 2.0).max(18.0);
            Some(
                div()
                    .id("inline-edit-edge-label")
                    .absolute()
                    .left(px(sp.x - pill_w * 0.5))
                    .top(px(sp.y - pill_h * 0.5))
                    .w(px(pill_w))
                    .rounded(px(pill_h * 0.5))
                    .bg(template.canvas_bg)
                    .border_2()
                    .border_color(accent)
                    .px(px(pad_x))
                    .py(px(pad_y))
                    .shadow(card_shadow)
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(label.clone())
                    .into_any_element(),
            )
        }
    }
}

/// Measure the exact single-line screen width of `text` using GPUI's live text shaper so zoomed
/// inline pill editors (`FreeFrame`, `EdgeLabel`, `FreeLabel`) never clip at any zoom level.
fn measure_line_width_px(
    text: &str,
    font_family: &'static str,
    font_size_px: f32,
    font_weight: FontWeight,
    window: &Window,
) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let font = Font {
        family: font_family.into(),
        weight: font_weight,
        ..Default::default()
    };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        px(font_size_px.max(1.0)),
        &[run],
        None,
    );
    f32::from(shaped.width)
}
