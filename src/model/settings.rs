//! Global cross-platform application settings and recent-files persistence (`docs/app-shell.md`).
//!
//! Pure data model with zero GPUI dependency. Persisted atomically to `settings.json` inside
//! Telluma's platform application support directory (`~/Library/Application Support/Telluma/` on
//! macOS, `%APPDATA%\Telluma\` on Windows).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::i18n::{Lang, LanguagePreference};

use super::types::{AppearancePreference, Corner, TextSize};

/// Current global settings schema version.
pub const SETTINGS_VERSION: u32 = 1;
/// Maximum number of recent `.telluma` files retained in the Welcome window list.
pub const MAX_RECENT_FILES: usize = 20;

/// Supported platform badges for global creator signature items (`docs/app-shell.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignaturePlatform {
    #[default]
    YouTube,
    X,
    Bilibili,
    Douyin,
    Xiaohongshu,
    Website,
    Email,
    TextOnly,
    Custom,
}

impl SignaturePlatform {
    pub const ALL: [Self; 8] = [
        Self::YouTube,
        Self::X,
        Self::Bilibili,
        Self::Douyin,
        Self::Xiaohongshu,
        Self::Website,
        Self::Email,
        Self::TextOnly,
    ];

    pub const fn label(self) -> &'static str {
        self.label_for(Lang::Zh)
    }

    pub const fn label_for(self, lang: Lang) -> &'static str {
        match self {
            Self::YouTube => lang.platform_youtube(),
            Self::X => lang.platform_x(),
            Self::Bilibili => lang.platform_bilibili(),
            Self::Douyin => lang.platform_douyin(),
            Self::Xiaohongshu => lang.platform_xiaohongshu(),
            Self::Website => lang.platform_website(),
            Self::Email => lang.platform_email(),
            Self::TextOnly => lang.platform_text_only(),
            Self::Custom => lang.platform_custom(),
        }
    }

    pub const fn badge_short(self) -> &'static str {
        match self {
            Self::YouTube => "YT",
            Self::X => "𝕏",
            Self::Bilibili => "B",
            Self::Douyin => "抖",
            Self::Xiaohongshu => "红",
            Self::Website => "网",
            Self::Email => "@",
            Self::TextOnly => "",
            Self::Custom => "★",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

/// One creator signature entry shown during playback (`docs/app-shell.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureItem {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default)]
    pub platform: SignaturePlatform,
    #[serde(default)]
    pub custom_icon: Option<PathBuf>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl SignatureItem {
    pub fn new_default() -> Self {
        Self {
            id: Uuid::new_v4(),
            platform: SignaturePlatform::YouTube,
            custom_icon: None,
            name: String::new(),
            handle: String::new(),
            enabled: true,
        }
    }
}

/// Arrangement direction when multiple creator signature items are enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureLayout {
    /// Stacked vertically (default, matching the original Telluma prototype).
    #[default]
    Column,
    /// Placed side-by-side horizontally.
    Row,
}

/// Global signature settings shared across all boards (`docs/data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureSettings {
    #[serde(default)]
    pub items: Vec<SignatureItem>,
    #[serde(default = "default_signature_corner")]
    pub default_position: Corner,
    #[serde(default)]
    pub size: TextSize,
    #[serde(default)]
    pub layout: SignatureLayout,
}

impl Default for SignatureSettings {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            default_position: Corner::BottomLeft,
            size: TextSize::M,
            layout: SignatureLayout::Column,
        }
    }
}

/// Default speaker-notes font size (pt) in the desktop Presenter window.
pub const DEFAULT_PRESENTER_FONT_SIZE: u16 = 26;
/// Minimum allowed speaker-notes font size (pt) in the Presenter window.
pub const MIN_PRESENTER_FONT_SIZE: u16 = 13;
/// Maximum allowed speaker-notes font size (pt) in the Presenter window.
pub const MAX_PRESENTER_FONT_SIZE: u16 = 64;

/// Default Compact presenter prompter width (logical px).
pub const DEFAULT_COMPACT_PRESENTER_WIDTH: u16 = 520;
/// Default Compact presenter prompter height (logical px).
pub const DEFAULT_COMPACT_PRESENTER_HEIGHT: u16 = 156;
/// Minimum allowed Compact presenter prompter width (logical px).
pub const MIN_COMPACT_PRESENTER_WIDTH: u16 = 360;
/// Maximum allowed Compact presenter prompter width (logical px).
pub const MAX_COMPACT_PRESENTER_WIDTH: u16 = 1200;
/// Minimum allowed Compact presenter prompter height (logical px).
pub const MIN_COMPACT_PRESENTER_HEIGHT: u16 = 108;
/// Maximum allowed Compact presenter prompter height (logical px).
pub const MAX_COMPACT_PRESENTER_HEIGHT: u16 = 560;

/// Supported speaker-notes auto-scroll speed presets (multiplier × 100).
pub const PRESENTER_SCROLL_SPEED_PRESETS: [u16; 5] = [50, 75, 100, 150, 200];
/// Default speaker-notes auto-scroll speed multiplier × 100 (`1.0×`).
pub const DEFAULT_PRESENTER_SCROLL_SPEED: u16 = 100;

