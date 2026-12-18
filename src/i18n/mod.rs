//! Internationalization (i18n) core for Telluma — Simplified Chinese (`Zh`) & idiomatic English (`En`).
//!
//! Pure-logic module with zero GPUI dependency:
//! - Persisted preference: [`LanguagePreference`] (`System` default, `Zh`, `En`).
//! - Resolved active language: [`Lang`] (`Zh` or `En`).
//! - Compile-time exhaustive translation methods on [`Lang`]: existing Chinese copy is preserved
//!   verbatim, while English copy follows native macOS HIG & creative-tool conventions rather than
//!   literal word-for-word translation.

mod canvas;
mod menu;
mod settings;

use serde::{Deserialize, Serialize};

/// Persisted user language preference stored in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguagePreference {
    /// Follow the operating system's preferred language (default).
    #[default]
    System,
    /// Simplified Chinese (`简体中文`).
    Zh,
    /// English.
    En,
}

/// Active resolved UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    Zh,
    En,
}

impl Lang {
    /// Parse a BCP-47 / POSIX locale identifier (e.g. `"zh-Hans-CN"`, `"zh_TW.UTF-8"`, `"en-US"`)
    /// into a supported Telluma [`Lang`].
    ///
    /// Any Chinese locale (`zh`, `zh-*`, `zh_*`) resolves to [`Lang::Zh`]; all others resolve to
    /// [`Lang::En`].
    pub fn parse_locale_tag(tag: &str) -> Self {
        let trimmed = tag.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower == "zh" || lower.starts_with("zh-") || lower.starts_with("zh_") {
            Self::Zh
        } else {
            Self::En
        }
    }

    /// Resolve a user [`LanguagePreference`] against the detected OS language.
    pub const fn resolve(pref: LanguagePreference, system_lang: Self) -> Self {
        match pref {
            LanguagePreference::System => system_lang,
            LanguagePreference::Zh => Self::Zh,
            LanguagePreference::En => Self::En,
        }
    }

    /// BCP-47 HTML `lang` attribute value.
    pub const fn html_lang(self) -> &'static str {
        match self {
            Self::Zh => "zh-CN",
            Self::En => "en",
        }
    }

    // =========================================================================
    // Language Preference Labels
    // =========================================================================

    pub const fn lang_pref_system(self) -> &'static str {
        match self {
            Self::Zh => "跟随系统",
            Self::En => "System",
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_locale_tag_handles_chinese_and_non_chinese() {
        assert_eq!(Lang::parse_locale_tag("zh"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh-Hans-CN"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh-Hant-TW"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("zh_CN.UTF-8"), Lang::Zh);
        assert_eq!(Lang::parse_locale_tag("ZH-HK"), Lang::Zh);

        assert_eq!(Lang::parse_locale_tag("en"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("en-US"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("en_GB.UTF-8"), Lang::En);
        assert_eq!(Lang::parse_locale_tag("ja-JP"), Lang::En);
        assert_eq!(Lang::parse_locale_tag(""), Lang::En);
    }

    #[test]
    fn resolve_preference_respects_override_and_system() {
        assert_eq!(Lang::resolve(LanguagePreference::System, Lang::Zh), Lang::Zh);
        assert_eq!(Lang::resolve(LanguagePreference::System, Lang::En), Lang::En);
        assert_eq!(Lang::resolve(LanguagePreference::Zh, Lang::En), Lang::Zh);
        assert_eq!(Lang::resolve(LanguagePreference::En, Lang::Zh), Lang::En);
    }

    #[test]
    fn relative_time_pluralizes_english_and_preserves_chinese() {
        assert_eq!(Lang::Zh.relative_time(2990, 3000), "刚刚");
        assert_eq!(Lang::Zh.relative_time(2700, 3000), "5 分钟前");
        assert_eq!(Lang::Zh.relative_time(1000, 9000), "2 小时前");
        assert_eq!(Lang::Zh.relative_time(0, 100_000), "昨天");
        assert_eq!(Lang::Zh.relative_time(0, 300_000), "3 天前");

        assert_eq!(Lang::En.relative_time(2990, 3000), "Just now");
        assert_eq!(Lang::En.relative_time(2930, 3000), "1 min ago");
        assert_eq!(Lang::En.relative_time(2700, 3000), "5 mins ago");
        assert_eq!(Lang::En.relative_time(1000, 5000), "1 hr ago");
        assert_eq!(Lang::En.relative_time(1000, 9000), "2 hrs ago");
        assert_eq!(Lang::En.relative_time(0, 100_000), "Yesterday");
        assert_eq!(Lang::En.relative_time(0, 300_000), "3 days ago");
    }

    #[test]
    fn english_pluralization_for_steps_cards_and_counts() {
        assert_eq!(Lang::En.order_steps_badge(1), "1 step");
        assert_eq!(Lang::En.order_steps_badge(4), "4 steps");
        assert_eq!(Lang::En.order_drag_step_label(2, 1), "Step 2 (1 card)");
        assert_eq!(Lang::En.order_drag_step_label(2, 3), "Step 2 (3 cards)");
        assert_eq!(Lang::En.welcome_recent_meta("Just now", 1), "Just now · 1 step");
        assert_eq!(Lang::En.welcome_recent_meta("Yesterday", 6), "Yesterday · 6 steps");
        assert_eq!(Lang::En.toast_imported_images(1), "Image imported");
        assert_eq!(Lang::En.toast_imported_images(3), "Imported 3 images");
        assert_eq!(Lang::En.toast_connected_edges(1), "Connected 1 link");
        assert_eq!(Lang::En.toast_connected_edges(2), "Connected 2 links in order");
    }

    #[test]
    fn presenter_edit_notes_copy_is_bilingual_and_non_empty() {
        assert!(!Lang::Zh.tip_presenter_edit_notes(false).is_empty());
        assert!(!Lang::Zh.tip_presenter_edit_notes(true).is_empty());
        assert_ne!(
            Lang::Zh.tip_presenter_edit_notes(false),
            Lang::Zh.tip_presenter_edit_notes(true)
        );
        assert!(!Lang::En.tip_presenter_edit_notes(false).is_empty());
        assert!(!Lang::En.tip_presenter_edit_notes(true).is_empty());
        assert_ne!(
            Lang::En.tip_presenter_edit_notes(false),
            Lang::En.tip_presenter_edit_notes(true)
        );
        assert!(!Lang::Zh.presenter_live_empty_note_hint().is_empty());
        assert!(!Lang::En.presenter_live_empty_note_hint().is_empty());
    }
}
