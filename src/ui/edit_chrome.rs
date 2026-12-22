//! Edit-mode floating UI chrome: left vertical tool strip, popup / context menus,
//! and the empty-canvas onboarding hint (`docs/edit-mode.md`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, BoxShadow, CursorStyle, FontWeight, MouseButton, MouseDownEvent, Window,
    canvas, div, point, prelude::*, px,
};

use crate::engine::{AlignAxis, DistributeAxis, EditTool, Point2, Rect, Size2};
use crate::i18n::Lang;
use crate::model::{
    CardSurface, CodeLang, EdgeId, FreeId, ImageFrame, NodeId, Side, StyleId, TextAlign, TextSize,
    VideoFrame, VideoPlayback, VideoSpeed, format_video_time_ms,
};
use crate::theme::{Template, UiTheme};

use super::icons::{
    icon_align_bottom, icon_align_center_h, icon_align_center_v, icon_align_left,
    icon_align_right, icon_align_text_center, icon_align_top, icon_check, icon_code, icon_cursor,
    icon_distribute_h, icon_distribute_v, icon_ellipse, icon_frame, icon_frame_none,
    icon_frame_polaroid, icon_frame_window, icon_image, icon_lock, icon_pause, icon_play,
    icon_reset, icon_reverse, icon_sticky, icon_surface_callout, icon_surface_outline,
    icon_surface_plain, icon_surface_solid, icon_text_card, icon_tilt, icon_type, icon_unlock,
    icon_video_frame_seamless, icon_video_hold, icon_video_loop, icon_video_trim, icon_volume_off,
    icon_volume_on, icon_widget_bar, icon_widget_stamp, icon_widget_stat, icon_widget_video,
    icon_widgets_plus,
};
use super::tooltip::hover_tooltip;

/// One item inside a floating popup / context menu.
pub enum MenuEntry {
    /// Non-interactive uppercase/muted section header (e.g. `"新建并连上"`).
    Header(&'static str),
    /// Horizontal hairline separator.
    Separator,
    /// Clickable action row with label, optional shortcut hint, danger styling, and callback.
    Action {
        id: &'static str,
        label: &'static str,
        shortcut: Option<&'static str>,
        danger: bool,
        on_click: Box<dyn Fn(&mut Window, &mut App)>,
    },
}

/// Render the left vertically-centered edit tool strip (`V` | `T I C S +` | `Label Frame Shape`)
/// plus the optional floating 3-item Widgets popover (`Stat` / `Bar` / `Stamp`).
#[allow(clippy::too_many_arguments)]
pub fn render_tool_strip(
    active_tool: EditTool,
    widgets_open: bool,
    left_offset: f32,
    ui: &UiTheme,
    ui_lang: Lang,
    on_select: impl Fn(EditTool, &mut Window, &mut App) + 'static,
    on_toggle_widgets: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_select = Rc::new(on_select);
    let hover_bg = ui.hover;
    let active_bg = ui.accent_soft_bg();
    let accent = ui.accent;
    let text_color = ui.text;
    let tip_ui = *ui;

    let tool_btn = |id: &'static str,
                    tool: EditTool,
                    icon_fn: fn(f32, gpui::Hsla) -> AnyElement,
                    tip: &'static str,
                    shortcut: Option<&'static str>| {
        let is_active = active_tool == tool;
        let cb = on_select.clone();
        let icon_color = if is_active { accent } else { text_color };
        div()
            .id(id)
            .w(px(34.0))
            .h(px(34.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(is_active, |el| el.bg(active_bg))
            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
            .tooltip(hover_tooltip(tip, shortcut, tip_ui))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                cb(tool, window, cx);
            })
            .child(icon_fn(16.0, icon_color))
    };

    let widgets_active = widgets_open || active_tool.is_widget_tool();
    let widgets_btn = div()
        .id("tool-widgets")
        .w(px(34.0))
        .h(px(34.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .when(widgets_active, |el| el.bg(active_bg))
        .when(!widgets_active, |el| el.hover(move |s| s.bg(hover_bg)))
        .tooltip(hover_tooltip(ui_lang.tip_tool_widgets(), None, tip_ui))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_toggle_widgets(window, cx);
        })
        .child(icon_widgets_plus(
            16.0,
            if widgets_active { accent } else { text_color },
        ));

    let sep = || div().w(px(20.0)).h(px(1.0)).my(px(2.0)).bg(ui.separator);