fn default_presenter_font_size() -> u16 {
    DEFAULT_PRESENTER_FONT_SIZE
}

fn default_presenter_scroll_speed() -> u16 {
    DEFAULT_PRESENTER_SCROLL_SPEED
}

/// Automatic window aspect-ratio resize behavior when entering playback mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AutoResizeMode {
    /// Leave the current window dimensions untouched on playback start.
    #[default]
    #[serde(rename = "off")]
    Off,
    /// Resize & center the content area to the largest exact `16:9` landscape frame.
    #[serde(rename = "landscape_16_9", alias = "landscape16_by9")]
    Landscape16By9,
    /// Resize & center the content area to the largest exact `9:16` portrait frame.
    #[serde(rename = "portrait_9_16", alias = "portrait9_by16")]
    Portrait9By16,
}

fn deserialize_auto_resize_mode_forgiving<'de, D>(
    deserializer: D,
) -> Result<Option<AutoResizeMode>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(val.and_then(|v| serde_json::from_value::<AutoResizeMode>(v).ok()))
}

/// Preferred speech recognition locale for Presenter voice-follow scrolling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VoiceLocale {
    /// Detect `zh-CN` vs `en-US` automatically from the current step's speaker notes.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// Mandarin Chinese (`zh-CN`).
    #[serde(rename = "zh-CN")]
    ZhCn,
    /// English (`en-US`).
    #[serde(rename = "en-US")]
    EnUs,
}

impl VoiceLocale {
    /// Cycle `Auto → ZhCn → EnUs → Auto`.
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::ZhCn,
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::Auto,
        }
    }

    /// Explicit BCP-47 locale identifier when pinned, or `None` for [`Self::Auto`].
    pub const fn explicit_bcp47(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::ZhCn => Some("zh-CN"),
            Self::EnUs => Some("en-US"),
        }
    }
}

fn deserialize_voice_locale_forgiving<'de, D>(
    deserializer: D,
) -> Result<VoiceLocale, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(val
        .and_then(|v| serde_json::from_value::<VoiceLocale>(v).ok())
        .unwrap_or_default())
}

/// Wire representation of [`PlaybackSettings`] providing seamless forward/backward compatibility
/// between legacy `auto_resize_16_9: bool` configs and the 3-way [`AutoResizeMode`] enum.
#[derive(Serialize, Deserialize)]
struct PlaybackSettingsWire {
    #[serde(default)]
    always_hide_cursor: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_auto_resize_mode_forgiving"
    )]
    auto_resize_mode: Option<AutoResizeMode>,
    #[serde(default)]
    auto_resize_16_9: bool,
    #[serde(default)]
    auto_open_presenter_if_notes: bool,
    #[serde(default = "default_true")]
    presenter_stealth: bool,
    #[serde(default = "default_presenter_font_size")]
    presenter_font_size: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presenter_compact_width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presenter_compact_height: Option<u16>,
    #[serde(default = "default_presenter_scroll_speed")]
    presenter_scroll_speed: u16,
    #[serde(default = "default_true")]
    presenter_voice_follow: bool,
    #[serde(default = "default_true")]
    presenter_voice_auto_advance: bool,
    #[serde(default, deserialize_with = "deserialize_voice_locale_forgiving")]
    presenter_voice_locale: VoiceLocale,
}

/// Global playback preferences (`docs/app-shell.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PlaybackSettingsWire", into = "PlaybackSettingsWire")]
pub struct PlaybackSettings {
    pub always_hide_cursor: bool,
    /// Target aspect ratio to auto-resize the window to when entering playback mode.
    pub auto_resize_mode: AutoResizeMode,
    /// Automatically open the independent Presenter window on playback start when the board has notes.
    pub auto_open_presenter_if_notes: bool,
    /// Hide the Presenter window from macOS screen recording / screen sharing (`NSWindowSharingNone`).
    pub presenter_stealth: bool,
    /// Preferred speaker-notes font size (pt) in the Presenter window.
    pub presenter_font_size: u16,
    /// User-resized width (logical px) for the Compact presenter prompter bar (`None` = default).
    pub presenter_compact_width: Option<u16>,
    /// User-resized height (logical px) for the Compact presenter prompter bar (`None` = default).
    pub presenter_compact_height: Option<u16>,
    /// Preferred speaker-notes auto-scroll speed multiplier × 100 (`50`..=`200`, default `100` = `1.0×`).
    pub presenter_scroll_speed: u16,
    /// Enable voice-follow scrolling automatically when opening the Presenter window (default `true`).
    pub presenter_voice_follow: bool,
    /// Automatically advance to the next step when voice-follow finishes the current step's notes.
    pub presenter_voice_auto_advance: bool,
    /// Preferred speech recognition locale for voice-follow mode.
    pub presenter_voice_locale: VoiceLocale,
}

