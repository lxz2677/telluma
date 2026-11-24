//! Reusable GPUI single-line / multi-line wrapped text input implementing native macOS IME
//! (`EntityInputHandler`) via GPUI's `WrappedLine` shaper.
//!
//! Supports both borderless inline canvas editing (including Bear/Obsidian-style live per-line
//! Markdown typography) and bordered form inputs for Settings (Phase 5).

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font, FontWeight,
    GlobalElementId, Hsla, InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill, point,
    prelude::*, px, relative, size,
};

use crate::engine::format_markdown_link_paste;
use crate::model::{
    MarkdownLineKind, apply_markdown_list_indent, apply_markdown_smart_enter,
    classify_markdown_line,
};

actions!(
    text_field,
    [
        TfBackspace,
        TfDelete,
        TfLeft,
        TfRight,
        TfUp,
        TfDown,
        TfSelectLeft,
        TfSelectRight,
        TfSelectUp,
        TfSelectDown,
        TfSelectAll,
        TfHome,
        TfEnd,
        TfEnter,
        TfShiftEnter,
        TfTab,
        TfShiftTab,
        TfPaste,
        TfCopy,
        TfCut,
        TfCommit,
        TfEscape,
    ]
);

/// Register all `TextField` keybindings scoped strictly to `"TextField"` key context.
pub fn register_text_field_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", TfBackspace, Some("TextField")),
        KeyBinding::new("delete", TfDelete, Some("TextField")),
        KeyBinding::new("left", TfLeft, Some("TextField")),
        KeyBinding::new("right", TfRight, Some("TextField")),
        KeyBinding::new("up", TfUp, Some("TextField")),
        KeyBinding::new("down", TfDown, Some("TextField")),
        KeyBinding::new("shift-left", TfSelectLeft, Some("TextField")),
        KeyBinding::new("shift-right", TfSelectRight, Some("TextField")),
        KeyBinding::new("shift-up", TfSelectUp, Some("TextField")),
        KeyBinding::new("shift-down", TfSelectDown, Some("TextField")),
        KeyBinding::new("cmd-a", TfSelectAll, Some("TextField")),
        KeyBinding::new("cmd-left", TfHome, Some("TextField")),
        KeyBinding::new("home", TfHome, Some("TextField")),
        KeyBinding::new("cmd-right", TfEnd, Some("TextField")),
        KeyBinding::new("end", TfEnd, Some("TextField")),
        KeyBinding::new("enter", TfEnter, Some("TextField")),
        KeyBinding::new("shift-enter", TfShiftEnter, Some("TextField")),
        KeyBinding::new("tab", TfTab, Some("TextField")),
        KeyBinding::new("shift-tab", TfShiftTab, Some("TextField")),
        KeyBinding::new("cmd-v", TfPaste, Some("TextField")),
        KeyBinding::new("cmd-c", TfCopy, Some("TextField")),
        KeyBinding::new("cmd-x", TfCut, Some("TextField")),
        KeyBinding::new("cmd-enter", TfCommit, Some("TextField")),
        KeyBinding::new("escape", TfEscape, Some("TextField")),
    ]);
}

/// How the `Enter` key behaves inside a [`TextField`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterMode {
    /// Insert a literal `\n` newline.
    Newline,
    /// Emit [`TextFieldEvent::SubmitEnter`] (e.g. single-line labels, frame titles, edge pills).
    EmitEvent,
}

/// Events emitted by [`TextField`] to its parent container (`CanvasView` / `SettingsView`).
#[derive(Debug, Clone)]
pub enum TextFieldEvent {
    Changed(String),
    SubmitEnter,
    SubmitShiftEnter,
    CommitEdit,
}

/// Per-line live Markdown typography theme (Bear / Obsidian Live Preview style) for cards.
#[derive(Debug, Clone, Copy)]
pub struct MarkdownLiveTheme {
    pub tag_size_px: f32,
    pub title_size_px: f32,
    pub title_weight: FontWeight,
    pub h2_size_px: f32,
    pub h3_size_px: f32,
    pub body_size_px: f32,
    pub title_line_height: f32,
    pub body_line_height: f32,
    pub list_line_height: f32,
    pub tag_color: Hsla,
    pub title_color: Hsla,
    pub body_color: Hsla,
    pub syntax_color: Hsla,
    pub list_marker_color: Hsla,
    pub block_gap_px: f32,
    pub list_item_gap_px: f32,
    pub list_sub_indent_px: f32,
}

