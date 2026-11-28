//! GPUI views and interactive window components.

pub mod app_state;
pub mod canvas;
pub mod card_cache;
pub mod changelog_window;
pub mod edge;
pub mod edit_chrome;
pub mod icons;
pub mod inline_editor;
pub mod node;
pub mod order_panel;
pub mod play_anim;
pub mod play_hud;
pub mod presenter;
pub mod settings_window;
pub mod text_field;
pub mod thumbnail;
pub mod tooltip;
pub mod welcome;

pub use app_state::{
    CheckForUpdates, CloseActiveWindow, OpenChangelog, OpenSettings, OpenWelcome, QuitApp,
    UpdateStore, UpdateUiState, apply_staged_update_and_restart, close_welcome_window,
    current_ui_theme, global_ui_theme, global_updater, init_app_settings, init_ui_theme,
    init_updater, maybe_show_whats_new_on_launch, open_canvas_from_path, open_canvas_window,
    open_changelog_window, open_new_empty_canvas, open_sample_canvas, open_settings_window,
    open_welcome_window, register_app_shell_keybindings, sync_app_menus, trigger_update_check,
    trigger_update_download,
};
pub use canvas::{CanvasView, register_canvas_keybindings};
pub use changelog_window::{ChangelogOpenMode, ChangelogView};
pub use settings_window::{SettingsTab, SettingsView};
pub use welcome::{WelcomeView, register_welcome_keybindings};
