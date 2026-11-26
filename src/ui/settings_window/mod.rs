//! macOS-style singleton Settings window (`720 × 640`, `⌘,` per `docs/app-shell.md`).
//!
//! Four tabs: 通用 (General) · 署名 (Signature) · 播放 (Playback) · Agent 接入 (Agent).
//! Reuses `TextField` (`borderless: false`) for signature name/handle inputs and persists every
//! change immediately to `settings.json` via [`SettingsStore`].

mod agent_tab;
mod general_playback;
mod signature_tab;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, BoxShadow, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable,
    FontWeight, MouseButton, MouseDownEvent, PathPromptOptions, RenderImage, Subscription, Task,
    Window, WindowControlArea, deferred, div, point, prelude::*, px,
};
use uuid::Uuid;

use crate::engine::{
    configured_download_page_url, current_app_version_str, import_signature_icon_for,
};
use crate::i18n::{Lang, LanguagePreference};
use crate::mcp;
use crate::model::{
    AppSettings, AppearancePreference, Corner, SignatureItem, SignatureLayout, SignaturePlatform,
    TextSize,
};
use crate::platform;
use crate::theme::UiTheme;

use super::app_state::{
    UpdateUiState, apply_staged_update_and_restart, current_lang, current_ui_theme,
    global_settings, global_ui_theme, global_updater, trigger_update_check,
    trigger_update_download,
};
use super::icons::{
    decode_icon_file, icon_chevron_down, icon_platform, icon_tab_agent, icon_tab_general,
    icon_tab_play, icon_tab_signature, icon_trash, icon_upload, render_icon_image,
};
use super::text_field::{EnterMode, TextField, TextFieldConfig, TextFieldEvent};

/// Active tab in the Telluma Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Signature,
    Playback,
    Agent,
}

impl SettingsTab {
    pub const fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::General => lang.settings_tab_general(),
            Self::Signature => lang.settings_tab_signature(),
            Self::Playback => lang.settings_tab_playback(),
            Self::Agent => lang.settings_tab_agent(),
        }
    }
}

struct SignatureRowFields {
    id: Uuid,
    name_field: Entity<TextField>,
    handle_field: Entity<TextField>,
    _subs: Vec<Subscription>,
}

/// Telluma Settings window root view (`720 × 640`).
pub struct SettingsView {
    focus_handle: FocusHandle,
    ui_theme: UiTheme,
    last_lang: Lang,
    tab: SettingsTab,
    sig_rows: Vec<SignatureRowFields>,
    /// Row currently showing the platform picker dropdown menu.
    open_platform_dropdown: Option<Uuid>,
    /// Decoded GPU textures for user-uploaded custom signature icons.
    custom_icons: HashMap<PathBuf, Arc<RenderImage>>,
    /// Brief inline error notice (e.g. unsupported icon format).
    sig_error: Option<String>,
    /// Selected target client on the `Agent 接入` tab.
    agent_client: mcp::AgentClient,
    /// Selected install scope (`Global` or `Project`) on the `Agent 接入` tab.
    agent_scope: mcp::AgentScope,
    /// Chosen project folder when `agent_scope == AgentScope::Project`.
    agent_project_dir: Option<PathBuf>,
    /// Active manual snippet format (`JSON` / `TOML` / `Command`).
    agent_snippet_fmt: mcp::SnippetFormat,
    /// Inline feedback banner for Agent MCP / Skill install & copy actions: `(is_ok, message)`.
    agent_notice: Option<(bool, String)>,
    /// Single-line input for the user's optional update access / license key.
    access_key_field: Entity<TextField>,
    _access_key_sub: Subscription,
    _icon_picker_task: Option<Task<()>>,
    _project_picker_task: Option<Task<()>>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
    _updater_sub: Option<Subscription>,
}