impl From<PlaybackSettingsWire> for PlaybackSettings {
    fn from(wire: PlaybackSettingsWire) -> Self {
        let auto_resize_mode = match wire.auto_resize_mode {
            Some(mode) => mode,
            None if wire.auto_resize_16_9 => AutoResizeMode::Landscape16By9,
            None => AutoResizeMode::Off,
        };
        Self {
            always_hide_cursor: wire.always_hide_cursor,
            auto_resize_mode,
            auto_open_presenter_if_notes: wire.auto_open_presenter_if_notes,
            presenter_stealth: wire.presenter_stealth,
            presenter_font_size: wire.presenter_font_size,
            presenter_compact_width: wire.presenter_compact_width,
            presenter_compact_height: wire.presenter_compact_height,
            presenter_scroll_speed: wire.presenter_scroll_speed,
            presenter_voice_follow: wire.presenter_voice_follow,
            presenter_voice_auto_advance: wire.presenter_voice_auto_advance,
            presenter_voice_locale: wire.presenter_voice_locale,
        }
    }
}

impl From<PlaybackSettings> for PlaybackSettingsWire {
    fn from(pb: PlaybackSettings) -> Self {
        Self {
            always_hide_cursor: pb.always_hide_cursor,
            auto_resize_mode: Some(pb.auto_resize_mode),
            auto_resize_16_9: pb.auto_resize_mode == AutoResizeMode::Landscape16By9,
            auto_open_presenter_if_notes: pb.auto_open_presenter_if_notes,
            presenter_stealth: pb.presenter_stealth,
            presenter_font_size: pb.presenter_font_size,
            presenter_compact_width: pb.presenter_compact_width,
            presenter_compact_height: pb.presenter_compact_height,
            presenter_scroll_speed: pb.presenter_scroll_speed,
            presenter_voice_follow: pb.presenter_voice_follow,
            presenter_voice_auto_advance: pb.presenter_voice_auto_advance,
            presenter_voice_locale: pb.presenter_voice_locale,
        }
    }
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            always_hide_cursor: false,
            auto_resize_mode: AutoResizeMode::Off,
            auto_open_presenter_if_notes: false,
            presenter_stealth: true,
            presenter_font_size: DEFAULT_PRESENTER_FONT_SIZE,
            presenter_compact_width: None,
            presenter_compact_height: None,
            presenter_scroll_speed: DEFAULT_PRESENTER_SCROLL_SPEED,
            presenter_voice_follow: true,
            presenter_voice_auto_advance: true,
            presenter_voice_locale: VoiceLocale::Auto,
        }
    }
}

impl PlaybackSettings {
    /// Return [`Self::presenter_font_size`] safely clamped to `[MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE]`.
    pub fn clamped_presenter_font_size(&self) -> u16 {
        self.presenter_font_size
            .clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE)
    }

    /// Return Compact presenter dimensions `(w, h)` safely clamped to `[MIN..MAX]`, using defaults when unset.
    pub fn clamped_compact_presenter_size(&self) -> (f32, f32) {
        let w = self
            .presenter_compact_width
            .unwrap_or(DEFAULT_COMPACT_PRESENTER_WIDTH)
            .clamp(MIN_COMPACT_PRESENTER_WIDTH, MAX_COMPACT_PRESENTER_WIDTH);
        let h = self
            .presenter_compact_height
            .unwrap_or(DEFAULT_COMPACT_PRESENTER_HEIGHT)
            .clamp(MIN_COMPACT_PRESENTER_HEIGHT, MAX_COMPACT_PRESENTER_HEIGHT);
        (w as f32, h as f32)
    }

    /// Snap [`Self::presenter_scroll_speed`] to the nearest supported preset in [`PRESENTER_SCROLL_SPEED_PRESETS`].
    pub fn clamped_presenter_scroll_speed(&self) -> u16 {
        let target = self.presenter_scroll_speed;
        PRESENTER_SCROLL_SPEED_PRESETS
            .iter()
            .copied()
            .min_by_key(|&preset| preset.abs_diff(target))
            .unwrap_or(DEFAULT_PRESENTER_SCROLL_SPEED)
    }
}

/// One entry in the Welcome window "最近打开" list (covers both user-saved files and autosaved drafts).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentFileEntry {
    pub path: PathBuf,
    /// Display title (`""` for unnamed drafts so UI localizes dynamically to `"未命名"` / `"Untitled"`).
    pub name: String,
    pub last_opened_epoch_secs: u64,
    #[serde(default)]
    pub step_count: usize,
    #[serde(default)]
    pub is_draft: bool,
}

impl RecentFileEntry {
    /// Human-readable display title in `lang`, normalizing unnamed or raw UUID draft names.
    pub fn display_name(&self, lang: Lang) -> String {
        let trimmed = self.name.trim();
        if self.is_draft {
            if trimmed.is_empty() || is_generated_draft_stem(trimmed) {
                return lang.untitled_board_name().to_string();
            }
            return trimmed.to_string();
        }
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        self.path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| lang.untitled_board_name())
            .to_string()
    }
}

