//! Pure-logic state and geometry helpers for the desktop Presenter window
//! (no GPUI dependency; fully unit-tested).

use std::collections::HashMap;

use crate::model::{
    Board, DEFAULT_COMPACT_PRESENTER_HEIGHT, DEFAULT_COMPACT_PRESENTER_WIDTH,
    MIN_COMPACT_PRESENTER_HEIGHT, MIN_COMPACT_PRESENTER_WIDTH, NodeContent, NodeId,
    PRESENTER_SCROLL_SPEED_PRESETS,
};

use super::camera::{Camera, Rect, Size2};
use super::player::PlayerState;

/// Compact single-screen stealth prompter dimensions (logical px).
pub const COMPACT_PRESENTER_WIDTH: f32 = DEFAULT_COMPACT_PRESENTER_WIDTH as f32;
pub const COMPACT_PRESENTER_HEIGHT: f32 = DEFAULT_COMPACT_PRESENTER_HEIGHT as f32;
pub const COMPACT_PRESENTER_TOP_MARGIN: f32 = 8.0;

/// Lead-in pause (seconds) after changing steps before auto-scroll resumes.
pub const PRESENTER_AUTO_SCROLL_LEAD_IN_SECS: f64 = 1.2;
/// Base auto-scroll speed (logical px/s) at `1.0×` and `18pt` font size.
pub const PRESENTER_BASE_SCROLL_PX_PER_SEC: f32 = 8.0;

/// Full dual-screen presenter console dimensions (logical px).
pub const FULL_PRESENTER_WIDTH: f32 = 980.0;
pub const FULL_PRESENTER_HEIGHT: f32 = 640.0;

/// Virtual 16:9 stage dimensions used to compute exact framing before scaling into mini previews.
const VIRTUAL_PREVIEW_W: f32 = 1280.0;
const VIRTUAL_PREVIEW_H: f32 = 720.0;

/// Visual layout mode of the independent Presenter window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresenterLayoutMode {
    /// Slim top-center floating prompter bar designed for single-screen recording.
    Compact,
    /// Full presenter console with live Current/Next slide previews + large scrollable notes.
    Full,
}

impl PresenterLayoutMode {
    pub const fn toggled(self) -> Self {
        match self {
            Self::Compact => Self::Full,
            Self::Full => Self::Compact,
        }
    }

    pub const fn is_compact(self) -> bool {
        matches!(self, Self::Compact)
    }
}

/// Pure elapsed-time stopwatch used in the Presenter window top bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresenterTimer {
    accumulated_secs: f64,
    started_at: Option<f64>,
}

impl PresenterTimer {
    /// Start a new running timer at timestamp `now` (monotonic seconds).
    pub const fn new_running(now: f64) -> Self {
        Self {
            accumulated_secs: 0.0,
            started_at: Some(now),
        }
    }

    pub const fn is_running(&self) -> bool {
        self.started_at.is_some()
    }

    /// Total elapsed presentation time in seconds at `now`.
    pub fn elapsed_secs(&self, now: f64) -> f64 {
        let live = self
            .started_at
            .map_or(0.0, |start| (now - start).max(0.0));
        (self.accumulated_secs + live).max(0.0)
    }

    /// Pause if running, or resume if paused.
    pub fn toggle(&mut self, now: f64) {
        if let Some(start) = self.started_at.take() {
            self.accumulated_secs += (now - start).max(0.0);
        } else {
            self.started_at = Some(now);
        }
    }

    /// Reset elapsed time to `00:00` while preserving whether the timer is currently running.
    pub fn reset(&mut self, now: f64) {
        self.accumulated_secs = 0.0;
        if self.started_at.is_some() {
            self.started_at = Some(now);
        }
    }

    /// Format whole seconds cleanly as `MM:SS` (or `H:MM:SS` once >= 1 hour).
    pub fn format_duration(total_secs: u64) -> String {
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;
        if hours > 0 {
            format!("{hours}:{mins:02}:{secs:02}")
        } else {
            format!("{mins:02}:{secs:02}")
        }
    }
}

/// Display usable bounds in top-left screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Computed initial screen assignment, layout mode, and logical window frame for `PresenterWindow`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresenterPlacement {
    pub display_idx: usize,
    pub mode: PresenterLayoutMode,
    pub bounds: Rect,
}

