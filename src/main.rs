//! Telluma application entry point.

use std::path::PathBuf;

use gpui::App;

use telluma::engine::parse_open_url_to_path;
use telluma::ui::{
    close_welcome_window, init_app_settings, init_ui_theme, init_updater,
    maybe_show_whats_new_on_launch, open_canvas_from_path, open_welcome_window,
    register_app_shell_keybindings, register_canvas_keybindings, register_welcome_keybindings,
    sync_app_menus,
};

fn is_running_inside_app_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .is_some_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
}

fn collect_cli_board_paths() -> Vec<PathBuf> {
    std::env::args_os()
        .skip(1)
        .filter_map(|arg| arg.to_str().and_then(parse_open_url_to_path))
        .collect()
}

fn open_requested_boards(paths: Vec<PathBuf>, cx: &mut App) -> bool {
    let mut opened_any = false;
    for path in paths {
        if open_canvas_from_path(path, cx).is_ok() {
            opened_any = true;
        }
    }
    if opened_any {
        close_welcome_window(cx);
        cx.activate(true);
    }
    opened_any
}

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--mcp") {
        telluma::mcp::run_stdio_server();
        return;
    }

    telluma::platform::cleanup_stale_video_temp_files();

    let (open_url_tx, open_url_rx) = async_channel::unbounded::<Vec<PathBuf>>();

    let app = gpui_platform::application();
    app.on_open_urls(move |urls| {
        let paths: Vec<PathBuf> = urls
            .iter()
            .filter_map(|raw| parse_open_url_to_path(raw))
            .collect();
        if !paths.is_empty() {
            let _ = open_url_tx.try_send(paths);
        }
    });
    app.on_reopen(|cx: &mut App| {
        if cx.windows().is_empty() {
            open_welcome_window(cx);
        }
        cx.activate(true);
    });

    app.run(move |cx: &mut App| {
        if !is_running_inside_app_bundle() {
            telluma::platform::install_app_icon();
        }
        let settings_store = init_app_settings(cx);
        let _theme_store = init_ui_theme(cx);
        let _updater_store = init_updater(cx);

        register_app_shell_keybindings(cx);
        register_welcome_keybindings(cx);
        register_canvas_keybindings(cx);
        sync_app_menus(cx);

        // Drain any `.telluma` files passed via CLI or queued before `finish_launching`.
        let mut initial_paths = collect_cli_board_paths();
        while let Ok(batch) = open_url_rx.try_recv() {
            initial_paths.extend(batch);
        }

        let opened_requested = open_requested_boards(initial_paths, cx);

        if !opened_requested {
            // macOS Keynote/Pages convention (`docs/app-shell.md`): reopen the last active board
            // when enabled and still present on disk; otherwise present the Welcome window.
            let reopen_path = settings_store
                .read(cx)
                .settings()
                .startup_reopen_path()
                .map(std::path::Path::to_path_buf);

            let opened_last = reopen_path.is_some_and(|p| open_canvas_from_path(p, cx).is_ok());
            if !opened_last {
                open_welcome_window(cx);
            }
        }

        maybe_show_whats_new_on_launch(opened_requested, cx);

        // Handle Finder double-clicks / "Open With" / Dock drops while Telluma is running
        // (and cold-launch `application:openURLs:` events delivered right after launch).
        cx.spawn(async move |cx| {
            while let Ok(paths) = open_url_rx.recv().await {
                let _ = cx.update(|cx| {
                    open_requested_boards(paths, cx);
                });
            }
        })
        .detach();

        cx.activate(true);
    });
}
