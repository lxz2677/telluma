//! Shared GPUI application settings store and multi-window coordinator (Canvas, Welcome, Settings).

use std::path::{Path, PathBuf};

use gpui::{
    App, Bounds, Context, Entity, Focusable, Global, KeyBinding, Menu, MenuItem, OsAction,
    PathPromptOptions, SystemMenuType, TitlebarOptions, WindowAppearance, WindowBounds,
    WindowHandle, WindowOptions, actions, point, prelude::*, px, size,
};

use crate::engine::{
    AssetStore, AvailableUpdate, DocumentSession, InstallTarget, StagedUpdate, UpdateCheckOutcome,
    UpdateClientConfig, UpdateError, WhatsNewCheck, check_for_update, cleanup_stale_update_staging,
    current_app_version_str, decide_whats_new_on_launch, download_and_stage_update,
    inspect_current_install_target, is_draft_path, load_archive, peek_archive_meta,
    scan_draft_files, settings_file_path, should_auto_check_now, support_mailto_url,
    updates_staging_base_dir,
};
use crate::i18n::Lang;
use crate::model::{
    AppSettings, AppearancePreference, Board, TemplateId, ThemeMode, unix_now_secs,
};
use crate::platform;
use crate::theme::{UiTheme, ui::DEFAULT_ACCENT_HEX};

use super::canvas::{
    CanvasView, EditCopy, EditDelete, EditDuplicate, EditPaste, EditRedo, EditUndo, ExportHtml,
    FitToWindow, NewBoard, OpenBoard, OpenSearch, PlayFromSelected, PlayFromStart, RenameBoard,
    ResizeMax16By9, SaveBoard, SaveBoardAs, SelectAll, SetTemplateBeige, SetTemplateEditorial,
    SetTemplateSlate, ToggleFullscreen, ToggleOrderPanel, TogglePresenterView, ToggleSpeakerNotes,
    ZoomIn, ZoomOut,
};
use super::changelog_window::{ChangelogOpenMode, ChangelogView};
use super::settings_window::{SettingsTab, SettingsView};
use super::welcome::WelcomeView;

actions!(
    app_shell,
    [
        QuitApp,
        CheckForUpdates,
        OpenSettings,
        OpenWelcome,
        OpenGuide,
        ToggleShortcuts,
        OpenChangelog,
        SendFeedback,
        CloseActiveWindow,
        ClearRecentFiles,
        OpenRecent0,
        OpenRecent1,
        OpenRecent2,
        OpenRecent3,
        OpenRecent4,
        OpenRecent5,
        OpenRecent6,
        OpenRecent7,
        OpenRecent8,
        OpenRecent9,
    ]
);

/// Register global app-shell keybindings (`⌘Q`, `⌘,`, `⌘/`, `⌘W`, `⇧⌘H`) and menu-bar fallback handlers.
pub fn register_app_shell_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-/", ToggleShortcuts, None),
        KeyBinding::new("cmd-w", CloseActiveWindow, None),
        KeyBinding::new("cmd-shift-h", OpenWelcome, None),
    ]);
    cx.on_action(|_: &QuitApp, cx| {
        platform::set_cursor_always_hidden(false);
        for handle in cx.windows() {
            if let Some(canvas_win) = handle.downcast::<CanvasView>() {
                let _ = canvas_win.update(cx, |view, window, cx| {
                    view.flush_before_close(window, cx);
                });
            }
        }
        // If a verified update was staged in the background, silently apply it on quit (no relaunch).
        apply_staged_update_on_quit(cx);
        cx.quit();
    });
    cx.on_action(|_: &OpenSettings, cx| {
        open_settings_window(SettingsTab::General, cx);
    });
    cx.on_action(|_: &CheckForUpdates, cx| {
        open_settings_window(SettingsTab::General, cx);
        trigger_update_check(false, cx);
    });
    cx.on_action(|_: &OpenWelcome, cx| {
        open_welcome_window(cx);
    });
    cx.on_action(|_: &OpenGuide, cx| {
        let _ = open_sample_canvas(cx);
    });
    cx.on_action(|_: &OpenChangelog, cx| {
        open_changelog_window(ChangelogOpenMode::Manual, cx);
    });
    cx.on_action(|_: &SendFeedback, _| {
        platform::open_url(&support_mailto_url());
    });
    cx.on_action(|_: &ToggleShortcuts, cx| {
        cx.defer(|cx| {
            let target = cx
                .active_window()
                .and_then(|w| w.downcast::<CanvasView>())
                .or_else(|| {
                    cx.windows()
                        .into_iter()
                        .find_map(|w| w.downcast::<CanvasView>())
                });
            if let Some(canvas_win) = target {
                let _ = canvas_win.update(cx, |view, window, cx| {
                    view.toggle_shortcuts_modal(window, cx);
                    window.activate_window();
                });
            }
        });
    });
    // Fallback handlers when `文件 › 新建画布 / 打开…` is triggered while no Canvas window is focused.
    cx.on_action(|_: &NewBoard, cx| {
        let _ = open_new_empty_canvas(cx);
    });
    cx.on_action(|_: &OpenBoard, cx| {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_open_board().into()),
        });
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = cx.update(|cx| {
                let _ = open_canvas_from_path(path, cx);
            });
        })
        .detach();
    });
    cx.on_action(|_: &ClearRecentFiles, cx| {
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.clear_non_draft_recents();
                });
            });
        }
    });
    cx.on_action(|_: &OpenRecent0, cx| open_recent_by_index(0, cx));
    cx.on_action(|_: &OpenRecent1, cx| open_recent_by_index(1, cx));
    cx.on_action(|_: &OpenRecent2, cx| open_recent_by_index(2, cx));
    cx.on_action(|_: &OpenRecent3, cx| open_recent_by_index(3, cx));
    cx.on_action(|_: &OpenRecent4, cx| open_recent_by_index(4, cx));
    cx.on_action(|_: &OpenRecent5, cx| open_recent_by_index(5, cx));
    cx.on_action(|_: &OpenRecent6, cx| open_recent_by_index(6, cx));
    cx.on_action(|_: &OpenRecent7, cx| open_recent_by_index(7, cx));
    cx.on_action(|_: &OpenRecent8, cx| open_recent_by_index(8, cx));
    cx.on_action(|_: &OpenRecent9, cx| open_recent_by_index(9, cx));
    cx.on_action(|_: &CloseActiveWindow, cx| {
        cx.defer(|cx| {
            if let Some(active) = cx.active_window() {
                if let Some(canvas_win) = active.downcast::<CanvasView>() {
                    let _ = canvas_win.update(cx, |view, window, cx| {
                        view.flush_before_close(window, cx);
                        window.remove_window();
                    });
                    schedule_home_if_no_canvas(None, cx);
                } else if let Some(pres_win) = active.downcast::<super::presenter::PresenterView>() {
                    let _ = pres_win.update(cx, |view, window, cx| {
                        view.close_self(window, cx);
                    });
                } else {
                    let _ = active.update(cx, |_, window, _| {
                        window.remove_window();
                    });
                }
            }
        });
    });
}

