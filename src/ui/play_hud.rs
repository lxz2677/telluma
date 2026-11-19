//! Compact macOS-style floating playback control bar (HUD).

use gpui::{
    AnyElement, BoxShadow, CursorStyle, FontWeight, MouseButton, MouseDownEvent, Window, div,
    point, prelude::*, px,
};

use crate::engine::PlayerState;
use crate::theme::{Template, UiTheme};

use super::icons::{icon_chevron_left, icon_chevron_right, icon_overview, icon_pencil};

/// Callbacks wired from [`super::CanvasView`] into the playback HUD controls.
pub struct HudCallbacks {
    pub on_prev: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_next: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_overview: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_exit: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_hover: Box<dyn Fn(bool, &mut Window, &mut gpui::App)>,
}

/// Render the sleek bottom-center playback bar and bottom-right zoom readout.
pub fn render_play_hud(
    player: &PlayerState,
    total_steps: usize,
    zoom_percent: i32,
    opacity: f32,
    ui: &UiTheme,
    template: &Template,
    callbacks: HudCallbacks,
) -> AnyElement {
    let HudCallbacks {
        on_prev,
        on_next,
        on_overview,
        on_exit,
        on_hover,
    } = callbacks;

    let can_prev = player.can_prev();
    let page_num = format!("{:02}", player.step + 1);
    let page_total = format!(" / {:02}", total_steps);

    let dots: Vec<AnyElement> = (0..total_steps)
        .map(|idx| {
            let (width, color) = if idx == player.step {
                (14.0, ui.accent)
            } else if idx < player.step {
                (5.0, ui.progress_done)
            } else {
                (5.0, ui.progress_todo)
            };
            div()
                .w(px(width))
                .h(px(5.0))
                .rounded_full()
                .bg(color)
                .into_any_element()
        })
        .collect();

    let hud_shadows = vec![
        BoxShadow {
            color: gpui::black().opacity(0.06),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: gpui::black().opacity(0.10),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(24.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ];

    let hover_bg = ui.hover;
    let pressed_bg = ui.pressed;
    let btn_size = 32.0;
    let btn_radius = 7.0;
    let icon_size = 15.0;

    let bar = div()
        .id("telluma-play-hud")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(4.0))
        .rounded(px(11.0))
        .bg(ui.panel.opacity(0.96))
        .border_1()
        .border_color(ui.border)
        .shadow(hud_shadows)
        .on_hover(move |hovered, window, cx| on_hover(*hovered, window, cx))
        .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
        })
        // Prev button
        .child(
            div()
                .id("hud-prev")
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(btn_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor(if can_prev {
                    CursorStyle::PointingHand
                } else {
                    CursorStyle::Arrow
                })
                .opacity(if can_prev { 1.0 } else { 0.3 })
                .when(can_prev, |el| el.hover(move |s| s.bg(hover_bg)))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_prev(window, cx);
                })
                .child(icon_chevron_left(icon_size, ui.text)),
        )
        // Progress dots
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(6.0))
                .children(dots),
        )
        // Compact page counter ("01 / 08")
        .child(
            div()
                .px(px(6.0))
                .flex()
                .flex_row()
                .justify_center()
                .font_family(template.fonts.mono)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .child(div().text_color(ui.text).child(page_num))
                .child(div().text_color(ui.text_3).child(page_total)),
        )
        // Next button
        .child(
            div()
                .id("hud-next")
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(btn_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_next(window, cx);
                })
                .child(icon_chevron_right(icon_size, ui.text)),
        )
        // Divider
        .child(div().w(px(1.0)).h(px(16.0)).mx(px(3.0)).bg(ui.separator))
        // Overview toggle icon button
        .child(
            div()
                .id("hud-overview")
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(btn_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .when(player.overview, |el| el.bg(pressed_bg))
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_overview(window, cx);
                })
                .child(icon_overview(
                    icon_size,
                    if player.overview { ui.accent } else { ui.text },
                )),
        )
        // Exit playback (pencil icon)
        .child(
            div()
                .id("hud-exit")
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(btn_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(hover_bg))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_exit(window, cx);
                })
                .child(icon_pencil(icon_size, ui.text)),
        );

    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(90.0))
        .opacity(opacity.clamp(0.0, 1.0))
        // Bottom-center HUD bar
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(22.0))
                .flex()
                .justify_center()
                .child(bar),
        )
        // Bottom-right zoom percentage synced with HUD visibility
        .child(
            div()
                .absolute()
                .right(px(20.0))
                .bottom(px(30.0))
                .font_family(template.fonts.mono)
                .text_size(px(11.0))
                .text_color(ui.text_2)
                .child(format!("{zoom_percent}%")),
        )
        .into_any_element()
}