    let panel_shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.05),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.08),
            offset: point(px(0.0), px(6.0)),
            blur_radius: px(20.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    let strip = div()
        .id("edit-tool-strip")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .p(px(4.0))
        .rounded(px(11.0))
        .bg(ui.panel.opacity(0.96))
        .border_1()
        .border_color(ui.border)
        .shadow(panel_shadows.clone())
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        // Group 1: Select (V)
        .child(tool_btn(
            "tool-select",
            EditTool::Select,
            icon_cursor,
            ui_lang.tip_tool_select(),
            Some("V"),
        ))
        .child(sep())
        // Group 2: Card types (T / I / C / S / + More Widgets)
        .child(tool_btn(
            "tool-text",
            EditTool::Text,
            icon_text_card,
            ui_lang.tip_tool_text(),
            Some("T"),
        ))
        .child(tool_btn(
            "tool-image",
            EditTool::Image,
            icon_image,
            ui_lang.tip_tool_image(),
            Some("I"),
        ))
        .child(tool_btn(
            "tool-code",
            EditTool::Code,
            icon_code,
            ui_lang.tip_tool_code(),
            Some("C"),
        ))
        .child(tool_btn(
            "tool-sticky",
            EditTool::Sticky,
            icon_sticky,
            ui_lang.tip_tool_sticky(),
            Some("S"),
        ))
        .child(widgets_btn)
        .child(sep())
        // Group 3: Free elements (Label / Frame / Shape)
        .child(tool_btn(
            "tool-label",
            EditTool::Label,
            icon_type,
            ui_lang.tip_tool_label(),
            None,
        ))
        .child(tool_btn(
            "tool-frame",
            EditTool::Frame,
            icon_frame,
            ui_lang.tip_tool_frame(),
            None,
        ))
        .child(tool_btn(
            "tool-shape",
            EditTool::Shape,
            icon_ellipse,
            ui_lang.tip_tool_shape(),
            None,
        ));

    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(strip);

    if widgets_open {
        let widget_specs: [(&str, EditTool, fn(f32, gpui::Hsla) -> AnyElement, &str, &str); 4] = [
            (
                "widget-opt-video",
                EditTool::Video,
                icon_widget_video,
                ui_lang.widget_video_title(),
                ui_lang.widget_video_desc(),
            ),
            (
                "widget-opt-stat",
                EditTool::Stat,
                icon_widget_stat,
                ui_lang.widget_stat_title(),
                ui_lang.widget_stat_desc(),
            ),
            (
                "widget-opt-bar",
                EditTool::Bar,
                icon_widget_bar,
                ui_lang.widget_bar_title(),
                ui_lang.widget_bar_desc(),
            ),
            (
                "widget-opt-stamp",
                EditTool::Stamp,
                icon_widget_stamp,
                ui_lang.widget_stamp_title(),
                ui_lang.widget_stamp_desc(),
            ),
        ];

        let mut popover = div()
            .id("edit-widgets-popover")
            .w(px(210.0))
            .p(px(5.0))
            .rounded(px(11.0))
            .bg(ui.panel.opacity(0.98))
            .border_1()
            .border_color(ui.border)
            .shadow(panel_shadows)
            .flex()
            .flex_col()
            .gap(px(2.0))
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
            });

        for (id, tool, icon_fn, title, desc) in widget_specs {
            let is_active = active_tool == tool;
            let cb = on_select.clone();
            popover = popover.child(
                div()
                    .id(id)
                    .px(px(8.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.0))
                    .cursor(CursorStyle::PointingHand)
                    .when(is_active, |el| el.bg(active_bg))
                    .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        cb(tool, window, cx);
                    })
                    .child(
                        div()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .bg(if is_active {
                                accent.opacity(0.14)
                            } else {
                                ui.hover
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(icon_fn(15.0, if is_active { accent } else { text_color })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if is_active { accent } else { ui.text })
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(ui.text_3)
                                    .child(desc),
                            ),
                    ),
            );
        }
        row = row.child(popover);
    }

    // Centered vertically along the left edge (`20px` collapsed, shifted right when order panel is open).
    div()
        .absolute()
        .left(px(left_offset))
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(row)
        .into_any_element()
}

/// Render a macOS-style floating popup menu clamped cleanly inside `viewport`.
pub fn render_popup_menu(
    anchor: Point2,
    viewport: Size2,
    entries: Vec<MenuEntry>,
    ui: &UiTheme,
) -> AnyElement {
    let menu_w = 196.0_f32;
    let est_h: f32 = entries
        .iter()
        .map(|e| match e {
            MenuEntry::Header(_) => 26.0,
            MenuEntry::Separator => 9.0,
            MenuEntry::Action { .. } => 30.0,
        })
        .sum::<f32>()
        + 10.0;

    let left = anchor.x.clamp(12.0, (viewport.w - menu_w - 12.0).max(12.0));
    let top = anchor.y.clamp(12.0, (viewport.h - est_h - 12.0).max(12.0));

    let hover_bg = ui.hover;
    let danger_color = ui.danger;

    let shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.14),
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(32.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    let mut menu = div()
        .id("canvas-popup-menu")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(menu_w))
        .p(px(5.0))
        .rounded(px(ui.menu_radius))
        .bg(ui.panel.opacity(0.98))
        .border_1()
        .border_color(ui.border)
        .shadow(shadows)
        .flex()
        .flex_col()
        .gap(px(1.0))
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        });

    for entry in entries {
        match entry {
            MenuEntry::Header(title) => {
                menu = menu.child(
                    div()
                        .px(px(10.0))
                        .pt(px(5.0))
                        .pb(px(3.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ui.text_3)
                        .child(title),
                );
            }
            MenuEntry::Separator => {
                menu = menu.child(div().h(px(1.0)).mx(px(6.0)).my(px(3.0)).bg(ui.separator));
            }
            MenuEntry::Action {
                id,
                label,
                shortcut,
                danger,
                on_click,
            } => {
                let label_color = if danger { danger_color.into() } else { ui.text };
                let mut row = div()
                    .id(id)
                    .h(px(29.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        on_click(window, cx);
                    })
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(label_color)
                            .child(label),
                    );

                if let Some(sc) = shortcut {
                    row = row.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(sc),
                    );
                }
                menu = menu.child(row);
            }
        }
    }

    menu.into_any_element()
}

/// Centered empty-canvas onboarding hint (`docs/edit-mode.md`).
pub fn render_empty_canvas_hint(left_inset: f32, ui: &UiTheme, lang: Lang) -> AnyElement {
    let keycap = |k: &'static str, label: &'static str| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(5.0))
                    .bg(ui.hover)
                    .border_1()
                    .border_color(ui.border)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ui.text_2)
                    .child(k),
            )
            .child(div().text_size(px(12.0)).text_color(ui.text_3).child(label))
    };

    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .left(px(left_inset))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.text_2)
                .child(lang.empty_canvas_hint()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .child(keycap("T", lang.card_text_short()))
                .child(keycap("I", lang.card_image_short()))
                .child(keycap("C", lang.card_code_short()))
                .child(keycap("S", lang.card_sticky_short())),
        )
        .into_any_element()
}

/// Active selection payload rendered inside the floating selection toolbar.
pub enum FloatingToolbarKind {
    SingleText {
        node_id: NodeId,
        style: StyleId,
        size: TextSize,
        surface: CardSurface,
        align: TextAlign,
        rotation: f32,
    },
    SingleStyledCard {
        node_id: NodeId,
        style: StyleId,
        rotation: f32,
    },
    SingleImage {
        node_id: NodeId,
        style: StyleId,
        frame: ImageFrame,
        rotation: f32,
    },
    SingleVideo {
        node_id: NodeId,
        style: StyleId,
        frame: VideoFrame,
        playback: VideoPlayback,
        speed: VideoSpeed,
        muted: bool,
        has_asset: bool,
        can_trim: bool,
        is_trimmed: bool,
        is_trimming: bool,
        is_previewing: bool,
    },
    SingleCode {
        node_id: NodeId,
        lang: CodeLang,
        line_numbers: bool,
        rotation: f32,
    },
    SingleFrame {
        free_id: FreeId,
        style: StyleId,
    },
    Multi {
        count: usize,
        node_count: usize,
        is_locked: bool,
        is_connected: bool,
        is_same_step: bool,
    },
    Edge {
        edge_id: EdgeId,
        from_side: Side,
        to_side: Side,
        has_label: bool,
    },
}