fn open_recent_by_index(index: usize, cx: &mut App) {
    let path = global_settings(cx).and_then(|s| {
        s.read(cx)
            .settings()
            .recent_files
            .get(index)
            .map(|e| e.path.clone())
    });
    if let Some(path) = path {
        let _ = open_canvas_from_path(path, cx);
    }
}

/// Install / refresh the native macOS top menu bar (`docs/app-shell.md`).
pub fn sync_app_menus(cx: &mut App) {
    let lang = current_lang(cx);
    let recents = global_settings(cx)
        .map(|s| s.read(cx).settings().recent_files.clone())
        .unwrap_or_default();

    let mut recent_items: Vec<MenuItem> = Vec::new();
    for (idx, entry) in recents.iter().take(10).enumerate() {
        let base_title = entry.display_name(lang);
        let label = if entry.is_draft {
            lang.menu_recent_draft_label(&base_title)
        } else {
            base_title
        };
        let item = match idx {
            0 => MenuItem::action(label, OpenRecent0),
            1 => MenuItem::action(label, OpenRecent1),
            2 => MenuItem::action(label, OpenRecent2),
            3 => MenuItem::action(label, OpenRecent3),
            4 => MenuItem::action(label, OpenRecent4),
            5 => MenuItem::action(label, OpenRecent5),
            6 => MenuItem::action(label, OpenRecent6),
            7 => MenuItem::action(label, OpenRecent7),
            8 => MenuItem::action(label, OpenRecent8),
            _ => MenuItem::action(label, OpenRecent9),
        };
        recent_items.push(item);
    }
    if !recent_items.is_empty() {
        recent_items.push(MenuItem::separator());
    }
    let has_clearable_recents = recents.iter().any(|e| !e.is_draft);
    recent_items.push(
        MenuItem::action(lang.menu_clear_recents(), ClearRecentFiles)
            .disabled(!has_clearable_recents),
    );

    cx.set_menus(vec![
        Menu::new("Telluma").items([
            MenuItem::action(lang.menu_check_updates(), CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action(lang.menu_settings(), OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu(lang.menu_services(), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(lang.menu_quit(), QuitApp),
        ]),
        Menu::new(lang.menu_file()).items([
            MenuItem::action(lang.menu_new_board(), NewBoard),
            MenuItem::action(lang.menu_open(), OpenBoard),
            MenuItem::submenu(Menu::new(lang.menu_open_recent()).items(recent_items)),
            MenuItem::separator(),
            MenuItem::action(lang.menu_close(), CloseActiveWindow),
            MenuItem::action(lang.menu_save(), SaveBoard),
            MenuItem::action(lang.menu_save_as(), SaveBoardAs),
            MenuItem::action(lang.menu_rename(), RenameBoard),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(lang.menu_export_as()).items([
                MenuItem::action(lang.menu_export_html(), ExportHtml),
            ])),
        ]),
        Menu::new(lang.menu_edit()).items([
            MenuItem::os_action(lang.menu_undo(), EditUndo, OsAction::Undo),
            MenuItem::os_action(lang.menu_redo(), EditRedo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(lang.menu_copy(), EditCopy, OsAction::Copy),
            MenuItem::os_action(lang.menu_paste(), EditPaste, OsAction::Paste),
            MenuItem::action(lang.menu_duplicate(), EditDuplicate),
            MenuItem::action(lang.menu_delete(), EditDelete),
            MenuItem::os_action(lang.menu_select_all(), SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::action(lang.menu_find(), OpenSearch),
        ]),
        Menu::new(lang.menu_view()).items([
            MenuItem::action(lang.menu_zoom_in(), ZoomIn),
            MenuItem::action(lang.menu_zoom_out(), ZoomOut),
            MenuItem::action(lang.menu_fit_to_window(), FitToWindow),
            MenuItem::separator(),
            MenuItem::action(lang.menu_toggle_order_panel(), ToggleOrderPanel),
            MenuItem::action(lang.menu_toggle_speaker_notes(), ToggleSpeakerNotes),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(lang.tip_template_picker()).items([
                MenuItem::action(lang.template_name(TemplateId::Beige), SetTemplateBeige),
                MenuItem::action(lang.template_name(TemplateId::Slate), SetTemplateSlate),
                MenuItem::action(lang.template_name(TemplateId::Editorial), SetTemplateEditorial),
            ])),
            MenuItem::separator(),
            MenuItem::action(lang.menu_resize_16_9(), ResizeMax16By9),
            MenuItem::action(lang.menu_toggle_fullscreen(), ToggleFullscreen),
        ]),
        Menu::new(lang.menu_play()).items([
            MenuItem::action(lang.menu_play_from_start(), PlayFromStart),
            MenuItem::action(lang.menu_play_from_selected(), PlayFromSelected),
            MenuItem::separator(),
            MenuItem::action(lang.menu_toggle_presenter(), TogglePresenterView),
        ]),
        Menu::new(lang.menu_window()).items([MenuItem::action(lang.menu_welcome(), OpenWelcome)]),
        Menu::new(lang.menu_help()).items([
            MenuItem::action(lang.menu_guide(), OpenGuide),
            MenuItem::action(lang.menu_shortcuts(), ToggleShortcuts),
            MenuItem::separator(),
            MenuItem::action(lang.menu_changelog(), OpenChangelog),
            MenuItem::action(lang.menu_feedback(), SendFeedback),
        ]),
    ]);
}

/// Reactive GPUI entity owning persisted [`AppSettings`].
pub struct SettingsStore {
    settings: AppSettings,
    path: PathBuf,
    system_lang: Lang,
    existed_on_disk: bool,
}

/// Reconcile `cfg.recent_files` against persisted `.telluma` drafts currently on disk so
/// modified drafts are always discoverable in Home and never become invisible orphans.
pub fn reconcile_settings_with_disk_drafts(cfg: &mut AppSettings) {
    let tracked: std::collections::HashSet<PathBuf> = cfg
        .recent_files
        .iter()
        .map(|e| std::fs::canonicalize(&e.path).unwrap_or_else(|_| e.path.clone()))
        .collect();
    let disk_drafts: Vec<(PathBuf, u64, usize)> = scan_draft_files()
        .into_iter()
        .map(|(path, mtime)| {
            let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let steps = if tracked.contains(&canon) {
                0
            } else {
                peek_archive_meta(&path).map(|m| m.step_count).unwrap_or(0)
            };
            (path, mtime, steps)
        })
        .collect();
    cfg.reconcile_drafts(&disk_drafts, is_draft_path);
}

impl SettingsStore {
    pub fn load() -> Self {
        let path = settings_file_path();
        let existed_on_disk = path.is_file();
        let mut settings = AppSettings::load_from_path(&path);
        let prev = settings.clone();
        reconcile_settings_with_disk_drafts(&mut settings);
        if settings != prev {
            let _ = settings.save_to_path(&path);
        }
        let system_lang = platform::system_language();
        Self {
            settings,
            path,
            system_lang,
            existed_on_disk,
        }
    }

    pub fn existed_on_disk(&self) -> bool {
        self.existed_on_disk
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// Resolved active UI language (`System` resolves against the detected OS language).
    pub fn lang(&self) -> Lang {
        Lang::resolve(self.settings.language, self.system_lang)
    }

    pub fn update_and_save(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AppSettings)) {
        let prev = self.settings.clone();
        f(&mut self.settings);
        if self.settings != prev {
            let menus_changed = self.settings.recent_files != prev.recent_files
                || self.settings.language != prev.language;
            let appearance_changed = self.settings.appearance != prev.appearance;
            let _ = self.settings.save_to_path(&self.path);
            cx.notify();
            if menus_changed {
                cx.defer(|cx| sync_app_menus(cx));
            }
            if appearance_changed {
                cx.defer(|cx| sync_app_appearance(cx));
            }
        }
    }
}

/// Global handle to Telluma's live [`SettingsStore`] entity.
#[derive(Clone)]
pub struct AppSettingsGlobal(pub Entity<SettingsStore>);

impl Global for AppSettingsGlobal {}

/// Initialize the global [`SettingsStore`] once during app startup.
pub fn init_app_settings(cx: &mut App) -> Entity<SettingsStore> {
    let entity = cx.new(|_| SettingsStore::load());
    cx.set_global(AppSettingsGlobal(entity.clone()));
    entity
}

/// Reactive GPUI entity owning the live [`UiTheme`] driven by the OS accent color and appearance.
pub struct UiThemeStore {
    theme: UiTheme,
}

fn theme_mode_from_window_appearance(appearance: WindowAppearance) -> ThemeMode {
    match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
        WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
    }
}

fn resolve_accent() -> gpui::Hsla {
    platform::system_accent_color().unwrap_or_else(|| gpui::rgb(DEFAULT_ACCENT_HEX).into())
}

fn apply_native_window_appearance(pref: AppearancePreference, cx: &App) {
    let target = match pref {
        AppearancePreference::System => None,
        AppearancePreference::Light => Some(WindowAppearance::Light),
        AppearancePreference::Dark => Some(WindowAppearance::Dark),
    };
    cx.set_window_appearance(target);
}

fn resolve_active_theme_mode(cx: &App) -> ThemeMode {
    let pref = global_settings(cx)
        .map(|s| s.read(cx).settings().appearance)
        .unwrap_or(AppearancePreference::System);
    let system_is_dark = theme_mode_from_window_appearance(cx.window_appearance()).is_dark();
    ThemeMode::resolve(pref, system_is_dark)
}

impl UiThemeStore {
    fn from_app(cx: &App) -> Self {
        let mode = resolve_active_theme_mode(cx);
        Self {
            theme: UiTheme::new(resolve_accent(), mode),
        }
    }

    pub fn theme(&self) -> UiTheme {
        self.theme
    }

    pub fn refresh_from_system(&mut self, cx: &mut Context<Self>) {
        let mode = resolve_active_theme_mode(cx);
        let next = UiTheme::new(resolve_accent(), mode);
        if next != self.theme {
            self.theme = next;
            cx.notify();
        }
    }
}

/// Global handle to Telluma's live [`UiThemeStore`] entity.
#[derive(Clone)]
pub struct UiThemeGlobal(pub Entity<UiThemeStore>);

impl Global for UiThemeGlobal {}

/// Initialize the live OS-accent & appearance [`UiThemeStore`] and subscribe to system color changes.
pub fn init_ui_theme(cx: &mut App) -> Entity<UiThemeStore> {
    let pref = global_settings(cx)
        .map(|s| s.read(cx).settings().appearance)
        .unwrap_or(AppearancePreference::System);
    apply_native_window_appearance(pref, cx);

    let entity = cx.new(|cx| UiThemeStore::from_app(cx));
    cx.set_global(UiThemeGlobal(entity.clone()));

    let (tx, rx) = async_channel::bounded::<()>(4);
    platform::install_system_accent_observer(move || {
        let _ = tx.try_send(());
    });
    let weak = entity.downgrade();
    cx.spawn(async move |cx| {
        while rx.recv().await.is_ok() {
            let _ = cx.update(|cx| {
                let _ = weak.update(cx, |store, cx| {
                    store.refresh_from_system(cx);
                });
            });
        }
    })
    .detach();

    entity
}

/// Apply the current [`AppearancePreference`] to native macOS/OS windows and refresh [`UiThemeStore`].
pub fn sync_app_appearance(cx: &mut App) {
    let pref = global_settings(cx)
        .map(|s| s.read(cx).settings().appearance)
        .unwrap_or(AppearancePreference::System);
    apply_native_window_appearance(pref, cx);
    refresh_ui_theme(cx);
}

/// Refresh [`UiThemeStore`] from the current OS accent color and window appearance (e.g. when macOS
/// switches Light ↔ Dark while Telluma is set to `AppearancePreference::System`).
pub fn refresh_ui_theme(cx: &mut App) {
    if let Some(store) = global_ui_theme(cx) {
        store.update(cx, |s, cx| {
            s.refresh_from_system(cx);
        });
    }
}

/// One-click Light ↔ Dark toggle invoked from the edit-mode canvas toolbar button.
pub fn toggle_app_appearance(cx: &mut App) {
    let next_pref = current_ui_theme(cx).mode.opposite_preference();
    if let Some(store) = global_settings(cx) {
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                cfg.appearance = next_pref;
            });
        });
    } else {
        apply_native_window_appearance(next_pref, cx);
        refresh_ui_theme(cx);
    }
}

