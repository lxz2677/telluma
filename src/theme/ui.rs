//! Fixed neutral App Chrome tokens (independent of canvas templates).
//!
//! Accent color is injected from the OS (`NSColor.controlAccentColor` on macOS) and falls back
//! to `#007AFF`. Accent is reserved strictly for selection, focus, primary actions, and active state.

use gpui::Hsla;

use super::{hex, hex_alpha};

/// Default macOS system blue fallback when reading the OS accent color is unavailable.
pub const DEFAULT_ACCENT_HEX: u32 = 0x007AFF;

/// App Chrome color and geometry tokens (`docs/ui-and-templates.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTheme {
    /// Active selection/focus accent color (read from OS; fallback `#007AFF`).
    pub accent: Hsla,
    /// Panel, menu, and button fill (`#ffffff`).
    pub panel: Hsla,
    /// Settings window and welcome right-pane background (`#f5f5f7`).
    pub window_bg: Hsla,
    /// 1px border for panels and buttons (`rgba(0,0,0,0.10)`).
    pub border: Hsla,
    /// Hairline divider (`rgba(0,0,0,0.08)`).
    pub separator: Hsla,
    /// Subtle hover / light pill fill (`rgba(0,0,0,0.05)`).
    pub hover: Hsla,
    /// Pressed toggle button fill (`rgba(0,0,0,0.07)`).
    pub pressed: Hsla,
    /// Primary UI text (`#1d1d1f`).
    pub text: Hsla,
    /// Secondary UI text (`#6e6e73`).
    pub text_2: Hsla,
    /// Shortcut hints and captions (`#8e8e93`).
    pub text_3: Hsla,
    /// Disabled text (`#aeaeb2`).
    pub disabled_text: Hsla,
    /// Drag-handle dots (`#c7c7cc`).
    pub drag_handle: Hsla,
    /// Dark floating toolbar and toast fill (`#1d1d1f`).
    pub toolbar_dark: Hsla,
    /// Active button and divider inside the floating toolbar (`#3a3a3c`).
    pub toolbar_active: Hsla,
    /// Field / segmented control fill inside the floating toolbar (`#2c2c2e`).
    pub toolbar_field: Hsla,
    /// Secondary text inside the floating toolbar (`#98989d`).
    pub toolbar_text_2: Hsla,
    /// Unselected step-order badge fill (`#48484a`).
    pub badge: Hsla,
    /// Alignment snap guide color (translucent OS accent, template-independent).
    pub guide: Hsla,
    /// Enabled switch tint (`#34C759`).
    pub switch_on: Hsla,
    /// Completed progress dot on the playback HUD (`#8e8e93`).
    pub progress_done: Hsla,
    /// Remaining progress dot on the playback HUD (`#d1d1d6`).
    pub progress_todo: Hsla,

    // Corner radii (screen px).
    pub panel_radius: f32,
    pub menu_radius: f32,
    pub toolbar_radius: f32,
    pub button_radius: f32,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::with_accent(hex(DEFAULT_ACCENT_HEX))
    }
}

impl UiTheme {
    /// Construct the neutral v1 App Chrome theme with the provided system accent color.
    pub fn with_accent(accent: Hsla) -> Self {
        Self {
            accent,
            panel: hex(0xffffff),
            window_bg: hex(0xf5f5f7),
            border: hex_alpha(0x000000, 0.10),
            separator: hex_alpha(0x000000, 0.08),
            hover: hex_alpha(0x000000, 0.05),
            pressed: hex_alpha(0x000000, 0.07),
            text: hex(0x1d1d1f),
            text_2: hex(0x6e6e73),
            text_3: hex(0x8e8e93),
            disabled_text: hex(0xaeaeb2),
            drag_handle: hex(0xc7c7cc),
            toolbar_dark: hex(0x1d1d1f),
            toolbar_active: hex(0x3a3a3c),
            toolbar_field: hex(0x2c2c2e),
            toolbar_text_2: hex(0x98989d),
            badge: hex(0x48484a),
            guide: accent.opacity(0.55),
            switch_on: hex(0x34c759),
            progress_done: hex(0x8e8e93),
            progress_todo: hex(0xd1d1d6),
            panel_radius: 12.0,
            menu_radius: 10.0,
            toolbar_radius: 10.0,
            button_radius: 8.0,
        }
    }

    /// Subtle accent tint used for the active tool button (12% opacity).
    pub fn accent_soft_bg(&self) -> Hsla {
        self.accent.opacity(0.12)
    }

    /// Accent tint for the active row in the playback order panel.
    pub fn accent_row_bg(&self) -> Hsla {
        self.accent.opacity(0.08)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ui_theme_uses_fallback_accent_and_supports_override() {
        let default_ui = UiTheme::default();
        assert_eq!(default_ui.accent, hex(DEFAULT_ACCENT_HEX));

        let purple = hex(0xaf52de);
        let custom = UiTheme::with_accent(purple);
        assert_eq!(custom.accent, purple);
        // Neutral chrome stays identical regardless of accent color.
        assert_eq!(custom.panel, default_ui.panel);
        assert_eq!(custom.toolbar_dark, default_ui.toolbar_dark);
    }
}
