//! Compact macOS-style floating playback control bar (HUD) and interactive top chapter progress bar.

use std::rc::Rc;

use gpui::{
    AnyElement, BoxShadow, CursorStyle, FontWeight, MouseButton, MouseDownEvent, Window, div,
    point, prelude::*, px, relative,
};

use crate::engine::{ChapterProgressMetrics, PlayerState, Size2};
use crate::i18n::Lang;
use crate::model::PlaybackProgressSnapshot;
use crate::theme::{Template, UiTheme};

use super::icons::{
    icon_chapter_progress, icon_chevron_left, icon_chevron_right, icon_overview, icon_pause,
    icon_pencil, icon_play, icon_presenter, icon_reset, icon_volume_off, icon_volume_on,
};
use super::tooltip::hover_tooltip;

/// Maximum step count that displays individual progress dots in the bottom HUD before collapsing
/// into a compact progress capsule (prevents overflow on long decks and narrow windows).
pub const HUD_DOTS_MAX_STEPS: usize = 24;

/// Viewport width (logical px) below which the bottom playback HUD uses its compact layout
/// (always showing a slim progress capsule, tighter buttons, and elevating the bottom-right zoom
/// readout safely above the HUD bar so all controls fit cleanly on narrow/portrait windows).
pub const HUD_COMPACT_VIEWPORT_W: f32 = 720.0;

/// Bottom offset (logical px) of the zoom readout on wide viewports (aligned with the HUD bar).
pub const HUD_ZOOM_BOTTOM_WIDE: f32 = 26.0;

/// Bottom offset (logical px) of the zoom readout on narrow/portrait viewports (safely elevated
/// above the centered HUD bar so it never collides or runs away under the user's pointer).
pub const HUD_ZOOM_BOTTOM_NARROW: f32 = 74.0;

/// Whether the bottom playback HUD should use its compact portrait-safe layout.
pub fn hud_uses_compact_layout(viewport_w: f32) -> bool {
    viewport_w < HUD_COMPACT_VIEWPORT_W
}

/// Whether the bottom playback HUD should render individual step dots instead of a progress capsule.
pub fn hud_shows_step_dots(total_steps: usize, viewport_w: f32) -> bool {
    total_steps <= HUD_DOTS_MAX_STEPS && !hud_uses_compact_layout(viewport_w)
}

/// Bottom offset (logical px) for the bottom-right zoom readout.
///
/// On narrow/portrait viewports (`viewport_w < HUD_COMPACT_VIEWPORT_W`), the readout sits at a
/// fixed elevated position above the centered HUD bar so it never collides with the HUD and never
/// unmounts or jumps away from the user's pointer.
pub fn hud_zoom_readout_bottom_px(viewport_w: f32) -> f32 {
    if hud_uses_compact_layout(viewport_w) {
        HUD_ZOOM_BOTTOM_NARROW
    } else {
        HUD_ZOOM_BOTTOM_WIDE
    }
}

/// Effective opacity for the bottom-right zoom readout given HUD opacity and whether free-camera
/// zoom/pan is active.
///
/// Always stays mounted & clickable while `free_camera` is active or while the HUD is visible.
pub fn hud_zoom_readout_opacity(hud_opacity: f32, free_camera: bool) -> f32 {
    let hud_op = hud_opacity.clamp(0.0, 1.0);
    if free_camera { 1.0 } else { hud_op }
}

/// Optional active-step video controls appended to the bottom playback HUD only when the
/// current step contains ≥1 video card (and playback is not in overview).
pub struct PlayHudVideoState {
    pub is_playing: bool,
    pub is_muted: bool,
    pub on_toggle_pause: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_replay: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_toggle_mute: Box<dyn Fn(&mut Window, &mut gpui::App)>,
}

/// Callbacks wired from [`super::CanvasView`] into the playback HUD controls.
pub struct HudCallbacks {
    pub on_prev: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_next: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_overview: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_toggle_progress: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_toggle_presenter: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_exit: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_reset_zoom: Box<dyn Fn(&mut Window, &mut gpui::App)>,
    pub on_hover: Rc<dyn Fn(bool, &mut Window, &mut gpui::App)>,
}

