//! Shared value types used across board, theme, syntax highlighting, and global settings.

use serde::{Deserialize, Serialize};

/// Board template identifier. Can be switched losslessly at any time because all templates share
/// identical typography and layout metrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateId {
    /// Warm paper & terracotta aesthetic ("暖米纸张").
    #[default]
    Beige,
    /// Cool technical slate & cobalt blue aesthetic ("工程岩灰").
    Slate,
    /// Crisp gallery ink & vermilion aesthetic ("画报墨白").
    Editorial,
}

impl TemplateId {
    /// All built-in canvas templates in UI display order.
    pub const ALL: [Self; 3] = [Self::Beige, Self::Slate, Self::Editorial];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Beige => "beige",
            Self::Slate => "slate",
            Self::Editorial => "editorial",
        }
    }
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

/// Visual surface style for text cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardSurface {
    /// Standard filled card with border and rounded corners (default).
    #[default]
    Solid,
    /// Transparent fill with crisp 1.5px outline stroke (lightweight wireframe contrast).
    Outline,
    /// Frameless bare typography floating directly on the canvas (no card box, no focus ring).
    Plain,
    /// Soft matte tinted highlight card for takeaways and conclusions (no border or focus ring).
    Callout,
}

impl CardSurface {
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Solid)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Outline => "outline",
            Self::Plain => "plain",
            Self::Callout => "callout",
        }
    }

    /// Resolve `(pad_left, pad_right, pad_y)` in world pixels for a text card given its size preset padding.
    pub fn paddings(self, preset_pad: f32) -> (f32, f32, f32) {
        match self {
            Self::Solid | Self::Outline => (preset_pad, preset_pad, preset_pad),
            Self::Plain => (8.0, 8.0, 6.0),
            Self::Callout => (preset_pad, preset_pad, (preset_pad * 0.78).max(18.0)),
        }
    }
}

/// Horizontal text alignment for text cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
}

impl TextAlign {
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Left)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
        }
    }
}

/// Decorative frame style for image cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFrame {
    /// Clean standard card frame (default).
    #[default]
    None,
    /// Minimal macOS-style window top bar with 3 subtle traffic-light dots.
    Window,
    /// Warm instant-photo frame with generous bottom caption margin (Polaroid feel).
    Polaroid,
}

impl ImageFrame {
    /// Height of the macOS-style minimal window title bar in world pixels.
    pub const WINDOW_HEADER_H: f32 = 28.0;

    pub const fn is_default(&self) -> bool {
        matches!(self, Self::None)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Window => "window",
            Self::Polaroid => "polaroid",
        }
    }

    /// Resolve `(pad_x, top_offset, bottom_pad, outer_radius, image_radius)` in world pixels
    /// given the template's base `image_metrics.padding`, `style.radius`, and `image_metrics.image_radius`,
    /// plus whether a Markdown caption is present.
    pub fn geometry(
        self,
        base_pad: f32,
        base_outer_radius: f32,
        base_img_radius: f32,
        has_caption: bool,
    ) -> (f32, f32, f32, f32, f32) {
        match self {
            Self::None => (base_pad, base_pad, base_pad, base_outer_radius, base_img_radius),
            Self::Window => (
                10.0,
                Self::WINDOW_HEADER_H + 10.0,
                if has_caption { 14.0 } else { 10.0 },
                base_outer_radius.min(12.0),
                6.0,
            ),
            Self::Polaroid => (
                14.0,
                14.0,
                if has_caption { 26.0 } else { 44.0 },
                6.0,
                2.0,
            ),
        }
    }
}

/// Visual frame style for video cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoFrame {
    /// Borderless canvas fusion — zero card box, zero shadow, zero focus ring (default).
    #[default]
    Seamless,
    /// Standard rounded card box with optional Markdown caption below.
    Card,
    /// macOS 3-dot window header frame, ideal for screen recordings.
    Window,
}

