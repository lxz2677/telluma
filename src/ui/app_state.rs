//! Shared GPUI application settings store and multi-window coordinator (Canvas, Welcome, Settings).

use std::path::PathBuf;

use gpui::{
    App, Bounds, Context, Entity, Focusable, Global, KeyBinding, Menu, MenuItem, OsAction,
    PathPromptOptions, SystemMenuType, TitlebarOptions, WindowBounds, WindowHandle, WindowOptions,
    actions, point, prelude::*, px, size,
};

use crate::engine::{AssetStore, DocumentSession, load_archive, settings_file_path};
use crate::model::{AppSettings, Board, TemplateId};
use crate::platform;
use crate::theme::UiTheme;

use super::canvas::{
    CanvasView, EditDelete, EditPaste, EditRedo, EditUndo, ExportHtml, FitToWindow, NewBoard,
    OpenBoard, PlayFromSelected, PlayFromStart, RenameBoard, ResizeMax16By9, SaveBoard,
    SaveBoardAs, SelectAll, ToggleFullscreen, ToggleOrderPanel, ZoomIn, ZoomOut,
};
use super::settings_window::{SettingsTab, SettingsView};
use super::welcome::WelcomeView;

actions!(
    app_shell,
    [
        QuitApp,
        OpenSettings,
        OpenWelcome,
        OpenGuide,
        ToggleShortcuts,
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

/// Register global app-shell keybindings (`⌘Q`, `⌘,`, `⌘/`, `⌘W`) and menu-bar fallback handlers.
pub fn register_app_shell_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", QuitApp, None),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new("cmd-/", ToggleShortcuts, None),
        KeyBinding::new("cmd-w", CloseActiveWindow, None),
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
        cx.quit();
    });
    cx.on_action(|_: &OpenSettings, cx| {
        open_settings_window(SettingsTab::General, cx);
    });
    cx.on_action(|_: &OpenWelcome, cx| {
        open_welcome_window(cx);
    });
    cx.on_action(|_: &OpenGuide, cx| {
        let _ = open_sample_canvas(cx);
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
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开 Telluma 画布".into()),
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
                    cfg.recent_files.clear();
                    cfg.last_opened_path = None;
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
    let recents = global_settings(cx)
        .map(|s| s.read(cx).settings().recent_files.clone())
        .unwrap_or_default();

    let mut recent_items: Vec<MenuItem> = Vec::new();
    for (idx, entry) in recents.iter().take(10).enumerate() {
        let item = match idx {
            0 => MenuItem::action(entry.name.clone(), OpenRecent0),
            1 => MenuItem::action(entry.name.clone(), OpenRecent1),
            2 => MenuItem::action(entry.name.clone(), OpenRecent2),
            3 => MenuItem::action(entry.name.clone(), OpenRecent3),
            4 => MenuItem::action(entry.name.clone(), OpenRecent4),
            5 => MenuItem::action(entry.name.clone(), OpenRecent5),
            6 => MenuItem::action(entry.name.clone(), OpenRecent6),
            7 => MenuItem::action(entry.name.clone(), OpenRecent7),
            8 => MenuItem::action(entry.name.clone(), OpenRecent8),
            _ => MenuItem::action(entry.name.clone(), OpenRecent9),
        };
        recent_items.push(item);
    }
    if !recent_items.is_empty() {
        recent_items.push(MenuItem::separator());
    }
    recent_items.push(MenuItem::action("清除最近列表", ClearRecentFiles).disabled(recents.is_empty()));

    cx.set_menus(vec![
        Menu::new("Telluma").items([
            MenuItem::action("Welcome", OpenWelcome),
            MenuItem::separator(),
            MenuItem::action("设置…", OpenSettings),
            MenuItem::separator(),
            MenuItem::os_submenu("服务", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("退出 Telluma", QuitApp),
        ]),
        Menu::new("文件").items([
            MenuItem::action("新建画布", NewBoard),
            MenuItem::action("打开…", OpenBoard),
            MenuItem::submenu(Menu::new("打开最近").items(recent_items)),
            MenuItem::separator(),
            MenuItem::action("关闭", CloseActiveWindow),
            MenuItem::action("存储", SaveBoard),
            MenuItem::action("另存为…", SaveBoardAs),
            MenuItem::action("重命名…", RenameBoard),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("导出为").items([
                MenuItem::action("HTML 演示…", ExportHtml),
            ])),
        ]),
        Menu::new("编辑").items([
            MenuItem::os_action("撤销", EditUndo, OsAction::Undo),
            MenuItem::os_action("重做", EditRedo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("粘贴", EditPaste, OsAction::Paste),
            MenuItem::action("删除", EditDelete),
            MenuItem::os_action("全选", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("显示").items([
            MenuItem::action("放大", ZoomIn),
            MenuItem::action("缩小", ZoomOut),
            MenuItem::action("适合窗口", FitToWindow),
            MenuItem::separator(),
            MenuItem::action("显示 / 隐藏播放顺序", ToggleOrderPanel),
            MenuItem::separator(),
            MenuItem::action("调整为最大 16:9", ResizeMax16By9),
            MenuItem::action("进入 / 退出全屏", ToggleFullscreen),
        ]),
        Menu::new("播放").items([
            MenuItem::action("从第一步播放", PlayFromStart),
            MenuItem::action("从选中处播放", PlayFromSelected),
        ]),
        Menu::new("窗口").items([MenuItem::action("欢迎窗口", OpenWelcome)]),
        Menu::new("帮助").items([
            MenuItem::action("使用指南", OpenGuide),
            MenuItem::action("快捷键", ToggleShortcuts),
        ]),
    ]);
}

/// Reactive GPUI entity owning persisted [`AppSettings`].
pub struct SettingsStore {
    settings: AppSettings,
    path: PathBuf,
}

impl SettingsStore {
    pub fn load() -> Self {
        let path = settings_file_path();
        let settings = AppSettings::load_from_path(&path);
        Self { settings, path }
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    pub fn update_and_save(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AppSettings)) {
        let prev = self.settings.clone();
        f(&mut self.settings);
        if self.settings != prev {
            let recents_changed = self.settings.recent_files != prev.recent_files;
            let _ = self.settings.save_to_path(&self.path);
            cx.notify();
            if recents_changed {
                cx.defer(|cx| sync_app_menus(cx));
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

/// Reactive GPUI entity owning the live [`UiTheme`] driven by the OS system accent color.
pub struct UiThemeStore {
    theme: UiTheme,
}

impl UiThemeStore {
    fn from_system() -> Self {
        let theme = platform::system_accent_color()
            .map(UiTheme::with_accent)
            .unwrap_or_default();
        Self { theme }
    }

    pub fn theme(&self) -> UiTheme {
        self.theme
    }

    pub fn refresh_from_system(&mut self, cx: &mut Context<Self>) {
        let next = platform::system_accent_color()
            .map(UiTheme::with_accent)
            .unwrap_or_default();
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

/// Initialize the live OS-accent [`UiThemeStore`] and subscribe to system accent-color changes.
pub fn init_ui_theme(cx: &mut App) -> Entity<UiThemeStore> {
    let entity = cx.new(|_| UiThemeStore::from_system());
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

/// Open a new Telluma canvas window for `(board, assets, session)`.
pub fn open_canvas_window(
    board: Board,
    assets: AssetStore,
    session: DocumentSession,
    cx: &mut App,
) -> Option<WindowHandle<CanvasView>> {
    let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(session.display_title().into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(18.0))),
            }),
            ..Default::default()
        },
        move |window, cx| {
            let initial_title = session.display_title();
            window.set_window_title(&initial_title);
            let view =
                cx.new(|cx| CanvasView::new_with_session(board, assets, session, cx));
            view.update(cx, |v, cx| v.attach_window_observers(window, cx));
            let weak_view = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let _ = weak_view.update(cx, |v, cx| {
                    v.flush_before_close(window, cx);
                });
                true
            });
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    )
    .ok()
}

/// Open a fresh empty untitled canvas window (`⌘N`).
pub fn open_new_empty_canvas(cx: &mut App) -> Option<WindowHandle<CanvasView>> {
    let board = Board::empty(TemplateId::Beige);
    let session = DocumentSession::new_draft(0, None);
    open_canvas_window(board, AssetStore::new(), session, cx)
}

/// Open the built-in interactive onboarding guide canvas ("Telluma 使用指南") as a draft.
pub fn open_sample_canvas(cx: &mut App) -> Option<WindowHandle<CanvasView>> {
    let board = crate::model::sample::guide_board();
    let session = DocumentSession::new_draft(0, Some("Telluma 使用指南".into()));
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
                let _ = existing.update(cx, |_, window, _| {
                    window.activate_window();
                });
                return Ok(existing);
            }
        }
    }

    let archive = load_archive(&path).map_err(|e| e.to_string())?;
    let step_count = archive.board.steps.len();
    let session = DocumentSession::from_file(path.clone(), 0);
    let display_name = session.display_title();

    if let Some(store) = global_settings(cx) {
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                cfg.record_recent_file(path, display_name, step_count);
            });
        });
    }

    open_canvas_window(archive.board, archive.assets, session, cx)
        .ok_or_else(|| "无法打开画布窗口".to_string())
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

    let bounds = Bounds::centered(None, size(px(720.0), px(640.0)), cx);
    let _ = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(tab.title().into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.0), px(16.0))),
            }),
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(tab.title());
            let view = cx.new(|cx| SettingsView::new(tab, cx));
            window.focus(&view.focus_handle(cx), cx);
            view
        },
    );
}
