//! Neutral App Chrome tokens (light & dark, independent of canvas template style).
//!
//! Accent color is injected from the OS (`NSColor.controlAccentColor` on macOS) and falls back
//! to `#007AFF`. Accent is reserved strictly for selection, focus, primary actions, and active state.

use gpui::Hsla;

use crate::model::ThemeMode;

use super::{hex, hex_alpha};

/// Default macOS system blue fallback when reading the OS accent color is unavailable.
pub const DEFAULT_ACCENT_HEX: u32 = 0x007AFF;

/// App Chrome color and geometry tokens (`docs/ui-and-templates.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTheme {
    /// Active resolved light/dark theme mode.
    pub mode: ThemeMode,
    /// Active selection/focus accent color (read from OS; fallback `#007AFF`).
    pub accent: Hsla,
    /// Panel, menu, card, and button fill (`#ffffff` light / `#262629` dark).
    pub panel: Hsla,
    /// Settings window and welcome right-pane background (`#f5f5f7` light / `#1c1c1e` dark).
    pub window_bg: Hsla,
    /// Elevated control fill for active segmented items and text inputs (`#ffffff` light / `#3a3a3c` dark).
    pub control_bg: Hsla,
    /// Translucent floating pill background over canvas (e.g. signature hover/hidden pill).
    pub canvas_pill_bg: Hsla,
    /// Modal overlay backdrop scrim.
    pub backdrop: Hsla,
    /// 1px border for panels and buttons.
    pub border: Hsla,
    /// Hairline divider.
    pub separator: Hsla,
    /// Subtle hover / light pill fill.
    pub hover: Hsla,
    /// Pressed toggle button fill.
    pub pressed: Hsla,
    /// Primary UI text.
    pub text: Hsla,
    /// Secondary UI text.
    pub text_2: Hsla,
    /// Shortcut hints and captions.
    pub text_3: Hsla,
    /// Disabled text.
    pub disabled_text: Hsla,
    /// Drag-handle dots.
    pub drag_handle: Hsla,
    /// Dark floating toolbar and toast fill.
    pub toolbar_dark: Hsla,
    /// Subtle rim border for dark floating toolbars and toasts (keeps contrast on dark canvas).
    pub toolbar_border: Hsla,
    /// Active button and divider inside the floating toolbar.
    pub toolbar_active: Hsla,
    /// Field / segmented control fill inside the floating toolbar.
    pub toolbar_field: Hsla,
    /// Secondary text inside the floating toolbar.
    pub toolbar_text_2: Hsla,
    /// Unselected step-order badge fill.
    pub badge: Hsla,
    /// Alignment snap guide color (translucent OS accent, template-independent).
    pub guide: Hsla,
    /// Enabled switch tint (`#34C759` light / `#30D158` dark).
    pub switch_on: Hsla,
    /// Destructive action / error foreground color.
    pub danger: Hsla,
    /// Subtle error banner background.
    pub danger_bg: Hsla,
    /// Subtle error banner border.
    pub danger_border: Hsla,
    /// Positive / configured status foreground color.
    pub success: Hsla,
    /// Completed progress dot on the playback HUD.
    pub progress_done: Hsla,
    /// Remaining progress dot on the playback HUD.
    pub progress_todo: Hsla,

    // Corner radii (screen px).
    pub panel_radius: f32,
    pub menu_radius: f32,
    pub toolbar_radius: f32,
    pub button_radius: f32,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::new(hex(DEFAULT_ACCENT_HEX), ThemeMode::Light)
    }
}

impl UiTheme {
    /// Construct the neutral light App Chrome theme with the provided system accent color.
    pub fn with_accent(accent: Hsla) -> Self {
        Self::new(accent, ThemeMode::Light)
    }