/// Callbacks wired from [`super::CanvasView`] into the top chapter progress bar segments.
pub struct ChapterProgressCallbacks {
    pub on_jump: Rc<dyn Fn(usize, &mut Window, &mut gpui::App)>,
    pub on_hover: Rc<dyn Fn(usize, bool, &mut Window, &mut gpui::App)>,
}

/// Render the sleek bottom-center playback bar and bottom-right clickable zoom readout.
#[allow(clippy::too_many_arguments)]
pub fn render_play_hud(
    player: &PlayerState,
    total_steps: usize,
    has_chapters: bool,
    progress_visible: bool,
    presenter_open: bool,
    video_controls: Option<PlayHudVideoState>,
    zoom_percent: i32,
    viewport_w: f32,
    opacity: f32,
    ui: &UiTheme,
    ui_lang: Lang,
    template: &Template,
    callbacks: HudCallbacks,
) -> AnyElement {
    let HudCallbacks {
        on_prev,
        on_next,
        on_overview,
        on_toggle_progress,
        on_toggle_presenter,
        on_exit,
        on_reset_zoom,
        on_hover,
    } = callbacks;
    let on_hover_zoom = on_hover.clone();

    let hud_op = opacity.clamp(0.0, 1.0);
    let zoom_op = hud_zoom_readout_opacity(hud_op, player.free_camera);
    let zoom_bottom = hud_zoom_readout_bottom_px(viewport_w);
    let compact = hud_uses_compact_layout(viewport_w);
    let can_prev = player.can_prev();
    let page_num = format!("{:02}", player.step + 1);
    let page_total = if compact {
        format!("/{:02}", total_steps)
    } else {
        format!(" / {:02}", total_steps)
    };

    let progress_indicator: AnyElement = if hud_shows_step_dots(total_steps, viewport_w) {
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
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .px(px(6.0))
            .children(dots)
            .into_any_element()
    } else {
        let frac = ((player.step + 1) as f32 / total_steps.max(1) as f32).clamp(0.0, 1.0);
        let capsule_w = if compact { 52.0 } else { 120.0 };
        let capsule_px = if compact { 4.0 } else { 6.0 };
        div()
            .px(px(capsule_px))
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(capsule_w))
                    .h(px(5.0))
                    .rounded_full()
                    .bg(ui.progress_todo)
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(frac))
                            .rounded_full()
                            .bg(ui.accent),
                    ),
            )
            .into_any_element()
    };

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
    let tip_ui = *ui;
    let btn_size = if compact { 28.0 } else { 32.0 };
    let btn_radius = if compact { 6.5 } else { 7.0 };
    let icon_size = if compact { 14.0 } else { 15.0 };
    let bar_gap = if compact { 1.0 } else { 2.0 };
    let bar_pad = if compact { 3.0 } else { 4.0 };
    let div_mx = if compact { 2.0 } else { 3.0 };
    let counter_px = if compact { 4.0 } else { 6.0 };
    let counter_font = if compact { 11.5 } else { 12.0 };

    let bar = div()
        .id("telluma-play-hud")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(bar_gap))
        .p(px(bar_pad))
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
                .tooltip(hover_tooltip(ui_lang.tip_hud_prev(), Some("←"), tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_prev(window, cx);
                })
                .child(icon_chevron_left(icon_size, ui.text)),
        )
        // Progress dots (<= 24 steps on wide viewports) or compact progress capsule
        .child(progress_indicator)
        // Compact page counter ("01 / 08" or "01/08" in compact mode)
        .child(
            div()
                .px(px(counter_px))
                .flex()
                .flex_row()
                .justify_center()
                .font_family(template.fonts.mono)
                .text_size(px(counter_font))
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
                .tooltip(hover_tooltip(ui_lang.tip_hud_next(), Some("→"), tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_next(window, cx);
                })
                .child(icon_chevron_right(icon_size, ui.text)),
        )
        // Divider
        .child(div().w(px(1.0)).h(px(16.0)).mx(px(div_mx)).bg(ui.separator))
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
                .tooltip(hover_tooltip(ui_lang.tip_hud_overview(), Some("F"), tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_overview(window, cx);
                })
                .child(icon_overview(
                    icon_size,
                    if player.overview { ui.accent } else { ui.text },
                )),
        )
        // Chapter progress bar toggle (only shown when the board has effective chapters)
        .when(has_chapters, |el| {
            el.child(
                div()
                    .id("hud-chapter-progress")
                    .w(px(btn_size))
                    .h(px(btn_size))
                    .rounded(px(btn_radius))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(progress_visible, |el| el.bg(pressed_bg))
                    .hover(move |s| s.bg(hover_bg))
                    .tooltip(hover_tooltip(ui_lang.tip_hud_chapters(), None, tip_ui))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        on_toggle_progress(window, cx);
                    })
                    .child(icon_chapter_progress(
                        icon_size,
                        if progress_visible { ui.accent } else { ui.text },
                    )),
            )
        })
        // Independent Presenter View toggle (`P`)
        .child(
            div()
                .id("hud-presenter")
                .w(px(btn_size))
                .h(px(btn_size))
                .rounded(px(btn_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .when(presenter_open, |el| el.bg(pressed_bg))
                .hover(move |s| s.bg(hover_bg))
                .tooltip(hover_tooltip(ui_lang.tip_hud_presenter(), Some("P"), tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_toggle_presenter(window, cx);
                })
                .child(icon_presenter(
                    icon_size,
                    if presenter_open { ui.accent } else { ui.text },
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
                .tooltip(hover_tooltip(ui_lang.tip_hud_exit(), Some("Esc"), tip_ui))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    on_exit(window, cx);
                })
                .child(icon_pencil(icon_size, ui.text)),
        )
        // Conditional active-step video controls (`Play/Pause (K) · Replay (R) · Mute/Unmute (M)`)
        .when_some(video_controls, |el, vc| {
            let PlayHudVideoState {
                is_playing,
                is_muted,
                on_toggle_pause,
                on_replay,
                on_toggle_mute,
            } = vc;
            el.child(div().w(px(1.0)).h(px(16.0)).mx(px(div_mx)).bg(ui.separator))
                .child(
                    div()
                        .id("hud-video-play-pause")
                        .w(px(btn_size))
                        .h(px(btn_size))
                        .rounded(px(btn_radius))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip(hover_tooltip(
                            ui_lang.tip_hud_video_play_pause(is_playing),
                            Some("K"),
                            tip_ui,
                        ))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_toggle_pause(window, cx);
                        })
                        .child(if is_playing {
                            icon_pause(icon_size, ui.text)
                        } else {
                            icon_play(icon_size, ui.text)
                        }),
                )
                .child(
                    div()
                        .id("hud-video-replay")
                        .w(px(btn_size))
                        .h(px(btn_size))
                        .rounded(px(btn_radius))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip(hover_tooltip(
                            ui_lang.tip_hud_video_replay(),
                            Some("R"),
                            tip_ui,
                        ))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_replay(window, cx);
                        })
                        .child(icon_reset(icon_size, ui.text)),
                )
                .child(
                    div()
                        .id("hud-video-mute")
                        .w(px(btn_size))
                        .h(px(btn_size))
                        .rounded(px(btn_radius))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .when(!is_muted, |b| b.bg(pressed_bg))
                        .hover(move |s| s.bg(hover_bg))
                        .tooltip(hover_tooltip(
                            ui_lang.tip_hud_video_mute(is_muted),
                            Some("M"),
                            tip_ui,
                        ))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            on_toggle_mute(window, cx);
                        })
                        .child(if is_muted {
                            icon_volume_off(icon_size, ui.text)
                        } else {
                            icon_volume_on(icon_size, ui.accent)
                        }),
                )
        });

    let zoom_readout = div()
        .id("hud-zoom")
        .absolute()
        .right(px(16.0))
        .bottom(px(zoom_bottom))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .font_family(template.fonts.mono)
        .text_size(px(11.0))
        .cursor(CursorStyle::PointingHand)
        .when(player.free_camera, |el| {
            el.bg(ui.panel.opacity(0.92))
                .border_1()
                .border_color(ui.border)
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.accent)
        })
        .when(!player.free_camera, |el| el.text_color(ui.text_2))
        .hover(move |s| s.bg(hover_bg))
        .tooltip(hover_tooltip(ui_lang.tip_hud_reset_zoom(), Some("0"), tip_ui))
        .on_hover(move |hovered, window, cx| on_hover_zoom(*hovered, window, cx))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_reset_zoom(window, cx);
        })
        .child(format!("{zoom_percent}%"));

    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(if compact { 112.0 } else { 90.0 }))
        // Bottom-center HUD bar (shown while HUD opacity > 0.005)
        .when(hud_op > 0.005, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(22.0))
                    .opacity(hud_op)
                    .flex()
                    .justify_center()
                    .child(bar),
            )
        })
        // Bottom-right clickable zoom percentage (elevated above HUD bar on narrow viewports)
        .when(zoom_op > 0.005, |el| {
            el.child(zoom_readout.opacity(zoom_op))
        })
        .into_any_element()
}

