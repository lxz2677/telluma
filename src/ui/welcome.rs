//! Telluma Welcome window (`880 × 560` per `docs/app-shell.md`).
//!
//! Shown on first launch, when no last-opened board exists, or when "启动时重新打开上次的画布"
//! is disabled in Settings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    App, Bounds, BoxShadow, Context, Corners, CursorStyle, FocusHandle, Focusable, FontWeight,
    ImageFormat, KeyBinding, MouseButton, MouseDownEvent, PathPromptOptions, RenderImage,
    Subscription, Task, Window, WindowControlArea, actions, canvas, div, point, prelude::*, px,
};

use crate::engine::peek_archive_meta;
use crate::model::{RecentFileEntry, format_relative_time_for, unix_now_secs};
use crate::theme::{Template, UiTheme};

use super::app_state::{
    current_lang, current_ui_theme, global_settings, global_ui_theme, open_canvas_from_path,
    open_new_empty_canvas, open_sample_canvas, open_settings_window,
};
use super::icons::{icon_settings, icon_telluma_logo};
use super::settings_window::SettingsTab;

actions!(welcome, [WelcomeNew, WelcomeOpen]);

/// Register Welcome-window shortcuts (`⌘N`, `⌘O`).
pub fn register_welcome_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-n", WelcomeNew, Some("Welcome")),
        KeyBinding::new("cmd-o", WelcomeOpen, Some("Welcome")),
    ]);
}

/// Welcome window root view.
pub struct WelcomeView {
    focus_handle: FocusHandle,
    ui_theme: UiTheme,
    recents: Vec<RecentFileEntry>,
    thumbs: HashMap<PathBuf, Arc<RenderImage>>,
    error_message: Option<String>,
    _open_dialog_task: Option<Task<()>>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
}

impl WelcomeView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            ui_theme: current_ui_theme(cx),
            recents: Vec::new(),
            thumbs: HashMap::new(),
            error_message: None,
            _open_dialog_task: None,
            _settings_sub: None,
            _theme_sub: None,
        };
        if let Some(store) = global_settings(cx) {
            let sub = cx.observe(&store, |this, _, cx| {
                this.sync_recents_from_store(cx);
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
        view.refresh_recents(cx);
        view
    }

    /// Prune missing files from persisted recents (if any) and reload thumbnails.
    pub fn refresh_recents(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| cfg.prune_missing_files());
            });
        }
        self.sync_recents_from_store(cx);
    }

    /// Read-only reload of recent files and cached archive thumbnails from [`SettingsStore`].
    fn sync_recents_from_store(&mut self, cx: &mut Context<Self>) {
        let entries = global_settings(cx)
            .map(|store| store.read(cx).settings().recent_files.clone())
            .unwrap_or_default();

        let svg_renderer = cx.svg_renderer();
        for entry in &entries {
            if self.thumbs.contains_key(&entry.path) {
                continue;
            }
            if let Ok(meta) = peek_archive_meta(&entry.path)
                && let Some(png_bytes) = meta.thumbnail_png
                && let Ok(img) = gpui::Image::from_bytes(ImageFormat::Png, png_bytes)
                    .to_image_data(svg_renderer.clone())
            {
                self.thumbs.insert(entry.path.clone(), img);
            }
        }
        self.recents = entries;
        cx.notify();
    }

    fn on_new(&mut self, _: &WelcomeNew, window: &mut Window, cx: &mut Context<Self>) {
        if open_new_empty_canvas(cx).is_some() {
            window.remove_window();
        }
    }

    fn on_open(&mut self, _: &WelcomeOpen, window: &mut Window, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_open_board().into()),
        });
        let win_handle = window.window_handle();
        self._open_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = win_handle.update(cx, |_, window, cx| {
                match open_canvas_from_path(path, cx) {
                    Ok(_) => {
                        window.remove_window();
                    }
                    Err(err) => {
                        let _ = this.update(cx, |view, cx| {
                            view.error_message = Some(err);
                            cx.notify();
                        });
                    }
                }
            });
        }));
    }

    fn open_recent(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match open_canvas_from_path(path, cx) {
            Ok(_) => window.remove_window(),
            Err(err) => {
                self.error_message = Some(err);
                cx.notify();
            }
        }
    }
}