/// Action callbacks dispatched by the floating selection toolbar.
pub struct ToolbarCallbacks {
    pub on_set_style: Box<dyn Fn(NodeId, StyleId, &mut Window, &mut App)>,
    pub on_set_frame_style: Box<dyn Fn(FreeId, StyleId, &mut Window, &mut App)>,
    pub on_set_text_size: Box<dyn Fn(NodeId, TextSize, &mut Window, &mut App)>,
    pub on_set_text_surface: Box<dyn Fn(NodeId, CardSurface, &mut Window, &mut App)>,
    pub on_set_text_align: Box<dyn Fn(NodeId, TextAlign, &mut Window, &mut App)>,
    pub on_set_image_frame: Box<dyn Fn(NodeId, ImageFrame, &mut Window, &mut App)>,
    pub on_cycle_tilt: Box<dyn Fn(NodeId, &mut Window, &mut App)>,
    pub on_pick_image: Box<dyn Fn(NodeId, &mut Window, &mut App)>,
    pub on_pick_video: Box<dyn Fn(NodeId, &mut Window, &mut App)>,
    pub on_set_video_frame: Box<dyn Fn(NodeId, VideoFrame, &mut Window, &mut App)>,
    pub on_set_video_playback: Box<dyn Fn(NodeId, VideoPlayback, &mut Window, &mut App)>,
    pub on_set_video_speed: Box<dyn Fn(NodeId, VideoSpeed, &mut Window, &mut App)>,
    pub on_set_video_muted: Box<dyn Fn(NodeId, bool, &mut Window, &mut App)>,
    pub on_toggle_video_trim: Box<dyn Fn(NodeId, &mut Window, &mut App)>,
    pub on_toggle_video_preview: Box<dyn Fn(NodeId, &mut Window, &mut App)>,
    pub on_set_code_lang: Box<dyn Fn(NodeId, CodeLang, &mut Window, &mut App)>,
    pub on_toggle_line_numbers: Box<dyn Fn(NodeId, bool, &mut Window, &mut App)>,
    pub on_set_edge_sides: Box<dyn Fn(EdgeId, Side, Side, &mut Window, &mut App)>,
    pub on_edit_edge_label: Box<dyn Fn(EdgeId, &mut Window, &mut App)>,
    pub on_reverse_edge: Box<dyn Fn(EdgeId, &mut Window, &mut App)>,
    pub on_align: Box<dyn Fn(AlignAxis, &mut Window, &mut App)>,
    pub on_distribute: Box<dyn Fn(DistributeAxis, &mut Window, &mut App)>,
    pub on_toggle_lock: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_connect_chain: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_merge_step: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_play_from_here: Box<dyn Fn(&mut Window, &mut App)>,
}