/// Access the global [`UiThemeStore`] entity if initialized.
pub fn global_ui_theme(cx: &App) -> Option<Entity<UiThemeStore>> {
    cx.try_global::<UiThemeGlobal>().map(|g| g.0.clone())
}

/// Read the current live [`UiTheme`] (falling back to `#007AFF` default before init).
pub fn current_ui_theme(cx: &App) -> UiTheme {
    global_ui_theme(cx)
        .map(|s| s.read(cx).theme())
        .unwrap_or_default()
}

/// Access the global [`SettingsStore`] entity if initialized.
pub fn global_settings(cx: &App) -> Option<Entity<SettingsStore>> {
    cx.try_global::<AppSettingsGlobal>().map(|g| g.0.clone())
}

/// Read the active resolved UI [`Lang`] from the global [`SettingsStore`].
pub fn current_lang(cx: &App) -> Lang {
    global_settings(cx)
        .map(|s| s.read(cx).lang())
        .unwrap_or_else(platform::system_language)
}

/// Live UI state machine for Telluma's private-beta auto-updater.
#[derive(Debug, Clone)]
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate { latest_version: String },
    Available(AvailableUpdate),
    Downloading {
        update: AvailableUpdate,
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    ReadyToInstall(StagedUpdate),
    Installing { version: String },
    Error(String),
}