impl VideoFrame {
    /// Height of the macOS-style minimal window title bar in world pixels.
    pub const WINDOW_HEADER_H: f32 = ImageFrame::WINDOW_HEADER_H;

    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Seamless)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Seamless => "seamless",
            Self::Card => "card",
            Self::Window => "window",
        }
    }

    /// Cycle frame style: `Seamless -> Card -> Window -> Seamless`.
    pub const fn next_cycle(self) -> Self {
        match self {
            Self::Seamless => Self::Card,
            Self::Card => Self::Window,
            Self::Window => Self::Seamless,
        }
    }

    /// Resolve `(pad_x, top_offset, bottom_pad, outer_radius, video_radius)` in world pixels
    /// given the template's base `image_metrics.padding`, `style.radius`, and `image_metrics.image_radius`,
    /// plus whether a Markdown caption is present (only rendered in `Card` / `Window` frames).
    pub fn geometry(
        self,
        base_pad: f32,
        base_outer_radius: f32,
        base_media_radius: f32,
        has_caption: bool,
    ) -> (f32, f32, f32, f32, f32) {
        match self {
            Self::Seamless => (0.0, 0.0, 0.0, 0.0, 0.0),
            Self::Card => (
                base_pad,
                base_pad,
                base_pad,
                base_outer_radius,
                base_media_radius,
            ),
            Self::Window => (
                10.0,
                Self::WINDOW_HEADER_H + 10.0,
                if has_caption { 14.0 } else { 10.0 },
                base_outer_radius.min(12.0),
                6.0,
            ),
        }
    }
}

/// Playback behavior for video cards when revealed in play mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoPlayback {
    /// Plays once from frame 0 and holds on the final frame (default).
    #[default]
    Hold,
    /// Seamless loop while step is active.
    Loop,
}

impl VideoPlayback {
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Hold)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Loop => "loop",
        }
    }

    /// Toggle between `Hold` and `Loop`.
    pub const fn toggle(self) -> Self {
        match self {
            Self::Hold => Self::Loop,
            Self::Loop => Self::Hold,
        }
    }
}

/// Playback speed preset for video cards (`1×`, `1.25×`, `1.5×`, `2×`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum VideoSpeed {
    #[default]
    #[serde(rename = "1x")]
    X1,
    #[serde(rename = "1.25x")]
    X1_25,
    #[serde(rename = "1.5x")]
    X1_5,
    #[serde(rename = "2x")]
    X2,
}

impl VideoSpeed {
    pub const ALL: [Self; 4] = [Self::X1, Self::X1_25, Self::X1_5, Self::X2];

    pub const fn is_default(&self) -> bool {
        matches!(self, Self::X1)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X1 => "1x",
            Self::X1_25 => "1.25x",
            Self::X1_5 => "1.5x",
            Self::X2 => "2x",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::X1 => "1×",
            Self::X1_25 => "1.25×",
            Self::X1_5 => "1.5×",
            Self::X2 => "2×",
        }
    }

    pub const fn rate(self) -> f32 {
        match self {
            Self::X1 => 1.0,
            Self::X1_25 => 1.25,
            Self::X1_5 => 1.5,
            Self::X2 => 2.0,
        }
    }

    /// Cycle through speed presets: `1× -> 1.25× -> 1.5× -> 2× -> 1×`.
    pub const fn next_cycle(self) -> Self {
        match self {
            Self::X1 => Self::X1_25,
            Self::X1_25 => Self::X1_5,
            Self::X1_5 => Self::X2,
            Self::X2 => Self::X1,
        }
    }

    /// Parse from string forms like `"1.5x"`, `"1.5×"`, or `"1.5"`.
    pub fn parse_loose(raw: &str) -> Option<Self> {
        let trimmed = raw
            .trim()
            .to_ascii_lowercase()
            .trim_end_matches(['x', '×'])
            .to_string();
        match trimmed.as_str() {
            "1" | "1.0" | "1.00" => Some(Self::X1),
            "1.25" => Some(Self::X1_25),
            "1.5" | "1.50" => Some(Self::X1_5),
            "2" | "2.0" | "2.00" => Some(Self::X2),
            _ => None,
        }
    }

    /// Map a numeric rate (`1.0`, `1.25`, `1.5`, `2.0`) to its exact preset if within tolerance.
    pub fn from_rate_exact(rate: f64) -> Option<Self> {
        if !rate.is_finite() {
            return None;
        }
        Self::ALL
            .into_iter()
            .find(|s| (f64::from(s.rate()) - rate).abs() < 0.01)
    }
}

/// Minimum playable duration (ms) enforced between `trim_start_ms` and `trim_end_ms`.
pub const MIN_VIDEO_TRIM_SPAN_MS: u32 = 200;