/// Render the floating selection toolbar (`docs/edit-mode.md`) using unified `UiTheme` panel tokens.
///
/// Positioned above `target_screen_rect`, flipping below when closer than 60 screen px to the top
/// of the viewport, and clamped horizontally to `[240, w-240]`.
#[allow(clippy::too_many_arguments)]
pub fn render_floating_toolbar(
    target_screen_rect: Rect,
    port_clearance_px: f32,
    viewport: Size2,
    kind: FloatingToolbarKind,
    template: &Template,
    ui: &UiTheme,
    ui_lang: Lang,
    cb: ToolbarCallbacks,
) -> AnyElement {
    let narrow_viewport = viewport.w < 600.0;
    let wraps_two_rows = narrow_viewport
        && matches!(
            &kind,
            FloatingToolbarKind::SingleText { .. }
                | FloatingToolbarKind::SingleVideo {
                    frame: VideoFrame::Card | VideoFrame::Window,
                    has_asset: true,
                    ..
                }
        );
    let toolbar_h = if wraps_two_rows { 58.0_f32 } else { 30.0_f32 };
    let min_top = if narrow_viewport { 84.0_f32 } else { 60.0_f32 };
    let clearance = port_clearance_px.max(10.0);
    let mut top = target_screen_rect.y - (toolbar_h + clearance);
    if top < min_top {
        top = target_screen_rect.bottom() + clearance;
    }
    top = top.clamp(min_top, (viewport.h - toolbar_h - 16.0).max(min_top));

    let raw_cx = target_screen_rect.x + target_screen_rect.w * 0.5;
    let clamp_half_w = match &kind {
        FloatingToolbarKind::SingleText { .. } => 270.0_f32,
        _ => 240.0_f32,
    };
    let center_x = if viewport.w <= clamp_half_w * 2.0 {
        viewport.w * 0.5
    } else {
        raw_cx.clamp(clamp_half_w, viewport.w - clamp_half_w)
    };

    let hover_bg = ui.hover;
    let active_bg = ui.accent_soft_bg();
    let accent = ui.accent;
    let text_primary = ui.text;
    let text_secondary = ui.text_2;
    let text_muted = ui.text_3;
    let tip_ui = *ui;

    let sep = || {
        div()
            .w(px(1.0))
            .h(px(14.0))
            .mx(px(3.0))
            .bg(ui.separator)
    };

    let pill_btn = |id: &'static str,
                    label: &'static str,
                    active: bool,
                    tip: Option<(&'static str, Option<&'static str>)>,
                    on_click: Rc<dyn Fn(&mut Window, &mut App)>| {
        let el = div()
            .id(id)
            .h(px(22.0))
            .px(px(7.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .font_weight(if active {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if active { accent } else { text_secondary })
            .cursor(CursorStyle::PointingHand)
            .when(active, |el| el.bg(active_bg))
            .when(!active, |el| el.hover(move |s| s.bg(hover_bg)))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_click(window, cx);
            })
            .child(label);
        if let Some((tip_text, sc)) = tip {
            el.tooltip(hover_tooltip(tip_text, sc, tip_ui))
        } else {
            el
        }
    };

    let icon_btn = |id: &'static str,
                    active: bool,
                    icon: AnyElement,
                    tip: &'static str,
                    shortcut: Option<&'static str>,
                    on_click: Rc<dyn Fn(&mut Window, &mut App)>| {
        div()
            .id(id)
            .w(px(24.0))
            .h(px(22.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .when(active, |el| el.bg(active_bg))
            .when(!active, |el| el.hover(move |s| s.bg(hover_bg)))
            .tooltip(hover_tooltip(tip, shortcut, tip_ui))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_click(window, cx);
            })
            .child(icon)
    };

    let on_tilt = Rc::new(cb.on_cycle_tilt);
    let tilt_btn = |node_id: NodeId, rotation: f32| {
        let active = rotation.abs() > 0.1;
        let cb_t = on_tilt.clone();
        icon_btn(
            "ftb-tilt",
            active,
            icon_tilt(14.5, if active { accent } else { text_secondary }),
            ui_lang.tip_micro_tilt(active),
            None,
            Rc::new(move |window, cx| cb_t(node_id, window, cx)),
        )
    };

    let on_play = Rc::new(cb.on_play_from_here);
    let play_btn = || {
        let cb_play = on_play.clone();
        div()
            .id("ftb-play-here")
            .w(px(24.0))
            .h(px(22.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .tooltip(hover_tooltip(
                ui_lang.tip_play_from_here(),
                Some("⌥⌘↩"),
                tip_ui,
            ))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                cb_play(window, cx);
            })
            .child(icon_play(13.0, text_primary))
    };

    let on_style = Rc::new(cb.on_set_style);
    let build_swatches = |node_id: NodeId, current: &StyleId| {
        let mut row = div().flex().flex_row().items_center().gap(px(3.0)).px(px(2.0));
        for (idx, style_def) in template.card_styles.iter().enumerate() {
            if idx == 5 {
                row = row.child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator));
            }
            let is_active = style_def.id == *current;
            let style_id = style_def.id.clone();
            let cb_s = on_style.clone();
            let inner_border = if style_def.bg.l < 0.35 {
                if ui.is_dark() {
                    gpui::white().opacity(0.24)
                } else {
                    gpui::black().opacity(0.22)
                }
            } else {
                gpui::black().opacity(0.16)
            };
            row = row.child(
                div()
                    .id(("ftb-swatch", idx))
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(is_active, |el| el.border_2().border_color(accent))
                    .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        cb_s(node_id, style_id.clone(), window, cx);
                    })
                    .child(
                        div()
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded_full()
                            .bg(style_def.bg)
                            .border_1()
                            .border_color(inner_border),
                    ),
            );
        }
        row
    };

    let shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.05),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.10),
            offset: point(px(0.0), px(6.0)),
            blur_radius: px(22.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    let bar_h = 30.0_f32;
    let max_bar_w = (viewport.w - 24.0).max(240.0);
    let mut bar = div()
        .id("floating-selection-toolbar")
        .when(!narrow_viewport, |el| el.h(px(bar_h)))
        .when(narrow_viewport, |el| {
            el.min_h(px(bar_h))
                .py(px(3.0))
                .max_w(px(max_bar_w))
                .flex_wrap()
                .justify_center()
        })
        .px(px(4.0))
        .rounded(px(9.0))
        .bg(ui.panel.opacity(0.96))
        .border_1()
        .border_color(ui.border)
        .shadow(shadows)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        });

    match kind {
        FloatingToolbarKind::SingleText {
            node_id,
            style,
            size,
            surface,
            align,
            rotation,
        } => {
            let on_size = Rc::new(cb.on_set_text_size);
            let on_surface = Rc::new(cb.on_set_text_surface);
            let on_align_text = Rc::new(cb.on_set_text_align);
            bar = bar.child(build_swatches(node_id, &style)).child(sep());
            for (id, label, preset) in [
                ("ftb-size-s", ui_lang.size_small(), TextSize::S),
                ("ftb-size-m", ui_lang.size_medium(), TextSize::M),
                ("ftb-size-l", ui_lang.size_large(), TextSize::L),
            ] {
                let cb_sz = on_size.clone();
                bar = bar.child(pill_btn(
                    id,
                    label,
                    size == preset,
                    None,
                    Rc::new(move |window, cx| cb_sz(node_id, preset, window, cx)),
                ));
            }
            bar = bar.child(sep());
            let surface_specs: [(&str, CardSurface, fn(f32, gpui::Hsla) -> AnyElement, &str); 4] = [
                (
                    "ftb-surf-solid",
                    CardSurface::Solid,
                    icon_surface_solid,
                    ui_lang.tip_surf_solid(),
                ),
                (
                    "ftb-surf-outline",
                    CardSurface::Outline,
                    icon_surface_outline,
                    ui_lang.tip_surf_outline(),
                ),
                (
                    "ftb-surf-plain",
                    CardSurface::Plain,
                    icon_surface_plain,
                    ui_lang.tip_surf_plain(),
                ),
                (
                    "ftb-surf-callout",
                    CardSurface::Callout,
                    icon_surface_callout,
                    ui_lang.tip_surf_callout(),
                ),
            ];
            for (id, target_surface, icon_fn, tip) in surface_specs {
                let active = surface == target_surface;
                let cb_sf = on_surface.clone();
                bar = bar.child(icon_btn(
                    id,
                    active,
                    icon_fn(14.5, if active { accent } else { text_secondary }),
                    tip,
                    None,
                    Rc::new(move |window, cx| cb_sf(node_id, target_surface, window, cx)),
                ));
            }
            let centered = align == TextAlign::Center;
            let next_align = if centered {
                TextAlign::Left
            } else {
                TextAlign::Center
            };
            bar = bar
                .child(sep())
                .child(icon_btn(
                    "ftb-text-align",
                    centered,
                    icon_align_text_center(14.5, if centered { accent } else { text_secondary }),
                    ui_lang.tip_text_align_center(centered),
                    None,
                    Rc::new(move |window, cx| on_align_text(node_id, next_align, window, cx)),
                ))
                .child(tilt_btn(node_id, rotation))
                .child(sep())
                .child(play_btn());
        }
        FloatingToolbarKind::SingleStyledCard {
            node_id,
            style,
            rotation,
        } => {
            bar = bar
                .child(build_swatches(node_id, &style))
                .child(sep())
                .child(tilt_btn(node_id, rotation))
                .child(sep())
                .child(play_btn());
        }
        FloatingToolbarKind::SingleImage {
            node_id,
            style,
            frame,
            rotation,
        } => {
            let on_pick = Rc::new(cb.on_pick_image);
            let on_frame = Rc::new(cb.on_set_image_frame);
            bar = bar
                .child(build_swatches(node_id, &style))
                .child(sep())
                .child(icon_btn(
                    "ftb-pick-image",
                    false,
                    icon_image(14.5, text_primary),
                    ui_lang.tip_pick_image(),
                    None,
                    Rc::new(move |window, cx| on_pick(node_id, window, cx)),
                ))
                .child(sep());
            let frame_specs: [(&str, ImageFrame, fn(f32, gpui::Hsla) -> AnyElement, &str); 3] = [
                (
                    "ftb-img-none",
                    ImageFrame::None,
                    icon_frame_none,
                    ui_lang.tip_img_frame_none(),
                ),
                (
                    "ftb-img-window",
                    ImageFrame::Window,
                    icon_frame_window,
                    ui_lang.tip_img_frame_window(),
                ),
                (
                    "ftb-img-polaroid",
                    ImageFrame::Polaroid,
                    icon_frame_polaroid,
                    ui_lang.tip_img_frame_polaroid(),
                ),
            ];
            for (id, target_frame, icon_fn, tip) in frame_specs {
                let active = frame == target_frame;
                let cb_fr = on_frame.clone();
                bar = bar.child(icon_btn(
                    id,
                    active,
                    icon_fn(14.5, if active { accent } else { text_secondary }),
                    tip,
                    None,
                    Rc::new(move |window, cx| cb_fr(node_id, target_frame, window, cx)),
                ));
            }
            bar = bar
                .child(sep())
                .child(tilt_btn(node_id, rotation))
                .child(sep())
                .child(play_btn());
        }
        FloatingToolbarKind::SingleVideo {
            node_id,
            style,
            frame,
            playback,
            speed,
            muted,
            has_asset,
            can_trim,
            is_trimmed,
            is_trimming,
            is_previewing,
        } => {
            let on_pick = Rc::new(cb.on_pick_video);
            let on_frame = Rc::new(cb.on_set_video_frame);
            let on_playback = Rc::new(cb.on_set_video_playback);
            let on_speed = Rc::new(cb.on_set_video_speed);
            let on_mute = Rc::new(cb.on_set_video_muted);
            let on_trim = Rc::new(cb.on_toggle_video_trim);
            let on_preview = Rc::new(cb.on_toggle_video_preview);

            // Hide color palette swatches in Seamless mode to keep the toolbar ultra-clean.
            if frame != VideoFrame::Seamless {
                bar = bar.child(build_swatches(node_id, &style)).child(sep());
            }

            let frame_active = frame != VideoFrame::Seamless;
            let frame_icon = match frame {
                VideoFrame::Seamless => {
                    icon_video_frame_seamless(14.5, text_secondary)
                }
                VideoFrame::Card => icon_frame_none(14.5, accent),
                VideoFrame::Window => icon_frame_window(14.5, accent),
            };
            let next_frame = frame.next_cycle();

            let is_loop = playback == VideoPlayback::Loop;
            let playback_icon = if is_loop {
                icon_video_loop(14.5, accent)
            } else {
                icon_video_hold(14.5, text_secondary)
            };
            let next_playback = playback.toggle();

            let sound_on = !muted;
            let mute_icon = if sound_on {
                icon_volume_on(14.5, accent)
            } else {
                icon_volume_off(14.5, text_secondary)
            };

            bar = bar
                .child(icon_btn(
                    "ftb-pick-video",
                    false,
                    icon_widget_video(14.5, text_primary),
                    ui_lang.tip_pick_video(),
                    None,
                    Rc::new(move |window, cx| on_pick(node_id, window, cx)),
                ))
                .child(sep())
                .child(icon_btn(
                    "ftb-video-frame",
                    frame_active,
                    frame_icon,
                    ui_lang.tip_video_frame(frame),
                    None,
                    Rc::new(move |window, cx| on_frame(node_id, next_frame, window, cx)),
                ))
                .child(icon_btn(
                    "ftb-video-playback",
                    is_loop,
                    playback_icon,
                    ui_lang.tip_video_playback(playback),
                    None,
                    Rc::new(move |window, cx| on_playback(node_id, next_playback, window, cx)),
                ))
                .child(icon_btn(
                    "ftb-video-mute",
                    sound_on,
                    mute_icon,
                    ui_lang.tip_video_mute(muted),
                    None,
                    Rc::new(move |window, cx| on_mute(node_id, !muted, window, cx)),
                ));

            if has_asset {
                let speed_active = !speed.is_default();
                let next_speed = speed.next_cycle();
                bar = bar.child(
                    div()
                        .id("ftb-video-speed")
                        .h(px(22.0))
                        .px(px(6.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .font_weight(if speed_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if speed_active { accent } else { text_secondary })
                        .cursor(CursorStyle::PointingHand)
                        .when(speed_active, |el| el.bg(active_bg))
                        .when(!speed_active, |el| el.hover(move |s| s.bg(hover_bg)))
                        .tooltip(hover_tooltip(ui_lang.tip_video_speed(speed), None, tip_ui))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_speed(node_id, next_speed, window, cx);
                        })
                        .child(speed.label()),
                );

                if can_trim {
                    let trim_active = is_trimming || is_trimmed;
                    let trim_color = if trim_active { accent } else { text_secondary };
                    bar = bar.child(icon_btn(
                        "ftb-video-trim",
                        trim_active,
                        icon_video_trim(14.5, trim_color),
                        ui_lang.tip_video_trim(is_trimming, is_trimmed),
                        None,
                        Rc::new(move |window, cx| on_trim(node_id, window, cx)),
                    ));
                }

                let preview_icon = if is_previewing {
                    icon_pause(13.5, accent)
                } else {
                    icon_play(13.0, text_primary)
                };
                bar = bar.child(sep()).child(icon_btn(
                    "ftb-video-preview",
                    is_previewing,
                    preview_icon,
                    ui_lang.tip_video_preview(is_previewing),
                    None,
                    Rc::new(move |window, cx| on_preview(node_id, window, cx)),
                ));
            }
        }
        FloatingToolbarKind::SingleCode {
            node_id,
            lang,
            line_numbers,
            rotation,
        } => {
            let on_lang = Rc::new(cb.on_set_code_lang);
            let on_ln = Rc::new(cb.on_toggle_line_numbers);
            for (id, short, target_lang) in [
                ("ftb-lang-py", "Py", CodeLang::Python),
                ("ftb-lang-ts", "TS", CodeLang::TypeScript),
                ("ftb-lang-js", "JS", CodeLang::JavaScript),
                ("ftb-lang-rs", "Rust", CodeLang::Rust),
                ("ftb-lang-sh", "Sh", CodeLang::Shell),
                ("ftb-lang-json", "JSON", CodeLang::Json),
            ] {
                let cb_l = on_lang.clone();
                bar = bar.child(pill_btn(
                    id,
                    short,
                    lang == target_lang,
                    None,
                    Rc::new(move |window, cx| cb_l(node_id, target_lang, window, cx)),
                ));
            }
            bar = bar
                .child(sep())
                .child(pill_btn(
                    "ftb-line-nums",
                    ui_lang.tb_line_numbers(),
                    line_numbers,
                    Some((ui_lang.tip_line_numbers(), None)),
                    Rc::new(move |window, cx| on_ln(node_id, !line_numbers, window, cx)),
                ))
                .child(tilt_btn(node_id, rotation))
                .child(sep())
                .child(play_btn());
        }
        FloatingToolbarKind::SingleFrame { free_id, style } => {
            let on_frame_style = Rc::new(cb.on_set_frame_style);
            let active_id = &template.frame_style(&style).id;
            let mut row = div().flex().flex_row().items_center().gap(px(3.0)).px(px(2.0));
            for (idx, frame_def) in template.frame_styles.iter().enumerate() {
                if idx == 1 {
                    row = row.child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator));
                }
                let is_active = frame_def.id == *active_id;
                let style_id = frame_def.id.clone();
                let cb_f = on_frame_style.clone();
                let inner_border = if ui.is_dark() {
                    gpui::white().opacity(0.24)
                } else {
                    gpui::black().opacity(0.18)
                };
                row = row.child(
                    div()
                        .id(("ftb-frame-swatch", idx))
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .when(is_active, |el| el.border_2().border_color(accent))
                        .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            cb_f(free_id, style_id.clone(), window, cx);
                        })
                        .child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded_full()
                                .bg(frame_def.swatch)
                                .border_1()
                                .border_color(inner_border),
                        ),
                );
            }
            bar = bar.child(row);
        }
        FloatingToolbarKind::Multi {
            count,
            node_count,
            is_locked,
            is_connected,
            is_same_step,
        } => {
            let on_align = Rc::new(cb.on_align);
            let on_dist = Rc::new(cb.on_distribute);
            let on_lock = Rc::new(cb.on_toggle_lock);
            let on_connect = Rc::new(cb.on_connect_chain);
            let on_merge = Rc::new(cb.on_merge_step);

            // 6 alignment icon buttons (left / center-h / right / top / center-v / bottom)
            let align_specs: [(&str, AlignAxis, fn(f32, gpui::Hsla) -> AnyElement, &str); 6] = [
                (
                    "ftb-align-left",
                    AlignAxis::Left,
                    icon_align_left,
                    ui_lang.tip_align_left(),
                ),
                (
                    "ftb-align-ch",
                    AlignAxis::CenterH,
                    icon_align_center_h,
                    ui_lang.tip_align_center_h(),
                ),
                (
                    "ftb-align-right",
                    AlignAxis::Right,
                    icon_align_right,
                    ui_lang.tip_align_right(),
                ),
                (
                    "ftb-align-top",
                    AlignAxis::Top,
                    icon_align_top,
                    ui_lang.tip_align_top(),
                ),
                (
                    "ftb-align-cv",
                    AlignAxis::CenterV,
                    icon_align_center_v,
                    ui_lang.tip_align_center_v(),
                ),
                (
                    "ftb-align-bottom",
                    AlignAxis::Bottom,
                    icon_align_bottom,
                    ui_lang.tip_align_bottom(),
                ),
            ];
            for (id, axis, icon_fn, tip) in align_specs {
                let cb_a = on_align.clone();
                bar = bar.child(icon_btn(
                    id,
                    false,
                    icon_fn(14.5, text_secondary),
                    tip,
                    None,
                    Rc::new(move |window, cx| cb_a(axis, window, cx)),
                ));
            }

            // Equal-spacing distribution icons when 3+ items are selected
            if count >= 3 {
                let cb_dh = on_dist.clone();
                let cb_dv = on_dist.clone();
                bar = bar
                    .child(sep())
                    .child(icon_btn(
                        "ftb-dist-h",
                        false,
                        icon_distribute_h(14.5, text_secondary),
                        ui_lang.tip_dist_h(),
                        None,
                        Rc::new(move |window, cx| cb_dh(DistributeAxis::Horizontal, window, cx)),
                    ))
                    .child(icon_btn(
                        "ftb-dist-v",
                        false,
                        icon_distribute_v(14.5, text_secondary),
                        ui_lang.tip_dist_v(),
                        None,
                        Rc::new(move |window, cx| cb_dv(DistributeAxis::Vertical, window, cx)),
                    ));
            }

            // Lock / Unlock group icon button (icon-only, highlighted when locked)
            let lock_icon = if is_locked {
                icon_lock(14.5, accent)
            } else {
                icon_unlock(14.5, text_secondary)
            };
            bar = bar.child(sep()).child(icon_btn(
                "ftb-lock-group",
                is_locked,
                lock_icon,
                ui_lang.tip_lock_group(is_locked),
                None,
                on_lock,
            ));

            if node_count >= 2 {
                bar = bar
                    .child(sep())
                    .child(pill_btn(
                        "ftb-connect",
                        ui_lang.tb_connect_l(),
                        is_connected,
                        Some((ui_lang.tip_connect_nodes(is_connected), Some("L"))),
                        on_connect,
                    ))
                    .child(pill_btn(
                        "ftb-merge",
                        ui_lang.tb_group_g(),
                        is_same_step,
                        Some((ui_lang.tip_merge_step(is_same_step), Some("G"))),
                        on_merge,
                    ));
            }
            if node_count >= 1 {
                bar = bar.child(sep()).child(play_btn());
            }
        }
        FloatingToolbarKind::Edge {
            edge_id,
            from_side,
            to_side,
            has_label,
        } => {
            let on_sides = Rc::new(cb.on_set_edge_sides);
            let on_edit_lbl = Rc::new(cb.on_edit_edge_label);
            let on_rev = Rc::new(cb.on_reverse_edge);

            let sides = [
                (ui_lang.side_auto(), Side::Auto),
                (ui_lang.side_top(), Side::Top),
                (ui_lang.side_right(), Side::Right),
                (ui_lang.side_bottom(), Side::Bottom),
                (ui_lang.side_left(), Side::Left),
            ];

            bar = bar.child(
                div()
                    .pl(px(6.0))
                    .pr(px(3.0))
                    .text_size(px(11.5))
                    .text_color(text_muted)
                    .child(ui_lang.tb_edge_from()),
            );
            for (idx, (label, side)) in sides.iter().copied().enumerate() {
                let cb_s = on_sides.clone();
                let is_active = from_side == side;
                bar = bar.child(
                    div()
                        .id(("ftb-from-side", idx))
                        .h(px(22.0))
                        .px(px(6.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .font_weight(if is_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_active { accent } else { text_secondary })
                        .cursor(CursorStyle::PointingHand)
                        .when(is_active, |el| el.bg(active_bg))
                        .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            cb_s(edge_id, side, to_side, window, cx);
                        })
                        .child(label),
                );
            }

            bar = bar.child(sep()).child(
                div()
                    .pl(px(3.0))
                    .pr(px(3.0))
                    .text_size(px(11.5))
                    .text_color(text_muted)
                    .child(ui_lang.tb_edge_to()),
            );
            for (idx, (label, side)) in sides.iter().copied().enumerate() {
                let cb_s = on_sides.clone();
                let is_active = to_side == side;
                bar = bar.child(
                    div()
                        .id(("ftb-to-side", idx))
                        .h(px(22.0))
                        .px(px(6.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .font_weight(if is_active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_active { accent } else { text_secondary })
                        .cursor(CursorStyle::PointingHand)
                        .when(is_active, |el| el.bg(active_bg))
                        .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            cb_s(edge_id, from_side, side, window, cx);
                        })
                        .child(label),
                );
            }

            bar = bar
                .child(sep())
                .child(pill_btn(
                    "ftb-edge-label",
                    if has_label {
                        ui_lang.tb_edit_label()
                    } else {
                        ui_lang.tb_add_label()
                    },
                    false,
                    None,
                    Rc::new(move |window, cx| on_edit_lbl(edge_id, window, cx)),
                ))
                .child(
                    div()
                        .id("ftb-edge-reverse")
                        .h(px(22.0))
                        .px(px(7.0))
                        .rounded(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip(hover_tooltip(ui_lang.tip_reverse_edge(), None, tip_ui))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_rev(edge_id, window, cx);
                        })
                        .child(icon_reverse(15.0, text_primary))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(text_primary)
                                .child(ui_lang.tb_reverse()),
                        ),
                );
        }
    }

    // Wide transparent centering container clamped inside `viewport` so the auto-sized pill
    // centers accurately on `center_x` without ever overflowing past narrow portrait edges.
    let container_w = viewport.w.min(640.0).max(240.0);
    let container_left = (center_x - container_w * 0.5).clamp(0.0, (viewport.w - container_w).max(0.0));
    div()
        .absolute()
        .top(px(top))
        .left(px(container_left))
        .w(px(container_w))
        .flex()
        .justify_center()
        .child(bar)
        .into_any_element()
}