/// Reactive GPUI entity owning the live software-update state across Home and Settings windows.
pub struct UpdateStore {
    state: UpdateUiState,
}

impl UpdateStore {
    fn new() -> Self {
        Self {
            state: UpdateUiState::Idle,
        }
    }

    pub fn state(&self) -> &UpdateUiState {
        &self.state
    }

    fn set_state(&mut self, next: UpdateUiState, cx: &mut Context<Self>) {
        self.state = next;
        cx.notify();
    }
}

/// Global handle to Telluma's live [`UpdateStore`] entity.
#[derive(Clone)]
pub struct UpdateStoreGlobal(pub Entity<UpdateStore>);

impl Global for UpdateStoreGlobal {}

/// Access the global [`UpdateStore`] entity if initialized.
pub fn global_updater(cx: &App) -> Option<Entity<UpdateStore>> {
    cx.try_global::<UpdateStoreGlobal>().map(|g| g.0.clone())
}

/// Initialize the global [`UpdateStore`], prune leftover staging directories, and schedule a
/// silent background update check on launch when enabled and due.
pub fn init_updater(cx: &mut App) -> Entity<UpdateStore> {
    std::thread::spawn(cleanup_stale_update_staging);

    let entity = cx.new(|_| UpdateStore::new());
    cx.set_global(UpdateStoreGlobal(entity.clone()));

    let should_check = global_settings(cx).is_some_and(|store| {
        let upd = &store.read(cx).settings().updates;
        should_auto_check_now(
            upd.auto_check,
            upd.last_checked_epoch_secs,
            unix_now_secs(),
        )
    });
    if should_check {
        cx.defer(|cx| trigger_update_check(true, cx));
    }

    entity
}

