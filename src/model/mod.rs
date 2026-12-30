//! Core data models (lowest layer; no business logic or GPUI dependency).

pub mod board;
pub mod markdown;
pub mod sample;
pub mod settings;
pub mod types;

pub use board::{
    BOARD_VERSION, Board, CanvasSignature, Chapter, ChapterId, Edge, EdgeId, FreeContent,
    FreeElement, FreeId, LoadError, Node, NodeContent, NodeId, PlaybackProgressSnapshot,
    ProgressChapterSegment, ValidationError,
};
pub use markdown::{
    MarkdownBlock, MarkdownEnterEdit, MarkdownLineKind, TableColAlign, apply_markdown_list_indent,
    apply_markdown_smart_enter, classify_markdown_line, markdown_display_name,
    markdown_list_item_count, parse_card_markdown,
};
pub use settings::{
    AppSettings, AutoResizeMode, DEFAULT_COMPACT_PRESENTER_HEIGHT, DEFAULT_COMPACT_PRESENTER_WIDTH,
    DEFAULT_PRESENTER_FONT_SIZE, DEFAULT_PRESENTER_SCROLL_SPEED, MAX_COMPACT_PRESENTER_HEIGHT,
    MAX_COMPACT_PRESENTER_WIDTH, MAX_PRESENTER_FONT_SIZE, MAX_RECENT_FILES,
    MIN_COMPACT_PRESENTER_HEIGHT, MIN_COMPACT_PRESENTER_WIDTH, MIN_PRESENTER_FONT_SIZE,
    PRESENTER_SCROLL_SPEED_PRESETS, PlaybackSettings, RecentFileEntry, SETTINGS_VERSION,
    SignatureItem, SignatureLayout, SignaturePlatform, SignatureSettings, UpdateSettings,
    VoiceLocale, format_relative_time, format_relative_time_for, unix_now_secs,
};
pub use types::{
    AppearancePreference, BarItem, CardSurface, CodeLang, Corner, CropRect, ImageFrame,
    MIN_VIDEO_TRIM_SPAN_MS, ShapeKind, Side, StyleId, TemplateId, TextAlign, TextSize, ThemeMode,
    VideoFrame, VideoPlayback, VideoSpeed, effective_video_trim_range, extract_first_number,
    format_bar_lines, format_bar_number, format_video_time_ms, is_video_trimmed, next_micro_tilt,
    normalize_video_trim, parse_bar_lines, stat_value_font_size, video_poster_target_ms,
};