/// Choose the ideal display, default mode, and initial frame for opening the Presenter window:
/// - **2+ displays**: default to [`PresenterLayoutMode::Full`] centered on a secondary display
///   (never obscuring the host playback monitor, matching Keynote / PowerPoint dual-screen flow).
/// - **1 display**: default to [`PresenterLayoutMode::Compact`] anchored top-center near the camera.
pub fn choose_initial_presenter_placement(
    displays: &[DisplayRect],
    host_display_idx: usize,
) -> PresenterPlacement {
    if displays.is_empty() {
        return PresenterPlacement {
            display_idx: 0,
            mode: PresenterLayoutMode::Compact,
            bounds: Rect::new(
                100.0,
                COMPACT_PRESENTER_TOP_MARGIN,
                COMPACT_PRESENTER_WIDTH,
                COMPACT_PRESENTER_HEIGHT,
            ),
        };
    }

    if displays.len() >= 2 {
        let secondary_idx = (0..displays.len())
            .find(|&idx| idx != host_display_idx)
            .unwrap_or(0);
        let bounds =
            placement_for_mode_on_display(displays[secondary_idx], PresenterLayoutMode::Full);
        PresenterPlacement {
            display_idx: secondary_idx,
            mode: PresenterLayoutMode::Full,
            bounds,
        }
    } else {
        let idx = host_display_idx.min(displays.len() - 1);
        let bounds = placement_for_mode_on_display(displays[idx], PresenterLayoutMode::Compact);
        PresenterPlacement {
            display_idx: idx,
            mode: PresenterLayoutMode::Compact,
            bounds,
        }
    }
}

/// Compute ideal logical window bounds for `mode` inside `display`'s usable rect.
pub fn placement_for_mode_on_display(display: DisplayRect, mode: PresenterLayoutMode) -> Rect {
    let safe_w = display.w.max(320.0);
    let safe_h = display.h.max(120.0);
    match mode {
        PresenterLayoutMode::Compact => {
            placement_for_compact_size(display, COMPACT_PRESENTER_WIDTH, COMPACT_PRESENTER_HEIGHT)
        }
        PresenterLayoutMode::Full => {
            let w = FULL_PRESENTER_WIDTH.min((safe_w * 0.92).max(640.0).min(safe_w));
            let h = FULL_PRESENTER_HEIGHT.min((safe_h * 0.90).max(460.0).min(safe_h));
            let x = display.x + ((safe_w - w) * 0.5).max(0.0);
            let y = display.y + ((safe_h - h) * 0.5).max(0.0);
            Rect::new(x.round(), y.round(), w.round(), h.round())
        }
    }
}

/// Compute centered top-edge logical window bounds for a Compact presenter of `(preferred_w × preferred_h)`
/// safely clamped within `display`'s usable rect.
pub fn placement_for_compact_size(display: DisplayRect, preferred_w: f32, preferred_h: f32) -> Rect {
    let min_w = MIN_COMPACT_PRESENTER_WIDTH as f32;
    let min_h = MIN_COMPACT_PRESENTER_HEIGHT as f32;
    let safe_w = display.w.max(min_w);
    let safe_h = display.h.max(min_h);
    let max_w = (safe_w - 24.0).max(min_w).min(safe_w);
    let max_h = (safe_h - 24.0).max(min_h).min(safe_h);
    let w = preferred_w.clamp(min_w, max_w);
    let h = preferred_h.clamp(min_h, max_h);
    let x = display.x + ((safe_w - w) * 0.5).max(0.0);
    let y = display.y + COMPACT_PRESENTER_TOP_MARGIN;
    Rect::new(x.round(), y.round(), w.round(), h.round())
}

/// Cycle to the next auto-scroll speed preset (`50 → 75 → 100 → 150 → 200 → 50`).
pub fn next_presenter_scroll_speed(current: u16) -> u16 {
    let nearest_idx = PRESENTER_SCROLL_SPEED_PRESETS
        .iter()
        .enumerate()
        .min_by_key(|&(_, &preset)| preset.abs_diff(current))
        .map_or(2, |(idx, _)| idx);
    PRESENTER_SCROLL_SPEED_PRESETS[(nearest_idx + 1) % PRESENTER_SCROLL_SPEED_PRESETS.len()]
}

/// Format an auto-scroll speed percentage preset into a concise badge label.
pub const fn format_presenter_scroll_speed(speed_pct: u16) -> &'static str {
    match speed_pct {
        50 => "0.5×",
        75 => "0.75×",
        100 => "1.0×",
        150 => "1.5×",
        200 => "2.0×",
        _ => "1.0×",
    }
}