/// Check `telluma.app/api/updates` for a newer signed release on a background thread.
///
/// When `silent` is `true`, network/auth errors quietly fall back to `Idle` so startup never
/// interrupts offline work.
pub fn trigger_update_check(silent: bool, cx: &mut App) {
    let Some(store) = global_updater(cx) else {
        return;
    };
    match store.read(cx).state() {
        UpdateUiState::Checking
        | UpdateUiState::Downloading { .. }
        | UpdateUiState::Installing { .. } => return,
        UpdateUiState::ReadyToInstall(_) if silent => return,
        _ => {}
    }

    let access_key = global_settings(cx)
        .map(|s| s.read(cx).settings().updates.access_key.trim().to_string())
        .unwrap_or_default();

    if !silent {
        store.update(cx, |s, cx| s.set_state(UpdateUiState::Checking, cx));
    }

    let cfg = UpdateClientConfig::from_runtime(access_key);
    let (tx, rx) = async_channel::bounded::<Result<UpdateCheckOutcome, UpdateError>>(1);
    std::thread::spawn(move || {
        let res = check_for_update(&cfg);
        let _ = tx.send_blocking(res);
    });

    let weak = store.downgrade();
    cx.spawn(async move |cx| {
        let Ok(result) = rx.recv().await else {
            return;
        };
        let _ = cx.update(|cx| {
            let lang = current_lang(cx);
            if (result.is_ok() || !silent)
                && let Some(settings) = global_settings(cx)
            {
                let now = unix_now_secs();
                settings.update(cx, |s, cx| {
                    s.update_and_save(cx, |cfg| {
                        cfg.updates.last_checked_epoch_secs = now;
                    });
                });
            }
            let mut auto_stage_after = false;
            let _ = weak.update(cx, |s, cx| match result {
                Ok(UpdateCheckOutcome::Available(update)) => {
                    s.set_state(UpdateUiState::Available(update), cx);
                    auto_stage_after = silent
                        && matches!(
                            inspect_current_install_target(),
                            InstallTarget::MacAppBundle(_)
                        );
                }
                Ok(UpdateCheckOutcome::UpToDate { latest_version }) => {
                    if silent {
                        if matches!(s.state(), UpdateUiState::Checking) {
                            s.set_state(UpdateUiState::Idle, cx);
                        }
                    } else {
                        s.set_state(
                            UpdateUiState::UpToDate {
                                latest_version: latest_version.to_string(),
                            },
                            cx,
                        );
                    }
                }
                Err(err) => {
                    if !silent {
                        s.set_state(UpdateUiState::Error(err.localized_message(lang)), cx);
                    }
                }
            });
            if auto_stage_after {
                trigger_update_download_internal(true, cx);
            }
        });
    })
    .detach();
}

enum DownloadEvent {
    Progress(u64, u64),
    Finished(Result<StagedUpdate, UpdateError>),
}

