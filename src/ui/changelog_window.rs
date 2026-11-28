//! Standalone singleton What's New / Changelog window (`560 × 620`).
//!
//! Shares the native macOS card styling of `SettingsView` and displays the compile-time embedded
//! bilingual `CHANGELOG.md`. Automatically opens once after an upgrade (when not launching
//! directly into a `.telluma` document), and can be reopened anytime from Help › What's New,
//! Settings › General › Software Updates, or the Welcome version pill.

use gpui::{
    App, Context, CursorStyle, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Subscription, Window, WindowControlArea, div, prelude::*, px,
};

use crate::engine::{
    ChangelogEntry, changelog_page_url, current_app_version_str, embedded_changelog_entries,
    is_entry_new_since,
};
use crate::i18n::Lang;
use crate::platform;
use crate::theme::UiTheme;

use super::app_state::{current_lang, current_ui_theme, global_settings, global_ui_theme};

/// Presentation mode for [`ChangelogView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangelogOpenMode {
    Manual,
    Upgraded { previous_version: Option<String> },
}

/// Standalone window presenting bilingual Telluma release notes.
pub struct ChangelogView {
    focus_handle: FocusHandle,
    ui_theme: UiTheme,
    last_lang: Lang,
    mode: ChangelogOpenMode,
    entries: Vec<ChangelogEntry>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
}

impl ChangelogView {
    pub fn new(mode: ChangelogOpenMode, cx: &mut Context<Self>) -> Self {
        let lang = current_lang(cx);
        let ui = current_ui_theme(cx);
        let entries = embedded_changelog_entries();

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            ui_theme: ui,
            last_lang: lang,
            mode,
            entries,
            _settings_sub: None,
            _theme_sub: None,
        };
        if let Some(store) = global_settings(cx) {
            let sub = cx.observe(&store, |_, _, cx| {
                cx.notify();
            });
            view._settings_sub = Some(sub);
        }
        if let Some(theme_store) = global_ui_theme(cx) {
            let sub = cx.observe(&theme_store, |this, store, cx| {
                this.ui_theme = store.read(cx).theme();
                cx.notify();
            });
            view._theme_sub = Some(sub);
        }
        view
    }

    pub fn window_title(&self, lang: Lang) -> String {
        match self.mode {
            ChangelogOpenMode::Upgraded { .. } => {
                lang.changelog_updated_title(current_app_version_str())
            }
            ChangelogOpenMode::Manual => lang.changelog_window_title().to_string(),
        }
    }

    pub fn set_mode(&mut self, mode: ChangelogOpenMode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        let lang = current_lang(cx);
        self.last_lang = lang;
        window.set_window_title(&self.window_title(lang));
        cx.notify();
    }
}

impl Focusable for ChangelogView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ChangelogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = current_lang(cx);
        if self.last_lang != lang {
            self.last_lang = lang;
            window.set_window_title(&self.window_title(lang));
        }

        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let current_ver = current_app_version_str();
        let (header_title, header_subtitle, prev_opt) = match &self.mode {
            ChangelogOpenMode::Upgraded { previous_version } => (
                lang.changelog_updated_title(current_ver),
                None,
                Some(previous_version.as_deref()),
            ),
            ChangelogOpenMode::Manual => (
                lang.changelog_window_title().to_string(),
                Some(format!("Telluma v{current_ver}")),
                None,
            ),
        };

        let mut cards = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.0));

        for entry in &self.entries {
            let is_upgraded_new = prev_opt
                .is_some_and(|prev| is_entry_new_since(&entry.version, prev, current_ver));
            let is_current = entry.version == current_ver;
            let emphasize = is_upgraded_new || is_current;

            let mut header_left = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ui.text)
                        .child(format!("v{}", entry.version)),
                );

            if is_upgraded_new {
                header_left = header_left.child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(ui.accent_soft_bg())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(accent)
                        .child(lang.changelog_badge_new()),
                );
            } else if is_current {
                header_left = header_left.child(
                    div()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ui.text_2)
                        .child(lang.changelog_badge_current()),
                );
            }

            let mut items_col = div().w_full().min_w_0().flex().flex_col().gap(px(7.0));
            for item in entry.items_for(lang) {
                items_col = items_col.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(9.0))
                        .child(
                            div()
                                .w(px(5.0))
                                .h(px(5.0))
                                .mt(px(7.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if emphasize { accent } else { ui.text_3 }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.5))
                                .line_height(px(19.0))
                                .text_color(if emphasize { ui.text } else { ui.text_2 })
                                .child(item.clone()),
                        ),
                );
            }

            let card = div()
                .w_full()
                .min_w_0()
                .p(px(16.0))
                .rounded(px(12.0))
                .bg(ui.panel)
                .border_1()
                .border_color(if is_upgraded_new {
                    accent.opacity(0.38)
                } else {
                    ui.border
                })
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(header_left)
                        .when(!entry.date.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .flex_shrink_0()
                                    .child(entry.date.clone()),
                            )
                        }),
                )
                .child(div().w_full().h(px(1.0)).bg(ui.separator))
                .child(items_col);

            cards = cards.child(card);
        }

        div()
            .id("telluma-changelog-root")
            .key_context("Changelog")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(ui.window_bg)
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, _| {
                if !ev.keystroke.modifiers.platform
                    && !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && matches!(ev.keystroke.key.as_str(), "escape" | "enter")
                {
                    window.remove_window();
                }
            }))
            // Header bar with drag area
            .child(
                div()
                    .w_full()
                    .bg(ui.panel)
                    .border_b_1()
                    .border_color(ui.separator)
                    .when(header_subtitle.is_some(), |el| el.pt(px(14.0)).pb(px(12.0)))
                    .when(header_subtitle.is_none(), |el| el.py(px(13.0)))
                    .px(px(24.0))
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(32.0))
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text)
                            .child(header_title),
                    )
                    .when_some(header_subtitle, |el, subtitle| {
                        el.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(ui.text_3)
                                .child(subtitle),
                        )
                    }),
            )
            // Scrollable list of release cards
            .child(
                div()
                    .id("changelog-body-scroll")
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .px(px(24.0))
                    .py(px(18.0))
                    .child(cards),
            )
            // Fixed footer bar
            .child(
                div()
                    .w_full()
                    .bg(ui.panel)
                    .border_t_1()
                    .border_color(ui.separator)
                    .px(px(24.0))
                    .py(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .id("changelog-web-link")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .hover(move |s| s.bg(hover_bg))
                            .cursor(CursorStyle::PointingHand)
                            .text_size(px(12.0))
                            .text_color(accent)
                            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                platform::open_url(changelog_page_url(lang));
                            })
                            .child(lang.changelog_web_link()),
                    )
                    .child(
                        div()
                            .id("changelog-done-btn")
                            .h(px(30.0))
                            .px(px(16.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(accent)
                            .hover(move |s| s.bg(accent.opacity(0.88)))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(gpui::white())
                            .cursor(CursorStyle::PointingHand)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.remove_window();
                            })
                            .child(lang.changelog_btn_done()),
                    ),
            )
    }
}