/// Compute speaker-notes auto-scroll velocity in logical px/s for `(speed_pct, font_size)`.
pub fn presenter_scroll_px_per_sec(speed_pct: u16, font_size: u16) -> f32 {
    PRESENTER_BASE_SCROLL_PX_PER_SEC
        * (speed_pct.clamp(50, 200) as f32 / 100.0)
        * (font_size.clamp(13, 32) as f32 / 18.0)
}

/// Advance a GPUI scroll offset (`offset_y` in `[-max_offset_y, 0.0]`) by `dt_secs`.
///
/// Returns `(next_offset_y, reached_bottom)`.
pub fn advance_presenter_scroll(
    current_offset_y: f32,
    max_offset_y: f32,
    dt_secs: f32,
    speed_pct: u16,
    font_size: u16,
) -> (f32, bool) {
    if max_offset_y <= 0.5 {
        return (0.0, true);
    }
    let dt = dt_secs.clamp(0.0, 0.1);
    let delta = presenter_scroll_px_per_sec(speed_pct, font_size) * dt;
    let next_y = (current_offset_y - delta).clamp(-max_offset_y, 0.0);
    let reached_bottom = next_y <= -max_offset_y + 0.25;
    (next_y, reached_bottom)
}

/// Structured summary of the current playback step shown in the Presenter window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenterStepInfo {
    pub step_index: usize,
    pub total_steps: usize,
    pub chapter_title: Option<String>,
    pub step_title: String,
    pub note: String,
    pub next_step_title: Option<String>,
    pub next_step_is_ending: bool,
    pub is_ending_overview: bool,
}

/// Extract the human-readable title, chapter, speaker note, and next-step preview label for the
/// live playback state.
pub fn build_presenter_step_info(board: &Board, player: &PlayerState) -> PresenterStepInfo {
    let total_steps = board.steps.len();
    let step_index = player.step.min(total_steps.saturating_sub(1));
    let chapter_title = board
        .chapter_index_for_step(step_index)
        .and_then(|idx| board.chapters.get(idx))
        .map(|ch| ch.title.trim().to_string())
        .filter(|t| !t.is_empty());
    let step_title = step_display_title(board, step_index);
    let note = if player.ending_overview {
        String::new()
    } else {
        board.step_note(step_index).to_string()
    };

    let (next_step_title, next_step_is_ending) = if player.ending_overview {
        (None, false)
    } else if step_index + 1 < total_steps {
        (Some(step_display_title(board, step_index + 1)), false)
    } else {
        (None, true)
    };

    PresenterStepInfo {
        step_index,
        total_steps,
        chapter_title,
        step_title,
        note,
        next_step_title,
        next_step_is_ending,
        is_ending_overview: player.ending_overview,
    }
}

/// Derive a crisp single-line label for `step_idx`: custom step name first, then first card title.
pub fn step_display_title(board: &Board, step_idx: usize) -> String {
    let custom = board.step_custom_name(step_idx).trim();
    if !custom.is_empty() {
        return truncate_chars(custom, 40);
    }
    let Some(step_nodes) = board.steps.get(step_idx) else {
        return String::new();
    };
    for &nid in step_nodes {
        let Some(node) = board.node(nid) else {
            continue;
        };
        let candidate = match &node.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. }
            | NodeContent::Video { markdown, .. } => first_meaningful_markdown_line(markdown),
            NodeContent::Code { title, file, lang, .. } => {
                if !title.trim().is_empty() {
                    title.trim().to_string()
                } else if !file.trim().is_empty() {
                    file.trim().to_string()
                } else {
                    lang.display_name().to_string()
                }
            }
            NodeContent::Stat { .. } | NodeContent::Bar { .. } | NodeContent::Stamp { .. } => {
                node.display_name()
            }
        };
        if !candidate.is_empty() {
            return truncate_chars(&candidate, 40);
        }
    }
    String::new()
}

fn first_meaningful_markdown_line(markdown: &str) -> String {
    for raw in markdown.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "***" {
            continue;
        }
        let cleaned = trimmed
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim_start_matches("- [x] ")
            .trim_start_matches("- [X] ")
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim()
            .replace("**", "")
            .replace("==", "")
            .replace("~~", "")
            .replace('`', "");
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() {
            return cleaned.to_string();
        }
    }
    String::new()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Build the simulated [`PlayerState`] representing the very next press of `Next` from `current`.