impl Focusable for WelcomeView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WelcomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = current_lang(cx);
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let canvas_beige = Template::beige().canvas_bg;
        let thumb_placeholder_bg =
            Template::resolve(crate::model::TemplateId::Beige, ui.mode).canvas_bg;
        let now = unix_now_secs();

        let icon_shadow = vec![BoxShadow {
            color: accent.opacity(0.24),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(20.0),
            spread_radius: px(0.0),
            inset: false,
        }];

        // Left column: brand mark + primary actions (`360px`, panel surface).
        let left_col = div()
            .w(px(360.0))
            .h_full()
            .bg(ui.panel)
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(36.0))
            // Drag area at top for window movement
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(44.0))
                    .window_control_area(WindowControlArea::Drag),
            )
            // App Icon (88x88 squircle combining Telluma's connected-nodes emblem with accent blue + warm cream)
            .child(
                div()
                    .w(px(88.0))
                    .h(px(88.0))
                    .rounded(px(22.0))
                    .bg(accent)
                    .border_1()
                    .border_color(gpui::white().opacity(0.18))
                    .shadow(icon_shadow)
                    .flex()
                    .items_center()
                    .justify_center()
                    .mb(px(20.0))
                    .child(icon_telluma_logo(
                        56.0,
                        gpui::white().opacity(0.92),
                        canvas_beige,
                    )),
            )
            .child(
                div()
                    .text_size(px(26.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ui.text)
                    .child("Telluma"),
            )
            .child(
                div()
                    .mt(px(6.0))
                    .mb(px(28.0))
                    .text_size(px(13.0))
                    .text_color(ui.text_2)
                    .child(lang.welcome_tagline()),
            )
            // Primary: 新建画布 ⌘N (220x36)
            .child(
                div()
                    .id("welcome-new-btn")
                    .w(px(220.0))
                    .h(px(36.0))
                    .rounded(px(9.0))
                    .bg(accent)
                    .hover(move |s| s.bg(accent.opacity(0.9)))
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.on_new(&WelcomeNew, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(gpui::white())
                            .child(lang.welcome_new_board()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(gpui::white().opacity(0.75))
                            .child("⌘N"),
                    ),
            )
            // Secondary: 打开… ⌘O (220x36)
            .child(
                div()
                    .id("welcome-open-btn")
                    .mt(px(10.0))
                    .w(px(220.0))
                    .h(px(36.0))
                    .rounded(px(9.0))
                    .bg(ui.hover)
                    .hover(move |s| s.bg(ui.border))
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            this.on_open(&WelcomeOpen, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.welcome_open()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child("⌘O"),
                    ),
            )
            // Tertiary: 打开使用指南
            .child(
                div()
                    .id("welcome-sample-btn")
                    .mt(px(14.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .hover(move |s| s.bg(hover_bg))
                    .cursor(CursorStyle::PointingHand)
                    .text_size(px(12.5))
                    .text_color(ui.text_2)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, window, cx| {
                            if open_sample_canvas(cx).is_some() {
                                window.remove_window();
                            }
                        }),
                    )
                    .child(lang.welcome_open_guide()),
            )
            // Bottom-left Settings entry
            .child(
                div()
                    .id("welcome-settings-btn")
                    .absolute()
                    .left(px(20.0))
                    .bottom(px(18.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        open_settings_window(SettingsTab::General, cx);
                    })
                    .child(icon_settings(13.5, ui.text_3))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(ui.text_3)
                            .child(lang.welcome_settings()),
                    ),
            );

        // Right column: recent boards (`#f5f5f7`, 1px left border).
        let mut list = div()
            .id("welcome-recent-scroll")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .pr(px(4.0));

        if self.recents.is_empty() {
            list = list.child(
                div()
                    .flex_1()
                    .pt(px(120.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .child(lang.welcome_recent_empty_title()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(ui.text_3)
                            .child(lang.welcome_recent_empty_hint()),
                    ),
            );
        } else {
            for (idx, entry) in self.recents.iter().enumerate() {
                let path = entry.path.clone();
                let thumb = self.thumbs.get(&entry.path).cloned();
                let rel_time = format_relative_time_for(entry.last_opened_epoch_secs, now, lang);
                let subtitle = lang.welcome_recent_meta(&rel_time, entry.step_count);

                let thumb_box = if let Some(img) = thumb {
                    div()
                        .w(px(96.0))
                        .h(px(60.0))
                        .rounded(px(7.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(ui.border)
                        .bg(canvas_beige)
                        .flex_shrink_0()
                        .child(
                            canvas(
                                |_, _, _| (),
                                move |bounds: Bounds<_>, (), window, _cx| {
                                    let _ = window.paint_image(
                                        bounds,
                                        bounds,
                                        Corners::all(px(6.0)),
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
                        .w(px(96.0))
                        .h(px(60.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(ui.border)
                        .bg(thumb_placeholder_bg)
                        .flex_shrink_0()
                };

                list = list.child(
                    div()
                        .id(("welcome-recent-item", idx))
                        .w_full()
                        .p(px(8.0))
                        .rounded(px(10.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                this.open_recent(path.clone(), window, cx);
                            }),
                        )
                        .child(thumb_box)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(ui.text)
                                        .truncate()
                                        .child(entry.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(ui.text_3)
                                        .child(subtitle),
                                ),
                        ),
                );
            }
        }

        let right_col = div()
            .flex_1()
            .h_full()
            .bg(ui.window_bg)
            .border_l_1()
            .border_color(ui.separator)
            .relative()
            .flex()
            .flex_col()
            .pt(px(28.0))
            .pb(px(20.0))
            .px(px(24.0))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(28.0))
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .mb(px(12.0))
                    .px(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ui.text_3)
                    .child(lang.welcome_recent_heading()),
            )
            .when_some(self.error_message.clone(), |el, msg| {
                el.child(
                    div()
                        .mb(px(10.0))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(8.0))
                        .bg(ui.danger_bg)
                        .border_1()
                        .border_color(ui.danger_border)
                        .text_size(px(12.0))
                        .text_color(ui.danger)
                        .child(msg),
                )
            })
            .child(list);

        div()
            .id("telluma-welcome-root")
            .key_context("Welcome")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_row()
            .bg(ui.panel)
            .on_action(cx.listener(Self::on_new))
            .on_action(cx.listener(Self::on_open))
            .child(left_col)
            .child(right_col)
    }
}