/// Normalize `(trim_start_ms, trim_end_ms)` into canonical persisted values against `duration_ms`.
///
/// Convention: persisted `trim_end_ms == 0` means "untrimmed tail (play through natural end)".
pub fn normalize_video_trim(duration_ms: u32, trim_start_ms: u32, trim_end_ms: u32) -> (u32, u32) {
    if duration_ms == 0 {
        return (0, 0);
    }
    let min_span = MIN_VIDEO_TRIM_SPAN_MS.min(duration_ms);
    let raw_end = if trim_end_ms == 0 || trim_end_ms >= duration_ms {
        duration_ms
    } else {
        trim_end_ms
    };
    let start = trim_start_ms.min(duration_ms.saturating_sub(min_span));
    let end = raw_end.max(start.saturating_add(min_span)).min(duration_ms);
    let stored_end = if end >= duration_ms { 0 } else { end };
    (start, stored_end)
}

/// Resolve concrete `(effective_start_ms, effective_end_ms)` playback bounds in `[0, duration_ms]`.
pub fn effective_video_trim_range(
    duration_ms: u32,
    trim_start_ms: u32,
    trim_end_ms: u32,
) -> (u32, u32) {
    if duration_ms == 0 {
        return (0, 0);
    }
    let (start, stored_end) = normalize_video_trim(duration_ms, trim_start_ms, trim_end_ms);
    let end = if stored_end == 0 { duration_ms } else { stored_end };
    (start, end)
}

/// Returns `true` when a video card has an active non-default start or end trim.
pub fn is_video_trimmed(duration_ms: u32, trim_start_ms: u32, trim_end_ms: u32) -> bool {
    if duration_ms == 0 {
        return false;
    }
    let (start, end) = effective_video_trim_range(duration_ms, trim_start_ms, trim_end_ms);
    start > 0 || end < duration_ms
}

/// Compute the 95% settled poster timestamp (ms) inside the effective trimmed playback range.
pub fn video_poster_target_ms(duration_ms: u32, trim_start_ms: u32, trim_end_ms: u32) -> u32 {
    if duration_ms == 0 {
        return 0;
    }
    let (start, end) = effective_video_trim_range(duration_ms, trim_start_ms, trim_end_ms);
    let span = end.saturating_sub(start);
    if span <= 50 {
        return start;
    }
    let target = start.saturating_add(((span as f64) * 0.95).round() as u32);
    target.min(end.saturating_sub(20).max(start))
}

/// Format a video timestamp (ms) compactly as `M:SS.d` (e.g. `0:02.5`, `1:04.0`).
pub fn format_video_time_ms(ms: u32) -> String {
    let tenths = ((ms as f64) / 100.0).round() as u64;
    let total_secs = tenths / 10;
    let dec = tenths % 10;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}.{dec}")
}

/// Cycle card micro-tilt angle for quick 1-click tactile variation: `0° -> -2.5° -> +2.5° -> 0°`.
pub fn next_micro_tilt(deg: f32) -> f32 {
    if deg.abs() < 0.1 {
        -2.5
    } else if deg < 0.0 {
        2.5
    } else {
        0.0
    }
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

/// One horizontal proportional bar row inside a [`crate::model::NodeContent::Bar`] card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: f32,
    /// Optional formatted readout shown on the right (e.g. `"120 FPS"`, `"98%"`).
    /// Falls back to a clean formatted `value` when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub display: String,
}

impl BarItem {
    /// Human-readable right-side text for this bar item.
    pub fn display_text(&self) -> String {
        let trimmed = self.display.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
        format_bar_number(self.value)
    }
}

/// Format a numeric bar value cleanly without noisy trailing zeros (`92.0` -> `"92"`, `4.25` -> `"4.25"`).
pub fn format_bar_number(v: f32) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if (v - v.round()).abs() < 1e-4 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Extract the first finite number from a display string such as `"120 FPS"`, `"$4.2M"`, `"1,250 ms"`, or `"98%"`.
pub fn extract_first_number(text: &str) -> Option<f32> {
    let bytes = text.as_bytes();
    let mut start = None;
    for (idx, &b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            start = Some(idx);
            break;
        }
        if (b == b'-' || b == b'+') && bytes.get(idx + 1).is_some_and(u8::is_ascii_digit) {
            start = Some(idx);
            break;
        }
    }
    let start = start?;
    let mut cleaned = String::new();
    let mut seen_dot = false;
    for (offset, &b) in bytes[start..].iter().enumerate() {
        if offset == 0 && (b == b'-' || b == b'+') {
            cleaned.push(b as char);
        } else if b.is_ascii_digit() {
            cleaned.push(b as char);
        } else if b == b',' {
            continue;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            cleaned.push('.');
        } else {
            break;
        }
    }
    cleaned.parse::<f32>().ok().filter(|n| n.is_finite())
}