/// Returns `true` when `stem` matches Telluma's internal generated draft filename (`draft-<uuid>`).
pub fn is_generated_draft_stem(stem: &str) -> bool {
    stem.strip_prefix("draft-")
        .is_some_and(|rest| Uuid::parse_str(rest).is_ok())
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Local software-update preferences persisted in `settings.json` (never stored in `.telluma` boards).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSettings {
    /// Silently check for updates in the background on launch (at most once every 12 hours).
    #[serde(default = "default_true")]
    pub auto_check: bool,
    /// Unix epoch timestamp (seconds) of the last completed update check.
    #[serde(default)]
    pub last_checked_epoch_secs: u64,
    /// Last Telluma version whose changelog the user has seen (or initial baseline on fresh install).
    #[serde(default)]
    pub last_seen_version: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto_check: true,
            last_checked_epoch_secs: 0,
            last_seen_version: String::new(),
        }
    }
}

/// Persisted global application settings (`settings.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_settings_version")]
    pub version: u32,
    #[serde(default)]
    pub language: LanguagePreference,
    #[serde(default)]
    pub appearance: AppearancePreference,
    #[serde(default = "default_true")]
    pub reopen_last_board: bool,
    #[serde(default)]
    pub last_opened_path: Option<PathBuf>,
    #[serde(default)]
    pub recent_files: Vec<RecentFileEntry>,
    #[serde(default)]
    pub playback: PlaybackSettings,
    #[serde(default)]
    pub signature: SignatureSettings,
    #[serde(default)]
    pub updates: UpdateSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            language: LanguagePreference::default(),
            appearance: AppearancePreference::default(),
            reopen_last_board: true,
            last_opened_path: None,
            recent_files: Vec::new(),
            playback: PlaybackSettings::default(),
            signature: SignatureSettings::default(),
            updates: UpdateSettings::default(),
        }
    }
}

