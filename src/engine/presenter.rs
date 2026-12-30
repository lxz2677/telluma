//! Pure-logic state and geometry helpers for the desktop Presenter window
//! (no GPUI dependency; fully unit-tested).

use std::collections::HashMap;

use crate::model::{
    Board, DEFAULT_COMPACT_PRESENTER_HEIGHT, DEFAULT_COMPACT_PRESENTER_WIDTH,
    MAX_PRESENTER_FONT_SIZE, MIN_COMPACT_PRESENTER_HEIGHT, MIN_COMPACT_PRESENTER_WIDTH,
    MIN_PRESENTER_FONT_SIZE, NodeContent, NodeId, PRESENTER_SCROLL_SPEED_PRESETS,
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

/// Virtual 16:9 landscape stage dimensions used to compute exact framing before scaling into mini previews.
pub const VIRTUAL_PREVIEW_W: f32 = 1280.0;
pub const VIRTUAL_PREVIEW_H: f32 = 720.0;

/// Virtual 9:16 portrait stage dimensions used when the host playback window is taller than wide.
pub const VIRTUAL_PORTRAIT_PREVIEW_W: f32 = 720.0;
pub const VIRTUAL_PORTRAIT_PREVIEW_H: f32 = 1280.0;

/// Virtual stage dimensions used to compute miniature presenter preview framing.
pub const fn presenter_virtual_stage_size(stage_portrait: bool) -> Size2 {
    if stage_portrait {
        Size2::new(VIRTUAL_PORTRAIT_PREVIEW_W, VIRTUAL_PORTRAIT_PREVIEW_H)
    } else {
        Size2::new(VIRTUAL_PREVIEW_W, VIRTUAL_PREVIEW_H)
    }
}

/// Compute `(current_size, next_size)` preview box dimensions inside Full Presenter's left column:
/// - Landscape (`stage_portrait == false`): stacked vertically in `16:9` aspect ratio.
/// - Portrait (`stage_portrait == true`): placed side-by-side in `9:16` aspect ratio so both tall
///   vertical previews stay crisp and unobstructed inside the column height.
pub fn compute_presenter_preview_boxes(
    left_col_w: f32,
    body_h: f32,
    stage_portrait: bool,
) -> (Size2, Size2) {
    if !stage_portrait {
        // Reserve ~64px for the two section header rows + gap between stacked boxes.
        let avail_previews_h = (body_h - 64.0).max(180.0);
        let cur_h_max = avail_previews_h * 0.60;
        let cur_w = left_col_w.min(cur_h_max * (16.0 / 9.0)).max(160.0);
        let cur_h = (cur_w * (9.0 / 16.0)).round();
        let next_h_max = (avail_previews_h - cur_h - 14.0).max(88.0);
        let next_w = (left_col_w * 0.86)
            .min(next_h_max * (16.0 / 9.0))
            .max(140.0);
        let next_h = (next_w * (9.0 / 16.0)).round();
        return (
            Size2::new(cur_w.round(), cur_h),
            Size2::new(next_w.round(), next_h),
        );
    }

    // Side-by-side 9:16 portrait boxes (`12px` horizontal gap, ~32px reserved for label header row).
    let gap = 12.0_f32;
    let avail_h = (body_h - 32.0).max(160.0);
    let avail_w = (left_col_w - gap).max(180.0);

    let cur_w_max = avail_w * 0.55;
    let cur_h = (cur_w_max * (16.0 / 9.0)).min(avail_h).max(140.0).round();
    let cur_w = (cur_h * (9.0 / 16.0)).round();

    let next_w_max = (avail_w - cur_w).max(80.0);
    let next_h_cap = (avail_h * 0.88).max(120.0);
    let next_h = (next_w_max * (16.0 / 9.0))
        .min(next_h_cap)
        .max(112.0)
        .round();
    let next_w = (next_h * (9.0 / 16.0)).round();

    (Size2::new(cur_w, cur_h), Size2::new(next_w, next_h))
}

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
/// - Always defaults to [`PresenterLayoutMode::Compact`] anchored top-center on the host playback
///   display (where the presenter's eyes and camera focus while recording with stealth enabled);
///   the presenter can press `T` at any time to expand into the [`PresenterLayoutMode::Full`] console.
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

    let idx = host_display_idx.min(displays.len() - 1);
    let bounds = placement_for_mode_on_display(displays[idx], PresenterLayoutMode::Compact);
    PresenterPlacement {
        display_idx: idx,
        mode: PresenterLayoutMode::Compact,
        bounds,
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

/// Compute the next `stealth` setting when the user clicks the Presenter stealth button.
///
/// On a hardware-mirrored display (`display_mirrored == true`), OS screen-capture stealth flags
/// cannot hide windows from the physical projector, so clicking the amber warning indicator must
/// NOT silently flip or persist the user's `presenter_stealth` preference.
pub const fn next_presenter_stealth_on_toggle(
    current_stealth: bool,
    display_mirrored: bool,
) -> Option<bool> {
    if display_mirrored {
        None
    } else {
        Some(!current_stealth)
    }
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

/// Step speaker-notes font size up or down cleanly across `[MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE]`.
/// Uses `2pt` increments up to `32pt` and `4pt` increments above `32pt` so large teleprompter sizes
/// (`36..64pt`) remain fast to reach.
pub fn step_presenter_font_size(current: u16, grow: bool) -> u16 {
    let clamped = current.clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE);
    let next = if grow {
        let step = if clamped >= 32 { 4 } else { 2 };
        clamped.saturating_add(step)
    } else {
        let step = if clamped > 32 { 4 } else { 2 };
        clamped.saturating_sub(step)
    };
    next.clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE)
}

/// Compute speaker-notes auto-scroll velocity in logical px/s for `(speed_pct, font_size)`.
pub fn presenter_scroll_px_per_sec(speed_pct: u16, font_size: u16) -> f32 {
    PRESENTER_BASE_SCROLL_PX_PER_SEC
        * (speed_pct.clamp(50, 200) as f32 / 100.0)
        * (font_size.clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE) as f32 / 18.0)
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
/// preview that matches Telluma's real `16:9` landscape or `9:16` portrait playback framing
/// (preserving margins, portrait upper-middle golden zone, and HUD insets).
pub fn preview_camera_for_player(
    board: &Board,
    node_rects: &HashMap<NodeId, Rect>,
    player: &PlayerState,
    preview_size: Size2,
    stage_portrait: bool,
) -> Camera {
    let virtual_vp = presenter_virtual_stage_size(stage_portrait);
    let base = player.target_camera(board, node_rects, virtual_vp);
    let pw = preview_size.w.max(1.0);
    let ph = preview_size.h.max(1.0);
    let k = (pw / virtual_vp.w).min(ph / virtual_vp.h);
    let offset_x = (pw - virtual_vp.w * k) * 0.5;
    let offset_y = (ph - virtual_vp.h * k) * 0.5;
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
    fn placement_defaults_to_compact_top_center_on_host_display_across_single_and_multi_monitor() {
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
        // Host on screen 0 -> opens Compact top-center on screen 0.
        let p2 = choose_initial_presenter_placement(&multi, 0);
        assert_eq!(p2.display_idx, 0);
        assert_eq!(p2.mode, PresenterLayoutMode::Compact);
        assert_eq!(p2.bounds.w, COMPACT_PRESENTER_WIDTH);
        assert!(((p2.bounds.x + p2.bounds.w * 0.5) - 756.0).abs() <= 1.0);

        // Host on screen 1 -> opens Compact top-center on screen 1.
        let p3 = choose_initial_presenter_placement(&multi, 1);
        assert_eq!(p3.display_idx, 1);
        assert_eq!(p3.mode, PresenterLayoutMode::Compact);
        assert!(((p3.bounds.x + p3.bounds.w * 0.5) - (1512.0 + 1280.0)).abs() <= 1.0);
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

        // Preview camera scales cleanly from 16:9 landscape and 9:16 portrait virtual stages.
        let rects = node_rects_from_min_h(&board);
        let cam_land =
            preview_camera_for_player(&board, &rects, &player, Size2::new(320.0, 180.0), false);
        assert!(cam_land.s > 0.0 && cam_land.tx.is_finite() && cam_land.ty.is_finite());

        let cam_port =
            preview_camera_for_player(&board, &rects, &player, Size2::new(180.0, 320.0), true);
        assert!(cam_port.s > 0.0 && cam_port.tx.is_finite() && cam_port.ty.is_finite());
        assert_ne!(cam_land, cam_port);
    }

    #[test]
    fn presenter_portrait_virtual_stage_and_preview_boxes_preserve_9_16_fit() {
        let land_stage = presenter_virtual_stage_size(false);
        assert_eq!(land_stage, Size2::new(1280.0, 720.0));
        let port_stage = presenter_virtual_stage_size(true);
        assert_eq!(port_stage, Size2::new(720.0, 1280.0));
        assert!(port_stage.h > port_stage.w);

        // Default Full Presenter left column (419 x 514):
        let (cur_l, next_l) = compute_presenter_preview_boxes(419.0, 514.0, false);
        assert!(cur_l.w > cur_l.h);
        assert!(next_l.w > next_l.h);
        assert!(cur_l.w <= 419.5 && next_l.w <= 419.5);

        // Portrait side-by-side 9:16 boxes fit within column width & height.
        let (cur_p, next_p) = compute_presenter_preview_boxes(419.0, 514.0, true);
        assert!(cur_p.h > cur_p.w);
        assert!(next_p.h > next_p.w);
        assert!(cur_p.w + 12.0 + next_p.w <= 420.0);
        assert!(cur_p.h <= 514.0 - 32.0 + 1.0);
        assert!(next_p.h <= 514.0 - 32.0 + 1.0);
        let cur_ratio = cur_p.w / cur_p.h;
        let next_ratio = next_p.w / next_p.h;
        assert!((cur_ratio - 9.0 / 16.0).abs() < 0.02);
        assert!((next_ratio - 9.0 / 16.0).abs() < 0.02);

        // Tighter window (680 x 460 -> left_col_w = 284, body_h = 334): still fits without overflow.
        let (cur_small, next_small) = compute_presenter_preview_boxes(284.0, 334.0, true);
        assert!(cur_small.w + 12.0 + next_small.w <= 286.0);
        assert!(cur_small.h <= 303.0);
        assert!(next_small.h <= 303.0);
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
        let v_huge = presenter_scroll_px_per_sec(100, 54);
        assert!((v_base - PRESENTER_BASE_SCROLL_PX_PER_SEC).abs() < 1e-5);
        assert!((v_big_fast - v_base * 3.0).abs() < 1e-4);
        assert!((v_huge - v_base * 3.0).abs() < 1e-4);

        assert_eq!(step_presenter_font_size(26, true), 28);
        assert_eq!(step_presenter_font_size(32, true), 36);
        assert_eq!(step_presenter_font_size(36, false), 32);
        assert_eq!(step_presenter_font_size(64, true), 64);
        assert_eq!(step_presenter_font_size(13, false), 13);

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

    #[test]
    fn mirrored_display_blocks_stealth_toggle_without_mutating_saved_preference() {
        // On a hardware-mirrored display, clicking the warning indicator must never flip stealth.
        assert_eq!(next_presenter_stealth_on_toggle(true, true), None);
        assert_eq!(next_presenter_stealth_on_toggle(false, true), None);

        // Once back on a non-mirrored display, the original stealth preference toggles cleanly.
        assert_eq!(next_presenter_stealth_on_toggle(true, false), Some(false));
        assert_eq!(next_presenter_stealth_on_toggle(false, false), Some(true));
    }
}