/// Visual & behavioral configuration for a [`TextField`].
#[derive(Debug, Clone)]
pub struct TextFieldConfig {
    pub placeholder: SharedString,
    pub multiline: bool,
    pub enter_mode: EnterMode,
    pub tab_spaces: Option<usize>,
    pub font_family: &'static str,
    pub font_size_px: f32,
    pub font_weight: FontWeight,
    pub line_height_ratio: f32,
    pub text_color: Hsla,
    pub placeholder_color: Hsla,
    pub accent_color: Hsla,
    /// When `true`, renders pure borderless text (zero box/border/fill) for inline canvas editing.
    pub borderless: bool,
    pub field_bg: Hsla,
    pub field_border: Hsla,
    pub wrap_width_px: Option<f32>,
    /// Optional live per-line Markdown styling (enabled on `Text` cards).
    pub markdown_theme: Option<MarkdownLiveTheme>,
}

/// Shaped layout for one `\n`-delimited logical paragraph inside a [`TextField`].
struct ParagraphLayout {
    byte_range: Range<usize>,
    x_offset: Pixels,
    y_offset: Pixels,
    height: Pixels,
    line_height: Pixels,
    line: WrappedLine,
}

/// Reusable single-line or multi-line wrapped text input with native macOS IME support.
pub struct TextField {
    focus_handle: FocusHandle,
    content: String,
    cfg: TextFieldConfig,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    paragraphs: Vec<ParagraphLayout>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl TextField {
    pub fn new(initial: String, cfg: TextFieldConfig, cx: &mut Context<Self>) -> Self {
        let end = initial.len();
        Self {
            focus_handle: cx.focus_handle(),
            content: initial,
            cfg,
            selected_range: end..end,
            selection_reversed: false,
            marked_range: None,
            paragraphs: Vec::new(),
            last_bounds: None,
            is_selecting: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.cfg.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn update_colors(
        &mut self,
        text_color: Hsla,
        placeholder_color: Hsla,
        accent_color: Hsla,
        field_bg: Hsla,
        field_border: Hsla,
        cx: &mut Context<Self>,
    ) {
        self.cfg.text_color = text_color;
        self.cfg.placeholder_color = placeholder_color;
        self.cfg.accent_color = accent_color;
        self.cfg.field_bg = field_bg;
        self.cfg.field_border = field_border;
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    /// Update live scaled font size, wrap width, and optional Markdown theme on camera zoom changes.
    pub fn sync_metrics(
        &mut self,
        font_size_px: f32,
        wrap_width_px: Option<f32>,
        markdown_theme: Option<MarkdownLiveTheme>,
    ) {
        self.cfg.font_size_px = font_size_px.max(1.0);
        self.cfg.wrap_width_px = wrap_width_px.map(|w| w.max(8.0));
        self.cfg.markdown_theme = markdown_theme;
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let clamped = self.clamp_char_boundary(offset);
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        let clamped = self.clamp_char_boundary(offset);
        if self.selection_reversed {
            self.selected_range.start = clamped;
        } else {
            self.selected_range.end = clamped;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn clamp_char_boundary(&self, offset: usize) -> usize {
        let mut idx = offset.min(self.content.len());
        while idx > 0 && !self.content.is_char_boundary(idx) {
            idx -= 1;
        }
        idx
    }

    fn prev_char_boundary(&self, offset: usize) -> usize {
        let clamped = self.clamp_char_boundary(offset);
        self.content[..clamped]
            .char_indices()
            .next_back()
            .map_or(0, |(idx, _)| idx)
    }

    fn next_char_boundary(&self, offset: usize) -> usize {
        let clamped = self.clamp_char_boundary(offset);
        self.content[clamped..]
            .chars()
            .next()
            .map_or(self.content.len(), |ch| clamped + ch.len_utf8())
    }

    fn offset_from_utf16(&self, utf16_offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.content.chars() {
            if utf16 >= utf16_offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn offset_to_utf16(&self, utf8_offset: usize) -> usize {
        let clamped = self.clamp_char_boundary(utf8_offset);
        self.content[..clamped].encode_utf16().count()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn position_and_lh_for_offset(&self, offset: usize) -> (Point<Pixels>, Pixels) {
        let default_lh = px((self.cfg.font_size_px * self.cfg.line_height_ratio).max(1.0));
        if self.content.is_empty() || self.paragraphs.is_empty() {
            let lh = self.paragraphs.first().map_or(default_lh, |p| p.line_height);
            return (point(px(0.0), px(0.0)), lh);
        }
        let clamped = self.clamp_char_boundary(offset);
        for para in &self.paragraphs {
            if clamped >= para.byte_range.start && clamped <= para.byte_range.end {
                let local_idx = clamped - para.byte_range.start;
                let local_pt = para
                    .line
                    .position_for_index(local_idx, para.line_height)
                    .unwrap_or_else(|| point(px(0.0), px(0.0)));
                return (
                    point(para.x_offset + local_pt.x, para.y_offset + local_pt.y),
                    para.line_height,
                );
            }
        }
        if let Some(last) = self.paragraphs.last() {
            let local_pt = last
                .line
                .position_for_index(last.line.len(), last.line_height)
                .unwrap_or_else(|| point(px(0.0), px(0.0)));
            return (
                point(last.x_offset + local_pt.x, last.y_offset + local_pt.y),
                last.line_height,
            );
        }
        (point(px(0.0), px(0.0)), default_lh)
    }

    fn offset_for_local_position(&self, local_pos: Point<Pixels>) -> usize {
        if self.content.is_empty() || self.paragraphs.is_empty() {
            return 0;
        }
        if local_pos.y < px(0.0) {
            let first = &self.paragraphs[0];
            let idx = first
                .line
                .closest_index_for_position(
                    point((local_pos.x - first.x_offset).max(px(0.0)), px(0.0)),
                    first.line_height,
                )
                .unwrap_or_else(|i| i);
            return (first.byte_range.start + idx).min(first.byte_range.end);
        }

        // Choose the paragraph closest vertically (handles inter-paragraph gaps cleanly).
        for (i, para) in self.paragraphs.iter().enumerate() {
            let next_top = self
                .paragraphs
                .get(i + 1)
                .map_or(Pixels::MAX, |next| next.y_offset);
            let split_y = if next_top < Pixels::MAX {
                (para.y_offset + para.height + next_top) * 0.5
            } else {
                Pixels::MAX
            };
            if local_pos.y < split_y {
                let max_local_y = (para.height - para.line_height * 0.5).max(px(0.0));
                let local_y = (local_pos.y - para.y_offset).clamp(px(0.0), max_local_y);
                let idx = para
                    .line
                    .closest_index_for_position(
                        point((local_pos.x - para.x_offset).max(px(0.0)), local_y),
                        para.line_height,
                    )
                    .unwrap_or_else(|i| i);
                return (para.byte_range.start + idx).min(para.byte_range.end);
            }
        }

        self.content.len()
    }

    fn index_for_mouse_position(&self, screen_pos: Point<Pixels>) -> usize {
        let Some(bounds) = self.last_bounds else {
            return self.content.len();
        };
        let local = point(screen_pos.x - bounds.origin.x, screen_pos.y - bounds.origin.y);
        self.offset_for_local_position(local)
    }

    fn move_vertical(&mut self, dir: f32, select: bool, window: &Window, cx: &mut Context<Self>) {
        if self.paragraphs.is_empty() {
            return;
        }
        let cur_offset = self.cursor_offset();
        let (cur_pos, cur_lh) = self.position_and_lh_for_offset(cur_offset);

        // Locate current paragraph so stepping across inter-paragraph gaps lands cleanly on the
        // neighboring paragraph rather than snapping back to the same line.
        let cur_para_idx = self
            .paragraphs
            .iter()
            .position(|p| cur_offset >= p.byte_range.start && cur_offset <= p.byte_range.end)
            .unwrap_or(0);
        let cur_para = &self.paragraphs[cur_para_idx];

        let target_offset = if dir < 0.0 {
            if cur_pos.y - cur_para.y_offset >= cur_lh * 0.5 {
                // Move up one visual wrapped row inside the same paragraph.
                self.offset_for_local_position(point(cur_pos.x, cur_pos.y - cur_lh * 0.6))
            } else if cur_para_idx > 0 {
                // Step to the last visual row of the previous paragraph.
                let prev = &self.paragraphs[cur_para_idx - 1];
                let y = prev.y_offset + (prev.height - prev.line_height * 0.5).max(px(0.0));
                self.offset_for_local_position(point(cur_pos.x, y))
            } else {
                0
            }
        } else if cur_pos.y + cur_lh * 1.2 < cur_para.y_offset + cur_para.height {
            // Move down one visual wrapped row inside the same paragraph.
            self.offset_for_local_position(point(cur_pos.x, cur_pos.y + cur_lh * 1.4))
        } else if cur_para_idx + 1 < self.paragraphs.len() {
            // Step to the first visual row of the next paragraph.
            let next = &self.paragraphs[cur_para_idx + 1];
            let y = next.y_offset + next.line_height * 0.3;
            self.offset_for_local_position(point(cur_pos.x, y))
        } else {
            self.content.len()
        };

        if select {
            self.select_to(target_offset, window, cx);
        } else {
            self.move_to(target_offset, window, cx);
        }
    }

    fn sanitize_inserted(&self, raw: &str) -> String {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        if self.cfg.multiline {
            normalized
        } else {
            normalized.replace('\n', " ")
        }
    }

    // =========================================================================
    // Action handlers
    // =========================================================================

    fn on_left(&mut self, _: &TfLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.prev_char_boundary(self.cursor_offset());
            self.move_to(prev, window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn on_right(&mut self, _: &TfRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_char_boundary(self.cursor_offset());
            self.move_to(next, window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn on_up(&mut self, _: &TfUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1.0, false, window, cx);
    }

    fn on_down(&mut self, _: &TfDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1.0, false, window, cx);
    }

    fn on_select_left(&mut self, _: &TfSelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let prev = self.prev_char_boundary(self.cursor_offset());
        self.select_to(prev, window, cx);
    }

    fn on_select_right(&mut self, _: &TfSelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.next_char_boundary(self.cursor_offset());
        self.select_to(next, window, cx);
    }

    fn on_select_up(&mut self, _: &TfSelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1.0, true, window, cx);
    }

    fn on_select_down(&mut self, _: &TfSelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1.0, true, window, cx);
    }

    fn on_select_all(&mut self, _: &TfSelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn on_home(&mut self, _: &TfHome, window: &mut Window, cx: &mut Context<Self>) {
        let cur = self.cursor_offset();
        let line_start = self.content[..cur].rfind('\n').map_or(0, |i| i + 1);
        self.move_to(line_start, window, cx);
    }

    fn on_end(&mut self, _: &TfEnd, window: &mut Window, cx: &mut Context<Self>) {
        let cur = self.cursor_offset();
        let line_end = self.content[cur..]
            .find('\n')
            .map_or(self.content.len(), |rel| cur + rel);
        self.move_to(line_end, window, cx);
    }

    fn on_backspace(&mut self, _: &TfBackspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() || self.content.is_empty() {
            return;
        }
        if self.selected_range.is_empty() {
            let prev = self.prev_char_boundary(self.cursor_offset());
            if prev == self.cursor_offset() {
                return;
            }
            self.select_to(prev, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_delete(&mut self, _: &TfDelete, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.selected_range.is_empty() {
            let next = self.next_char_boundary(self.cursor_offset());
            if next == self.cursor_offset() {
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn on_enter(&mut self, _: &TfEnter, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        match self.cfg.enter_mode {
            EnterMode::Newline => {
                if self.cfg.markdown_theme.is_some()
                    && let Some(edit) =
                        apply_markdown_smart_enter(&self.content, self.selected_range.clone())
                {
                    self.content = edit.content;
                    self.selected_range = edit.cursor..edit.cursor;
                    self.selection_reversed = false;
                    self.marked_range = None;
                    window.notify_text_input_changed(&self.focus_handle);
                    cx.emit(TextFieldEvent::Changed(self.content.clone()));
                    cx.notify();
                    return;
                }
                self.replace_text_in_range(None, "\n", window, cx);
            }
            EnterMode::EmitEvent => {
                cx.emit(TextFieldEvent::SubmitEnter);
            }
        }
    }

    fn on_shift_enter(&mut self, _: &TfShiftEnter, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        match self.cfg.enter_mode {
            EnterMode::Newline => {
                self.replace_text_in_range(None, "\n", window, cx);
            }
            EnterMode::EmitEvent => {
                cx.emit(TextFieldEvent::SubmitShiftEnter);
            }
        }
    }

    fn on_tab(&mut self, _: &TfTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.cfg.markdown_theme.is_some()
            && let Some(edit) =
                apply_markdown_list_indent(&self.content, self.selected_range.clone(), false)
        {
            self.content = edit.content;
            self.selected_range = edit.cursor..edit.cursor;
            self.selection_reversed = false;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(TextFieldEvent::Changed(self.content.clone()));
            cx.notify();
            return;
        }
        if let Some(spaces) = self.cfg.tab_spaces {
            let indent = " ".repeat(spaces);
            self.replace_text_in_range(None, &indent, window, cx);
        }
    }

    fn on_shift_tab(&mut self, _: &TfShiftTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        if self.cfg.markdown_theme.is_some()
            && let Some(edit) =
                apply_markdown_list_indent(&self.content, self.selected_range.clone(), true)
        {
            self.content = edit.content;
            self.selected_range = edit.cursor..edit.cursor;
            self.selection_reversed = false;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.emit(TextFieldEvent::Changed(self.content.clone()));
            cx.notify();
        }
    }

    fn on_paste(&mut self, _: &TfPaste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let clean = self.sanitize_inserted(&text);
            let to_insert = if self.cfg.markdown_theme.is_some()
                && self.marked_range.is_none()
                && let Some(wrapped) =
                    format_markdown_link_paste(&self.content, self.selected_range.clone(), &clean)
            {
                wrapped
            } else {
                clean
            };
            self.replace_text_in_range(None, &to_insert, window, cx);
        }
    }

    fn on_copy(&mut self, _: &TfCopy, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn on_cut(&mut self, _: &TfCut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn on_commit(&mut self, _: &TfCommit, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextFieldEvent::CommitEdit);
    }

    fn on_escape(&mut self, _: &TfEscape, _window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        cx.emit(TextFieldEvent::CommitEdit);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        self.is_selecting = true;
        if event.click_count >= 2 {
            // Double-click selects the current logical line (triple-click selects all).
            if event.click_count >= 3 {
                self.selected_range = 0..self.content.len();
            } else {
                let idx = self.index_for_mouse_position(event.position);
                let line_start = self.content[..idx].rfind('\n').map_or(0, |i| i + 1);
                let line_end = self.content[idx..]
                    .find('\n')
                    .map_or(self.content.len(), |rel| idx + rel);
                self.selected_range = line_start..line_end;
            }
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        let idx = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(idx, window, cx);
        } else {
            self.move_to(idx, window, cx);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            if !event.dragging() {
                self.is_selecting = false;
                return;
            }
            let idx = self.index_for_mouse_position(event.position);
            self.select_to(idx, window, cx);
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.is_selecting = false;
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let clean = self.sanitize_inserted(new_text);
        self.content.replace_range(range.clone(), &clean);
        let new_cursor = range.start + clean.len();
        self.selected_range = new_cursor..new_cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());

        let clean = self.sanitize_inserted(new_text);
        self.content.replace_range(range.clone(), &clean);
        if !clean.is_empty() {
            self.marked_range = Some(range.start..range.start + clean.len());
        } else {
            self.marked_range = None;
        }
        let insert_start_utf16 = self.offset_to_utf16(range.start);
        let insert_len_utf16 = clean.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|sel| {
                self.range_from_utf16(
                    &(insert_start_utf16 + sel.start.min(insert_len_utf16)
                        ..insert_start_utf16 + sel.end.min(insert_len_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + clean.len()..range.start + clean.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextFieldEvent::Changed(self.content.clone()));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range_utf16);
        let (p0, lh0) = self.position_and_lh_for_offset(range.start);
        let (p1, lh1) = self.position_and_lh_for_offset(range.end);
        Some(Bounds::from_corners(
            point(bounds.left() + p0.x, bounds.top() + p0.y),
            point(
                bounds.left() + p1.x.max(p0.x + px(2.0)),
                bounds.top() + p1.y + lh1.max(lh0),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point_screen: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&point_screen)?;
        let utf8 = self.offset_for_local_position(local);
        Some(self.offset_to_utf16(utf8))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let border_color = if focused {
            self.cfg.accent_color.opacity(0.72)
        } else {
            self.cfg.field_border
        };

        let mut container = div()
            .key_context("TextField")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .w_full();

        if !self.cfg.borderless {
            container = container
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(self.cfg.field_bg)
                .border_1()
                .border_color(border_color);
        }

        container
            .on_action(cx.listener(Self::on_backspace))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_left))
            .on_action(cx.listener(Self::on_right))
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_select_left))
            .on_action(cx.listener(Self::on_select_right))
            .on_action(cx.listener(Self::on_select_up))
            .on_action(cx.listener(Self::on_select_down))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_home))
            .on_action(cx.listener(Self::on_end))
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_shift_enter))
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_shift_tab))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_cut))
            .on_action(cx.listener(Self::on_commit))
            .on_action(cx.listener(Self::on_escape))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(TextFieldElement {
                input: cx.entity().clone(),
            })
    }
}

struct TextFieldElement {
    input: Entity<TextField>,
}

struct LayoutState {
    paragraphs: Vec<ParagraphLayout>,
    is_placeholder: bool,
}

struct PrepaintState {
    paragraphs: Vec<ParagraphLayout>,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for TextFieldElement {
    type RequestLayoutState = LayoutState;
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let field = self.input.read(cx);
        let default_font_size = px(field.cfg.font_size_px.max(1.0));
        let default_lh = px((field.cfg.font_size_px * field.cfg.line_height_ratio).max(1.0));
        let pad_adjust = if field.cfg.borderless { 1.0 } else { 14.0 };
        let wrap_width = field
            .cfg
            .wrap_width_px
            .map(|w| px((w - pad_adjust).max(8.0)));
        let is_placeholder = field.content.is_empty();

        let mut paragraphs = Vec::new();
        let mut y_cursor = px(0.0);

        if is_placeholder {
            let font = Font {
                family: field.cfg.font_family.into(),
                weight: field.cfg.font_weight,
                ..Default::default()
            };
            let display = field.cfg.placeholder.clone();
            let run = TextRun {
                len: display.len(),
                font,
                color: field.cfg.placeholder_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_text(display, default_font_size, &[run], wrap_width, None)
                .unwrap_or_default();
            if let Some(line) = shaped.into_iter().next() {
                let h = line.size(default_lh).height.max(default_lh);
                paragraphs.push(ParagraphLayout {
                    byte_range: 0..0,
                    x_offset: px(0.0),
                    y_offset: px(0.0),
                    height: h,
                    line_height: default_lh,
                    line,
                });
                y_cursor = h;
            } else {
                y_cursor = default_lh;
            }
        } else {
            let marked = field.marked_range.clone();
            let mut offset = 0usize;
            let mut prev_kind: Option<MarkdownLineKind> = None;

            for (idx, segment) in field.content.split('\n').enumerate() {
                let seg_start = offset;
                let seg_end = seg_start + segment.len();
                let seg_str: SharedString = segment.to_string().into();

                let (font_size, line_height, font, text_color, prefix_style, x_offset) =
                    if let Some(md) = field.cfg.markdown_theme {
                        let kind = classify_markdown_line(segment);
                        if idx > 0 {
                            let gap = inter_line_markdown_gap(prev_kind, kind, md);
                            y_cursor += px(gap);
                        }
                        prev_kind = Some(kind);
                        let (fs, lh, font, color, pfx) =
                            markdown_line_typography(kind, field.cfg.font_family, md);
                        let is_sub_list = matches!(
                            kind,
                            MarkdownLineKind::Bullet { indent, .. }
                                | MarkdownLineKind::Ordered { indent, .. }
                                | MarkdownLineKind::Checklist { indent, .. }
                                if indent > 0
                        );
                        let x_off = if is_sub_list {
                            px(md.list_sub_indent_px)
                        } else {
                            px(0.0)
                        };
                        (fs, lh, font, color, pfx, x_off)
                    } else {
                        let font = Font {
                            family: field.cfg.font_family.into(),
                            weight: field.cfg.font_weight,
                            ..Default::default()
                        };
                        (
                            default_font_size,
                            default_lh,
                            font,
                            field.cfg.text_color,
                            None,
                            px(0.0),
                        )
                    };

                let runs = build_segment_runs(
                    seg_start,
                    segment.len(),
                    &marked,
                    &font,
                    text_color,
                    prefix_style,
                );
                let para_wrap = wrap_width.map(|w| (w - x_offset).max(px(8.0)));
                let shaped = window
                    .text_system()
                    .shape_text(seg_str, font_size, &runs, para_wrap, None)
                    .unwrap_or_default();
                let line = shaped.into_iter().next().unwrap_or_else(WrappedLine::default);
                let h = line.size(line_height).height.max(line_height);
                paragraphs.push(ParagraphLayout {
                    byte_range: seg_start..seg_end,
                    x_offset,
                    y_offset: y_cursor,
                    height: h,
                    line_height,
                    line,
                });
                y_cursor += h;
                offset = seg_end + 1;
            }
        }

        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = y_cursor.max(default_lh).into();
        (
            window.request_layout(style, [], cx),
            LayoutState {
                paragraphs,
                is_placeholder,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let field = self.input.read(cx);
        let focused = field.focus_handle.is_focused(window);
        let sel_range = field.selected_range.clone();
        let cursor_offset = field.cursor_offset();
        let accent = field.cfg.accent_color;
        let fallback_lh = px((field.cfg.font_size_px * field.cfg.line_height_ratio).max(1.0));

        let mut selections = Vec::new();
        let mut cursor = None;

        if focused {
            if sel_range.is_empty() {
                let (pos, lh) = position_and_lh_in_paragraphs(
                    &layout.paragraphs,
                    layout.is_placeholder,
                    cursor_offset,
                    fallback_lh,
                );
                let caret_x = (bounds.left() + pos.x).min(bounds.right() - px(1.5));
                cursor = Some(fill(
                    Bounds::new(point(caret_x, bounds.top() + pos.y), size(px(2.0), lh)),
                    accent,
                ));
            } else if !layout.is_placeholder {
                let sel_color = accent.opacity(0.24);
                for para in &layout.paragraphs {
                    let s = sel_range.start.max(para.byte_range.start);
                    let e = sel_range.end.min(para.byte_range.end);
                    if s > e
                        || (s == e
                            && !(sel_range.start <= para.byte_range.start
                                && sel_range.end > para.byte_range.end))
                    {
                        continue;
                    }
                    let lh = para.line_height;
                    let p0 = para
                        .line
                        .position_for_index(s - para.byte_range.start, lh)
                        .unwrap_or_else(|| point(px(0.0), px(0.0)));
                    let p1 = para
                        .line
                        .position_for_index(e - para.byte_range.start, lh)
                        .unwrap_or_else(|| point(px(0.0), px(0.0)));
                    let row0 = (f32::from(p0.y) / f32::from(lh).max(1.0)).round() as usize;
                    let row1 = (f32::from(p1.y) / f32::from(lh).max(1.0)).round() as usize;
                    for row in row0..=row1 {
                        let rx0 = para.x_offset + if row == row0 { p0.x } else { px(0.0) };
                        let rx1 = if row == row1 {
                            if sel_range.end > para.byte_range.end {
                                (para.x_offset + p1.x + px(6.0)).min(bounds.size.width)
                            } else {
                                (para.x_offset + p1.x).min(bounds.size.width)
                            }
                        } else {
                            bounds.size.width
                        };
                        if rx1 > rx0 {
                            let ry = para.y_offset + lh * row as f32;
                            selections.push(fill(
                                Bounds::new(
                                    point(bounds.left() + rx0, bounds.top() + ry),
                                    size(rx1 - rx0, lh),
                                ),
                                sel_color,
                            ));
                        }
                    }
                }
            }
        }

        PrepaintState {
            paragraphs: std::mem::take(&mut layout.paragraphs),
            selections,
            cursor,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        for quad in prepaint.selections.drain(..) {
            window.paint_quad(quad);
        }

        for para in &prepaint.paragraphs {
            let origin = point(
                bounds.origin.x + para.x_offset,
                bounds.origin.y + para.y_offset,
            );
            let _ = para.line.paint(
                origin,
                para.line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
        }

        if let Some(caret) = prepaint.cursor.take() {
            window.paint_quad(caret);
        }

        let painted_paragraphs = std::mem::take(&mut prepaint.paragraphs);
        self.input.update(cx, |field, _cx| {
            field.paragraphs = painted_paragraphs;
            field.last_bounds = Some(bounds);
        });
    }
}

fn markdown_line_typography(
    kind: MarkdownLineKind,
    font_family: &'static str,
    md: MarkdownLiveTheme,
) -> (Pixels, Pixels, Font, Hsla, Option<(usize, Hsla)>) {
    let make_font = |weight: FontWeight| Font {
        family: font_family.into(),
        weight,
        ..Default::default()
    };
    match kind {
        MarkdownLineKind::Tag { prefix_len } => {
            let sz = md.tag_size_px.max(1.0);
            (
                px(sz),
                px((sz * 1.35).max(1.0)),
                make_font(FontWeight::MEDIUM),
                md.tag_color,
                Some((prefix_len, md.syntax_color)),
            )
        }
        MarkdownLineKind::Heading1 { prefix_len } => {
            let sz = md.title_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.title_line_height).max(1.0)),
                make_font(md.title_weight),
                md.title_color,
                Some((prefix_len, md.syntax_color)),
            )
        }
        MarkdownLineKind::Heading2 { prefix_len } => {
            let sz = md.h2_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.title_line_height).max(1.0)),
                make_font(md.title_weight),
                md.title_color,
                Some((prefix_len, md.syntax_color)),
            )
        }
        MarkdownLineKind::Heading3 { prefix_len } => {
            let sz = md.h3_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.title_line_height).max(1.0)),
                make_font(md.title_weight),
                md.title_color,
                Some((prefix_len, md.syntax_color)),
            )
        }
        MarkdownLineKind::Divider => {
            let sz = md.body_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.body_line_height).max(1.0)),
                make_font(FontWeight::NORMAL),
                md.syntax_color,
                None,
            )
        }
        MarkdownLineKind::TableRow => {
            let sz = (md.body_size_px * 0.92).max(1.0);
            (
                px(sz),
                px((sz * 1.45).max(1.0)),
                make_font(FontWeight::MEDIUM),
                md.body_color,
                None,
            )
        }
        MarkdownLineKind::Bullet { prefix_len, .. }
        | MarkdownLineKind::Ordered { prefix_len, .. }
        | MarkdownLineKind::Checklist { prefix_len, .. } => {
            let sz = md.body_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.list_line_height).max(1.0)),
                make_font(FontWeight::MEDIUM),
                md.body_color,
                Some((prefix_len, md.list_marker_color)),
            )
        }
        MarkdownLineKind::Body => {
            let sz = md.body_size_px.max(1.0);
            (
                px(sz),
                px((sz * md.body_line_height).max(1.0)),
                make_font(FontWeight::MEDIUM),
                md.body_color,
                None,
            )
        }
    }
}