/// Download, SHA-256 + Ed25519 verify, and extract the currently available update in the background.
pub fn trigger_update_download(cx: &mut App) {
    trigger_update_download_internal(false, cx);
}

fn trigger_update_download_internal(silent: bool, cx: &mut App) {
    let Some(store) = global_updater(cx) else {
        return;
    };
    let available = match store.read(cx).state() {
        UpdateUiState::Available(u) => u.clone(),
        _ => return,
    };

    let lang = current_lang(cx);
    match inspect_current_install_target() {
        InstallTarget::ReadOnlyVolume(_) => {
            if !silent {
                store.update(cx, |s, cx| {
                    s.set_state(
                        UpdateUiState::Error(lang.update_err_read_only_volume().into()),
                        cx,
                    );
                });
            }
            return;
        }
        InstallTarget::NotWritable(_) => {
            if !silent {
                store.update(cx, |s, cx| {
                    s.set_state(
                        UpdateUiState::Error(lang.update_err_not_writable().into()),
                        cx,
                    );
                });
            }
            return;
        }
        InstallTarget::MacAppBundle(_) | InstallTarget::DevelopmentBuild => {}
    }

    let access_key = global_settings(cx)
        .map(|s| s.read(cx).settings().updates.access_key.trim().to_string())
        .unwrap_or_default();

    let total_bytes = available.artifact.size.max(1);
    store.update(cx, |s, cx| {
        s.set_state(
            UpdateUiState::Downloading {
                update: available.clone(),
                downloaded_bytes: 0,
                total_bytes,
            },
            cx,
        );
    });

    let cfg = UpdateClientConfig::from_runtime(access_key);
    let staging_parent = updates_staging_base_dir();
    let (tx, rx) = async_channel::unbounded::<DownloadEvent>();
    let available_bg = available.clone();
    std::thread::spawn(move || {
        let tx_prog = tx.clone();
        let res = download_and_stage_update(&cfg, &available_bg, &staging_parent, |done, total| {
            let _ = tx_prog.try_send(DownloadEvent::Progress(done, total));
        });
        let _ = tx.send_blocking(DownloadEvent::Finished(res));
    });

    let weak = store.downgrade();
    let available_fallback = available;
    cx.spawn(async move |cx| {
        while let Ok(ev) = rx.recv().await {
            let done = matches!(ev, DownloadEvent::Finished(_));
            let _ = cx.update(|cx| {
                let lang = current_lang(cx);
                let _ = weak.update(cx, |s, cx| match ev {
                    DownloadEvent::Progress(downloaded_bytes, total_bytes) => {
                        if let UpdateUiState::Downloading { update, .. } = s.state().clone() {
                            s.set_state(
                                UpdateUiState::Downloading {
                                    update,
                                    downloaded_bytes,
                                    total_bytes: total_bytes.max(1),
                                },
                                cx,
                            );
                        }
                    }
                    DownloadEvent::Finished(Ok(staged)) => {
                        s.set_state(UpdateUiState::ReadyToInstall(staged), cx);
                    }
                    DownloadEvent::Finished(Err(err)) => {
                        if silent {
                            // Keep the available update visible without alarming the user on a silent background failure.
                            s.set_state(UpdateUiState::Available(available_fallback.clone()), cx);
                        } else {
                            s.set_state(UpdateUiState::Error(err.localized_message(lang)), cx);
                        }
                    }
                });
            });
            if done {
                break;
            }
        }
    })
    .detach();
}

/// Silently spawn the atomic `.app` swap (without relaunching) when the user exits normally via `⌘Q`
/// and a verified update is already staged and ready.
fn apply_staged_update_on_quit(cx: &mut App) {
    let Some(store) = global_updater(cx) else {
        return;
    };
    let staged = match store.read(cx).state() {
        UpdateUiState::ReadyToInstall(s) => s.clone(),
        _ => return,
    };
    let InstallTarget::MacAppBundle(target_app) = inspect_current_install_target() else {
        return;
    };
    let _ = platform::launch_staged_update_installer(
        &staged.staged_app_path,
        &staged.staging_root,
        &target_app,
        false,
    );
}

/// Flush all open boards, launch the detached atomic `.app` swap helper, and quit so the new
/// version relaunches automatically.
pub fn apply_staged_update_and_restart(cx: &mut App) {
    let Some(store) = global_updater(cx) else {
        return;
    };
    let staged = match store.read(cx).state() {
        UpdateUiState::ReadyToInstall(s) => s.clone(),
        _ => return,
    };

    let lang = current_lang(cx);
    let target_app = match inspect_current_install_target() {
        InstallTarget::MacAppBundle(path) => path,
        InstallTarget::ReadOnlyVolume(_) => {
            store.update(cx, |s, cx| {
                s.set_state(
                    UpdateUiState::Error(lang.update_err_read_only_volume().into()),
                    cx,
                );
            });
            return;
        }
        InstallTarget::NotWritable(_) => {
            store.update(cx, |s, cx| {
                s.set_state(
                    UpdateUiState::Error(lang.update_err_not_writable().into()),
                    cx,
                );
            });
            return;
        }
        InstallTarget::DevelopmentBuild => {
            store.update(cx, |s, cx| {
                s.set_state(
                    UpdateUiState::Error(lang.update_err_dev_build().into()),
                    cx,
                );
            });
            return;
        }
    };

    store.update(cx, |s, cx| {
        s.set_state(
            UpdateUiState::Installing {
                version: staged.version.to_string(),
            },
            cx,
        );
    });

    // Ensure every open canvas flushes unsaved edits before swapping binaries.
    platform::set_cursor_always_hidden(false);
    for handle in cx.windows() {
        if let Some(canvas_win) = handle.downcast::<CanvasView>() {
            let _ = canvas_win.update(cx, |view, window, cx| {
                view.flush_before_close(window, cx);
            });
        }
    }

    match platform::launch_staged_update_installer(
        &staged.staged_app_path,
        &staged.staging_root,
        &target_app,
        true,
    ) {
        Ok(()) => cx.quit(),
        Err(err) => {
            store.update(cx, |s, cx| s.set_state(UpdateUiState::Error(err), cx));
        }
    }
}

