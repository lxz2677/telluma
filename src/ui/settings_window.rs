//! macOS-style singleton Settings window (`720 × 640`, `⌘,` per `docs/app-shell.md`).
//!
//! Four tabs: 通用 (General) · 署名 (Signature) · 播放 (Playback) · Agent 接入 (Agent).
//! Reuses `TextField` (`borderless: false`) for signature name/handle inputs and persists every
//! change immediately to `settings.json` via [`SettingsStore`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, BoxShadow, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable,
    FontWeight, MouseButton, MouseDownEvent, PathPromptOptions, RenderImage, Subscription, Task,
    Window, WindowControlArea, deferred, div, point, prelude::*, px,
};
use uuid::Uuid;

use crate::engine::import_signature_icon_for;
use crate::i18n::{Lang, LanguagePreference};
use crate::mcp;
use crate::model::{
    AppSettings, AppearancePreference, Corner, SignatureItem, SignatureLayout, SignaturePlatform,
    TextSize,
};
use crate::theme::UiTheme;

use super::app_state::{current_lang, current_ui_theme, global_settings, global_ui_theme};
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
    _icon_picker_task: Option<Task<()>>,
    _project_picker_task: Option<Task<()>>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
}

impl SettingsView {
    pub fn new(tab: SettingsTab, cx: &mut Context<Self>) -> Self {
        let lang = current_lang(cx);
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            ui_theme: current_ui_theme(cx),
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
            _icon_picker_task: None,
            _project_picker_task: None,
            _settings_sub: None,
            _theme_sub: None,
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

    /// Decode any custom signature icon files referenced by settings into cached GPU textures.
    fn ensure_custom_icons_loaded(&mut self, cx: &mut Context<Self>) {
        let items = self.current_settings(cx).signature.items;
        let svg_renderer = cx.svg_renderer();
        for item in &items {
            let Some(path) = &item.custom_icon else {
                continue;
            };
            if self.custom_icons.contains_key(path) {
                continue;
            }
            if let Some(img) = decode_icon_file(path, svg_renderer.clone()) {
                self.custom_icons.insert(path.clone(), img);
            }
        }
    }

    /// Open the native file picker to upload a custom signature logo for item `id`.
    fn pick_custom_icon(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        self.open_platform_dropdown = None;
        self.sig_error = None;
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_pick_signature_icon().into()),
        });
        self._icon_picker_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(source) = paths.into_iter().next() else {
                return;
            };
            let result = import_signature_icon_for(&source, lang);
            let _ = this.update(cx, |view, cx| match result {
                Ok(managed_path) => {
                    view.sig_error = None;
                    view.mutate_settings(cx, |cfg| {
                        if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                            it.platform = SignaturePlatform::Custom;
                            it.custom_icon = Some(managed_path);
                        }
                    });
                    view.ensure_custom_icons_loaded(cx);
                    cx.notify();
                }
                Err(err) => {
                    view.sig_error = Some(err);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Keep `TextField` entities aligned 1-to-1 with `AppSettings::signature.items`.
    fn sync_signature_rows(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let items = self.current_settings(cx).signature.items;
        let existing_ids: Vec<Uuid> = self.sig_rows.iter().map(|r| r.id).collect();
        let target_ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
        if existing_ids == target_ids {
            for row in &self.sig_rows {
                row.name_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_name_placeholder(), cx));
                row.handle_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_handle_placeholder(), cx));
            }
            return;
        }

        let ui = self.ui_theme;
        let mut old: std::collections::HashMap<Uuid, SignatureRowFields> =
            self.sig_rows.drain(..).map(|r| (r.id, r)).collect();

        for item in items {
            if let Some(row) = old.remove(&item.id) {
                row.name_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_name_placeholder(), cx));
                row.handle_field
                    .update(cx, |f, cx| f.set_placeholder(lang.sig_handle_placeholder(), cx));
                self.sig_rows.push(row);
            } else {
                let id = item.id;
                let make_cfg = |placeholder: &'static str| TextFieldConfig {
                    placeholder: placeholder.into(),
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
                };
                let name_field = cx.new(|cx| {
                    TextField::new(item.name, make_cfg(lang.sig_name_placeholder()), cx)
                });
                let handle_field = cx.new(|cx| {
                    TextField::new(item.handle, make_cfg(lang.sig_handle_placeholder()), cx)
                });

                let sub_name = cx.subscribe(&name_field, move |this, _field, ev, cx| {
                    if let TextFieldEvent::Changed(val) = ev {
                        let val = val.clone();
                        this.mutate_settings(cx, move |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.name = val;
                            }
                        });
                    }
                });
                let sub_handle = cx.subscribe(&handle_field, move |this, _field, ev, cx| {
                    if let TextFieldEvent::Changed(val) = ev {
                        let val = val.clone();
                        this.mutate_settings(cx, move |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.handle = val;
                            }
                        });
                    }
                });

                self.sig_rows.push(SignatureRowFields {
                    id,
                    name_field,
                    handle_field,
                    _subs: vec![sub_name, sub_handle],
                });
            }
        }
    }

    fn render_signature_tab(
        &self,
        settings: &AppSettings,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let sig = &settings.signature;

        // 1. Signature items card
        let mut items_list = div().flex().flex_col().gap(px(8.0));
        if sig.items.is_empty() {
            items_list = items_list.child(
                div()
                    .py(px(14.0))
                    .text_size(px(12.5))
                    .text_color(ui.text_3)
                    .child(lang.sig_empty_hint()),
            );
        } else {
            let total = sig.items.len();
            for (idx, item) in sig.items.iter().enumerate() {
                let id = item.id;
                let enabled = item.enabled;
                let row_fields = self.sig_rows.iter().find(|r| r.id == id);

                let move_up = div()
                    .id(("sig-up", idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(if idx > 0 { ui.text_2 } else { ui.text_3.opacity(0.35) })
                    .when(idx > 0, |el| {
                        el.cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.mutate_settings(cx, |cfg| {
                                        if idx > 0 && idx < cfg.signature.items.len() {
                                            cfg.signature.items.swap(idx, idx - 1);
                                        }
                                    });
                                    this.sync_signature_rows(cx);
                                }),
                            )
                    })
                    .child("↑");

                let move_down = div()
                    .id(("sig-down", idx))
                    .w(px(22.0))
                    .h(px(22.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(if idx + 1 < total {
                        ui.text_2
                    } else {
                        ui.text_3.opacity(0.35)
                    })
                    .when(idx + 1 < total, |el| {
                        el.cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.mutate_settings(cx, |cfg| {
                                        if idx + 1 < cfg.signature.items.len() {
                                            cfg.signature.items.swap(idx, idx + 1);
                                        }
                                    });
                                    this.sync_signature_rows(cx);
                                }),
                            )
                    })
                    .child("↓");

                let custom_img = item
                    .custom_icon
                    .as_ref()
                    .and_then(|p| self.custom_icons.get(p))
                    .cloned();

                // Clickable icon preview badge (clicking directly opens the custom icon picker).
                let icon_badge = div()
                    .id(("sig-icon-badge", idx))
                    .w(px(30.0))
                    .h(px(26.0))
                    .rounded(px(6.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(
                        item.platform == SignaturePlatform::Custom && custom_img.is_some(),
                        |el| {
                            let img = custom_img.clone().unwrap();
                            el.bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .overflow_hidden()
                                .child(render_icon_image(img, 20.0))
                        },
                    )
                    .when(
                        item.platform == SignaturePlatform::Custom && custom_img.is_none(),
                        |el| {
                            el.bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .hover(move |s| s.bg(hover_bg))
                                .child(icon_upload(14.0, ui.text_2))
                        },
                    )
                    .when(item.platform == SignaturePlatform::TextOnly, |el| {
                        el.bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.separator)
                            .text_size(px(11.0))
                            .text_color(ui.text_3)
                            .hover(move |s| s.bg(hover_bg))
                            .child("—")
                    })
                    .when(
                        !matches!(
                            item.platform,
                            SignaturePlatform::Custom | SignaturePlatform::TextOnly
                        ),
                        |el| {
                            el.hover(move |s| s.bg(hover_bg))
                                .child(icon_platform(item.platform, 20.0))
                        },
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.pick_custom_icon(id, cx);
                        }),
                    );

                let dropdown_open = self.open_platform_dropdown == Some(id);
                let dropdown_trigger = div()
                    .id(("sig-platform", idx))
                    .w(px(108.0))
                    .h(px(28.0))
                    .px(px(9.0))
                    .rounded(px(7.0))
                    .bg(ui.control_bg)
                    .border_1()
                    .border_color(if dropdown_open { accent } else { ui.border })
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_platform_dropdown =
                                if this.open_platform_dropdown == Some(id) {
                                    None
                                } else {
                                    Some(id)
                                };
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(item.platform.label_for(lang)),
                    )
                    .child(icon_chevron_down(12.0, ui.text_3));

                let mut platform_cell = div().relative().flex_shrink_0().child(dropdown_trigger);
                if dropdown_open {
                    let menu_shadow = vec![BoxShadow {
                        color: gpui::black().opacity(0.14),
                        offset: point(px(0.0), px(8.0)),
                        blur_radius: px(24.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }];
                    let mut menu = div()
                        .id(("sig-platform-menu", idx))
                        .absolute()
                        .top(px(32.0))
                        .left_0()
                        .w(px(148.0))
                        .py(px(4.0))
                        .rounded(px(9.0))
                        .bg(ui.panel)
                        .border_1()
                        .border_color(ui.border)
                        .shadow(menu_shadow)
                        .flex()
                        .flex_col()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        });

                    for (p_idx, platform) in SignaturePlatform::ALL.into_iter().enumerate() {
                        let is_selected = item.platform == platform;
                        menu = menu.child(
                            div()
                                .id(("sig-plat-opt", idx * 16 + p_idx))
                                .mx(px(4.0))
                                .px(px(8.0))
                                .h(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .text_size(px(12.5))
                                .text_color(if is_selected { accent } else { ui.text })
                                .font_weight(if is_selected {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.open_platform_dropdown = None;
                                        this.mutate_settings(cx, |cfg| {
                                            if let Some(it) =
                                                cfg.signature.items.iter_mut().find(|i| i.id == id)
                                            {
                                                it.platform = platform;
                                            }
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .w(px(20.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(
                                                    platform != SignaturePlatform::TextOnly,
                                                    |el| el.child(icon_platform(platform, 14.0)),
                                                )
                                                .when(
                                                    platform == SignaturePlatform::TextOnly,
                                                    |el| {
                                                        el.text_size(px(11.0))
                                                            .text_color(ui.text_3)
                                                            .child("—")
                                                    },
                                                ),
                                        )
                                        .child(platform.label_for(lang)),
                                )
                                .when(is_selected, |el| el.child("✓")),
                        );
                    }

                    let is_custom = item.platform == SignaturePlatform::Custom;
                    menu = menu
                        .child(div().my(px(4.0)).w_full().h(px(1.0)).bg(ui.separator))
                        .child(
                            div()
                                .id(("sig-plat-upload", idx))
                                .mx(px(4.0))
                                .px(px(8.0))
                                .h(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .text_size(px(12.5))
                                .text_color(accent)
                                .font_weight(FontWeight::MEDIUM)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.pick_custom_icon(id, cx);
                                    }),
                                )
                                .child(if is_custom && item.custom_icon.is_some() {
                                    lang.sig_replace_icon()
                                } else {
                                    lang.sig_upload_icon()
                                })
                                .when(is_custom, |el| el.child("✓")),
                        );

                    platform_cell = platform_cell.child(deferred(menu).with_priority(10));
                }

                let toggle_btn = render_toggle_switch(
                    ("sig-toggle", idx),
                    enabled,
                    accent,
                    ui.border,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.mutate_settings(cx, |cfg| {
                            if let Some(it) = cfg.signature.items.iter_mut().find(|i| i.id == id) {
                                it.enabled = !it.enabled;
                            }
                        });
                    }),
                );

                let delete_btn = div()
                    .id(("sig-del", idx))
                    .w(px(26.0))
                    .h(px(26.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(ui.danger.opacity(0.14)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            if this.open_platform_dropdown == Some(id) {
                                this.open_platform_dropdown = None;
                            }
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.items.retain(|i| i.id != id);
                            });
                            this.sync_signature_rows(cx);
                        }),
                    )
                    .child(icon_trash(14.0, ui.danger));

                let mut row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .opacity(if enabled { 1.0 } else { 0.45 })
                    .child(div().flex().flex_row().gap(px(2.0)).child(move_up).child(move_down))
                    .child(icon_badge)
                    .child(platform_cell);

                if let Some(rf) = row_fields {
                    row = row
                        .child(div().flex_1().min_w_0().child(rf.name_field.clone()))
                        .child(div().w(px(136.0)).flex_shrink_0().child(rf.handle_field.clone()));
                }

                row = row.child(toggle_btn).child(delete_btn);
                items_list = items_list.child(row);
            }
        }

        let add_btn = div()
            .id("sig-add-item")
            .mt(px(6.0))
            .h(px(30.0))
            .px(px(12.0))
            .rounded(px(7.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.mutate_settings(cx, |cfg| {
                        cfg.signature.items.push(SignatureItem::new_default());
                    });
                    this.sync_signature_rows(cx);
                }),
            )
            .child(lang.sig_add_item());

        // 2. Default position & size controls
        let corners = [
            (lang.corner_bottom_left(), Corner::BottomLeft),
            (lang.corner_bottom_right(), Corner::BottomRight),
            (lang.corner_top_left(), Corner::TopLeft),
            (lang.corner_top_right(), Corner::TopRight),
        ];
        let mut corner_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, corner)) in corners.into_iter().enumerate() {
            let active = sig.default_position == corner;
            corner_seg = corner_seg.child(
                div()
                    .id(("sig-corner", idx))
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(12.0))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.mutate_settings(cx, |cfg| {
                                cfg.signature.default_position = corner;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        let sizes = [
            (lang.size_small(), TextSize::S),
            (lang.size_medium(), TextSize::M),
            (lang.size_large(), TextSize::L),
        ];
        let mut size_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, sz)) in sizes.into_iter().enumerate() {
            let active = sig.size == sz;
            size_seg = size_seg.child(
                div()
                    .id(("sig-size", idx))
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
                                cfg.signature.size = sz;
                            });
                        }),
                    )
                    .child(lbl),
            );
        }

        let layouts = [
            (lang.sig_layout_column(), SignatureLayout::Column),
            (lang.sig_layout_row(), SignatureLayout::Row),
        ];
        let mut layout_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, lo)) in layouts.into_iter().enumerate() {
            let active = sig.layout == lo;
            layout_seg = layout_seg.child(
                div()
                    .id(("sig-layout", idx))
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
                                cfg.signature.layout = lo;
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
                div()
                    .text_size(px(12.5))
                    .text_color(ui.text_2)
                    .child(lang.sig_intro()),
            )
            .child(
                settings_card(ui)
                    .child(items_list)
                    .child(div().flex().justify_start().child(add_btn))
                    .when_some(self.sig_error.clone(), |el, msg| {
                        el.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(ui.danger)
                                .child(msg),
                        )
                    }),
            )
            .child(
                settings_card(ui)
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
                                    .child(lang.sig_default_corner()),
                            )
                            .child(corner_seg),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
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
                                    .child(lang.sig_size()),
                            )
                            .child(size_seg),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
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
                                    .child(lang.sig_layout()),
                            )
                            .child(layout_seg),
                    ),
            )
    }

    fn render_playback_tab(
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

    fn render_general_tab(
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

    /// Open native macOS directory picker for project-scoped Agent MCP / Skill installation.
    fn pick_agent_project_dir(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(lang.prompt_pick_agent_project().into()),
        });
        self._project_picker_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                view.agent_project_dir = Some(dir);
                view.agent_notice = None;
                cx.notify();
            });
        }));
    }

    fn render_agent_tab(&self, lang: Lang, cx: &mut Context<Self>) -> gpui::Div {
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let ok_fg: gpui::Hsla = ui.success;
        let ok_bg: gpui::Hsla = ok_fg.opacity(if ui.is_dark() { 0.16 } else { 0.11 });
        let err_fg: gpui::Hsla = ui.danger;

        let exe_path = mcp::resolved_mcp_executable_path();
        let client = self.agent_client;
        let scope = self.agent_scope;
        let project_dir = self.agent_project_dir.clone();

        let status_badge = |installed: bool, on_label: &'static str, off_label: &'static str| {
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded_full()
                .bg(if installed { ok_bg } else { ui.window_bg })
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if installed { ok_fg } else { ui.text_3 })
                .child(if installed { on_label } else { off_label })
        };

        let make_action_btn = |id: &'static str,
                               label: &'static str,
                               primary: bool,
                               disabled: bool,
                               on_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>| {
            div()
                .id(id)
                .h(px(28.0))
                .px(px(12.0))
                .rounded(px(7.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .when(disabled, |el| {
                    el.bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_color(ui.text_3.opacity(0.55))
                })
                .when(!disabled && primary, |el| {
                    el.bg(accent)
                        .text_color(gpui::white())
                        .hover(move |s| s.bg(accent.opacity(0.88)))
                })
                .when(!disabled && !primary, |el| {
                    el.bg(ui.window_bg)
                        .border_1()
                        .border_color(ui.border)
                        .text_color(ui.text)
                        .hover(move |s| s.bg(hover_bg))
                })
                .when(!disabled, |el| {
                    el.cursor(CursorStyle::PointingHand)
                        .on_mouse_down(MouseButton::Left, on_click)
                })
                .child(label)
        };

        // 1. Target client segmented control
        let clients = [
            ("Antigravity", mcp::AgentClient::Antigravity),
            ("Codex", mcp::AgentClient::Codex),
            (lang.agent_client_generic(), mcp::AgentClient::Generic),
        ];
        let mut client_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, c)) in clients.into_iter().enumerate() {
            let active = client == c;
            client_seg = client_seg.child(
                div()
                    .id(("agent-client-seg", idx))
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
                            cx.stop_propagation();
                            this.agent_client = c;
                            this.agent_notice = None;
                            // Sync manual snippet preview format to match selected client
                            this.agent_snippet_fmt = match c {
                                mcp::AgentClient::Codex => mcp::SnippetFormat::Toml,
                                mcp::AgentClient::Antigravity | mcp::AgentClient::Generic => {
                                    mcp::SnippetFormat::Json
                                }
                            };
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        // 2. Scope segmented control (Global vs Project)
        let scopes = [
            (lang.agent_scope_global(), mcp::AgentScope::Global),
            (lang.agent_scope_project(), mcp::AgentScope::Project),
        ];
        let mut scope_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, sc)) in scopes.into_iter().enumerate() {
            let active = scope == sc;
            scope_seg = scope_seg.child(
                div()
                    .id(("agent-scope-seg", idx))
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
                            cx.stop_propagation();
                            this.agent_scope = sc;
                            this.agent_notice = None;
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        // 3. Build Card 1 body dynamically according to (client, scope)
        let mut setup_card = settings_card(ui)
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
                            .child(lang.agent_client_label()),
                    )
                    .child(client_seg),
            )
            .child(div().w_full().h(px(1.0)).bg(ui.separator))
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
                            .child(lang.agent_scope_label()),
                    )
                    .child(scope_seg),
            );

        // Optional project folder selector row when scope == Project
        if scope == mcp::AgentScope::Project {
            let folder_text = project_dir
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| lang.agent_no_project_chosen().to_string());
            let has_folder = project_dir.is_some();

            setup_card = setup_card
                .child(div().w_full().h(px(1.0)).bg(ui.separator))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .overflow_hidden()
                                .text_size(px(12.0))
                                .text_color(if has_folder { ui.text } else { ui.text_3 })
                                .child(folder_text),
                        )
                        .child(make_action_btn(
                            "agent-pick-project",
                            if has_folder {
                                lang.agent_change_folder()
                            } else {
                                lang.agent_choose_folder()
                            },
                            !has_folder,
                            false,
                            Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.pick_agent_project_dir(cx);
                            })),
                        )),
                );
        }

        setup_card = setup_card.child(div().w_full().h(px(1.0)).bg(ui.separator));

        match (client, scope) {
            (mcp::AgentClient::Antigravity, mcp::AgentScope::Global) => {
                let mcp_installed = mcp::is_antigravity_mcp_installed();
                let skill_installed = mcp::is_antigravity_skill_installed();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_ag_mcp_title()),
                                            )
                                            .child(status_badge(
                                                mcp_installed,
                                                lang.agent_status_configured(),
                                                lang.agent_status_not_configured(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_ag_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-agy-global-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                false,
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_antigravity_mcp_config(&exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_ag_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_skill_title()),
                                            )
                                            .child(status_badge(
                                                skill_installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_ag_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-agy-global-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                false,
                                Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_antigravity_skill() {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Antigravity, mcp::AgentScope::Project) => {
                let installed = project_dir
                    .as_deref()
                    .is_some_and(mcp::is_antigravity_project_plugin_installed);
                let dir_clone = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(ui.text)
                                                .child(lang.agent_ag_plugin_title()),
                                        )
                                        .when(project_dir.is_some(), |el| {
                                            el.child(status_badge(
                                                installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(ui.text_3)
                                        .child(lang.agent_ag_plugin_desc()),
                                ),
                        )
                        .child(make_action_btn(
                            "agent-agy-project-plugin",
                            if installed {
                                lang.agent_btn_update_plugin()
                            } else {
                                lang.agent_btn_install_plugin()
                            },
                            !installed,
                            dir_clone.is_none(),
                            Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let Some(dir) = dir_clone.as_deref() else {
                                    return;
                                };
                                let lang = current_lang(cx);
                                match mcp::install_antigravity_project_plugin(dir, &exe_clone) {
                                    Ok(path) => {
                                        this.agent_notice = Some((
                                            true,
                                            lang.agent_ag_plugin_ok(&path.display().to_string()),
                                        ));
                                    }
                                    Err(err) => this.agent_notice = Some((false, err)),
                                }
                                cx.notify();
                            })),
                        )),
                );
            }
            (mcp::AgentClient::Codex, mcp::AgentScope::Global) => {
                let mcp_installed = mcp::is_codex_global_mcp_installed();
                let skill_installed = mcp::is_codex_global_skill_installed();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_codex_mcp_title()),
                                            )
                                            .child(status_badge(
                                                mcp_installed,
                                                lang.agent_status_configured(),
                                                lang.agent_status_not_configured(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-global-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                false,
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_global_mcp_config(&exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_codex_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_skill_title()),
                                            )
                                            .child(status_badge(
                                                skill_installed,
                                                lang.agent_status_installed(),
                                                lang.agent_status_not_installed(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-global-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                false,
                                Box::new(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_global_skill() {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Codex, mcp::AgentScope::Project) => {
                let mcp_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::is_codex_mcp_installed_at(&mcp::codex_project_mcp_config_path(d)));
                let skill_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::standard_project_skill_path(d).is_file());
                let dir_mcp = project_dir.clone();
                let dir_skill = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_codex_proj_mcp_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    mcp_installed,
                                                    lang.agent_status_configured(),
                                                    lang.agent_status_not_configured(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_codex_proj_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-project-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_one_click_config()
                                },
                                !mcp_installed,
                                dir_mcp.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_mcp.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_codex_project_mcp_config(dir, &exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_codex_proj_mcp_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_proj_skill_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    skill_installed,
                                                    lang.agent_status_installed(),
                                                    lang.agent_status_not_installed(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_proj_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-codex-project-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                dir_skill.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_skill.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_project_skill(dir) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_proj_skill_ok(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
            (mcp::AgentClient::Generic, mcp::AgentScope::Global) => {
                let exe_clone = exe_path.clone();
                setup_card = setup_card.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.text)
                                        .child(lang.agent_generic_global_title()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(ui.text_3)
                                        .child(lang.agent_generic_global_desc()),
                                ),
                        )
                        .child(make_action_btn(
                            "agent-generic-bootstrap",
                            lang.agent_btn_copy_auto_setup(),
                            true,
                            false,
                            Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let lang = current_lang(cx);
                                let prompt =
                                    mcp::build_agent_bootstrap_prompt_for(&exe_clone, None, lang);
                                cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                                this.agent_notice =
                                    Some((true, lang.agent_copied_auto_setup().into()));
                                cx.notify();
                            })),
                        )),
                );
            }
            (mcp::AgentClient::Generic, mcp::AgentScope::Project) => {
                let mcp_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::is_json_mcp_installed_at(&mcp::generic_project_mcp_config_path(d)));
                let skill_installed = project_dir
                    .as_deref()
                    .is_some_and(|d| mcp::standard_project_skill_path(d).is_file());
                let dir_mcp = project_dir.clone();
                let dir_skill = project_dir.clone();
                let exe_clone = exe_path.clone();

                setup_card = setup_card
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_generic_proj_mcp_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    mcp_installed,
                                                    lang.agent_status_configured(),
                                                    lang.agent_status_not_configured(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_generic_proj_mcp_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-generic-project-mcp",
                                if mcp_installed {
                                    lang.agent_btn_update_config()
                                } else {
                                    lang.agent_btn_write()
                                },
                                !mcp_installed,
                                dir_mcp.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_mcp.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_generic_project_mcp_config(dir, &exe_clone) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_wrote_path(&path.display().to_string()),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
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
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(ui.text)
                                                    .child(lang.agent_generic_proj_skill_title()),
                                            )
                                            .when(project_dir.is_some(), |el| {
                                                el.child(status_badge(
                                                    skill_installed,
                                                    lang.agent_status_installed(),
                                                    lang.agent_status_not_installed(),
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(ui.text_3)
                                            .child(lang.agent_generic_proj_skill_desc()),
                                    ),
                            )
                            .child(make_action_btn(
                                "agent-generic-project-skill",
                                if skill_installed {
                                    lang.agent_btn_update_skill()
                                } else {
                                    lang.agent_btn_one_click_install()
                                },
                                !skill_installed,
                                dir_skill.is_none(),
                                Box::new(cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let Some(dir) = dir_skill.as_deref() else {
                                        return;
                                    };
                                    let lang = current_lang(cx);
                                    match mcp::install_project_skill(dir) {
                                        Ok(path) => {
                                            this.agent_notice = Some((
                                                true,
                                                lang.agent_generic_proj_skill_ok(
                                                    &path.display().to_string(),
                                                ),
                                            ));
                                        }
                                        Err(err) => this.agent_notice = Some((false, err)),
                                    }
                                    cx.notify();
                                })),
                            )),
                    );
            }
        }

        if let Some((is_ok, msg)) = self.agent_notice.clone() {
            setup_card = setup_card.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(if is_ok { ok_bg } else { err_fg.opacity(0.1) })
                    .text_size(px(11.5))
                    .text_color(if is_ok { ok_fg } else { err_fg })
                    .child(msg),
            );
        }

        // 4. Card 2: Manual config snippet (JSON / TOML / Command) + copy actions
        let fmt_options = [
            ("JSON", mcp::SnippetFormat::Json),
            ("TOML", mcp::SnippetFormat::Toml),
            (lang.agent_snippet_command(), mcp::SnippetFormat::Command),
        ];
        let mut fmt_seg = div()
            .flex()
            .flex_row()
            .p(px(2.0))
            .rounded(px(8.0))
            .bg(ui.window_bg)
            .gap(px(2.0));
        for (idx, (lbl, fmt)) in fmt_options.into_iter().enumerate() {
            let active = self.agent_snippet_fmt == fmt;
            fmt_seg = fmt_seg.child(
                div()
                    .id(("agent-fmt-seg", idx))
                    .h(px(24.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                    .when(!active, |el| el.text_color(ui.text_2))
                    .text_size(px(11.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.agent_snippet_fmt = fmt;
                            cx.notify();
                        }),
                    )
                    .child(lbl),
            );
        }

        let active_snippet = match self.agent_snippet_fmt {
            mcp::SnippetFormat::Json => mcp::build_mcp_config_snippet(&exe_path),
            mcp::SnippetFormat::Toml => mcp::build_mcp_toml_snippet(&exe_path),
            mcp::SnippetFormat::Command => mcp::build_mcp_command_snippet(&exe_path),
        };
        let snippet_copy_label = match self.agent_snippet_fmt {
            mcp::SnippetFormat::Json => lang.agent_copied_json(),
            mcp::SnippetFormat::Toml => lang.agent_copied_toml(),
            mcp::SnippetFormat::Command => lang.agent_copied_cmd(),
        };
        let snippet_for_copy = active_snippet.clone();
        let exe_for_prompt = exe_path.clone();
        let proj_for_prompt = if scope == mcp::AgentScope::Project {
            project_dir.clone()
        } else {
            None
        };

        let copy_snippet_btn = div()
            .id("agent-copy-snippet")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(ClipboardItem::new_string(snippet_for_copy.clone()));
                    this.agent_notice = Some((true, snippet_copy_label.into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_config());

        let copy_skill_btn = div()
            .id("agent-copy-skill")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ui.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let lang = current_lang(cx);
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        mcp::TELLUMA_SKILL_MD.to_string(),
                    ));
                    this.agent_notice = Some((true, lang.agent_copied_skill().into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_skill());

        let copy_prompt_btn = div()
            .id("agent-copy-prompt")
            .h(px(26.0))
            .px(px(10.0))
            .rounded(px(6.5))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ui.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let lang = current_lang(cx);
                    let prompt = mcp::build_agent_bootstrap_prompt_for(
                        &exe_for_prompt,
                        proj_for_prompt.as_deref(),
                        lang,
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(prompt));
                    this.agent_notice = Some((true, lang.agent_copied_auto_setup_alt().into()));
                    cx.notify();
                }),
            )
            .child(lang.agent_btn_copy_auto_setup());

        // 5. Card 3: Tool overview
        let tools = [
            ("list_templates", lang.agent_tool_desc_list_templates()),
            ("list_recent_boards", lang.agent_tool_desc_list_recent()),
            ("create_board", lang.agent_tool_desc_create_board()),
            ("inspect_board", lang.agent_tool_desc_inspect_board()),
            ("edit_board", lang.agent_tool_desc_edit_board()),
            ("relayout_board", lang.agent_tool_desc_relayout_board()),
            ("export_html", lang.agent_tool_desc_export_html()),
            ("open_in_telluma", lang.agent_tool_desc_open_in_telluma()),
        ];
        let mut tool_list = div().flex().flex_col().gap(px(7.0));
        for (name, desc) in tools {
            tool_list = tool_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .px(px(6.5))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.border)
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .text_color(ui.text)
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_right()
                            .text_size(px(12.0))
                            .text_color(ui.text_2)
                            .child(desc),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(ui.text_2)
                    .child(lang.agent_intro()),
            )
            .child(setup_card)
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(fmt_seg)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(copy_snippet_btn)
                                    .child(copy_skill_btn)
                                    .child(copy_prompt_btn),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.border)
                            .font_family("Menlo")
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .text_color(ui.text_2)
                            .child(active_snippet),
                    ),
            )
            .child(
                settings_card(ui)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.text_3)
                            .child(lang.agent_tools_heading()),
                    )
                    .child(tool_list)
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(lang.agent_tools_footer()),
                    ),
            )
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
                        .text_size(px(11.5))
                        .text_color(ui.text_3)
                        .child(desc),
                ),
        )
        .child(render_toggle_switch(id, on, accent, ui.border, on_click))
}