/// Parse user-friendly multiline text (`"Label: 120 FPS"` / `"方案 A：92%"` / `"Rust | 88"`) into [`BarItem`] rows.
pub fn parse_bar_lines(raw: &str) -> Vec<BarItem> {
    let mut out = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let split = line
            .find([':', '：', '|', '\t'])
            .map(|idx| {
                let sep_len = line[idx..].chars().next().map_or(1, char::len_utf8);
                (line[..idx].trim(), line[idx + sep_len..].trim())
            });
        let (label, rhs) = if let Some((l, r)) = split {
            (l.to_string(), r.to_string())
        } else if let Some((l, r)) = line.rsplit_once(char::is_whitespace)
            && extract_first_number(r).is_some()
        {
            (l.trim().to_string(), r.trim().to_string())
        } else {
            (line.to_string(), String::new())
        };

        let value = extract_first_number(&rhs).unwrap_or(0.0).max(0.0);
        out.push(BarItem {
            label,
            value,
            display: rhs,
        });
    }
    out
}

/// Format [`BarItem`] rows back into clean editable lines (`"Label: 120 FPS"`).
pub fn format_bar_lines(items: &[BarItem]) -> String {
    items
        .iter()
        .map(|item| {
            let label = item.label.trim();
            let disp = item.display_text();
            if item.display.trim().is_empty() && item.value <= 0.0 && !label.is_empty() {
                label.to_string()
            } else if label.is_empty() {
                disp
            } else {
                format!("{label}: {disp}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Choose a clean, proportional font size for a `Stat` hero value based on its visible character width.
pub fn stat_value_font_size(value: &str, card_w: f32) -> f32 {
    let visual_units: f32 = value
        .trim()
        .chars()
        .map(|c| if c.is_ascii() { 0.62 } else { 1.0 })
        .sum();
    let max_fit = if visual_units > 0.1 {
        ((card_w - 52.0).max(120.0) / visual_units).clamp(26.0, 50.0)
    } else {
        50.0
    };
    max_fit.min(50.0).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_lines_parse_and_roundtrip_bilingual_units() {
        let raw = "GPUI 原生: 120 FPS\nElectron 方案：45 FPS\nWebView | 1,250 ms\n纯数字 82.5\n";
        let items = parse_bar_lines(raw);
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].label, "GPUI 原生");
        assert_eq!(items[0].value, 120.0);
        assert_eq!(items[0].display, "120 FPS");

        assert_eq!(items[1].label, "Electron 方案");
        assert_eq!(items[1].value, 45.0);
        assert_eq!(items[1].display, "45 FPS");

        assert_eq!(items[2].label, "WebView");
        assert_eq!(items[2].value, 1250.0);
        assert_eq!(items[2].display, "1,250 ms");

        assert_eq!(items[3].label, "纯数字");
        assert_eq!(items[3].value, 82.5);
        assert_eq!(items[3].display_text(), "82.5");

        let formatted = format_bar_lines(&items);
        let reparsed = parse_bar_lines(&formatted);
        assert_eq!(reparsed, items);
    }

    #[test]
    fn video_frame_and_playback_helpers_and_serde() {
        assert_eq!(VideoFrame::default(), VideoFrame::Seamless);
        assert!(VideoFrame::Seamless.is_default());
        assert!(!VideoFrame::Card.is_default());
        assert!(!VideoFrame::Window.is_default());
        assert_eq!(VideoFrame::Seamless.as_str(), "seamless");
        assert_eq!(VideoFrame::Card.as_str(), "card");
        assert_eq!(VideoFrame::Window.as_str(), "window");
        assert_eq!(VideoFrame::Seamless.next_cycle(), VideoFrame::Card);
        assert_eq!(VideoFrame::Card.next_cycle(), VideoFrame::Window);
        assert_eq!(VideoFrame::Window.next_cycle(), VideoFrame::Seamless);

        assert_eq!(VideoFrame::Seamless.geometry(14.0, 14.0, 10.0, true), (0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(VideoFrame::Card.geometry(14.0, 14.0, 10.0, false), (14.0, 14.0, 14.0, 14.0, 10.0));
        assert_eq!(
            VideoFrame::Window.geometry(14.0, 16.0, 10.0, true),
            (10.0, VideoFrame::WINDOW_HEADER_H + 10.0, 14.0, 12.0, 6.0)
        );

        assert_eq!(VideoPlayback::default(), VideoPlayback::Hold);
        assert!(VideoPlayback::Hold.is_default());
        assert!(!VideoPlayback::Loop.is_default());
        assert_eq!(VideoPlayback::Hold.as_str(), "hold");
        assert_eq!(VideoPlayback::Loop.as_str(), "loop");
        assert_eq!(VideoPlayback::Hold.toggle(), VideoPlayback::Loop);
        assert_eq!(VideoPlayback::Loop.toggle(), VideoPlayback::Hold);

        assert_eq!(
            serde_json::to_string(&VideoFrame::Window).unwrap(),
            "\"window\""
        );
        assert_eq!(
            serde_json::from_str::<VideoFrame>("\"seamless\"").unwrap(),
            VideoFrame::Seamless
        );
        assert_eq!(
            serde_json::to_string(&VideoPlayback::Loop).unwrap(),
            "\"loop\""
        );
        assert_eq!(
            serde_json::from_str::<VideoPlayback>("\"hold\"").unwrap(),
            VideoPlayback::Hold
        );

        assert_eq!(VideoSpeed::default(), VideoSpeed::X1);
        assert!(VideoSpeed::X1.is_default());
        assert_eq!(VideoSpeed::X1.next_cycle(), VideoSpeed::X1_25);
        assert_eq!(VideoSpeed::X1_25.next_cycle(), VideoSpeed::X1_5);
        assert_eq!(VideoSpeed::X1_5.next_cycle(), VideoSpeed::X2);
        assert_eq!(VideoSpeed::X2.next_cycle(), VideoSpeed::X1);
        assert_eq!(VideoSpeed::X1_5.rate(), 1.5);
        assert_eq!(VideoSpeed::parse_loose("1.5x"), Some(VideoSpeed::X1_5));
        assert_eq!(VideoSpeed::parse_loose("1.25×"), Some(VideoSpeed::X1_25));
        assert_eq!(VideoSpeed::parse_loose("2"), Some(VideoSpeed::X2));
        assert_eq!(VideoSpeed::from_rate_exact(1.25), Some(VideoSpeed::X1_25));
        assert_eq!(VideoSpeed::from_rate_exact(3.0), None);
        assert_eq!(
            serde_json::to_string(&VideoSpeed::X1_5).unwrap(),
            "\"1.5x\""
        );
        assert_eq!(
            serde_json::from_str::<VideoSpeed>("\"2x\"").unwrap(),
            VideoSpeed::X2
        );

        // Trim normalization & helpers
        assert_eq!(normalize_video_trim(0, 500, 1000), (0, 0));
        assert_eq!(normalize_video_trim(10_000, 0, 0), (0, 0));
        assert_eq!(normalize_video_trim(10_000, 0, 10_000), (0, 0));
        assert_eq!(normalize_video_trim(10_000, 2000, 8000), (2000, 8000));
        assert_eq!(normalize_video_trim(10_000, 9950, 9990), (9800, 0));
        assert_eq!(normalize_video_trim(10_000, 5000, 4000), (5000, 5200));
        assert_eq!(effective_video_trim_range(10_000, 2000, 0), (2000, 10_000));
        assert!(!is_video_trimmed(10_000, 0, 0));
        assert!(is_video_trimmed(10_000, 500, 0));
        assert!(is_video_trimmed(10_000, 0, 8000));
        assert_eq!(video_poster_target_ms(10_000, 2000, 6000), 5800);
        assert_eq!(format_video_time_ms(0), "0:00.0");
        assert_eq!(format_video_time_ms(2_450), "0:02.5");
        assert_eq!(format_video_time_ms(65_000), "1:05.0");
    }
}