impl AppSettings {
    /// Load settings from `path`, falling back cleanly to [`Self::default`] on missing/corrupt file.
    pub fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&raw).unwrap_or_default();
        settings.prune_missing_files();
        settings
    }

    /// Atomically persist settings JSON to `path`.
    pub fn save_to_path(&self, path: &Path) -> Result<(), std::io::Error> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension(format!("json.{}.tmp", Uuid::new_v4()));
        fs::write(&tmp, json.as_bytes())?;
        #[cfg(windows)]
        {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
        fs::rename(&tmp, path)
    }

    /// Remove any recent-file or last-opened entries whose files no longer exist on disk.
    pub fn prune_missing_files(&mut self) {
        self.recent_files.retain(|entry| entry.path.is_file());
        if let Some(last) = &self.last_opened_path
            && !last.is_file()
        {
            self.last_opened_path = None;
        }
    }

    /// Record a user-saved `.telluma` file as the most recently opened/saved board.
    pub fn record_recent_file(&mut self, path: PathBuf, name: String, step_count: usize) {
        self.record_recent_file_at(path, name, step_count, unix_now_secs());
    }

    /// Deterministic timestamp variant of [`Self::record_recent_file`] for unit testing.
    pub fn record_recent_file_at(
        &mut self,
        path: PathBuf,
        name: String,
        step_count: usize,
        now_epoch_secs: u64,
    ) {
        self.last_opened_path = Some(path.clone());
        self.recent_files.retain(|e| !paths_match(&e.path, &path));
        self.recent_files.insert(
            0,
            RecentFileEntry {
                path,
                name,
                last_opened_epoch_secs: now_epoch_secs,
                step_count,
                is_draft: false,
            },
        );
        self.truncate_non_draft_recents();
    }

    /// Record an autosaved draft `.telluma` file in `recent_files` and as `last_opened_path`.
    ///
    /// Pass `label = None` for unnamed drafts so the UI renders `"未命名"` / `"Untitled"` dynamically.
    pub fn record_draft(&mut self, path: PathBuf, label: Option<String>, step_count: usize) {
        self.record_draft_at(path, label, step_count, unix_now_secs());
    }

    /// Deterministic timestamp variant of [`Self::record_draft`] for unit testing.
    pub fn record_draft_at(
        &mut self,
        path: PathBuf,
        label: Option<String>,
        step_count: usize,
        now_epoch_secs: u64,
    ) {
        let name = label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !is_generated_draft_stem(s))
            .unwrap_or_default();
        self.last_opened_path = Some(path.clone());
        self.recent_files.retain(|e| !paths_match(&e.path, &path));
        self.recent_files.insert(
            0,
            RecentFileEntry {
                path,
                name,
                last_opened_epoch_secs: now_epoch_secs,
                step_count,
                is_draft: true,
            },
        );
        self.truncate_non_draft_recents();
    }

    /// Update the custom title stored for an already-persisted draft without reordering.
    pub fn update_draft_label(&mut self, path: &Path, label: String) {
        let cleaned = label.trim().to_string();
        for entry in &mut self.recent_files {
            if paths_match(&entry.path, path) {
                entry.name = cleaned;
                entry.is_draft = true;
                break;
            }
        }
    }

    /// Look up the persisted custom label for an existing draft (`None` when unnamed).
    pub fn draft_label_for(&self, path: &Path) -> Option<String> {
        let entry = self
            .recent_files
            .iter()
            .find(|e| paths_match(&e.path, path))?;
        let trimmed = entry.name.trim();
        if trimmed.is_empty() || is_generated_draft_stem(trimmed) {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    /// Remove a specific file or draft entry from `recent_files` (and clear `last_opened_path` if matching).
    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|e| !paths_match(&e.path, path));
        if self
            .last_opened_path
            .as_deref()
            .is_some_and(|p| paths_match(p, path))
        {
            self.last_opened_path = None;
        }
    }

    /// Clear user-saved recent file shortcuts while preserving unsaved drafts on disk so they
    /// never become invisible orphans inside `drafts/`.
    pub fn clear_non_draft_recents(&mut self) {
        self.recent_files.retain(|e| e.is_draft);
        if let Some(last) = &self.last_opened_path
            && !self.recent_files.iter().any(|e| paths_match(&e.path, last))
        {
            self.last_opened_path = None;
        }
    }

    /// Reconcile `recent_files` against persisted `.telluma` drafts currently on disk:
    /// - Marks any existing entry inside `drafts/` as `is_draft = true` and cleans legacy raw UUID titles.
    /// - Surfaces any orphan draft files not yet present in `recent_files` sorted chronologically.
    pub fn reconcile_drafts(
        &mut self,
        disk_drafts: &[(PathBuf, u64, usize)],
        is_draft_fn: impl Fn(&Path) -> bool,
    ) {
        for entry in &mut self.recent_files {
            if is_draft_fn(&entry.path) {
                entry.is_draft = true;
                if is_generated_draft_stem(entry.name.trim()) {
                    entry.name.clear();
                }
            }
        }

        let mut added_any = false;
        for (path, mtime, step_count) in disk_drafts {
            if self.recent_files.iter().any(|e| paths_match(&e.path, path)) {
                continue;
            }
            self.recent_files.push(RecentFileEntry {
                path: path.clone(),
                name: String::new(),
                last_opened_epoch_secs: *mtime,
                step_count: *step_count,
                is_draft: true,
            });
            added_any = true;
        }
        if added_any {
            self.recent_files
                .sort_by(|a, b| b.last_opened_epoch_secs.cmp(&a.last_opened_epoch_secs));
        }
    }

    /// Cap saved non-draft entries at [`MAX_RECENT_FILES`] while never evicting live drafts.
    fn truncate_non_draft_recents(&mut self) {
        let mut non_draft_seen = 0usize;
        self.recent_files.retain(|entry| {
            if entry.is_draft {
                true
            } else {
                non_draft_seen += 1;
                non_draft_seen <= MAX_RECENT_FILES
            }
        });
    }

    /// Update `last_opened_path` and matching `recent_files` entry when a saved `.telluma` file is
    /// renamed on disk.
    pub fn rename_recent_file(&mut self, old_path: &Path, new_path: PathBuf, new_name: String) {
        if self.last_opened_path.as_deref() == Some(old_path) {
            self.last_opened_path = Some(new_path.clone());
        }
        let mut updated = false;
        self.recent_files.retain(|e| e.path != new_path || e.path == old_path);
        for entry in &mut self.recent_files {
            if entry.path == old_path {
                entry.path = new_path.clone();
                entry.name = new_name.clone();
                updated = true;
            }
        }
        if !updated && self.last_opened_path.as_deref() == Some(new_path.as_path()) {
            self.recent_files.insert(
                0,
                RecentFileEntry {
                    path: new_path,
                    name: new_name,
                    last_opened_epoch_secs: unix_now_secs(),
                    step_count: 0,
                    is_draft: false,
                },
            );
            self.truncate_non_draft_recents();
        }
    }

    /// Update only `last_opened_path` (e.g. for an edited autosaved draft) without polluting the
    /// named "最近打开" list unless the user explicitly saved it.
    pub fn set_last_opened(&mut self, path: Option<PathBuf>) {
        self.last_opened_path = path;
    }

    /// Return the path to reopen on launch if `reopen_last_board` is enabled and the file exists.
    pub fn startup_reopen_path(&self) -> Option<&Path> {
        if !self.reopen_last_board {
            return None;
        }
        let path = self.last_opened_path.as_deref()?;
        path.is_file().then_some(path)
    }
}

/// Current Unix epoch timestamp in seconds.
pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Format a relative Chinese timestamp for the Welcome window recent list (cross-platform, zero deps).
pub fn format_relative_time(epoch_secs: u64, now_secs: u64) -> String {
    format_relative_time_for(epoch_secs, now_secs, Lang::Zh)
}

/// Format a localized relative timestamp for the Welcome window recent list.
pub fn format_relative_time_for(epoch_secs: u64, now_secs: u64, lang: Lang) -> String {
    lang.relative_time(epoch_secs, now_secs)
}

const fn default_true() -> bool {
    true
}

const fn default_settings_version() -> u32 {
    SETTINGS_VERSION
}