    /// Construct the neutral App Chrome theme for `(accent, mode)`.
    pub fn new(accent: Hsla, mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self {
                mode,
                accent,
                panel: hex(0xffffff),
                window_bg: hex(0xf5f5f7),
                control_bg: hex(0xffffff),
                canvas_pill_bg: hex_alpha(0xffffff, 0.72),
                backdrop: hex_alpha(0x000000, 0.18),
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
                toolbar_border: hex_alpha(0xffffff, 0.08),
                toolbar_active: hex(0x3a3a3c),
                toolbar_field: hex(0x2c2c2e),
                toolbar_text_2: hex(0x98989d),
                badge: hex(0x48484a),
                guide: accent.opacity(0.55),
                switch_on: hex(0x34c759),
                danger: hex(0xd93838),
                danger_bg: hex(0xfff1f0),
                danger_border: hex(0xffccc7),
                success: hex(0x1f7a4c),
                progress_done: hex(0x8e8e93),
                progress_todo: hex(0xd1d1d6),
                panel_radius: 12.0,
                menu_radius: 10.0,
                toolbar_radius: 10.0,
                button_radius: 8.0,
            },
            ThemeMode::Dark => Self {
                mode,
                accent,
                panel: hex(0x262629),
                window_bg: hex(0x1c1c1e),
                control_bg: hex(0x3a3a3c),
                canvas_pill_bg: hex_alpha(0x28282b, 0.82),
                backdrop: hex_alpha(0x000000, 0.48),
                border: hex_alpha(0xffffff, 0.12),
                separator: hex_alpha(0xffffff, 0.08),
                hover: hex_alpha(0xffffff, 0.08),
                pressed: hex_alpha(0xffffff, 0.14),
                text: hex(0xf5f5f7),
                text_2: hex(0xaeaeb2),
                text_3: hex(0x8e8e93),
                disabled_text: hex(0x636366),
                drag_handle: hex(0x555558),
                toolbar_dark: hex(0x2c2c2e),
                toolbar_border: hex_alpha(0xffffff, 0.15),
                toolbar_active: hex(0x48484a),
                toolbar_field: hex(0x3a3a3c),
                toolbar_text_2: hex(0xaeaeb2),
                badge: hex(0x5a5a5e),
                guide: accent.opacity(0.65),
                switch_on: hex(0x30d158),
                danger: hex(0xff6961),
                danger_bg: hex_alpha(0xff453a, 0.16),
                danger_border: hex_alpha(0xff453a, 0.36),
                success: hex(0x4cd98a),
                progress_done: hex(0xaeaeb2),
                progress_todo: hex(0x48484a),
                panel_radius: 12.0,
                menu_radius: 10.0,
                toolbar_radius: 10.0,
                button_radius: 8.0,
            },
        }
    }

    pub const fn is_dark(&self) -> bool {
        self.mode.is_dark()
    }

    /// Subtle accent tint used for the active tool button (12% light / 20% dark).
    pub fn accent_soft_bg(&self) -> Hsla {
        self.accent.opacity(if self.is_dark() { 0.22 } else { 0.12 })
    }

    /// Accent tint for the active row in the playback order panel.
    pub fn accent_row_bg(&self) -> Hsla {
        self.accent.opacity(if self.is_dark() { 0.16 } else { 0.08 })
    }

    /// Frosted-glass surface for Compact Presenter window matching the active Light/Dark theme.
    pub fn presenter_glass_bg(&self) -> Hsla {
        self.panel.opacity(if self.is_dark() { 0.78 } else { 0.74 })
    }

    /// Elevated translucent toolbar surface overlaid inside Compact Presenter on hover.
    pub fn presenter_toolbar_glass_bg(&self) -> Hsla {
        self.panel.opacity(0.92)
    }

    /// Always-dark opaque obsidian HUD palette for the Compact floating teleprompter bar.
    ///
    /// Designed to blend into the top bezel / camera area without facial screen glare, with zero
    /// compositor blur overhead (`WindowBackgroundAppearance::Opaque`) and identical rendering
    /// across macOS and Windows.
    pub fn compact_prompter_hud(&self) -> Self {
        // Lift dark accents slightly so active highlights and the 2px progress line stay crisp on obsidian.
        let mut hud_accent = self.accent;
        hud_accent.l = hud_accent.l.max(0.60);
        hud_accent.s = hud_accent.s.max(0.70);

        let mut theme = Self::new(hud_accent, ThemeMode::Dark);
        theme.panel = hex(0x0b0c10);
        theme.window_bg = hex(0x13151b);
        theme.control_bg = hex_alpha(0xffffff, 0.08);
        theme.border = hex_alpha(0xffffff, 0.12);
        theme.separator = hex_alpha(0xffffff, 0.08);
        theme.hover = hex_alpha(0xffffff, 0.11);
        theme.pressed = hex_alpha(0xffffff, 0.17);
        theme.text = hex(0xf5f6f8);
        theme.text_2 = hex_alpha(0xe5e7eb, 0.78);
        theme.text_3 = hex_alpha(0xcbd5e1, 0.56);
        theme
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_ui_theme_uses_fallback_accent_and_supports_override_and_dark_mode() {
        let default_ui = UiTheme::default();
        assert_eq!(default_ui.accent, hex(DEFAULT_ACCENT_HEX));
        assert!(!default_ui.is_dark());

        let purple = hex(0xaf52de);
        let custom = UiTheme::with_accent(purple);
        assert_eq!(custom.accent, purple);
        assert_eq!(custom.panel, default_ui.panel);
        assert_eq!(custom.toolbar_dark, default_ui.toolbar_dark);

        let dark = UiTheme::new(purple, ThemeMode::Dark);
        assert!(dark.is_dark());
        assert_eq!(dark.accent, purple);
        assert!(dark.window_bg.l < 0.2);
        assert!(dark.text.l > 0.85);

        let light_glass = default_ui.presenter_glass_bg();
        let dark_glass = dark.presenter_glass_bg();
        let light_bar = default_ui.presenter_toolbar_glass_bg();
        let dark_bar = dark.presenter_toolbar_glass_bg();
        assert!(light_glass.l > 0.9 && light_glass.a < 0.85);
        assert!(dark_glass.l < 0.25 && dark_glass.a < 0.85);
        assert!(light_bar.l > 0.9 && light_bar.a > 0.85);
        assert!(dark_bar.l < 0.25 && dark_bar.a > 0.85);

        let hud = default_ui.compact_prompter_hud();
        assert!(hud.is_dark());
        assert_eq!(hud.panel.a, 1.0);
        assert!(hud.panel.l < 0.08);
        assert!(hud.text.l > 0.92);
        assert!(hud.accent.l >= 0.60);
    }
}
