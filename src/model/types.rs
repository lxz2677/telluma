//! Shared value types used across board, theme, syntax highlighting, and global settings.

use serde::{Deserialize, Serialize};

/// Board template identifier. Chosen at creation time and immutable afterward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateId {
    /// The sole v1 template ("beige").
    #[default]
    Beige,
}

/// User-selected global appearance preference (`settings.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearancePreference {
    /// Follow macOS / OS light or dark mode automatically (default).
    #[default]
    System,
    /// Force light appearance across both App Chrome and canvas templates.
    Light,
    /// Force dark appearance across both App Chrome and canvas templates.
    Dark,
}

/// Resolved runtime light/dark theme mode applied uniformly to App Chrome and canvas templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// Resolve [`AppearancePreference`] against the OS dark-mode flag.
    pub const fn resolve(pref: AppearancePreference, system_is_dark: bool) -> Self {
        match pref {
            AppearancePreference::System => {
                if system_is_dark {
                    Self::Dark
                } else {
                    Self::Light
                }
            }
            AppearancePreference::Light => Self::Light,
            AppearancePreference::Dark => Self::Dark,
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    /// Return the opposite concrete preference for one-click Light ↔ Dark toggling.
    pub const fn opposite_preference(self) -> AppearancePreference {
        match self {
            Self::Light => AppearancePreference::Dark,
            Self::Dark => AppearancePreference::Light,
        }
    }
}

/// Dynamic card style identifier.
///
/// Cards store a style ID string rather than fixed colors; the active template resolves it
/// against its own palette (falling back to the template's primary style if unknown).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StyleId(pub String);

impl StyleId {
    pub const DEFAULT_ID: &'static str = "default";
    pub const SOFT_ID: &'static str = "soft";
    pub const DARK_ID: &'static str = "dark";
    pub const ACCENT_ID: &'static str = "accent";
    pub const STICKY_ID: &'static str = "sticky";
    pub const SAGE_ID: &'static str = "sage";
    pub const SKY_ID: &'static str = "sky";
    pub const ROSE_ID: &'static str = "rose";
    pub const LAVENDER_ID: &'static str = "lavender";

    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn default_slot() -> Self {
        Self::new(Self::DEFAULT_ID)
    }

    pub fn soft() -> Self {
        Self::new(Self::SOFT_ID)
    }

    pub fn dark() -> Self {
        Self::new(Self::DARK_ID)
    }

    pub fn accent() -> Self {
        Self::new(Self::ACCENT_ID)
    }

    pub fn sticky() -> Self {
        Self::new(Self::STICKY_ID)
    }

    pub fn sage() -> Self {
        Self::new(Self::SAGE_ID)
    }

    pub fn sky() -> Self {
        Self::new(Self::SKY_ID)
    }

    pub fn rose() -> Self {
        Self::new(Self::ROSE_ID)
    }

    pub fn lavender() -> Self {
        Self::new(Self::LAVENDER_ID)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for StyleId {
    fn default() -> Self {
        Self::default_slot()
    }
}

impl From<&str> for StyleId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Typography size preset for text cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextSize {
    S,
    #[default]
    M,
    L,
}

/// Supported languages for code blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeLang {
    #[default]
    Python,
    TypeScript,
    JavaScript,
    Rust,
    Shell,
    Json,
}

impl CodeLang {
    /// Human-readable language label shown in the UI.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Rust => "Rust",
            Self::Shell => "Shell",
            Self::Json => "JSON",
        }
    }
}

/// Edge attachment side on a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Automatically choose the side from the relative positions of both endpoints.
    #[default]
    Auto,
    Top,
    Right,
    Bottom,
    Left,
}

/// Screen corner for the signature overlay (shared by per-board overrides and global settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    #[default]
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

/// Free-element geometric shape kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    #[default]
    Ellipse,
}

/// Normalized image crop rectangle (all components in `0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
