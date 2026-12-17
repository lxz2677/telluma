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

        let active_resize_mode = pb.auto_resize_mode;
        let auto_resize_options = [
            (lang.play_auto_resize_off(), AutoResizeMode::Off),
            (lang.play_auto_resize_16_9(), AutoResizeMode::Landscape16By9),
            (lang.play_auto_resize_9_16(), AutoResizeMode::Portrait9By16),
        ];
        let mut auto_resize_seg = div()
            .flex()
            .flex_row()
            .flex_shrink_0()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, mode)) in auto_resize_options.into_iter().enumerate() {
            let active = active_resize_mode == mode;
            auto_resize_seg = auto_resize_seg.child(
                div()
                    .id(("play-auto-resize", idx))
                    .h(px(26.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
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
                                cfg.playback.auto_resize_mode = mode;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        div()
            .w_full()
            .min_w_0()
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
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ui.text)
                                            .child(lang.play_auto_resize_title()),
                                    )
                                    .child(auto_resize_seg),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .line_height(px(16.5))
                                    .text_color(ui.text_3)
                                    .child(lang.play_auto_resize_desc()),
                            ),
                    )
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
            .w_full()
            .min_w_0()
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
            .child(self.render_updates_card(settings, lang, cx))
            .child(self.render_support_card(lang, cx))
            .child(
                div()
                    .px(px(4.0))
                    .text_size(px(12.0))
                    .text_color(ui.text_3)
                    .child(lang.settings_accent_note()),
            )
    }

    fn render_updates_card(
        &self,
        settings: &AppSettings,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let version_badge = format!("v{}", current_app_version_str());
        let update_state = global_updater(cx)
            .map(|u| u.read(cx).state().clone())
            .unwrap_or(UpdateUiState::Idle);

        let action_btn = |id: &'static str, label: String, primary: bool, disabled: bool| {
            div()
                .id(id)
                .h(px(30.0))
                .px(px(12.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .when(disabled, |el| {
                    el.bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_color(ui.disabled_text)
                })
                .when(!disabled && primary, |el| {
                    el.bg(accent)
                        .hover(move |s| s.bg(accent.opacity(0.88)))
                        .text_color(gpui::white())
                        .cursor(CursorStyle::PointingHand)
                })
                .when(!disabled && !primary, |el| {
                    el.bg(ui.control_bg)
                        .border_1()
                        .border_color(ui.border)
                        .hover(move |s| s.bg(hover_bg))
                        .text_color(ui.text)
                        .cursor(CursorStyle::PointingHand)
                })
                .child(label)
        };

        let status_block = match update_state {
            UpdateUiState::Idle => div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(ui.text_3)
                        .child(format!("Telluma {version_badge}")),
                )
                .child(
                    action_btn("update-check-btn", lang.update_btn_check().into(), false, false)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            trigger_update_check(false, cx);
                        }),
                ),
            UpdateUiState::Checking => div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(ui.text_2)
                        .child(lang.update_btn_checking()),
                )
                .child(action_btn(
                    "update-checking-btn",
                    lang.update_btn_checking().into(),
                    false,
                    true,
                )),
            UpdateUiState::UpToDate { latest_version } => div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(ui.success)
                        .child(lang.update_status_up_to_date(&latest_version)),
                )
                .child(
                    action_btn("update-recheck-btn", lang.update_btn_check().into(), false, false)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            trigger_update_check(false, cx);
                        }),
                ),
            UpdateUiState::Available(ref avail) => {
                let ver = avail.version.to_string();
                let notes = avail.notes_for(lang).to_string();
                let size_mb = (avail.artifact.size as f64) / 1_048_576.0;
                div()
                    .p(px(12.0))
                    .rounded(px(9.0))
                    .bg(ui.accent_soft_bg())
                    .border_1()
                    .border_color(accent.opacity(0.25))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ui.text)
                                    .child(lang.update_status_available(&ver)),
                            )
                            .child(
                                action_btn(
                                    "update-download-btn",
                                    lang.update_btn_download(size_mb),
                                    true,
                                    false,
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    trigger_update_download(cx);
                                }),
                            ),
                    )
                    .when(!notes.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(ui.text_2)
                                .child(notes),
                        )
                    })
            }
            UpdateUiState::Downloading {
                ref update,
                downloaded_bytes,
                total_bytes,
            } => {
                let ver = update.version.to_string();
                let ratio = (downloaded_bytes as f32 / total_bytes.max(1) as f32).clamp(0.0, 1.0);
                let pct = (ratio * 100.0).round() as u32;
                let done_mb = (downloaded_bytes as f64) / 1_048_576.0;
                let total_mb = (total_bytes as f64) / 1_048_576.0;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(ui.text_2)
                            .child(lang.update_status_downloading(&ver, pct, done_mb, total_mb)),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded_full()
                            .bg(ui.border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(ratio))
                                    .rounded_full()
                                    .bg(accent),
                            ),
                    )
            }
            UpdateUiState::ReadyToInstall(ref staged) => {
                let ver = staged.version.to_string();
                let notes = match lang {
                    Lang::Zh if !staged.notes_zh.trim().is_empty() => staged.notes_zh.trim().to_string(),
                    Lang::En if !staged.notes_en.trim().is_empty() => staged.notes_en.trim().to_string(),
                    _ => {
                        if !staged.notes_zh.trim().is_empty() {
                            staged.notes_zh.trim().to_string()
                        } else {
                            staged.notes_en.trim().to_string()
                        }
                    }
                };
                div()
                    .p(px(12.0))
                    .rounded(px(9.0))
                    .bg(ui.accent_soft_bg())
                    .border_1()
                    .border_color(accent.opacity(0.28))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ui.success)
                                    .child(lang.update_status_ready(&ver)),
                            )
                            .child(
                                action_btn(
                                    "update-restart-btn",
                                    lang.update_btn_restart().into(),
                                    true,
                                    false,
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    apply_staged_update_and_restart(cx);
                                }),
                            ),
                    )
                    .when(!notes.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(ui.text_2)
                                .child(notes),
                        )
                    })
            }
            UpdateUiState::Installing { .. } => div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(ui.text_2)
                        .child(lang.update_btn_installing()),
                ),
            UpdateUiState::Error(msg) => div()
                .p(px(10.0))
                .rounded(px(9.0))
                .bg(ui.danger_bg)
                .border_1()
                .border_color(ui.danger_border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(ui.danger)
                        .child(msg),
                )
                .child(
                    action_btn("update-retry-btn", lang.update_btn_retry().into(), false, false)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            trigger_update_check(false, cx);
                        }),
                ),
        };

        settings_card(ui)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ui.text)
                                    .child(lang.update_section_title()),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(ui.window_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .text_size(px(11.0))
                                    .text_color(ui.text_2)
                                    .child(version_badge),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("update-changelog-link")
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .hover(move |s| s.bg(hover_bg))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(12.0))
                                    .text_color(accent)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        open_changelog_window(ChangelogOpenMode::Manual, cx);
                                    })
                                    .child(lang.update_btn_changelog()),
                            )
                            .child(
                                div()
                                    .id("update-portal-link")
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .hover(move |s| s.bg(hover_bg))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(12.0))
                                    .text_color(accent)
                                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                                        platform::open_url(&configured_download_page_url());
                                    })
                                    .child(lang.update_btn_portal()),
                            ),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(ui.separator))
            .child(render_setting_toggle_row(
                "general-auto-check-updates",
                lang.update_auto_check_title(),
                lang.update_auto_check_desc(),
                settings.updates.auto_check,
                ui,
                accent,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.mutate_settings(cx, |cfg| {
                        cfg.updates.auto_check = !cfg.updates.auto_check;
                    });
                }),
            ))
            .child(div().w_full().h(px(1.0)).bg(ui.separator))
            .child(status_block)
    }

    fn render_support_card(&self, lang: Lang, cx: &mut Context<Self>) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let copied = self.support_email_copied;
        let email_hover_bg = accent.opacity(if ui.is_dark() { 0.30 } else { 0.18 });

        settings_card(ui)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text)
                            .child(lang.support_section_title()),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(px(12.0))
                            .line_height(px(17.5))
                            .text_color(ui.text_3)
                            .child(lang.support_section_desc()),
                    ),
            )
            .child(div().w_full().h(px(1.0)).bg(ui.separator))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_size(px(12.0))
                            .text_color(ui.text_2)
                            .child(DEFAULT_SUPPORT_EMAIL),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id("support-copy-email-btn")
                                    .h(px(28.0))
                                    .px(px(11.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .bg(ui.control_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .hover(move |s| s.bg(hover_bg))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if copied { ui.success } else { ui.text })
                                    .cursor(CursorStyle::PointingHand)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                DEFAULT_SUPPORT_EMAIL.to_string(),
                                            ));
                                            this.support_email_copied = true;
                                            cx.notify();
                                        }),
                                    )
                                    .child(if copied {
                                        lang.support_btn_copied()
                                    } else {
                                        lang.support_btn_copy()
                                    }),
                            )
                            .child(
                                div()
                                    .id("support-open-email-btn")
                                    .h(px(28.0))
                                    .px(px(11.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .bg(ui.accent_soft_bg())
                                    .border_1()
                                    .border_color(accent.opacity(0.28))
                                    .hover(move |s| s.bg(email_hover_bg))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(accent)
                                    .cursor(CursorStyle::PointingHand)
                                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                                        platform::open_url(&support_mailto_url());
                                    })
                                    .child(lang.support_btn_email()),
                            ),
                    ),
            )
    }

}