///
/// Returns `None` once playback has already reached the ending overview.
pub fn simulated_next_player(board: &Board, current: &PlayerState) -> Option<PlayerState> {
    if board.steps.is_empty() || current.ending_overview {
        return None;
    }
    let mut next = current.clone();
    next.overview = false;
    next.preview_all = false;
    next.peek = None;
    next.free_camera = false;
    next.next(board);
    Some(next)
}

/// Compute a mathematically faithful miniature camera for rendering a `preview_size` live canvas
/// preview that matches Telluma's real 16:9 playback framing (preserving margins and HUD insets).
pub fn preview_camera_for_player(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    player: &PlayerState,
    preview_size: Size2,
) -> Camera {
    let virtual_vp = Size2::new(VIRTUAL_PREVIEW_W, VIRTUAL_PREVIEW_H);
    let base = player.target_camera(board, node_rects, virtual_vp);
    let pw = preview_size.w.max(1.0);
    let ph = preview_size.h.max(1.0);
    let k = (pw / VIRTUAL_PREVIEW_W).min(ph / VIRTUAL_PREVIEW_H);
    let offset_x = (pw - VIRTUAL_PREVIEW_W * k) * 0.5;
    let offset_y = (ph - VIRTUAL_PREVIEW_H * k) * 0.5;
    Camera {
        tx: base.tx * k + offset_x,
        ty: base.ty * k + offset_y,
        s: base.s * k,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::node_rects_from_min_h;
    use crate::model::{Chapter, ChapterId, sample::sample_board};

    #[test]
    fn presenter_timer_tracks_pause_resume_reset_and_formats() {
        let mut timer = PresenterTimer::new_running(10.0);
        assert!(timer.is_running());
        assert!((timer.elapsed_secs(15.5) - 5.5).abs() < 1e-6);

        timer.toggle(15.5);
        assert!(!timer.is_running());
        assert!((timer.elapsed_secs(99.0) - 5.5).abs() < 1e-6);

        timer.toggle(100.0);
        assert!(timer.is_running());
        assert!((timer.elapsed_secs(104.5) - 10.0).abs() < 1e-6);

        timer.reset(104.5);
        assert!(timer.is_running());
        assert!((timer.elapsed_secs(106.5) - 2.0).abs() < 1e-6);

        timer.toggle(106.5);
        timer.reset(110.0);
        assert!(!timer.is_running());
        assert_eq!(timer.elapsed_secs(200.0), 0.0);

        assert_eq!(PresenterTimer::format_duration(0), "00:00");
        assert_eq!(PresenterTimer::format_duration(65), "01:05");
        assert_eq!(PresenterTimer::format_duration(3661), "1:01:01");
    }

    #[test]
    fn placement_picks_secondary_display_full_mode_or_single_screen_compact_top_center() {
        let single = [DisplayRect {
            x: 0.0,
            y: 25.0,
            w: 1512.0,
            h: 957.0,
        }];
        let p1 = choose_initial_presenter_placement(&single, 0);
        assert_eq!(p1.display_idx, 0);
        assert_eq!(p1.mode, PresenterLayoutMode::Compact);
        assert_eq!(p1.bounds.w, COMPACT_PRESENTER_WIDTH);
        assert_eq!(p1.bounds.h, COMPACT_PRESENTER_HEIGHT);
        assert_eq!(p1.bounds.y, 25.0 + COMPACT_PRESENTER_TOP_MARGIN);
        assert!(((p1.bounds.x + p1.bounds.w * 0.5) - 756.0).abs() <= 1.0);

        let multi = [
            single[0],
            DisplayRect {
                x: 1512.0,
                y: 0.0,
                w: 2560.0,
                h: 1415.0,
            },
            DisplayRect {
                x: -1920.0,
                y: 0.0,
                w: 1920.0,
                h: 1055.0,
            },
        ];
        // Host on screen 0 -> opens Full on screen 1.
        let p2 = choose_initial_presenter_placement(&multi, 0);
        assert_eq!(p2.display_idx, 1);
        assert_eq!(p2.mode, PresenterLayoutMode::Full);
        assert_eq!(p2.bounds.w, FULL_PRESENTER_WIDTH);
        assert_eq!(p2.bounds.h, FULL_PRESENTER_HEIGHT);
        assert!(p2.bounds.x > 1512.0);

        // Host on screen 1 -> opens Full on screen 0 (not overlapping host).
        let p3 = choose_initial_presenter_placement(&multi, 1);
        assert_eq!(p3.display_idx, 0);
        assert_eq!(p3.mode, PresenterLayoutMode::Full);
    }

    #[test]
    fn step_info_and_simulated_next_player_follow_board_steps_and_ending() {
        let mut board = sample_board();
        board.step_names = vec!["开场白".into()];
        board.step_notes = vec!["先抛出核心问题".into(), "拆解三块拼图".into()];
        board.chapters = vec![Chapter {
            id: ChapterId(uuid::Uuid::new_v4()),
            title: "背景导入".into(),
            start_step: 0,
        }];
        let mut player = PlayerState::start(&board, 0).expect("player");
        let info0 = build_presenter_step_info(&board, &player);
        assert_eq!(info0.step_index, 0);
        assert_eq!(info0.chapter_title.as_deref(), Some("背景导入"));
        assert_eq!(info0.step_title, "开场白");
        assert_eq!(info0.note, "先抛出核心问题");
        assert!(!info0.next_step_is_ending);
        assert!(info0.next_step_title.is_some());

        let next = simulated_next_player(&board, &player).expect("next step");
        assert_eq!(next.step, 1);
        assert!(!next.ending_overview);

        // Advance to final step; next preview becomes ending overview.
        let last_step = board.steps.len() - 1;
        player.jump_to_step(&board, last_step);
        let info_last = build_presenter_step_info(&board, &player);
        assert!(info_last.next_step_is_ending);
        let next_end = simulated_next_player(&board, &player).expect("ending overview");
        assert!(next_end.ending_overview);
        assert!(next_end.overview);

        // Once on ending overview, there is no further next preview.
        assert!(simulated_next_player(&board, &next_end).is_none());

        // Preview camera scales cleanly from 16:9 virtual stage.
        let rects = node_rects_from_min_h(&board);
        let cam = preview_camera_for_player(&board, &rects, &player, Size2::new(320.0, 180.0));
        assert!(cam.s > 0.0 && cam.tx.is_finite() && cam.ty.is_finite());
    }

    #[test]
    fn compact_size_placement_and_auto_scroll_helpers_behave_cleanly() {
        let display = DisplayRect {
            x: 100.0,
            y: 25.0,
            w: 1000.0,
            h: 600.0,
        };
        let custom = placement_for_compact_size(display, 720.0, 260.0);
        assert_eq!((custom.w, custom.h), (720.0, 260.0));
        assert_eq!(custom.x, 240.0);
        assert_eq!(custom.y, 25.0 + COMPACT_PRESENTER_TOP_MARGIN);

        let clamped = placement_for_compact_size(display, 2000.0, 900.0);
        assert_eq!((clamped.w, clamped.h), (976.0, 576.0));

        assert_eq!(next_presenter_scroll_speed(50), 75);
        assert_eq!(next_presenter_scroll_speed(75), 100);
        assert_eq!(next_presenter_scroll_speed(100), 150);
        assert_eq!(next_presenter_scroll_speed(150), 200);
        assert_eq!(next_presenter_scroll_speed(200), 50);
        assert_eq!(next_presenter_scroll_speed(110), 150);

        assert_eq!(format_presenter_scroll_speed(50), "0.5×");
        assert_eq!(format_presenter_scroll_speed(75), "0.75×");
        assert_eq!(format_presenter_scroll_speed(100), "1.0×");
        assert_eq!(format_presenter_scroll_speed(150), "1.5×");
        assert_eq!(format_presenter_scroll_speed(200), "2.0×");

        let v_base = presenter_scroll_px_per_sec(100, 18);
        let v_big_fast = presenter_scroll_px_per_sec(200, 27);
        assert!((v_base - PRESENTER_BASE_SCROLL_PX_PER_SEC).abs() < 1e-5);
        assert!((v_big_fast - v_base * 3.0).abs() < 1e-4);

        // Short content: no scrolling needed.
        assert_eq!(advance_presenter_scroll(-10.0, 0.2, 0.05, 100, 18), (0.0, true));

        // Large dt is clamped to 0.1s and offset clamps cleanly at bottom.
        let (y1, done1) = advance_presenter_scroll(0.0, 100.0, 0.5, 100, 18);
        assert!((y1 - (-v_base * 0.1)).abs() < 1e-4);
        assert!(!done1);

        let (y2, done2) = advance_presenter_scroll(-99.9, 100.0, 0.1, 100, 18);
        assert_eq!(y2, -100.0);
        assert!(done2);
    }
}