fn inter_line_markdown_gap(
    prev: Option<MarkdownLineKind>,
    cur: MarkdownLineKind,
    md: MarkdownLiveTheme,
) -> f32 {
    let Some(prev) = prev else {
        return 0.0;
    };
    let is_list = |k: MarkdownLineKind| {
        matches!(
            k,
            MarkdownLineKind::Bullet { .. }
                | MarkdownLineKind::Ordered { .. }
                | MarkdownLineKind::Checklist { .. }
        )
    };
    if is_list(prev) && is_list(cur) {
        return md.list_item_gap_px;
    }
    let same_block_group = matches!(
        (prev, cur),
        (
            MarkdownLineKind::Heading1 { .. },
            MarkdownLineKind::Heading1 { .. }
        ) | (
            MarkdownLineKind::Heading2 { .. },
            MarkdownLineKind::Heading2 { .. }
        ) | (
            MarkdownLineKind::Heading3 { .. },
            MarkdownLineKind::Heading3 { .. }
        ) | (MarkdownLineKind::TableRow, MarkdownLineKind::TableRow)
            | (MarkdownLineKind::Body, MarkdownLineKind::Body)
    );
    if same_block_group {
        0.0
    } else {
        md.block_gap_px
    }
}

fn build_segment_runs(
    seg_start: usize,
    seg_len: usize,
    marked: &Option<Range<usize>>,
    font: &Font,
    color: Hsla,
    prefix_style: Option<(usize, Hsla)>,
) -> Vec<TextRun> {
    if seg_len == 0 {
        return Vec::new();
    }

    // Collect boundary split points inside `0..=seg_len` for syntax prefix + IME marked underline.
    let mut cuts = vec![0usize, seg_len];
    let prefix_end = prefix_style.map_or(0, |(len, _)| len.min(seg_len));
    if prefix_end > 0 && prefix_end < seg_len {
        cuts.push(prefix_end);
    }

    let marked_rel = marked.as_ref().and_then(|m| {
        let seg_end = seg_start + seg_len;
        let s = m.start.max(seg_start);
        let e = m.end.min(seg_end);
        (s < e).then_some((s - seg_start)..(e - seg_start))
    });
    if let Some(ref mr) = marked_rel {
        cuts.push(mr.start);
        cuts.push(mr.end);
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut runs = Vec::with_capacity(cuts.len().saturating_sub(1));
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b <= a {
            continue;
        }
        let run_color = if let Some((_, p_color)) = prefix_style
            && b <= prefix_end
        {
            p_color
        } else {
            color
        };
        let is_marked = marked_rel
            .as_ref()
            .is_some_and(|mr| a >= mr.start && b <= mr.end);
        runs.push(TextRun {
            len: b - a,
            font: font.clone(),
            color: run_color,
            background_color: None,
            underline: is_marked.then_some(UnderlineStyle {
                color: Some(run_color),
                thickness: px(1.5),
                wavy: false,
            }),
            strikethrough: None,
        });
    }
    runs
}

fn position_and_lh_in_paragraphs(
    paragraphs: &[ParagraphLayout],
    is_placeholder: bool,
    offset: usize,
    fallback_lh: Pixels,
) -> (Point<Pixels>, Pixels) {
    if is_placeholder || paragraphs.is_empty() {
        let lh = paragraphs.first().map_or(fallback_lh, |p| p.line_height);
        return (point(px(0.0), px(0.0)), lh);
    }
    for para in paragraphs {
        if offset >= para.byte_range.start && offset <= para.byte_range.end {
            let local_pt = para
                .line
                .position_for_index(offset - para.byte_range.start, para.line_height)
                .unwrap_or_else(|| point(px(0.0), px(0.0)));
            return (
                point(para.x_offset + local_pt.x, para.y_offset + local_pt.y),
                para.line_height,
            );
        }
    }
    (point(px(0.0), px(0.0)), fallback_lh)
}