const fn default_signature_corner() -> Corner {
    Corner::BottomLeft
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_recent_dedup_and_prune() {
        let dir = std::env::temp_dir().join(format!("telluma-settings-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp dir");
        let settings_path = dir.join("settings.json");
        let file_a = dir.join("a.telluma");
        let file_b = dir.join("b.telluma");
        fs::write(&file_a, b"a").expect("write a");
        fs::write(&file_b, b"b").expect("write b");

        let mut settings = AppSettings::default();
        assert!(settings.reopen_last_board);
        assert!(settings.signature.items.is_empty());

        settings.record_recent_file_at(file_a.clone(), "画布 A".into(), 5, 1000);
        settings.record_recent_file_at(file_b.clone(), "画布 B".into(), 8, 2000);
        settings.record_recent_file_at(file_a.clone(), "画布 A".into(), 6, 3000);
        assert_eq!(settings.recent_files.len(), 2);
        assert_eq!(settings.recent_files[0].path, file_a);
        assert_eq!(settings.recent_files[0].step_count, 6);
        assert_eq!(settings.startup_reopen_path(), Some(file_a.as_path()));

        settings.signature.items.push(SignatureItem {
            id: Uuid::new_v4(),
            platform: SignaturePlatform::Bilibili,
            custom_icon: None,
            name: "测试频道".into(),
            handle: "@demo".into(),
            enabled: true,
        });
        settings.playback.always_hide_cursor = true;
        settings.save_to_path(&settings_path).expect("save settings");

        // Deleting `file_a` must prune it cleanly on reload.
        fs::remove_file(&file_a).expect("remove a");
        let loaded = AppSettings::load_from_path(&settings_path);
        assert_eq!(loaded.recent_files.len(), 1);
        assert_eq!(loaded.recent_files[0].path, file_b);
        assert_eq!(loaded.startup_reopen_path(), None);
        assert!(loaded.playback.always_hide_cursor);
        assert_eq!(loaded.signature.items.len(), 1);
        assert_eq!(loaded.signature.items[0].platform, SignaturePlatform::Bilibili);

        assert_eq!(format_relative_time(2990, 3000), "刚刚");
        assert_eq!(format_relative_time(2700, 3000), "5 分钟前");
        assert_eq!(format_relative_time(1000, 9000), "2 小时前");
        assert_eq!(format_relative_time(0, 100_000), "昨天");
        assert_eq!(format_relative_time(0, 300_000), "3 天前");

        // Renaming a recent file updates both `recent_files` and `last_opened_path`.
        let renamed_b = dir.join("renamed_b.telluma");
        let mut s2 = loaded;
        s2.last_opened_path = Some(file_b.clone());
        s2.rename_recent_file(&file_b, renamed_b.clone(), "重命名后的画布".into());
        assert_eq!(s2.last_opened_path.as_deref(), Some(renamed_b.as_path()));
        assert_eq!(s2.recent_files.len(), 1);
        assert_eq!(s2.recent_files[0].path, renamed_b);
        assert_eq!(s2.recent_files[0].name, "重命名后的画布");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_language_defaults_to_system_and_roundtrips() {
        // Legacy settings.json without `language` field must deserialize cleanly to `System`.
        let legacy: AppSettings = serde_json::from_str(r#"{"version":1,"reopen_last_board":true}"#)
            .expect("parse legacy settings");
        assert_eq!(legacy.language, LanguagePreference::System);

        let mut cfg = AppSettings {
            language: LanguagePreference::En,
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).expect("serialize");
        assert!(json.contains("\"language\":\"en\""));
        let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.language, LanguagePreference::En);

        cfg.language = LanguagePreference::Zh;
        let decoded_zh: AppSettings =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(decoded_zh.language, LanguagePreference::Zh);
    }

    #[test]
    fn settings_appearance_defaults_to_system_and_roundtrips() {
        use crate::model::ThemeMode;

        // Legacy settings.json without `appearance` field must deserialize cleanly to `System`.
        let legacy: AppSettings = serde_json::from_str(r#"{"version":1,"reopen_last_board":true}"#)
            .expect("parse legacy settings");
        assert_eq!(legacy.appearance, AppearancePreference::System);
        assert_eq!(ThemeMode::resolve(legacy.appearance, false), ThemeMode::Light);
        assert_eq!(ThemeMode::resolve(legacy.appearance, true), ThemeMode::Dark);

        let mut cfg = AppSettings {
            appearance: AppearancePreference::Dark,
            ..Default::default()
        };
        let json = serde_json::to_string(&cfg).expect("serialize");
        assert!(json.contains("\"appearance\":\"dark\""));
        let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.appearance, AppearancePreference::Dark);
        assert_eq!(ThemeMode::resolve(decoded.appearance, false), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.opposite_preference(), AppearancePreference::Light);

        cfg.appearance = AppearancePreference::Light;
        let decoded_light: AppSettings =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(decoded_light.appearance, AppearancePreference::Light);
        assert_eq!(ThemeMode::resolve(decoded_light.appearance, true), ThemeMode::Light);
    }

    #[test]
    fn draft_entries_track_labels_reconcile_orphans_and_survive_clear_recents() {
        let dir = std::env::temp_dir().join(format!("telluma-drafts-cfg-{}", Uuid::new_v4()));
        let drafts_dir = dir.join("drafts");
        fs::create_dir_all(&drafts_dir).expect("create drafts dir");

        let saved = dir.join("saved.telluma");
        let draft_named = drafts_dir.join(format!("draft-{}.telluma", Uuid::new_v4()));
        let draft_unnamed = drafts_dir.join(format!("draft-{}.telluma", Uuid::new_v4()));
        let draft_orphan = drafts_dir.join(format!("draft-{}.telluma", Uuid::new_v4()));
        for p in [&saved, &draft_named, &draft_unnamed, &draft_orphan] {
            fs::write(p, b"zip").expect("write dummy file");
        }

        let mut cfg = AppSettings::default();
        cfg.record_recent_file_at(saved.clone(), "正式演示".into(), 5, 1000);
        cfg.record_draft_at(
            draft_named.clone(),
            Some("Telluma 使用指南".into()),
            6,
            2000,
        );
        cfg.record_draft_at(draft_unnamed.clone(), None, 2, 3000);

        assert_eq!(cfg.recent_files.len(), 3);
        assert_eq!(cfg.draft_label_for(&draft_named).as_deref(), Some("Telluma 使用指南"));
        assert_eq!(cfg.draft_label_for(&draft_unnamed), None);
        assert_eq!(cfg.recent_files[0].display_name(Lang::Zh), "未命名");
        assert_eq!(cfg.recent_files[0].display_name(Lang::En), "Untitled");
        assert_eq!(cfg.recent_files[1].display_name(Lang::Zh), "Telluma 使用指南");

        // Renaming an existing draft updates its stored label.
        cfg.update_draft_label(&draft_unnamed, "临时想法".into());
        assert_eq!(cfg.draft_label_for(&draft_unnamed).as_deref(), Some("临时想法"));
        assert_eq!(cfg.recent_files[0].display_name(Lang::Zh), "临时想法");

        // Reconciling discovers orphan drafts on disk and migrates legacy raw UUID names.
        let legacy_stem = draft_orphan
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap()
            .to_string();
        assert!(is_generated_draft_stem(&legacy_stem));
        cfg.reconcile_drafts(
            &[(draft_orphan.clone(), 2500, 3)],
            |p| p.parent() == Some(drafts_dir.as_path()),
        );
        assert_eq!(cfg.recent_files.len(), 4);
        assert_eq!(cfg.recent_files[1].path, draft_orphan);
        assert!(cfg.recent_files[1].is_draft);
        assert_eq!(cfg.recent_files[1].display_name(Lang::Zh), "未命名");

        // Clearing non-draft recents removes saved shortcuts while preserving live drafts.
        cfg.clear_non_draft_recents();
        assert_eq!(cfg.recent_files.len(), 3);
        assert!(cfg.recent_files.iter().all(|e| e.is_draft));

        // Explicitly removing a draft removes it from recents and clears matching last_opened_path.
        cfg.remove_recent_file(&draft_unnamed);
        assert_eq!(cfg.recent_files.len(), 2);
        assert_eq!(cfg.last_opened_path, None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn playback_settings_presenter_size_and_speed_clamp_and_roundtrip() {
        let legacy: AppSettings = serde_json::from_str(r#"{"version":1,"playback":{}}"#)
            .expect("parse legacy playback settings");
        assert_eq!(
            legacy.playback.clamped_compact_presenter_size(),
            (
                DEFAULT_COMPACT_PRESENTER_WIDTH as f32,
                DEFAULT_COMPACT_PRESENTER_HEIGHT as f32
            )
        );
        assert_eq!(
            legacy.playback.clamped_presenter_scroll_speed(),
            DEFAULT_PRESENTER_SCROLL_SPEED
        );
        assert_eq!(
            legacy.playback.clamped_presenter_font_size(),
            DEFAULT_PRESENTER_FONT_SIZE
        );
        assert!(legacy.playback.presenter_voice_follow);
        assert!(legacy.playback.presenter_voice_auto_advance);
        assert_eq!(legacy.playback.presenter_voice_locale, VoiceLocale::Auto);

        let mut cfg = AppSettings::default();
        cfg.playback.presenter_compact_width = Some(200);
        cfg.playback.presenter_compact_height = Some(9999);
        cfg.playback.presenter_scroll_speed = 130;
        cfg.playback.presenter_font_size = 96;
        assert_eq!(
            cfg.playback.clamped_compact_presenter_size(),
            (
                MIN_COMPACT_PRESENTER_WIDTH as f32,
                MAX_COMPACT_PRESENTER_HEIGHT as f32
            )
        );
        assert_eq!(cfg.playback.clamped_presenter_scroll_speed(), 150);
        assert_eq!(cfg.playback.clamped_presenter_font_size(), MAX_PRESENTER_FONT_SIZE);

        cfg.playback.presenter_compact_width = Some(720);
        cfg.playback.presenter_compact_height = Some(240);
        cfg.playback.presenter_scroll_speed = 75;
        cfg.playback.presenter_font_size = 48;
        cfg.playback.presenter_voice_auto_advance = false;
        cfg.playback.presenter_voice_locale = VoiceLocale::ZhCn;
        let json = serde_json::to_string(&cfg).expect("serialize");
        let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded.playback.clamped_compact_presenter_size(), (720.0, 240.0));
        assert_eq!(decoded.playback.clamped_presenter_scroll_speed(), 75);
        assert_eq!(decoded.playback.clamped_presenter_font_size(), 48);
        assert!(!decoded.playback.presenter_voice_auto_advance);
        assert_eq!(decoded.playback.presenter_voice_locale, VoiceLocale::ZhCn);
    }

    #[test]
    fn update_settings_ignores_legacy_access_key_field() {
        let legacy: AppSettings = serde_json::from_str(
            r#"{"version":1,"updates":{"access_key":"TLM-OLD","auto_check":false,"last_checked_epoch_secs":42,"last_seen_version":"0.1.6"}}"#,
        )
        .expect("legacy settings with access_key should still deserialize");
        assert!(!legacy.updates.auto_check);
        assert_eq!(legacy.updates.last_checked_epoch_secs, 42);
        assert_eq!(legacy.updates.last_seen_version, "0.1.6");
    }

    #[test]
    fn playback_auto_resize_mode_roundtrips_and_migrates_legacy_16_9_flag() {
        // Legacy settings.json with `auto_resize_16_9: true` and no `auto_resize_mode`
        // migrates seamlessly to `AutoResizeMode::Landscape16By9`.
        let legacy_on: AppSettings =
            serde_json::from_str(r#"{"version":1,"playback":{"auto_resize_16_9":true}}"#)
                .expect("parse legacy auto_resize_16_9=true");
        assert_eq!(
            legacy_on.playback.auto_resize_mode,
            AutoResizeMode::Landscape16By9
        );

        // Legacy settings.json with `auto_resize_16_9: false` or empty playback stays `Off`.
        let legacy_off: AppSettings =
            serde_json::from_str(r#"{"version":1,"playback":{"auto_resize_16_9":false}}"#)
                .expect("parse legacy auto_resize_16_9=false");
        assert_eq!(legacy_off.playback.auto_resize_mode, AutoResizeMode::Off);

        // Explicit `auto_resize_mode: "off"` overrides stale `auto_resize_16_9: true`.
        let explicit_off: AppSettings = serde_json::from_str(
            r#"{"version":1,"playback":{"auto_resize_mode":"off","auto_resize_16_9":true}}"#,
        )
        .expect("parse explicit off");
        assert_eq!(explicit_off.playback.auto_resize_mode, AutoResizeMode::Off);

        // Legacy serde aliases (`landscape16_by9`, `portrait9_by16`) deserialize seamlessly.
        let alias_16_9: AppSettings = serde_json::from_str(
            r#"{"version":1,"playback":{"auto_resize_mode":"landscape16_by9"}}"#,
        )
        .expect("parse landscape16_by9 alias");
        assert_eq!(
            alias_16_9.playback.auto_resize_mode,
            AutoResizeMode::Landscape16By9
        );
        let alias_9_16: AppSettings = serde_json::from_str(
            r#"{"version":1,"playback":{"auto_resize_mode":"portrait9_by16"}}"#,
        )
        .expect("parse portrait9_by16 alias");
        assert_eq!(
            alias_9_16.playback.auto_resize_mode,
            AutoResizeMode::Portrait9By16
        );

        // Unrecognized future/corrupt values fall back cleanly without wiping other settings.
        let unknown_mode: AppSettings = serde_json::from_str(
            r#"{
                "version": 1,
                "language": "en",
                "recent_files": [{"path": "/tmp/demo.telluma", "name": "Demo", "last_opened_epoch_secs": 42}],
                "playback": {"always_hide_cursor": true, "auto_resize_mode": "square_1_1"},
                "signature": {"items": [{"platform": "bilibili", "name": "Creator", "handle": "@creator", "enabled": true}]}
            }"#,
        )
        .expect("unknown auto_resize_mode must not wipe AppSettings");
        assert_eq!(unknown_mode.playback.auto_resize_mode, AutoResizeMode::Off);
        assert!(unknown_mode.playback.always_hide_cursor);
        assert_eq!(unknown_mode.language, LanguagePreference::En);
        assert_eq!(unknown_mode.recent_files.len(), 1);
        assert_eq!(unknown_mode.recent_files[0].name, "Demo");
        assert_eq!(unknown_mode.signature.items.len(), 1);
        assert_eq!(unknown_mode.signature.items[0].name, "Creator");

        // Roundtrip all three modes and verify clean wire names + synced legacy `auto_resize_16_9`.
        for (mode, expected_wire, expected_legacy_flag) in [
            (AutoResizeMode::Off, "off", false),
            (AutoResizeMode::Landscape16By9, "landscape_16_9", true),
            (AutoResizeMode::Portrait9By16, "portrait_9_16", false),
        ] {
            let mut cfg = AppSettings::default();
            cfg.playback.auto_resize_mode = mode;
            let json = serde_json::to_string(&cfg).expect("serialize");
            let val: serde_json::Value = serde_json::from_str(&json).expect("parse json value");
            assert_eq!(
                val["playback"]["auto_resize_mode"].as_str(),
                Some(expected_wire)
            );
            assert_eq!(
                val["playback"]["auto_resize_16_9"].as_bool(),
                Some(expected_legacy_flag)
            );
            let decoded: AppSettings = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(decoded.playback.auto_resize_mode, mode);
        }
    }
}
