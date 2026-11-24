//! General and Playback settings tabs: language, appearance, startup, and cursor/16:9 preferences.

use super::*;

impl SettingsView {
    pub(super) fn render_playback_tab(
        &self,
        settings: &AppSettings,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let pb = settings.playback;

        let shortcuts = [
            (lang.play_sc_next_label(), lang.play_sc_next_keys()),
            (lang.play_sc_prev_label(), "←"),
            (lang.play_sc_overview_label(), "F"),
            (lang.play_sc_presenter_label(), "P"),
            (lang.play_sc_peek_label(), lang.play_sc_peek_keys()),
            (lang.play_sc_from_start_label(), "⌘⏎"),
            (lang.play_sc_from_sel_label(), "⌥⌘⏎"),
            (lang.play_sc_exit_label(), "Esc"),
        ];
        let mut sc_list = div().flex().flex_col().gap(px(8.0));
        for (label, key) in shortcuts {
            sc_list = sc_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.5)).text_color(ui.text_2).child(label))
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.border)
                            .text_size(px(11.5))
                            .text_color(ui.text)
                            .child(key),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                settings_card(ui)
                    .child(render_setting_toggle_row(
                        "play-hide-cursor",
                        lang.play_always_hide_cursor_title(),
                        lang.play_always_hide_cursor_desc(),
                        pb.always_hide_cursor,
                        ui,
                        accent,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.playback.always_hide_cursor = !cfg.playback.always_hide_cursor;
                            });
                        }),
                    ))
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(render_setting_toggle_row(
                        "play-auto-16-9",
                        lang.play_auto_16_9_title(),
                        lang.play_auto_16_9_desc(),
                        pb.auto_resize_16_9,
                        ui,
                        accent,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.playback.auto_resize_16_9 = !cfg.playback.auto_resize_16_9;
                            });
                        }),
                    ))
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(render_setting_toggle_row(
                        "play-auto-presenter",
                        lang.play_auto_presenter_title(),
                        lang.play_auto_presenter_desc(),
                        pb.auto_open_presenter_if_notes,
                        ui,
                        accent,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.playback.auto_open_presenter_if_notes =
                                    !cfg.playback.auto_open_presenter_if_notes;
                            });
                        }),
                    )),
            )
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text_3)
                            .child(lang.play_shortcuts_heading()),
                    )
                    .child(sc_list),
            )
    }

    pub(super) fn render_general_tab(
        &self,
        settings: &AppSettings,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;

        let lang_options = [
            (lang.lang_pref_system(), LanguagePreference::System),
            ("简体中文", LanguagePreference::Zh),
            ("English", LanguagePreference::En),
        ];
        let mut lang_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, pref)) in lang_options.into_iter().enumerate() {
            let active = settings.language == pref;
            lang_seg = lang_seg.child(
                div()
                    .id(("general-lang", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.language = pref;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        let appearance_options = [
            (lang.settings_appearance_system(), AppearancePreference::System),
            (lang.settings_appearance_light(), AppearancePreference::Light),
            (lang.settings_appearance_dark(), AppearancePreference::Dark),
        ];
        let mut appearance_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, pref)) in appearance_options.into_iter().enumerate() {
            let active = settings.appearance == pref;
            appearance_seg = appearance_seg.child(
                div()
                    .id(("general-appearance", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.appearance = pref;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text)
                                            .child(lang.settings_language_label()),
                                    )
                                    .child(lang_seg),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .child(lang.settings_language_desc()),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text)
                                            .child(lang.settings_appearance_label()),
                                    )
                                    .child(appearance_seg),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .child(lang.settings_appearance_note()),
                            ),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(render_setting_toggle_row(
                        "general-reopen-last",
                        lang.settings_reopen_title(),
                        lang.settings_reopen_desc(),
                        settings.reopen_last_board,
                        ui,
                        accent,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.reopen_last_board = !cfg.reopen_last_board;
                            });
                        }),
                    ))
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text)
                                            .child(lang.settings_template_title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(ui.window_bg)
                                            .text_size(px(12.5))
                                            .text_color(ui.text_2)
                                            .child(lang.template_beige()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .child(lang.settings_template_desc()),
                            ),
                    ),
            )
            .child(
                div()
                    .px(px(4.0))
                    .text_size(px(12.0))
                    .text_color(ui.text_3)
                    .child(lang.settings_accent_note()),
            )
    }

}
