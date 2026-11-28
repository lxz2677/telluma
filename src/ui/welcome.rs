//! Telluma Welcome window (`880 × 560` per `docs/app-shell.md`).
//!
//! Shown on first launch, when no last-opened board exists, or when "启动时重新打开上次的画布"
//! is disabled in Settings.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use gpui::{
    App, Bounds, BoxShadow, Context, Corners, CursorStyle, FocusHandle, Focusable, FontWeight,
    Global, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, PathPromptOptions, RenderImage,
    Subscription, Task, Window, WindowControlArea, actions, canvas, div, point, prelude::*, px,
};

use crate::engine::{
    current_app_version_str, load_archive, peek_archive_meta, sniff_image_dimensions,
};
use crate::model::{RecentFileEntry, ThemeMode, format_relative_time_for, unix_now_secs};
use crate::platform::decode_raster_image;
use crate::theme::{Template, UiTheme};

use super::app_state::{
    UpdateUiState, current_lang, current_ui_theme, delete_draft_by_path, global_settings,
    global_ui_theme, global_updater, open_canvas_from_path, open_changelog_window,
    open_new_empty_canvas, open_sample_canvas, open_settings_window,
    reconcile_settings_with_disk_drafts, remove_recent_entry,
};
use super::changelog_window::ChangelogOpenMode;
use super::icons::{icon_check, icon_close, icon_settings, icon_telluma_logo, icon_trash};
use super::settings_window::SettingsTab;
use super::thumbnail::render_board_thumbnail_image;

actions!(welcome, [WelcomeNew, WelcomeOpen]);

/// Register Welcome-window shortcuts (`⌘N`, `⌘O`).
pub fn register_welcome_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-n", WelcomeNew, Some("Welcome")),
        KeyBinding::new("cmd-o", WelcomeOpen, Some("Welcome")),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ThumbFileStamp {
    mtime_secs: u64,
    mtime_nanos: u32,
    len: u64,
}

fn read_file_stamp(path: &Path) -> Option<ThumbFileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(ThumbFileStamp {
        mtime_secs: modified.as_secs(),
        mtime_nanos: modified.subsec_nanos(),
        len: meta.len(),
    })
}

/// Process-lifetime GPU thumbnail cache shared across Welcome window re-opens.
#[derive(Default)]
struct WelcomeThumbCache {
    entries: HashMap<(PathBuf, ThemeMode), (ThumbFileStamp, Arc<RenderImage>)>,
}

impl Global for WelcomeThumbCache {}

fn decode_png_to_render_image(png_bytes: &[u8]) -> Option<Arc<RenderImage>> {
    decode_raster_image(png_bytes).map(|(img, _, _)| img)
}

fn load_welcome_thumbnail(path: &Path, mode: ThemeMode) -> Option<Arc<RenderImage>> {
    if !mode.is_dark()
        && let Ok(meta) = peek_archive_meta(path)
        && let Some(png) = meta.thumbnail_png
        && sniff_image_dimensions(&png).is_some_and(|(w, _)| w >= 900)
        && let Some(img) = decode_png_to_render_image(&png)
    {
        return Some(img);
    }

    load_archive(path)
        .ok()
        .and_then(|archive| {
            let tpl = Template::resolve(archive.board.template, mode);
            render_board_thumbnail_image(&archive.board, &archive.assets, &tpl)
        })
        .or_else(|| {
            peek_archive_meta(path)
                .ok()
                .and_then(|meta| meta.thumbnail_png)
                .and_then(|png| decode_png_to_render_image(&png))
        })
}

/// Welcome window root view.
pub struct WelcomeView {
    focus_handle: FocusHandle,
    ui_theme: UiTheme,
    recents: Vec<RecentFileEntry>,
    thumbs: HashMap<PathBuf, (ThumbFileStamp, ThemeMode, Arc<RenderImage>)>,
    hovered_path: Option<PathBuf>,
    confirm_delete_path: Option<PathBuf>,
    error_message: Option<String>,
    _open_dialog_task: Option<Task<()>>,
    _thumb_load_task: Option<Task<()>>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
    _updater_sub: Option<Subscription>,
}