/// Which trim range handle is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoTrimHandle {
    Start,
    End,
}

/// Action callbacks dispatched by the floating video trim pill.
pub struct VideoTrimBarCallbacks {
    pub on_start_drag: Box<dyn Fn(VideoTrimHandle, f32, &mut Window, &mut App)>,
    pub on_toggle_preview: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_reset: Box<dyn Fn(&mut Window, &mut App)>,
    pub on_done: Box<dyn Fn(&mut Window, &mut App)>,
}

/// Render a minimalist non-destructive video trim bar anchored directly below the selected video card.
#[allow(clippy::too_many_arguments)]
pub fn render_video_trim_bar(
    target_screen_rect: Rect,
    viewport: Size2,
    notes_open: bool,
    duration_ms: u32,
    start_ms: u32,
    end_ms: u32,
    playhead_ms: Option<u32>,
    is_previewing: bool,
    is_trimmed: bool,
    track_bounds: Rc<RefCell<(f32, f32)>>,
    ui: &UiTheme,
    ui_lang: Lang,
    cb: VideoTrimBarCallbacks,
) -> AnyElement {
    let accent = ui.accent;
    let hover_bg = ui.hover;
    let active_bg = ui.accent_soft_bg();
    let text_primary = ui.text;
    let text_secondary = ui.text_2;
    let tip_ui = *ui;

    let bar_h = 40.0_f32;
    let gap_below = 12.0_f32;
    let narrow_viewport = viewport.w < 600.0;
    let min_top = if narrow_viewport { 84.0_f32 } else { 60.0_f32 };
    let bottom_inset = if notes_open { 176.0_f32 } else { 14.0_f32 };
    let bottom_limit = (viewport.h - bar_h - bottom_inset).max(min_top);
    let top = if target_screen_rect.bottom() + gap_below <= bottom_limit {
        (target_screen_rect.bottom() + gap_below).max(min_top)
    } else {
        (target_screen_rect.y - bar_h - 54.0).clamp(min_top, bottom_limit)
    };

    let narrow = viewport.w < 460.0;
    let track_w = if narrow { 116.0_f32 } else { 176.0_f32 };
    let handle_w = 10.0_f32;
    let usable_w = (track_w - handle_w).max(20.0);

    let dur = duration_ms.max(1) as f32;
    let start_frac = (start_ms as f32 / dur).clamp(0.0, 1.0);
    let end_frac = (end_ms as f32 / dur).clamp(start_frac, 1.0);

    // Keep Start and End 10px handles visually separable even on very short tail-trimmed spans.
    let raw_start_x = start_frac * usable_w;
    let raw_end_x = end_frac * usable_w;
    let (start_x, end_x) = if raw_end_x - raw_start_x < handle_w {
        let clamped_start = raw_start_x.min((usable_w - handle_w).max(0.0));
        let clamped_end = (clamped_start + handle_w).min(usable_w);
        (clamped_start, clamped_end)
    } else {
        (raw_start_x, raw_end_x.min(usable_w))
    };
    let active_left = start_x + handle_w * 0.5;
    let active_w = (end_x - start_x).max(2.0);

    let on_start_drag = Rc::new(cb.on_start_drag);
    let on_drag_start = on_start_drag.clone();
    let on_drag_end = on_start_drag;
    let on_preview = Rc::new(cb.on_toggle_preview);
    let on_reset = Rc::new(cb.on_reset);
    let on_done = Rc::new(cb.on_done);

    let panel_shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.11),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    let track_bounds_capture = track_bounds;
    let mut track = div()
        .id("video-trim-track")
        .relative()
        .w(px(track_w))
        .h(px(24.0))
        .flex()
        .items_center()
        // Zero-cost bounds capture so handle drags map pointer X accurately to `[0, duration_ms]`.
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    *track_bounds_capture.borrow_mut() =
                        (f32::from(bounds.origin.x), f32::from(bounds.size.width));
                },
                |_bounds, _, _window, _cx| {},
            )
            .absolute()
            .inset_0(),
        )
        // Full-duration dimmed rail
        .child(
            div()
                .absolute()
                .left(px(handle_w * 0.5))
                .right(px(handle_w * 0.5))
                .top(px(10.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(ui.border),
        )
        // Active trimmed highlight span
        .child(
            div()
                .absolute()
                .left(px(active_left))
                .top(px(9.0))
                .w(px(active_w))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(accent.opacity(0.75)),
        );

    // Live playhead tick while previewing inside the trim bar
    if let Some(ph_ms) = playhead_ms {
        let ph_frac = (ph_ms as f32 / dur).clamp(start_frac, end_frac);
        let ph_x = handle_w * 0.5 + ph_frac * usable_w - 1.0;
        track = track.child(
            div()
                .absolute()
                .left(px(ph_x))
                .top(px(5.0))
                .w(px(2.0))
                .h(px(14.0))
                .rounded(px(1.0))
                .bg(text_primary),
        );
    }

    // Draggable Start handle
    track = track
        .child(
            div()
                .id("video-trim-handle-start")
                .absolute()
                .left(px(start_x))
                .top(px(3.0))
                .w(px(handle_w))
                .h(px(18.0))
                .rounded(px(4.0))
                .bg(accent)
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_drag_start(VideoTrimHandle::Start, f32::from(ev.position.x), window, cx);
                })
                .child(
                    div()
                        .w(px(2.0))
                        .h(px(8.0))
                        .rounded(px(1.0))
                        .bg(gpui::white().opacity(0.9)),
                ),
        )
        // Draggable End handle
        .child(
            div()
                .id("video-trim-handle-end")
                .absolute()
                .left(px(end_x))
                .top(px(3.0))
                .w(px(handle_w))
                .h(px(18.0))
                .rounded(px(4.0))
                .bg(accent)
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    on_drag_end(VideoTrimHandle::End, f32::from(ev.position.x), window, cx);
                })
                .child(
                    div()
                        .w(px(2.0))
                        .h(px(8.0))
                        .rounded(px(1.0))
                        .bg(gpui::white().opacity(0.9)),
                ),
        );

    let time_label = format!(
        "{}–{}",
        format_video_time_ms(start_ms),
        format_video_time_ms(end_ms)
    );

    let preview_icon = if is_previewing {
        icon_pause(13.0, accent)
    } else {
        icon_play(12.5, text_primary)
    };

    let mut bar = div()
        .id("video-trim-bar")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(bar_h))
        .px(px(8.0))
        .rounded(px(10.0))
        .bg(ui.panel.opacity(0.96))
        .border_1()
        .border_color(ui.border)
        .shadow(panel_shadows)
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Right, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("vtrim-preview")
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .when(is_previewing, |el| el.bg(active_bg))
                .when(!is_previewing, |el| el.hover(move |s| s.bg(hover_bg)))
                .tooltip(hover_tooltip(
                    ui_lang.tip_video_preview(is_previewing),
                    None,
                    tip_ui,
                ))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_preview(window, cx);
                })
                .child(preview_icon),
        )
        .child(track)
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if is_trimmed { accent } else { text_secondary })
                .whitespace_nowrap()
                .child(time_label),
        );

    if is_trimmed {
        bar = bar.child(
            div()
                .id("vtrim-reset")
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg))
                .tooltip(hover_tooltip(ui_lang.tip_video_trim_reset(), None, tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_reset(window, cx);
                })
                .child(icon_reset(13.0, text_secondary)),
        );
    }

    bar = bar.child(
        div()
            .id("vtrim-done")
            .w(px(22.0))
            .h(px(22.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .tooltip(hover_tooltip(ui_lang.tip_video_trim_done(), None, tip_ui))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_done(window, cx);
            })
            .child(icon_check(13.0, accent)),
    );

    let center_x = target_screen_rect.x + target_screen_rect.w * 0.5;
    let container_w = viewport.w.min(480.0).max(240.0);
    let container_left =
        (center_x - container_w * 0.5).clamp(0.0, (viewport.w - container_w).max(0.0));
    div()
        .absolute()
        .top(px(top))
        .left(px(container_left))
        .w(px(container_w))
        .flex()
        .justify_center()
        .child(bar)
        .into_any_element()
}