/// Open a new Telluma canvas window for `(board, assets, session)`.
pub fn open_canvas_window(
    board: Board,
    assets: AssetStore,
    session: DocumentSession,
    cx: &mut App,
) -> Option<WindowHandle<CanvasView>> {
    let lang = current_lang(cx);
    let initial_title = session.display_title_for(lang);
    let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(initial_title.clone().into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(18.0))),
            }),
            // Keep full native display refresh rate (e.g. 120 FPS ProMotion) even while another
            // window (such as the Presenter console on a secondary screen) holds keyboard focus;
            // GPUI is demand-driven so idle windows still consume zero frames.
            inactive_frame_interval: None,
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&initial_title);
            let view =
                cx.new(|cx| CanvasView::new_with_session(board, assets, session, cx));
            view.update(cx, |v, cx| v.attach_window_observers(window, cx));
            let weak_view = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let closing_id = window.window_handle().window_id();
                let _ = weak_view.update(cx, |v, cx| {
                    v.flush_before_close(window, cx);
                });
                schedule_home_if_no_canvas(Some(closing_id), cx);
                true
            });
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    )
    .ok()
}

fn has_other_canvas_window(excluding: Option<gpui::WindowId>, cx: &App) -> bool {
    cx.windows()
        .into_iter()
        .any(|w| Some(w.window_id()) != excluding && w.downcast::<CanvasView>().is_some())
}

/// When the last open canvas window is closed (red button or `⌘W`), return smoothly to Home
/// instead of leaving the user on an empty desktop.
fn schedule_home_if_no_canvas(excluding: Option<gpui::WindowId>, cx: &mut App) {
    if !has_other_canvas_window(excluding, cx) {
        cx.defer(move |cx| {
            if !has_other_canvas_window(excluding, cx) {
                open_welcome_window(cx);
            }
        });
    }
}

/// Open a fresh empty untitled canvas window (`⌘N`).
pub fn open_new_empty_canvas(cx: &mut App) -> Option<WindowHandle<CanvasView>> {
    let board = Board::empty(TemplateId::Beige);
    let session = DocumentSession::new_draft(0, None);
    open_canvas_window(board, AssetStore::new(), session, cx)
}

/// Open the built-in interactive onboarding guide canvas ("Telluma 使用指南" / "Telluma User Guide") as a draft.
pub fn open_sample_canvas(cx: &mut App) -> Option<WindowHandle<CanvasView>> {
    let lang = current_lang(cx);
    let board = crate::model::sample::guide_board_for(lang);
    let session = DocumentSession::new_draft(0, Some(lang.guide_board_title().into()));
    open_canvas_window(board, AssetStore::new(), session, cx)
}

/// Open an existing `.telluma` file from disk in a Canvas window (focusing an existing window if
/// that exact file is already open) and record it in recents.
pub fn open_canvas_from_path(path: PathBuf, cx: &mut App) -> Result<WindowHandle<CanvasView>, String> {
    let target_canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<CanvasView>() {
            let matches = existing
                .read_with(cx, |view, _| {
                    view.document_path().is_some_and(|p| {
                        std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()) == target_canon
                    })
                })
                .unwrap_or(false);
            if matches {
                let _ = existing.update(cx, |view, window, cx| {
                    view.reload_if_changed_on_disk(window, cx);
                    window.activate_window();
                });
                return Ok(existing);
            }
        }
    }

    let archive = load_archive(&path).map_err(|e| e.to_string())?;
    let step_count = archive.board.steps.len();
    let is_draft = is_draft_path(&path);
    let session = if is_draft {
        let label = global_settings(cx)
            .and_then(|s| s.read(cx).settings().draft_label_for(&path));
        DocumentSession::open_existing_draft(path.clone(), label, 0)
    } else {
        DocumentSession::from_file(path.clone(), 0)
    };

    if let Some(store) = global_settings(cx) {
        let draft_label = session.draft_label.clone();
        let display_name = session.display_title();
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                if is_draft {
                    cfg.record_draft(path, draft_label, step_count);
                } else {
                    cfg.record_recent_file(path, display_name, step_count);
                }
            });
        });
    }

    let lang = current_lang(cx);
    open_canvas_window(archive.board, archive.assets, session, cx)
        .ok_or_else(|| lang.err_open_canvas_window().to_string())
}