impl SettingsView {
    pub fn new(tab: SettingsTab, cx: &mut Context<Self>) -> Self {
        let lang = current_lang(cx);
        let ui = current_ui_theme(cx);
        let initial_access_key = global_settings(cx)
            .map(|s| s.read(cx).settings().updates.access_key.clone())
            .unwrap_or_default();
        let access_key_field = cx.new(|cx| {
            TextField::new(
                initial_access_key,
                TextFieldConfig {
                    placeholder: lang.update_access_key_placeholder().into(),
                    multiline: false,
                    enter_mode: EnterMode::EmitEvent,
                    tab_spaces: None,
                    font_family: ".SystemUIFont",
                    font_size_px: 12.5,
                    font_weight: FontWeight::NORMAL,
                    line_height_ratio: 1.35,
                    text_color: ui.text,
                    placeholder_color: ui.text_3,
                    accent_color: ui.accent,
                    borderless: false,
                    field_bg: ui.control_bg,
                    field_border: ui.border,
                    wrap_width_px: None,
                    markdown_theme: None,
                },
                cx,
            )
        });
        let access_key_sub = cx.subscribe(&access_key_field, |this, _field, ev, cx| match ev {
            TextFieldEvent::Changed(val) => {
                let cleaned = val.trim().to_string();
                this.mutate_settings(cx, move |cfg| {
                    cfg.updates.access_key = cleaned;
                });
            }
            TextFieldEvent::SubmitEnter | TextFieldEvent::CommitEdit => {
                trigger_update_check(false, cx);
            }
            TextFieldEvent::SubmitShiftEnter => {}
        });

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            ui_theme: ui,
            last_lang: lang,
            tab,
            sig_rows: Vec::new(),
            open_platform_dropdown: None,
            custom_icons: HashMap::new(),
            sig_error: None,
            agent_client: mcp::AgentClient::Antigravity,
            agent_scope: mcp::AgentScope::Global,
            agent_project_dir: None,
            agent_snippet_fmt: mcp::SnippetFormat::Json,
            agent_notice: None,
            access_key_field,
            _access_key_sub: access_key_sub,
            _icon_picker_task: None,
            _project_picker_task: None,
            _settings_sub: None,
            _theme_sub: None,
            _updater_sub: None,
        };
        if let Some(store) = global_settings(cx) {
            let sub = cx.observe(&store, |this, _, cx| {
                this.sync_signature_rows(cx);
                this.ensure_custom_icons_loaded(cx);
                cx.notify();
            });
            view._settings_sub = Some(sub);
        }
        if let Some(theme_store) = global_ui_theme(cx) {
            let sub = cx.observe(&theme_store, |this, store, cx| {
                let ui = store.read(cx).theme();
                this.ui_theme = ui;
                this.access_key_field.update(cx, |f, cx| {
                    f.update_colors(ui.text, ui.text_3, ui.accent, ui.control_bg, ui.border, cx);
                });
                for row in &this.sig_rows {
                    row.name_field.update(cx, |f, cx| {
                        f.update_colors(ui.text, ui.text_3, ui.accent, ui.control_bg, ui.border, cx);
                    });
                    row.handle_field.update(cx, |f, cx| {
                        f.update_colors(ui.text, ui.text_3, ui.accent, ui.control_bg, ui.border, cx);
                    });
                }
                cx.notify();
            });
            view._theme_sub = Some(sub);
        }
        if let Some(updater_store) = global_updater(cx) {
            let sub = cx.observe(&updater_store, |_, _, cx| {
                cx.notify();
            });
            view._updater_sub = Some(sub);
        }
        view.sync_signature_rows(cx);
        view.ensure_custom_icons_loaded(cx);
        view
    }

    pub fn set_tab(&mut self, tab: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.open_platform_dropdown = None;
        let lang = current_lang(cx);
        self.last_lang = lang;
        window.set_window_title(tab.title(lang));
        cx.notify();
    }

    fn current_settings(&self, cx: &App) -> AppSettings {
        global_settings(cx)
            .map(|s| s.read(cx).settings().clone())
            .unwrap_or_default()
    }

    fn mutate_settings(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut AppSettings)) {
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| s.update_and_save(cx, f));
        }
    }

}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = current_lang(cx);
        if self.last_lang != lang {
            self.last_lang = lang;
            self.agent_notice = None;
            self.access_key_field.update(cx, |f, cx| {
                f.set_placeholder(lang.update_access_key_placeholder(), cx);
            });
            window.set_window_title(self.tab.title(lang));
        }

        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let settings = self.current_settings(cx);

        let tabs = [
            (SettingsTab::General, lang.settings_tab_general()),
            (SettingsTab::Signature, lang.settings_tab_signature()),
            (SettingsTab::Playback, lang.settings_tab_playback()),
            (SettingsTab::Agent, lang.settings_tab_agent()),
        ];

        let mut tab_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(8.0));
        for (idx, (tab, label)) in tabs.into_iter().enumerate() {
            let active = self.tab == tab;
            let fg = if active { accent } else { ui.text_2 };
            let icon_el = match tab {
                SettingsTab::General => icon_tab_general(20.0, fg),
                SettingsTab::Signature => icon_tab_signature(20.0, fg),
                SettingsTab::Playback => icon_tab_play(20.0, fg),
                SettingsTab::Agent => icon_tab_agent(20.0, fg),
            };
            tab_bar = tab_bar.child(
                div()
                    .id(("settings-tab", idx))
                    .w(px(82.0))
                    .py(px(6.0))
                    .rounded(px(9.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.accent_soft_bg()))
                    .when(!active, |el| el.hover(move |s| s.bg(hover_bg)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.set_tab(tab, window, cx);
                        }),
                    )
                    .child(icon_el)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(if active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(fg)
                            .child(label),
                    ),
            );
        }

        let body = match self.tab {
            SettingsTab::General => self.render_general_tab(&settings, lang, cx),
            SettingsTab::Signature => self.render_signature_tab(&settings, lang, cx),
            SettingsTab::Playback => self.render_playback_tab(&settings, lang, cx),
            SettingsTab::Agent => self.render_agent_tab(lang, cx),
        };

        div()
            .id("telluma-settings-root")
            .key_context("Settings")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(ui.window_bg)
            .flex()
            .flex_col()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    if this.open_platform_dropdown.is_some() {
                        this.open_platform_dropdown = None;
                        cx.notify();
                    }
                }),
            )
            // Top macOS settings header bar
            .child(
                div()
                    .w_full()
                    .bg(ui.panel)
                    .border_b_1()
                    .border_color(ui.separator)
                    .pt(px(12.0))
                    .pb(px(10.0))
                    .relative()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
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
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text)
                            .child(self.tab.title(lang)),
                    )
                    .child(tab_bar),
            )
            // Scrollable settings body
            .child(
                div()
                    .id("settings-body-scroll")
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .px(px(28.0))
                    .py(px(20.0))
                    .child(body),
            )
    }
}

fn settings_card(ui: UiTheme) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(ui.panel)
        .border_1()
        .border_color(ui.border)
        .flex()
        .flex_col()
        .gap(px(12.0))
}

fn render_toggle_switch(
    id: impl Into<gpui::ElementId>,
    on: bool,
    accent: gpui::Hsla,
    off_bg: gpui::Hsla,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(36.0))
        .h(px(20.0))
        .rounded_full()
        .bg(if on { accent } else { off_bg })
        .p(px(2.0))
        .flex()
        .flex_row()
        .items_center()
        .when(on, |el| el.justify_end())
        .when(!on, |el| el.justify_start())
        .cursor(CursorStyle::PointingHand)
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, on_click)
        .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()))
}

fn render_setting_toggle_row(
    id: &'static str,
    title: &'static str,
    desc: &'static str,
    on: bool,
    ui: UiTheme,
    accent: gpui::Hsla,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(ui.text)
                        .child(title),
                )
                .child(
                    div()
                        .w_full()
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .text_color(ui.text_3)
                        .child(desc),
                ),
        )
        .child(render_toggle_switch(id, on, accent, ui.border, on_click))
}