/// Render the restrained, template-styled top chapter progress bar during playback.
///
/// Strictly driven by `PlaybackProgressSnapshot` (only mounted when `board.show_progress == true`
/// and at least one non-empty chapter exists):
/// - Edge-to-edge ultra-thin segmented bar weighted by steps per chapter;
/// - Hovering any segment thickens its track and previews its chapter title; clicking jumps right there;
/// - Subtle indicator dot + active chapter title on the top-left, zero right-side numbers.
pub fn render_play_chapter_progress(
    snapshot: &PlaybackProgressSnapshot,
    animated_fills: &[f32],
    hovered_segment: Option<usize>,
    viewport: Size2,
    ui: &UiTheme,
    template: &Template,
    callbacks: ChapterProgressCallbacks,
) -> AnyElement {
    let pb = template.progress_bar;
    let m = ChapterProgressMetrics::for_viewport(viewport);
    let total_segs = snapshot.segments.len();

    let tip_shadow = vec![BoxShadow {
        color: gpui::black().opacity(if ui.mode.is_dark() { 0.36 } else { 0.10 }),
        offset: point(px(0.0), px(4.0)),
        blur_radius: px(12.0),
        spread_radius: px(0.0),
        inset: false,
    }];

    let mut tracks_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(m.track_gap));

    for (idx, seg) in snapshot.segments.iter().enumerate() {
        let is_hovered = hovered_segment == Some(idx);
        let fill = animated_fills
            .get(idx)
            .copied()
            .unwrap_or(seg.fill)
            .clamp(0.0, 1.0);
        let fill_color = if seg.is_active {
            pb.fill_active
        } else {
            pb.fill_done
        };
        let track_h = if seg.is_active || is_hovered {
            m.track_h_active
        } else {
            m.track_h
        };
        let start_step = seg.start_step;
        let on_jump = callbacks.on_jump.clone();
        let on_hover = callbacks.on_hover.clone();

        let track = div()
            .w_full()
            .h(px(track_h))
            .rounded_full()
            .bg(pb.track)
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(fill))
                    .rounded_full()
                    .bg(fill_color),
            );

        let mut seg_hit = div()
            .id(("play-cp-seg", idx))
            .relative()
            .py(px(m.seg_hit_py))
            .flex()
            .flex_row()
            .items_center()
            .cursor(CursorStyle::PointingHand)
            .on_hover(move |hovered, window, cx| on_hover(idx, *hovered, window, cx))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_jump(start_step, window, cx);
            })
            .child(track);

        if is_hovered && !seg.title.trim().is_empty() {
            let pill = div()
                .flex_shrink_0()
                .px(px((8.0 * m.scale).round()))
                .py(px((3.0 * m.scale).round()))
                .rounded(px(6.0))
                .bg(ui.panel.opacity(0.96))
                .border_1()
                .border_color(ui.border)
                .shadow(tip_shadow.clone())
                .font_family(template.fonts.sans)
                .text_size(px(m.tip_font_px))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ui.text)
                .whitespace_nowrap()
                .child(seg.title.clone());

            let tip_anchor = if idx == 0 {
                div().absolute().top(px(m.tip_top)).left_0().child(pill)
            } else if idx + 1 == total_segs && total_segs > 1 {
                div().absolute().top(px(m.tip_top)).right_0().child(pill)
            } else {
                div()
                    .absolute()
                    .top(px(m.tip_top))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(pill)
            };
            seg_hit = seg_hit.child(tip_anchor);
        }

        seg_hit.style().flex_grow = Some(seg.step_count.max(1) as f32);
        seg_hit.style().flex_shrink = Some(1.0);
        seg_hit.style().flex_basis = Some(px(0.0).into());
        tracks_row = tracks_row.child(seg_hit);
    }

    let mut bar = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .px(px(m.pad_x))
        .pt(px(m.pad_top))
        .flex()
        .flex_col()
        .child(tracks_row);

    if let Some(title) = &snapshot.active_title {
        bar = bar.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(m.label_gap))
                .child(
                    div()
                        .w(px(m.dot_px))
                        .h(px(m.dot_px))
                        .rounded_full()
                        .bg(pb.fill_active)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .font_family(template.fonts.sans)
                        .text_size(px(m.title_font_px))
                        .line_height(px((m.title_font_px * 1.35).round()))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(pb.text)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(title.clone()),
                ),
        );
    }

    bar.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_portrait_hud_switches_to_compact_capsule_and_elevates_zoom_readout() {
        // Wide desktop window (>= 720px): dots for <= 24 steps, capsule for > 24.
        assert!(!hud_uses_compact_layout(1280.0));
        assert!(!hud_uses_compact_layout(HUD_COMPACT_VIEWPORT_W));
        assert!(hud_shows_step_dots(8, 1280.0));
        assert!(hud_shows_step_dots(HUD_DOTS_MAX_STEPS, HUD_COMPACT_VIEWPORT_W));
        assert!(!hud_shows_step_dots(HUD_DOTS_MAX_STEPS + 1, 1280.0));

        // Narrow/portrait window (< 720px, including 640-719px): always compact capsule.
        assert!(hud_uses_compact_layout(522.0));
        assert!(hud_uses_compact_layout(640.0));
        assert!(hud_uses_compact_layout(680.0));
        assert!(hud_uses_compact_layout(719.0));
        assert!(!hud_shows_step_dots(6, 522.0));
        assert!(!hud_shows_step_dots(1, 719.0));

        // Zoom readout NEVER unmounts on hover/HUD reveal and elevates safely above the HUD bar.
        assert_eq!(hud_zoom_readout_bottom_px(522.0), HUD_ZOOM_BOTTOM_NARROW);
        assert_eq!(hud_zoom_readout_bottom_px(680.0), HUD_ZOOM_BOTTOM_NARROW);
        assert_eq!(hud_zoom_readout_bottom_px(719.0), HUD_ZOOM_BOTTOM_NARROW);
        assert!(hud_zoom_readout_bottom_px(522.0) > 64.0);
        assert_eq!(hud_zoom_readout_bottom_px(720.0), HUD_ZOOM_BOTTOM_WIDE);
        assert_eq!(hud_zoom_readout_bottom_px(1280.0), HUD_ZOOM_BOTTOM_WIDE);

        // Opacity stays 1.0 whenever free_camera is active (even while HUD is visible or hidden),
        // and follows HUD opacity otherwise.
        assert_eq!(hud_zoom_readout_opacity(1.0, false), 1.0);
        assert_eq!(hud_zoom_readout_opacity(1.0, true), 1.0);
        assert_eq!(hud_zoom_readout_opacity(0.6, false), 0.6);
        assert_eq!(hud_zoom_readout_opacity(0.2, true), 1.0);
        assert_eq!(hud_zoom_readout_opacity(0.0, true), 1.0);
        assert_eq!(hud_zoom_readout_opacity(0.0, false), 0.0);
    }
}