/// Permanently delete a managed draft `.telluma` file from disk, closing any open window editing
/// it (without flushing it back to disk) and removing it from `SettingsStore`.
pub fn delete_draft_by_path(path: &Path, cx: &mut App) -> Result<(), String> {
    let target_canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<CanvasView>() {
            let matches = existing
                .read_with(cx, |view, _| {
                    view.document_path().is_some_and(|p| {
                        std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()) == target_canon
                    })
                })
                .unwrap_or(false);
            if matches {
                let _ = existing.update(cx, |view, window, _| {
                    view.discard_without_saving();
                    window.remove_window();
                });
            }
        }
    }

    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        return Err(current_lang(cx).err_delete_draft_failed(&err.to_string()));
    }

    if let Some(store) = global_settings(cx) {
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                cfg.remove_recent_file(path);
            });
        });
    }
    Ok(())
}

/// Remove a saved file shortcut from the recent list without deleting the user's file on disk.
pub fn remove_recent_entry(path: &Path, cx: &mut App) {
    if let Some(store) = global_settings(cx) {
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                cfg.remove_recent_file(path);
            });
        });
    }
}

/// Close the Welcome window if it is currently open (e.g. after opening a file from Finder).
pub fn close_welcome_window(cx: &mut App) {
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<WelcomeView>() {
            let _ = existing.update(cx, |_, window, _| {
                window.remove_window();
            });
        }
    }
}

/// Open (or focus existing) Welcome window (`880 × 560` per `docs/app-shell.md`).
pub fn open_welcome_window(cx: &mut App) {
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<WelcomeView>() {
            let _ = existing.update(cx, |view, window, cx| {
                view.refresh_recents(cx);
                window.activate_window();
            });
            return;
        }
    }

    let bounds = Bounds::centered(None, size(px(880.0), px(560.0)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Telluma".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(16.0))),
            }),
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(WelcomeView::new);
            window
                .observe_window_appearance(|_, cx| {
                    refresh_ui_theme(cx);
                })
                .detach();
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    );
}

/// Open (or focus existing) singleton Settings window (`720 × 640`, `⌘,` per `docs/app-shell.md`).
pub fn open_settings_window(tab: SettingsTab, cx: &mut App) {
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<SettingsView>() {
            let _ = existing.update(cx, |view, window, cx| {
                view.set_tab(tab, window, cx);
                window.activate_window();
            });
            return;
        }
    }

    let lang = current_lang(cx);
    let title = tab.title(lang);
    let bounds = Bounds::centered(None, size(px(720.0), px(640.0)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(16.0))),
            }),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(title);
            let view = cx.new(|cx| SettingsView::new(tab, cx));
            window
                .observe_window_appearance(|_, cx| {
                    refresh_ui_theme(cx);
                })
                .detach();
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    );
}

/// Open (or focus existing) singleton Changelog / What's New window (`560 × 620`).
pub fn open_changelog_window(mode: ChangelogOpenMode, cx: &mut App) {
    for handle in cx.windows() {
        if let Some(existing) = handle.downcast::<ChangelogView>() {
            let _ = existing.update(cx, |view, window, cx| {
                view.set_mode(mode, window, cx);
                window.activate_window();
            });
            return;
        }
    }

    let lang = current_lang(cx);
    let title = match &mode {
        ChangelogOpenMode::Upgraded { .. } => {
            lang.changelog_updated_title(current_app_version_str())
        }
        ChangelogOpenMode::Manual => lang.changelog_window_title().to_string(),
    };
    let bounds = Bounds::centered(None, size(px(560.0), px(620.0)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone().into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(16.0))),
            }),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&title);
            let view = cx.new(|cx| ChangelogView::new(mode, cx));
            window
                .observe_window_appearance(|_, cx| {
                    refresh_ui_theme(cx);
                })
                .detach();
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    );
}

/// Show the What's New window once after upgrading to a newer version (never on fresh installs or
/// when the user double-clicked a `.telluma` file to open it directly).
pub fn maybe_show_whats_new_on_launch(opened_requested_files: bool, cx: &mut App) {
    let Some(store) = global_settings(cx) else {
        return;
    };
    let (existed_on_disk, last_seen_version) = {
        let read = store.read(cx);
        (
            read.existed_on_disk(),
            read.settings().updates.last_seen_version.clone(),
        )
    };
    let current = current_app_version_str();
    match decide_whats_new_on_launch(existed_on_disk, &last_seen_version, current) {
        WhatsNewCheck::Silent => {
            if last_seen_version.trim() != current {
                store.update(cx, |s, cx| {
                    s.update_and_save(cx, |cfg| {
                        cfg.updates.last_seen_version = current.to_string();
                    });
                });
            }
        }
        WhatsNewCheck::ShowUpgrade { previous_version } => {
            if opened_requested_files {
                return;
            }
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.updates.last_seen_version = current.to_string();
                });
            });
            cx.defer(move |cx| {
                open_changelog_window(ChangelogOpenMode::Upgraded { previous_version }, cx);
            });
        }
    }
}
