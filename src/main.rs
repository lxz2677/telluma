//! Telluma application entry point.

use gpui::App;

use telluma::ui::{
    init_app_settings, init_ui_theme, open_canvas_from_path, open_welcome_window,
    register_app_shell_keybindings, register_canvas_keybindings, register_welcome_keybindings,
    sync_app_menus,
};

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        telluma::platform::install_app_icon();
        let settings_store = init_app_settings(cx);
        let _theme_store = init_ui_theme(cx);

        register_app_shell_keybindings(cx);
        register_welcome_keybindings(cx);
        register_canvas_keybindings(cx);
        sync_app_menus(cx);

        // macOS Keynote/Pages convention (`docs/app-shell.md`): reopen the last active board when
        // enabled and still present on disk; otherwise present the Welcome window.
        let reopen_path = settings_store
            .read(cx)
            .settings()
            .startup_reopen_path()
            .map(std::path::Path::to_path_buf);

        let opened_last = reopen_path.is_some_and(|p| open_canvas_from_path(p, cx).is_ok());
        if !opened_last {
            open_welcome_window(cx);
        }

        cx.activate(true);
    });
}