impl WelcomeView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            focus_handle: cx.focus_handle(),
            ui_theme: current_ui_theme(cx),
            recents: Vec::new(),
            thumbs: HashMap::new(),
            hovered_path: None,
            confirm_delete_path: None,
            error_message: None,
            _open_dialog_task: None,
            _thumb_load_task: None,
            _settings_sub: None,
            _theme_sub: None,
            _updater_sub: None,
        };
        if let Some(store) = global_settings(cx) {
            let sub = cx.observe(&store, |this, _, cx| {
                this.sync_recents_from_store(cx);
            });
            view._settings_sub = Some(sub);
        }
        if let Some(theme_store) = global_ui_theme(cx) {
            let sub = cx.observe(&theme_store, |this, store, cx| {
                let next_theme = store.read(cx).theme();
                let mode_changed = this.ui_theme.mode != next_theme.mode;
                this.ui_theme = next_theme;
                if mode_changed {
                    this.sync_recents_from_store(cx);
                } else {
                    cx.notify();
                }
            });
            view._theme_sub = Some(sub);
        }
        if let Some(updater_store) = global_updater(cx) {
            let sub = cx.observe(&updater_store, |_, _, cx| {
                cx.notify();
            });
            view._updater_sub = Some(sub);
        }
        view.refresh_recents(cx);
        view
    }

    /// Prune missing files, reconcile any persisted drafts on disk, and reload thumbnails.
    pub fn refresh_recents(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.prune_missing_files();
                    reconcile_settings_with_disk_drafts(cfg);
                });
            });
        }
        self.sync_recents_from_store(cx);
    }

    /// Read-only reload of recent files and cached archive thumbnails from [`SettingsStore`].
    fn sync_recents_from_store(&mut self, cx: &mut Context<Self>) {
        let entries = global_settings(cx)
            .map(|store| store.read(cx).settings().recent_files.clone())
            .unwrap_or_default();

        let active_paths: HashSet<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
        self.thumbs.retain(|p, _| active_paths.contains(p));
        let mode = self.ui_theme.mode;

        let mut missing: Vec<(PathBuf, ThumbFileStamp)> = Vec::new();
        {
            let cache = cx.default_global::<WelcomeThumbCache>();
            cache.entries.retain(|(p, _), _| active_paths.contains(p));
            for entry in &entries {
                let Some(stamp) = read_file_stamp(&entry.path) else {
                    continue;
                };
                if self
                    .thumbs
                    .get(&entry.path)
                    .is_some_and(|(s, m, _)| *s == stamp && *m == mode)
                {
                    continue;
                }
                if let Some((cached_stamp, img)) = cache.entries.get(&(entry.path.clone(), mode))
                    && *cached_stamp == stamp
                {
                    self.thumbs
                        .insert(entry.path.clone(), (stamp, mode, img.clone()));
                } else {
                    missing.push((entry.path.clone(), stamp));
                }
            }
        }

        if let Some(p) = &self.confirm_delete_path
            && !active_paths.contains(p)
        {
            self.confirm_delete_path = None;
        }
        if let Some(p) = &self.hovered_path
            && !active_paths.contains(p)
        {
            self.hovered_path = None;
        }
        self.recents = entries;
        cx.notify();

        self._thumb_load_task = None;
        if !missing.is_empty() {
            self._thumb_load_task = Some(cx.spawn(async move |this, cx| {
                for (path, stamp) in missing {
                    let p_bg = path.clone();
                    let img = cx
                        .background_executor()
                        .spawn(async move { load_welcome_thumbnail(&p_bg, mode) })
                        .await;
                    let keep_going = this
                        .update(cx, |view, cx| {
                            if view.ui_theme.mode != mode {
                                return;
                            }
                            if let Some(img) = img {
                                cx.default_global::<WelcomeThumbCache>()
                                    .entries
                                    .insert((path.clone(), mode), (stamp, img.clone()));
                                view.thumbs.insert(path, (stamp, mode, img));
                                cx.notify();
                            }
                        })
                        .is_ok();
                    if !keep_going {
                        break;
                    }
                }
            }));
        }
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
        self.confirm_delete_path = None;
        match open_canvas_from_path(path, cx) {
            Ok(_) => window.remove_window(),
            Err(err) => {
                self.error_message = Some(err);
                cx.notify();
            }
        }
    }

    fn delete_draft(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.confirm_delete_path = None;
        if let Err(err) = delete_draft_by_path(&path, cx) {
            self.error_message = Some(err);
        } else {
            self.error_message = None;
        }
        cx.notify();
    }

    fn remove_recent(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.confirm_delete_path = None;
        self.error_message = None;
        remove_recent_entry(&path, cx);
        cx.notify();
    }

    fn cancel_confirm_delete(&mut self, cx: &mut Context<Self>) {
        if self.confirm_delete_path.take().is_some() {
            cx.notify();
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
            .flex_shrink_0()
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
            )
            // Bottom-right quiet version label (elevates to subtle accent pill when update is ready/available)
            .child({
                let update_state = global_updater(cx)
                    .map(|u| u.read(cx).state().clone())
                    .unwrap_or(UpdateUiState::Idle);
                let (label, highlight) = match update_state {
                    UpdateUiState::Available(u) => (
                        lang.welcome_update_available_badge(&u.version.to_string()),
                        true,
                    ),
                    UpdateUiState::ReadyToInstall(s) => (
                        lang.welcome_update_ready_badge(&s.version.to_string()),
                        true,
                    ),
                    _ => (format!("v{}", current_app_version_str()), false),
                };
                div()
                    .id("welcome-version-pill")
                    .absolute()
                    .right(px(20.0))
                    .bottom(px(18.0))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(7.0))
                    .cursor(CursorStyle::PointingHand)
                    .when(highlight, |el| {
                        el.bg(ui.accent_soft_bg())
                            .text_color(accent)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!highlight, |el| {
                        el.text_color(ui.text_3).hover(move |s| s.bg(hover_bg))
                    })
                    .text_size(px(11.5))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        if highlight {
                            open_settings_window(SettingsTab::General, cx);
                        } else {
                            open_changelog_window(ChangelogOpenMode::Manual, cx);
                        }
                    })
                    .child(label)
            });

        // Right column: recent boards (`#f5f5f7`, 1px left border).
        let mut list = div()
            .id("welcome-recent-scroll")
            .w_full()
            .min_w_0()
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
            let draft_bg = ui.accent_soft_bg();
            let draft_text = ui.accent;
            let danger_bg = ui.danger_bg;
            let danger_confirm_hover = ui.danger.opacity(0.22);
            let pressed_bg = ui.pressed;

            for (idx, entry) in self.recents.iter().enumerate() {
                let path = entry.path.clone();
                let path_for_hover = entry.path.clone();
                let path_for_action = entry.path.clone();
                let is_draft = entry.is_draft;
                let is_confirming = self.confirm_delete_path.as_ref() == Some(&entry.path);
                let is_hovered = self.hovered_path.as_ref() == Some(&entry.path);
                let show_actions = is_confirming || is_hovered;
                let title_text = entry.display_name(lang);
                let thumb = self.thumbs.get(&entry.path).map(|(_, _, img)| img.clone());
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

                let title_row = div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .truncate()
                            .child(title_text),
                    )
                    .when(is_draft, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(draft_bg)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(draft_text)
                                .child(lang.draft_badge()),
                        )
                    });

                let row_actions = if !show_actions {
                    None
                } else if is_confirming {
                    let confirm_path = path_for_action;
                    Some(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                div()
                                    .id(("welcome-confirm-delete", idx))
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(6.0))
                                    .bg(danger_bg)
                                    .border_1()
                                    .border_color(ui.danger_border)
                                    .hover(move |s| s.bg(danger_confirm_hover))
                                    .cursor(CursorStyle::PointingHand)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.delete_draft(confirm_path.clone(), cx);
                                        }),
                                    )
                                    .child(icon_check(13.5, ui.danger)),
                            )
                            .child(
                                div()
                                    .id(("welcome-cancel-delete", idx))
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(6.0))
                                    .bg(ui.panel)
                                    .border_1()
                                    .border_color(ui.border)
                                    .hover(move |s| s.bg(pressed_bg))
                                    .cursor(CursorStyle::PointingHand)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.cancel_confirm_delete(cx);
                                        }),
                                    )
                                    .child(icon_close(11.5, ui.text_2)),
                            )
                            .into_any_element(),
                    )
                } else if is_draft {
                    let draft_path = path_for_action;
                    Some(
                        div()
                            .id(("welcome-delete-draft-btn", idx))
                            .flex_shrink_0()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .hover(move |s| s.bg(danger_bg))
                            .cursor(CursorStyle::PointingHand)
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.confirm_delete_path = Some(draft_path.clone());
                                    cx.notify();
                                }),
                            )
                            .child(icon_trash(14.0, ui.text_3))
                            .into_any_element(),
                    )
                } else {
                    let recent_path = path_for_action;
                    Some(
                        div()
                            .id(("welcome-remove-recent-btn", idx))
                            .flex_shrink_0()
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .hover(move |s| s.bg(pressed_bg))
                            .cursor(CursorStyle::PointingHand)
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_recent(recent_path.clone(), cx);
                                }),
                            )
                            .child(icon_close(12.0, ui.text_3))
                            .into_any_element(),
                    )
                };

                list = list.child(
                    div()
                        .id(("welcome-recent-item", idx))
                        .w_full()
                        .min_w_0()
                        .p(px(8.0))
                        .rounded(px(10.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .cursor(CursorStyle::PointingHand)
                        .when(is_confirming, |el| el.bg(hover_bg))
                        .hover(move |s| s.bg(hover_bg))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if this.hovered_path.as_ref() != Some(&path_for_hover) {
                                    this.hovered_path = Some(path_for_hover.clone());
                                    cx.notify();
                                }
                            } else if this.hovered_path.as_ref() == Some(&path_for_hover) {
                                this.hovered_path = None;
                                cx.notify();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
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
                                .child(title_row)
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(ui.text_3)
                                        .child(subtitle),
                                ),
                        )
                        .when_some(row_actions, |el, actions| el.child(actions)),
                );
            }
        }

        let right_col = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.cancel_confirm_delete(cx);
                }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.cancel_confirm_delete(cx);
                }
            }))
            .child(left_col)
            .child(right_col)
    }
}
