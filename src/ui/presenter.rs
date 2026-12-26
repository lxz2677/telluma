//! Independent desktop Presenter Window (`Step C2`):
//! - **Compact Prompter Mode** (default on single display): slim top-center floating bar with
//!   macOS `NSWindowSharingNone` recording stealth, hover-revealed controls, scrollable speaker
//!   notes, next-step preview, and live timer;
//! - **Full Presenter Console** (default on secondary display when 2+ monitors are connected):
//!   live GPU-rendered Current & Up-Next 16:9 canvas previews, large scrollable speaker notes,
//!   chapter/step progress, stopwatch, stealth toggle, and one-click Compact ⇄ Full switching.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, DispatchPhase, DisplayId, Entity, FocusHandle,
    Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderImage, ScrollHandle, StyleRefinement, Subscription,
    Task, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowHandle, WindowKind, WindowOptions, canvas, div, point, prelude::*, px, size,
};

use crate::engine::{
    COMPACT_PRESENTER_HEIGHT, COMPACT_PRESENTER_WIDTH, DisplayRect, EdgeGeometry, EdgePlayVisual,
    FULL_PRESENTER_HEIGHT, FULL_PRESENTER_WIDTH, NodePlayVisual, PRESENTER_AUTO_SCROLL_LEAD_IN_SECS,
    PlayerState, PresenterLayoutMode, PresenterTimer, Rect, Size2, advance_presenter_scroll,
    build_presenter_step_info, choose_initial_presenter_placement, compute_presenter_preview_boxes,
    format_presenter_scroll_speed, next_presenter_scroll_speed, next_presenter_stealth_on_toggle,
    placement_for_compact_size, preview_camera_for_player, simulated_next_player,
};
use crate::i18n::Lang;
use crate::model::{
    Board, MAX_COMPACT_PRESENTER_HEIGHT, MAX_COMPACT_PRESENTER_WIDTH, MAX_PRESENTER_FONT_SIZE,
    MIN_COMPACT_PRESENTER_HEIGHT, MIN_COMPACT_PRESENTER_WIDTH, MIN_PRESENTER_FONT_SIZE,
    NodeContent, NodeId,
};
use crate::platform;
use crate::theme::{Template, UiTheme};

use super::app_state::{
    current_lang, current_ui_theme, global_settings, global_ui_theme, refresh_ui_theme,
};
use super::canvas::{CanvasView, TogglePresenterView, ToggleSpeakerNotes};
use super::card_cache::{BakedCard, CardTextureCache, RasterTier};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::icons::{
    icon_check, icon_chevron_left, icon_chevron_right, icon_close, icon_eye, icon_eye_off,
    icon_layout_compact, icon_layout_full, icon_overview, icon_pause, icon_pencil, icon_play,
    icon_reset,
};
use super::node::{
    PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer,
};
use super::text_field::{EnterMode, TextField, TextFieldConfig, TextFieldEvent};
use super::tooltip::hover_tooltip;

const COMPACT_TOOLBAR_HEIGHT: f32 = 34.0;

/// Playback commands dispatched from [`PresenterView`] back to its host [`CanvasView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresenterCommand {
    Next,
    Prev,
    ToggleOverview,
    Home,
    End,
    Escape,
    ReplayVideo,
    ToggleVideoPause,
    ToggleVideoMute,
    SetStepNote { step_index: usize, text: String },
    CommitStepNote,
}

/// Active inline speaker-notes editing session inside [`PresenterView`].
struct PresenterNoteEditor {
    step_index: usize,
    field: Entity<TextField>,
    _sub: Subscription,
    last_font_size: u16,
    last_wrap_w: f32,
}

/// Immutable board + pre-baked GPU texture snapshot shared between `CanvasView` and `PresenterView`.
pub struct PresenterBoardSnapshot {
    pub board: Board,
    pub node_rects: HashMap<NodeId, Rect>,
    pub edge_geos: Vec<EdgeGeometry>,
    pub baked_cards: HashMap<NodeId, BakedCard>,
    pub decoded_images: HashMap<String, (Arc<RenderImage>, u32, u32)>,
    pub template: Template,
    /// `true` when the host playback window is taller than wide (`viewport.h > viewport.w`),
    /// switching Full Presenter live previews to an exact `9:16` portrait virtual stage.
    pub stage_portrait: bool,
}

/// Isolated cached miniature canvas preview (`Current` or `Up Next`) for Full Presenter mode.
/// Mounted via [`Entity::cached`] so 1-second stopwatch ticks and high-refresh auto-scroll frames
/// replay the cached GPU scene via `window.reuse_paint` without rebuilding cards or Bezier edges.
struct PresenterPreviewView {
    snapshot: Arc<PresenterBoardSnapshot>,
    player: PlayerState,
    preview_size: Size2,
    highlight_border: bool,
    ui_theme: UiTheme,
    label_cache: CardTextureCache,
    label_cache_dirty: bool,
}

impl PresenterPreviewView {
    fn new(
        snapshot: Arc<PresenterBoardSnapshot>,
        player: PlayerState,
        highlight_border: bool,
        ui_theme: UiTheme,
    ) -> Self {
        Self {
            snapshot,
            player,
            preview_size: Size2::new(320.0, 180.0),
            highlight_border,
            ui_theme,
            label_cache: CardTextureCache::new(),
            label_cache_dirty: false,
        }
    }

    fn sync(
        &mut self,
        snapshot: &Arc<PresenterBoardSnapshot>,
        player: &PlayerState,
        preview_size: Size2,
        ui_theme: UiTheme,
        cx: &mut Context<Self>,
    ) {
        let same_snap = Arc::ptr_eq(&self.snapshot, snapshot);
        let same_player = self.player == *player;
        let same_size = (self.preview_size.w - preview_size.w).abs() < 0.5
            && (self.preview_size.h - preview_size.h).abs() < 0.5;
        let same_theme = self.ui_theme == ui_theme;
        if same_snap && same_player && same_size && same_theme {
            return;
        }
        if !same_snap || !same_theme {
            self.label_cache_dirty = true;
        }
        self.snapshot = snapshot.clone();
        self.player = player.clone();
        self.preview_size = preview_size;
        self.ui_theme = ui_theme;
        cx.notify();
    }
}

impl gpui::Render for PresenterPreviewView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if self.label_cache_dirty {
            self.label_cache.clear(window);
            self.label_cache_dirty = false;
        }
        render_live_preview_element(
            &self.snapshot,
            &self.player,
            self.preview_size,
            self.highlight_border,
            self.ui_theme,
            &mut self.label_cache,
        )
    }
}

/// Render a pixel-accurate miniature live Telluma canvas preview for `preview_player`.
fn render_live_preview_element(
    snap: &PresenterBoardSnapshot,
    preview_player: &PlayerState,
    preview_size: Size2,
    highlight_border: bool,
    ui: UiTheme,
    label_cache: &mut CardTextureCache,
) -> AnyElement {
    let board = &snap.board;
    let template = &snap.template;
    let cam = preview_camera_for_player(
        board,
        &snap.node_rects,
        preview_player,
        preview_size,
        snap.stage_portrait,
    );

    // 1. Free elements (frames + foreground labels/ellipses) visible at this playback step.
    let visible_frees: Vec<_> = board
        .frees
        .iter()
        .filter(|f| preview_player.is_free_revealed(board, &snap.node_rects, f.id))
        .map(|f| (f, 1.0_f32, false))
        .collect();
    let frames_layer = render_frames_layer(
        &visible_frees,
        None,
        cam,
        RasterTier::Standard,
        template,
        ui.accent,
        label_cache,
    );
    let fg_frees_layer = render_fg_frees_layer(
        &visible_frees,
        cam,
        RasterTier::Standard,
        template,
        ui.accent,
        label_cache,
    );

    // 2. Cards painted directly from the shared Retina texture cache.
    let mut paintable_cards = Vec::with_capacity(board.nodes.len());
    for node in &board.nodes {
        let visual = preview_player.node_visual(board, node.id);
        if visual == NodePlayVisual::Hidden {
            continue;
        }
        let Some(baked) = snap.baked_cards.get(&node.id).cloned() else {
            continue;
        };
        let opacity = match visual {
            NodePlayVisual::Ghost => 0.16,
            _ => 1.0,
        };
        let highlight_strength = match visual {
            NodePlayVisual::Current => 1.0,
            NodePlayVisual::CurrentDimmed => 0.35,
            _ => 0.0,
        };
        let image_overlay = match &node.content {
            NodeContent::Image {
                asset: Some(key), ..
            }
            | NodeContent::Video {
                poster: Some(key), ..
            } => snap.decoded_images.get(key).cloned(),
            _ => None,
        };
        paintable_cards.push(PaintableCard {
            world_x: node.x,
            world_y: node.y,
            opacity,
            play_visual: Some(visual),
            highlight_strength,
            focus_ring: template.node_focus_ring(node),
            selected: false,
            dragging: false,
            step_badge: None,
            video_badge: None,
            image_overlay,
            baked,
        });
    }
    let cards_layer = render_cards_layer(paintable_cards, cam, template, &ui);

    // 3. Directed Bezier edges visible at this playback step.
    let edge_specs: Vec<EdgeRenderSpec<'_>> = snap
        .edge_geos
        .iter()
        .filter_map(|geo| {
            let edge = board.edges.iter().find(|e| e.id == geo.edge_id)?;
            let ev = preview_player.edge_visual(board, edge);
            let (color, dashed, arrow_op, label_op) = match ev {
                EdgePlayVisual::Hidden => return None,
                EdgePlayVisual::PendingGhost => (template.edge_pending, true, 0.45, 0.25),
                EdgePlayVisual::Revealed => (template.edge, false, 1.0, 1.0),
                EdgePlayVisual::Highlighted => (template.highlight, false, 1.0, 1.0),
            };
            Some(EdgeRenderSpec {
                geometry: geo,
                label: edge.label.as_str(),
                color,
                stroke_width: EDGE_STROKE_WIDTH,
                selected_glow: None,
                dashed,
                draw_progress: 1.0,
                arrow_opacity: arrow_op,
                label_opacity: label_op,
            })
        })
        .collect();
    let edges_layer = render_edges_layer(
        &edge_specs,
        cam,
        RasterTier::Standard,
        template,
        label_cache,
    );

    let border_color = if highlight_border {
        ui.accent.opacity(0.55)
    } else {
        ui.border
    };

    div()
        .w(px(preview_size.w))
        .h(px(preview_size.h))
        .relative()
        .overflow_hidden()
        .rounded(px(9.0))
        .bg(template.canvas_bg)
        .border_1()
        .border_color(border_color)
        .child(frames_layer)
        .child(edges_layer)
        .child(cards_layer)
        .child(fg_frees_layer)
        .into_any_element()
}

/// Independent desktop Presenter window view.
pub struct PresenterView {
    host_window: WindowHandle<CanvasView>,
    snapshot: Arc<PresenterBoardSnapshot>,
    /// Local mirror of `Board::step_notes`, updated live during Play-Mode editing so
    /// `self.snapshot` stays pointer-stable and cached GPU previews never re-bake on typing.
    step_notes: Vec<String>,
    note_editor: Option<PresenterNoteEditor>,
    player: PlayerState,
    board_title: String,
    mode: PresenterLayoutMode,
    stealth: bool,
    closed: Arc<AtomicBool>,
    host_display_id: Option<DisplayId>,
    host_is_fullscreen: bool,
    display_mirrored: bool,
    shares_host_display_fullscreen: bool,
    font_size: u16,
    ui_theme: UiTheme,
    lang: Lang,
    timer: PresenterTimer,
    timer_epoch: Instant,
    last_displayed_sec: u64,
    compact_hovered: bool,
    toolbar_hovered: bool,
    notes_hovered: bool,
    titlebar_drag_armed: bool,
    compact_notes_scroll: ScrollHandle,
    full_notes_scroll: ScrollHandle,
    auto_scroll: bool,
    scroll_speed: u16,
    auto_scroll_last_tick: Option<f64>,
    auto_scroll_delay_until: Option<f64>,
    auto_scroll_pending_check: bool,
    current_preview_view: Entity<PresenterPreviewView>,
    next_preview_view: Entity<PresenterPreviewView>,
    focus_handle: FocusHandle,
    _timer_task: Task<()>,
    _screen_params_observer: platform::ScreenParametersObserver,
    _screen_params_task: Task<()>,
    _settings_sub: Option<Subscription>,
    _theme_sub: Option<Subscription>,
    _activation_sub: Subscription,
    _bounds_sub: Subscription,
}

impl Drop for PresenterView {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

impl PresenterView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host_window: WindowHandle<CanvasView>,
        host_display_id: Option<DisplayId>,
        host_is_fullscreen: bool,
        snapshot: Arc<PresenterBoardSnapshot>,
        player: PlayerState,
        board_title: String,
        mode: PresenterLayoutMode,
        stealth: bool,
        font_size: u16,
        scroll_speed: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ui_theme = current_ui_theme(cx);
        let lang = current_lang(cx);
        let focus_handle = cx.focus_handle();
        let closed = Arc::new(AtomicBool::new(false));
        let display_mirrored = platform::is_window_on_mirrored_display(window);
        let my_display_id = window.display(cx).map(|d| d.id());
        let shares_host_display_fullscreen = host_is_fullscreen && my_display_id == host_display_id;

        platform::configure_presenter_window(
            window,
            stealth,
            mode.is_compact() || shares_host_display_fullscreen,
        );
        window.set_native_titlebar_visibility(false);

        let settings_sub = global_settings(cx).map(|store| {
            cx.observe(&store, |this, store, cx| {
                let st = store.read(cx);
                let new_lang = st.lang();
                let pb = st.settings().playback;
                let new_font = pb.clamped_presenter_font_size();
                let new_speed = pb.clamped_presenter_scroll_speed();
                if this.lang != new_lang || this.font_size != new_font || this.scroll_speed != new_speed {
                    let lang_changed = this.lang != new_lang;
                    this.lang = new_lang;
                    this.font_size = new_font;
                    this.scroll_speed = new_speed;
                    if lang_changed
                        && let Some(editor) = &this.note_editor
                    {
                        editor.field.update(cx, |f, cx| {
                            f.set_placeholder(new_lang.notes_bar_placeholder(), cx);
                        });
                    }
                    if this.auto_scroll {
                        this.auto_scroll_pending_check = true;
                    }
                    cx.notify();
                }
            })
        });

        let theme_sub = global_ui_theme(cx).map(|store| {
            cx.observe(&store, |this, store, cx| {
                let ui = store.read(cx).theme();
                this.ui_theme = ui;
                if let Some(editor) = &this.note_editor {
                    editor.field.update(cx, |f, cx| {
                        f.update_colors(
                            ui.text,
                            ui.text_3,
                            ui.accent,
                            gpui::transparent_black(),
                            gpui::transparent_black(),
                            cx,
                        );
                    });
                }
                cx.notify();
            })
        });

        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                platform::set_cursor_always_hidden(false);
            }
            this.refresh_display_state(window, cx);
        });

        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            this.refresh_display_state(window, cx);
        });

        let (screen_tx, screen_rx) = async_channel::bounded::<()>(4);
        let screen_params_observer = platform::observe_screen_parameters(move || {
            let _ = screen_tx.try_send(());
        });
        let self_win_handle = window.window_handle();
        let screen_params_task = cx.spawn(async move |weak, cx| {
            while screen_rx.recv().await.is_ok() {
                let keep_going = self_win_handle
                    .update(cx, |_, window, cx| {
                        weak.update(cx, |this, cx| {
                            this.refresh_display_state(window, cx);
                        })
                        .is_ok()
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });

        // Gentle ticker that ONLY repaints when the whole-second stopwatch readout actually advances.
        let timer_task = cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if this.timer.is_running() {
                            let sec = this.timer.elapsed_secs(this.now_secs()).floor() as u64;
                            if sec != this.last_displayed_sec {
                                this.last_displayed_sec = sec;
                                cx.notify();
                            }
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        });

        let current_preview_view = {
            let snap = snapshot.clone();
            let p = player.clone();
            cx.new(move |_| PresenterPreviewView::new(snap, p, true, ui_theme))
        };
        let next_preview_view = {
            let snap = snapshot.clone();
            let p = simulated_next_player(&snapshot.board, &player).unwrap_or_else(|| player.clone());
            cx.new(move |_| PresenterPreviewView::new(snap, p, false, ui_theme))
        };

        let step_notes = snapshot.board.step_notes.clone();
        Self {
            host_window,
            snapshot,
            step_notes,
            note_editor: None,
            player,
            board_title,
            mode,
            stealth,
            closed,
            host_display_id,
            host_is_fullscreen,
            display_mirrored,
            shares_host_display_fullscreen,
            font_size: font_size.clamp(MIN_PRESENTER_FONT_SIZE, MAX_PRESENTER_FONT_SIZE),
            ui_theme,
            lang,
            timer: PresenterTimer::new_running(0.0),
            timer_epoch: Instant::now(),
            last_displayed_sec: 0,
            compact_hovered: false,
            toolbar_hovered: false,
            notes_hovered: false,
            titlebar_drag_armed: false,
            compact_notes_scroll: ScrollHandle::new(),
            full_notes_scroll: ScrollHandle::new(),
            auto_scroll: false,
            scroll_speed,
            auto_scroll_last_tick: None,
            auto_scroll_delay_until: None,
            auto_scroll_pending_check: false,
            current_preview_view,
            next_preview_view,
            focus_handle,
            _timer_task: timer_task,
            _screen_params_observer: screen_params_observer,
            _screen_params_task: screen_params_task,
            _settings_sub: settings_sub,
            _theme_sub: theme_sub,
            _activation_sub: activation_sub,
            _bounds_sub: bounds_sub,
        }
    }

    /// Mark this Presenter window as closing so any pending deferred `orderFront` is skipped.
    pub fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    /// Reveal or raise the non-activating Presenter panel on the next runloop turn without
    /// stealing OS key focus from the main playback window.
    pub fn order_front_without_activating(&self, window: &Window) {
        platform::order_front_presenter_window_deferred(window, self.closed.clone());
    }

    /// Sync host window fullscreen/display changes so floating level and Space coexistence stay
    /// accurate when the user toggles native fullscreen or moves windows mid-presentation.
    pub fn sync_host_display_state(
        &mut self,
        host_is_fullscreen: bool,
        host_display_id: Option<DisplayId>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.host_is_fullscreen = host_is_fullscreen;
        self.host_display_id = host_display_id;
        self.refresh_display_state(window, cx);
    }

    fn refresh_display_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        let mirrored = platform::is_window_on_mirrored_display(window);
        let my_display_id = window.display(cx).map(|d| d.id());
        let shares_fs = self.host_is_fullscreen && my_display_id == self.host_display_id;
        let mirror_changed = self.display_mirrored != mirrored;
        let fs_changed = self.shares_host_display_fullscreen != shares_fs;
        if mirror_changed || fs_changed {
            self.display_mirrored = mirrored;
            self.shares_host_display_fullscreen = shares_fs;
            if fs_changed {
                platform::configure_presenter_window(
                    window,
                    self.stealth,
                    self.mode.is_compact() || self.shares_host_display_fullscreen,
                );
            }
            cx.notify();
        }
    }

    /// Receive an updated playback state (and optional refreshed board/theme snapshot) from the host.
    pub fn sync_from_host(
        &mut self,
        player: PlayerState,
        snapshot: Option<Arc<PresenterBoardSnapshot>>,
        board_title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step_changed = self.player.step != player.step
            || self.player.ending_overview != player.ending_overview;
        self.player = player;
        if let Some(snap) = snapshot {
            let active_edit = self
                .note_editor
                .as_ref()
                .map(|e| (e.step_index, e.field.read(cx).text().to_string()));
            self.snapshot = snap;
            self.step_notes = self.snapshot.board.step_notes.clone();
            // Never clobber an actively edited step's live TextField cursor or IME composition.
            if !step_changed
                && let Some((idx, live_text)) = active_edit
            {
                self.set_local_step_note(idx, live_text);
            }
        }
        self.board_title = board_title;
        self.refresh_display_state(window, cx);
        if step_changed {
            self.reset_notes_scroll();
            if self.note_editor.is_some() {
                self.flush_note_editor(cx);
                if let Some(new_step) = self.current_step_index() {
                    let editor = self.create_note_editor(new_step, window, cx);
                    let fh = editor.field.focus_handle(cx);
                    self.note_editor = Some(editor);
                    window.focus(&fh, cx);
                } else {
                    self.note_editor = None;
                    window.focus(&self.focus_handle, cx);
                }
            }
            if self.auto_scroll && !self.player.ending_overview && self.note_editor.is_none() {
                self.auto_scroll_delay_until =
                    Some(self.now_secs() + PRESENTER_AUTO_SCROLL_LEAD_IN_SECS);
                self.auto_scroll_pending_check = true;
            } else {
                self.auto_scroll_delay_until = None;
                self.auto_scroll_pending_check = false;
            }
        }
        cx.notify();
    }

    fn current_step_index(&self) -> Option<usize> {
        let total = self.snapshot.board.steps.len();
        if self.player.ending_overview || total == 0 {
            return None;
        }
        Some(self.player.step.min(total - 1))
    }

    fn step_note(&self, step_index: usize) -> &str {
        self.step_notes
            .get(step_index)
            .map(String::as_str)
            .unwrap_or("")
    }

    fn set_local_step_note(&mut self, step_index: usize, text: String) {
        if text.trim().is_empty() {
            if let Some(slot) = self.step_notes.get_mut(step_index) {
                slot.clear();
            }
        } else {
            if self.step_notes.len() <= step_index {
                self.step_notes.resize(step_index + 1, String::new());
            }
            self.step_notes[step_index] = text;
        }
    }

    fn note_editor_wrap_width(&self, window: &Window) -> f32 {
        let vp = window.viewport_size();
        if self.mode.is_compact() {
            (f32::from(vp.width) - 44.0).max(120.0)
        } else {
            let vw = f32::from(vp.width).max(680.0);
            let left_col_w = ((vw - 48.0) * 0.45).clamp(270.0, 520.0);
            (vw - left_col_w - 90.0).max(160.0)
        }
    }

    fn create_note_editor(
        &self,
        step_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PresenterNoteEditor {
        let ui = self.ui_theme;
        let compact = self.mode.is_compact();
        let wrap_w = self.note_editor_wrap_width(window);
        let initial = self.step_note(step_index).to_string();
        let cfg = TextFieldConfig {
            placeholder: self.lang.notes_bar_placeholder().into(),
            multiline: true,
            enter_mode: EnterMode::Newline,
            tab_spaces: None,
            font_family: self.snapshot.template.fonts.sans,
            font_size_px: self.font_size as f32,
            font_weight: if compact {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            },
            line_height_ratio: if compact { 1.52 } else { 1.58 },
            text_color: ui.text,
            placeholder_color: ui.text_3,
            accent_color: ui.accent,
            borderless: true,
            field_bg: gpui::transparent_black(),
            field_border: gpui::transparent_black(),
            wrap_width_px: Some(wrap_w),
            markdown_theme: None,
        };
        let field = cx.new(|cx| TextField::new(initial, cfg, cx));
        let sub = cx.subscribe_in(&field, window, move |this, _tf, ev, window, cx| match ev {
            TextFieldEvent::Changed(val) => {
                let Some(active_step) = this.note_editor.as_ref().map(|e| e.step_index) else {
                    return;
                };
                if active_step != step_index {
                    return;
                }
                this.set_local_step_note(step_index, val.clone());
                this.send_command(
                    PresenterCommand::SetStepNote {
                        step_index,
                        text: val.clone(),
                    },
                    cx,
                );
                cx.notify();
            }
            TextFieldEvent::CommitEdit => {
                this.commit_and_close_note_editor(window, cx);
            }
            TextFieldEvent::SubmitEnter | TextFieldEvent::SubmitShiftEnter => {}
        });
        PresenterNoteEditor {
            step_index,
            field,
            _sub: sub,
            last_font_size: self.font_size,
            last_wrap_w: wrap_w,
        }
    }

    /// Enter live inline speaker-notes editing for the current playback step.
    /// Returns `true` if a note editor was focused/created and the window was activated.
    pub fn enter_note_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(step_index) = self.current_step_index() else {
            return false;
        };
        if let Some(editor) = &self.note_editor
            && editor.step_index == step_index
        {
            let fh = editor.field.focus_handle(cx);
            window.focus(&fh, cx);
            window.activate_window();
            cx.notify();
            return true;
        }
        self.flush_note_editor(cx);
        let editor = self.create_note_editor(step_index, window, cx);
        let fh = editor.field.focus_handle(cx);
        self.note_editor = Some(editor);
        self.auto_scroll_last_tick = None;
        window.focus(&fh, cx);
        window.activate_window();
        cx.notify();
        true
    }

    fn focus_note_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = &self.note_editor {
            let fh = editor.field.focus_handle(cx);
            window.focus(&fh, cx);
        }
    }

    /// Flush the active note editor's latest text and finish the host undo transaction.
    pub fn flush_note_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.note_editor else {
            return;
        };
        let step_index = editor.step_index;
        let text = editor.field.read(cx).text().to_string();
        let canonical = if text.trim().is_empty() { "" } else { text.as_str() };
        if self.step_note(step_index) != canonical {
            self.set_local_step_note(step_index, text.clone());
            self.send_command(
                PresenterCommand::SetStepNote {
                    step_index,
                    text,
                },
                cx,
            );
        }
        self.send_command(PresenterCommand::CommitStepNote, cx);
    }

    fn commit_and_close_note_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.note_editor.is_none() {
            return;
        }
        self.flush_note_editor(cx);
        self.note_editor = None;
        if self.auto_scroll && !self.player.ending_overview {
            self.auto_scroll_last_tick = Some(self.now_secs());
            self.auto_scroll_pending_check = true;
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn toggle_note_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.note_editor.is_some() {
            self.commit_and_close_note_editor(window, cx);
        } else {
            self.enter_note_editing(window, cx);
        }
    }

    fn sync_note_editor_layout(&mut self, window: &Window, cx: &mut Context<Self>) {
        let wrap_w = self.note_editor_wrap_width(window);
        let font_size = self.font_size;
        if let Some(editor) = &mut self.note_editor
            && (editor.last_font_size != font_size || (editor.last_wrap_w - wrap_w).abs() > 1.0)
        {
            editor.last_font_size = font_size;
            editor.last_wrap_w = wrap_w;
            editor.field.update(cx, |f, cx| {
                f.sync_metrics(font_size as f32, Some(wrap_w), None);
                cx.notify();
            });
        }
    }

    fn step_nav(&mut self, cmd: PresenterCommand, cx: &mut Context<Self>) {
        if self.note_editor.is_some() {
            self.flush_note_editor(cx);
        }
        self.send_command(cmd, cx);
    }

    fn now_secs(&self) -> f64 {
        self.timer_epoch.elapsed().as_secs_f64()
    }

    /// Persist user-resized Compact presenter dimensions when they differ from the active saved/default size.
    pub fn save_compact_size_if_needed(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.mode.is_compact() || window.is_fullscreen() {
            return;
        }
        let vp = window.viewport_size();
        let w = (f32::from(vp.width).round() as u16)
            .clamp(MIN_COMPACT_PRESENTER_WIDTH, MAX_COMPACT_PRESENTER_WIDTH);
        let h = (f32::from(vp.height).round() as u16)
            .clamp(MIN_COMPACT_PRESENTER_HEIGHT, MAX_COMPACT_PRESENTER_HEIGHT);
        let Some(store) = global_settings(cx) else {
            return;
        };
        let needs_save = {
            let pb = store.read(cx).settings().playback;
            let (cur_w, cur_h) = pb.clamped_compact_presenter_size();
            (w as f32 - cur_w).abs() >= 1.0 || (h as f32 - cur_h).abs() >= 1.0
        };
        if needs_save {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_compact_width = Some(w);
                    cfg.playback.presenter_compact_height = Some(h);
                });
            });
        }
    }

    /// Close this Presenter window cleanly and notify its host canvas so the HUD icon updates.
    pub fn close_self(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mark_closed();
        self.flush_note_editor(cx);
        self.note_editor = None;
        self.save_compact_size_if_needed(window, cx);
        let host = self.host_window;
        cx.defer(move |cx| {
            let _ = host.update(cx, |canvas, _, cx| {
                canvas.on_presenter_window_closed(cx);
            });
        });
        window.remove_window();
    }

    fn clear_hover_state(&mut self, cx: &mut Context<Self>) {
        let changed = self.compact_hovered || self.toolbar_hovered || self.notes_hovered;
        self.compact_hovered = false;
        self.toolbar_hovered = false;
        self.notes_hovered = false;
        self.auto_scroll_last_tick = None;
        if changed || self.auto_scroll {
            cx.notify();
        }
    }

    fn send_command(&self, cmd: PresenterCommand, cx: &mut Context<Self>) {
        let host = self.host_window;
        cx.defer(move |cx| {
            let _ = host.update(cx, |canvas, window, cx| {
                canvas.handle_presenter_command(cmd, window, cx);
            });
        });
    }

    fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode.is_compact() {
            self.save_compact_size_if_needed(window, cx);
        }
        self.mode = self.mode.toggled();
        self.notes_hovered = false;
        self.compact_hovered = false;
        self.toolbar_hovered = false;
        self.reset_notes_scroll();
        if self.auto_scroll {
            self.auto_scroll_pending_check = true;
        }
        let compact = self.mode.is_compact();
        window.set_native_titlebar_visibility(false);
        window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        platform::configure_presenter_window(
            window,
            self.stealth,
            compact || self.shares_host_display_fullscreen,
        );
        let (w, h) = if compact {
            let (cw, ch) = global_settings(cx)
                .map(|s| s.read(cx).settings().playback.clamped_compact_presenter_size())
                .unwrap_or((COMPACT_PRESENTER_WIDTH, COMPACT_PRESENTER_HEIGHT));
            (cw as f64, ch as f64)
        } else {
            (FULL_PRESENTER_WIDTH as f64, FULL_PRESENTER_HEIGHT as f64)
        };
        platform::reframe_presenter_window(window, w, h, compact);
        cx.notify();
    }

    fn toggle_stealth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_display_state(window, cx);
        let Some(next_stealth) = next_presenter_stealth_on_toggle(self.stealth, self.display_mirrored)
        else {
            cx.notify();
            return;
        };
        self.stealth = next_stealth;
        platform::configure_presenter_window(
            window,
            self.stealth,
            self.mode.is_compact() || self.shares_host_display_fullscreen,
        );
        let stealth = self.stealth;
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_stealth = stealth;
                });
            });
        }
        cx.notify();
    }

    fn adjust_font_size(&mut self, delta: i16, cx: &mut Context<Self>) {
        let next = (self.font_size as i16 + delta)
            .clamp(MIN_PRESENTER_FONT_SIZE as i16, MAX_PRESENTER_FONT_SIZE as i16)
            as u16;
        if next == self.font_size {
            return;
        }
        self.font_size = next;
        if self.auto_scroll {
            self.auto_scroll_pending_check = true;
        }
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_font_size = next;
                });
            });
        }
        cx.notify();
    }

    fn active_scroll_handle(&self) -> &ScrollHandle {
        if self.mode.is_compact() {
            &self.compact_notes_scroll
        } else {
            &self.full_notes_scroll
        }
    }

    fn reset_notes_scroll(&mut self) {
        self.compact_notes_scroll.set_offset(point(px(0.0), px(0.0)));
        self.full_notes_scroll.set_offset(point(px(0.0), px(0.0)));
        self.auto_scroll_last_tick = None;
    }

    fn toggle_auto_scroll(&mut self, cx: &mut Context<Self>) {
        self.auto_scroll = !self.auto_scroll;
        if self.auto_scroll {
            let handle = self.active_scroll_handle();
            let cur_y = f32::from(handle.offset().y);
            let max_y = f32::from(handle.max_offset().y);
            if max_y > 0.5 && cur_y <= -max_y + 0.5 {
                handle.set_offset(point(px(0.0), px(0.0)));
            }
            self.auto_scroll_delay_until = None;
            self.auto_scroll_last_tick = Some(self.now_secs());
            self.auto_scroll_pending_check = true;
        } else {
            self.auto_scroll_last_tick = None;
            self.auto_scroll_delay_until = None;
            self.auto_scroll_pending_check = false;
        }
        cx.notify();
    }

    fn cycle_scroll_speed(&mut self, cx: &mut Context<Self>) {
        let next = next_presenter_scroll_speed(self.scroll_speed);
        self.scroll_speed = next;
        if let Some(store) = global_settings(cx) {
            store.update(cx, |s, cx| {
                s.update_and_save(cx, |cfg| {
                    cfg.playback.presenter_scroll_speed = next;
                });
            });
        }
        cx.notify();
    }

    fn tick_auto_scroll(&mut self, window: &Window) {
        let notes_paused = self.notes_hovered && !self.toolbar_hovered;
        if !self.auto_scroll
            || notes_paused
            || self.player.ending_overview
            || self.note_editor.is_some()
        {
            self.auto_scroll_last_tick = None;
            return;
        }
        let now = self.now_secs();
        if let Some(until) = self.auto_scroll_delay_until {
            if now < until {
                self.auto_scroll_last_tick = Some(now);
                window.request_animation_frame();
                return;
            }
            self.auto_scroll_delay_until = None;
            self.auto_scroll_last_tick = Some(now);
        }

        let handle = self.active_scroll_handle().clone();
        let cur = handle.offset();
        let max_y = f32::from(handle.max_offset().y);
        if max_y <= 0.5 {
            if self.auto_scroll_pending_check {
                self.auto_scroll_pending_check = false;
                self.auto_scroll_last_tick = Some(now);
                window.request_animation_frame();
            } else {
                self.auto_scroll_last_tick = None;
            }
            return;
        }
        self.auto_scroll_pending_check = false;

        let dt = self
            .auto_scroll_last_tick
            .map_or(0.0, |prev| (now - prev).max(0.0) as f32);
        self.auto_scroll_last_tick = Some(now);

        let (next_y, reached_bottom) = advance_presenter_scroll(
            f32::from(cur.y),
            max_y,
            dt,
            self.scroll_speed,
            self.font_size,
        );
        if (next_y - f32::from(cur.y)).abs() > 1e-4 {
            handle.set_offset(point(cur.x, px(next_y)));
        }
        if !reached_bottom {
            window.request_animation_frame();
        } else {
            self.auto_scroll_last_tick = None;
        }
    }

    fn attach_titlebar_drag<E: InteractiveElement>(
        &self,
        el: E,
        allow_double_click_zoom: bool,
        cx: &mut Context<Self>,
    ) -> E {
        el.window_control_area(WindowControlArea::Drag)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    if event.click_count >= 2 {
                        this.titlebar_drag_armed = false;
                        cx.stop_propagation();
                        if allow_double_click_zoom {
                            window.titlebar_double_click();
                        }
                    } else {
                        this.titlebar_drag_armed = true;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.titlebar_drag_armed = false;
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, _| {
                this.titlebar_drag_armed = false;
            }))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, window, _| {
                if this.titlebar_drag_armed {
                    this.titlebar_drag_armed = false;
                    window.start_window_move();
                }
            }))
    }

    fn render_auto_scroll_controls(&self, compact: bool, cx: &mut Context<Self>) -> gpui::Div {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let active = self.auto_scroll;
        let speed_label = format_presenter_scroll_speed(self.scroll_speed);
        let mono_font = self.snapshot.template.fonts.mono;
        let toggle_id = if compact {
            "presenter-compact-autoscroll"
        } else {
            "presenter-full-autoscroll"
        };
        let speed_id = if compact {
            "presenter-compact-scroll-speed"
        } else {
            "presenter-full-scroll-speed"
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .child(
                div()
                    .id(toggle_id)
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .when(active, |b| b.bg(ui.accent_soft_bg()))
                    .hover(move |s| s.bg(hover_bg))
                    .tooltip(hover_tooltip(
                        lang.tip_presenter_autoscroll(active),
                        Some("S"),
                        ui,
                    ))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.toggle_auto_scroll(cx);
                        }),
                    )
                    .child(if active {
                        icon_pause(12.0, ui.accent)
                    } else {
                        icon_play(12.0, ui.text_2)
                    }),
            )
            .child(
                div()
                    .id(speed_id)
                    .h(px(24.0))
                    .px(px(5.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .font_family(mono_font)
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active { ui.accent } else { ui.text_2 })
                    .tooltip(hover_tooltip(lang.tip_presenter_scroll_speed(), None, ui))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.cycle_scroll_speed(cx);
                        }),
                    )
                    .child(speed_label),
            )
    }

    fn render_edit_notes_button(
        &self,
        compact: bool,
        can_edit: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let is_editing = self.note_editor.is_some();
        let id = if compact {
            "presenter-compact-edit-notes"
        } else {
            "presenter-full-edit-notes"
        };
        let shortcut = if is_editing { "Esc" } else { "E" };

        div()
            .id(id)
            .w(px(24.0))
            .h(px(24.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor(if can_edit {
                CursorStyle::PointingHand
            } else {
                CursorStyle::Arrow
            })
            .opacity(if can_edit { 1.0 } else { 0.32 })
            .when(is_editing, |b| b.bg(ui.accent_soft_bg()))
            .when(can_edit, |b| b.hover(move |s| s.bg(hover_bg)))
            .tooltip(hover_tooltip(
                lang.tip_presenter_edit_notes(is_editing),
                Some(shortcut),
                ui,
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if can_edit {
                        this.toggle_note_editing(window, cx);
                    }
                }),
            )
            .child(if is_editing {
                icon_check(13.0, ui.accent)
            } else {
                icon_pencil(13.0, ui.text_2)
            })
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        if mods.platform {
            if mods.alt && !mods.control && !mods.shift {
                match key {
                    "[" => {
                        if self.note_editor.is_some() {
                            cx.stop_propagation();
                            if self.player.can_prev() {
                                self.step_nav(PresenterCommand::Prev, cx);
                            }
                        }
                        return;
                    }
                    "]" => {
                        if self.note_editor.is_some() {
                            cx.stop_propagation();
                            self.step_nav(PresenterCommand::Next, cx);
                        }
                        return;
                    }
                    "n" => {
                        cx.stop_propagation();
                        self.toggle_note_editing(window, cx);
                        return;
                    }
                    _ => return,
                }
            }
            match key {
                "=" | "+" => {
                    self.adjust_font_size(2, cx);
                    return;
                }
                "-" => {
                    self.adjust_font_size(-2, cx);
                    return;
                }
                "p" if mods.shift => {
                    self.close_self(window, cx);
                    return;
                }
                "enter" if self.note_editor.is_some() => {
                    cx.stop_propagation();
                    self.commit_and_close_note_editor(window, cx);
                    return;
                }
                _ => return,
            }
        }

        // While editing speaker notes, never let playback shortcuts hijack typing.
        if self.note_editor.is_some() {
            if key == "escape" && !mods.control && !mods.alt {
                cx.stop_propagation();
                self.commit_and_close_note_editor(window, cx);
            }
            return;
        }

        if mods.control || mods.alt {
            return;
        }

        match key {
            "right" | "down" | "space" | "enter" | "pagedown" => {
                self.send_command(PresenterCommand::Next, cx);
            }
            "left" | "up" | "pageup" | "backspace" => {
                self.send_command(PresenterCommand::Prev, cx);
            }
            "f" | "o" => {
                self.send_command(PresenterCommand::ToggleOverview, cx);
            }
            "home" => {
                self.send_command(PresenterCommand::Home, cx);
            }
            "end" => {
                self.send_command(PresenterCommand::End, cx);
            }
            "escape" => {
                self.send_command(PresenterCommand::Escape, cx);
            }
            "p" => {
                self.close_self(window, cx);
            }
            "e" => {
                self.enter_note_editing(window, cx);
            }
            "s" => {
                self.toggle_auto_scroll(cx);
            }
            "t" => {
                self.toggle_mode(window, cx);
            }
            "r" => {
                self.send_command(PresenterCommand::ReplayVideo, cx);
            }
            "k" => {
                self.send_command(PresenterCommand::ToggleVideoPause, cx);
            }
            "m" => {
                self.send_command(PresenterCommand::ToggleVideoMute, cx);
            }
            _ => {}
        }
    }

    fn render_notes_paragraphs(&self, note: &str, empty_hint: &'static str, compact: bool) -> AnyElement {
        let ui = self.ui_theme;
        let fs = self.font_size as f32;
        let trimmed = note.trim();
        if trimmed.is_empty() {
            return div()
                .when(compact, |el| el.py(px(4.0)))
                .text_size(px(if compact { 13.5 } else { 15.0 }))
                .text_color(ui.text_3)
                .child(empty_hint)
                .into_any_element();
        }

        let line_h = fs * if compact { 1.52 } else { 1.58 };
        let para_gap = if compact { 8.0 } else { 9.0 };
        let mut col = div().flex().flex_col().gap(px(para_gap)).w_full();
        for raw_line in trimmed.lines() {
            let line = raw_line.trim_end();
            if line.is_empty() {
                col = col.child(div().h(px(if compact { 6.0 } else { 8.0 })));
            } else {
                col = col.child(
                    div()
                        .w_full()
                        .text_size(px(fs))
                        .line_height(px(line_h))
                        .when(compact, |el| el.font_weight(FontWeight::MEDIUM))
                        .text_color(ui.text)
                        .child(line.to_string()),
                );
            }
        }
        col.into_any_element()
    }

    fn render_compact(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let info = build_presenter_step_info(&self.snapshot.board, &self.player);
        let elapsed = self.timer.elapsed_secs(self.now_secs()).floor() as u64;
        let timer_text = PresenterTimer::format_duration(elapsed);
        let timer_running = self.timer.is_running();
        let can_prev = self.player.can_prev();
        let can_dec_font = self.font_size > MIN_PRESENTER_FONT_SIZE;
        let can_inc_font = self.font_size < MAX_PRESENTER_FONT_SIZE;
        let is_editing = self.note_editor.is_some();
        let can_edit_notes = !info.is_ending_overview && info.total_steps > 0;
        let show_controls = self.compact_hovered || is_editing;
        let mono_font = self.snapshot.template.fonts.mono;

        let step_label = format!(
            "{:02}/{:02}",
            info.step_index + 1,
            info.total_steps.max(1)
        );
        let next_hint = if info.is_ending_overview {
            lang.presenter_ending_overview_title().to_string()
        } else if info.next_step_is_ending {
            lang.presenter_next_is_ending().to_string()
        } else if let Some(next_title) = &info.next_step_title {
            if !next_title.is_empty() {
                lang.presenter_next_prefix(next_title)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        let notes_body = if info.is_ending_overview {
            self.render_notes_paragraphs("", lang.presenter_ending_overview_title(), true)
        } else {
            self.render_notes_paragraphs(
                self.step_note(info.step_index),
                lang.presenter_live_empty_note_hint(),
                true,
            )
        };

        let stealth = self.stealth;
        let edit_notes_btn = self.render_edit_notes_button(true, can_edit_notes, cx);
        let auto_scroll_controls = self.render_auto_scroll_controls(true, cx);

        let toolbar = self
            .attach_titlebar_drag(
                div()
                    .id("presenter-compact-toolbar")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(COMPACT_TOOLBAR_HEIGHT))
                    .pl(px(12.0))
                    .pr(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .bg(ui.window_bg)
                    .border_b_1()
                    .border_color(ui.separator),
                false,
                cx,
            )
            // Left: step counter pill + subtle next-step teaser
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(ui.accent_soft_bg())
                            .font_family(mono_font)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.accent)
                            .child(step_label),
                    )
                    .when(!next_hint.is_empty(), |el| {
                        el.child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(11.5))
                                .text_color(ui.text_2)
                                .child(next_hint),
                        )
                    }),
            )
            // Right: micro controls + timer + close
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .flex_shrink_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .id("presenter-compact-prev")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(if can_prev {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .opacity(if can_prev { 1.0 } else { 0.3 })
                            .when(can_prev, |b| b.hover(move |s| s.bg(hover_bg)))
                            .tooltip(hover_tooltip(lang.tip_hud_prev(), Some("←"), ui))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if can_prev {
                                        this.step_nav(PresenterCommand::Prev, cx);
                                    }
                                }),
                            )
                            .child(icon_chevron_left(13.0, ui.text_2)),
                    )
                    .child(
                        div()
                            .id("presenter-compact-next")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(lang.tip_hud_next(), Some("→"), ui))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.step_nav(PresenterCommand::Next, cx);
                                }),
                            )
                            .child(icon_chevron_right(13.0, ui.text_2)),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                    .child(edit_notes_btn)
                    .child(auto_scroll_controls)
                    .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                    .child(
                        div()
                            .id("presenter-compact-font-dec")
                            .px(px(5.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(if can_dec_font {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .opacity(if can_dec_font { 1.0 } else { 0.32 })
                            .when(can_dec_font, |b| b.hover(move |s| s.bg(hover_bg)))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_font_dec(),
                                Some("⌘-"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.adjust_font_size(-2, cx);
                                }),
                            )
                            .child("A-"),
                    )
                    .child(
                        div()
                            .px(px(3.0))
                            .font_family(mono_font)
                            .text_size(px(10.5))
                            .text_color(ui.text_3)
                            .child(format!("{}pt", self.font_size)),
                    )
                    .child(
                        div()
                            .id("presenter-compact-font-inc")
                            .px(px(5.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(if can_inc_font {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .opacity(if can_inc_font { 1.0 } else { 0.32 })
                            .when(can_inc_font, |b| b.hover(move |s| s.bg(hover_bg)))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text_2)
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_font_inc(),
                                Some("⌘+"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.adjust_font_size(2, cx);
                                }),
                            )
                            .child("A+"),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                    .child({
                        let mirrored = self.display_mirrored;
                        let mirror_amber = gpui::hsla(36.0 / 360.0, 0.90, 0.46, 1.0);
                        div()
                            .id("presenter-compact-stealth")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .when(mirrored, |b| b.bg(mirror_amber.opacity(0.16)))
                            .when(!mirrored && stealth, |b| b.bg(ui.accent_soft_bg()))
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                if mirrored {
                                    lang.tip_presenter_mirrored()
                                } else {
                                    lang.tip_presenter_stealth(stealth)
                                },
                                None,
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_stealth(window, cx);
                                }),
                            )
                            .child(if mirrored {
                                icon_eye(13.5, mirror_amber)
                            } else if stealth {
                                icon_eye_off(13.5, ui.accent)
                            } else {
                                icon_eye(13.5, ui.text_3)
                            })
                    })
                    .child(
                        div()
                            .id("presenter-compact-expand")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_expand(),
                                Some("T"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_mode(window, cx);
                                }),
                            )
                            .child(icon_layout_full(13.5, ui.text_2)),
                    )
                    .child(div().w(px(1.0)).h(px(12.0)).mx(px(2.0)).bg(ui.separator))
                    .child(
                        div()
                            .id("presenter-compact-timer")
                            .px(px(6.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .font_family(mono_font)
                            .text_size(px(11.0))
                            .text_color(if timer_running { ui.text_2 } else { ui.text_3 })
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_timer_toggle(timer_running),
                                None,
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let now = this.now_secs();
                                    this.timer.toggle(now);
                                    cx.notify();
                                }),
                            )
                            .child(timer_text),
                    )
                    .child(
                        div()
                            .id("presenter-compact-close")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_close(),
                                Some("P"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.close_self(window, cx);
                                }),
                            )
                            .child(icon_close(11.5, ui.text_2)),
                    ),
            );

        div()
            .id("presenter-compact-root")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(ui.panel)
            .border_1()
            .border_color(ui.border)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let in_toolbar = f32::from(event.position.y) <= COMPACT_TOOLBAR_HEIGHT;
                let in_notes = !in_toolbar;
                let changed = !this.compact_hovered
                    || this.toolbar_hovered != in_toolbar
                    || this.notes_hovered != in_notes;
                if changed {
                    this.compact_hovered = true;
                    this.toolbar_hovered = in_toolbar;
                    this.notes_hovered = in_notes;
                    this.auto_scroll_last_tick = None;
                    cx.notify();
                }
            }))
            // 1. Full-bleed scrollable speaker-notes body (or live inline editor below pinned toolbar)
            .child(if let Some(editor) = &self.note_editor {
                div()
                    .size_full()
                    .pt(px(COMPACT_TOOLBAR_HEIGHT + 8.0))
                    .px(px(8.0))
                    .pb(px(8.0))
                    .child(
                        div()
                            .id("presenter-compact-notes")
                            .track_scroll(&self.compact_notes_scroll)
                            .size_full()
                            .overflow_y_scroll()
                            .rounded(px(8.0))
                            .bg(ui.window_bg)
                            .border_1()
                            .border_color(ui.accent.opacity(0.65))
                            .px(px(12.0))
                            .py(px(10.0))
                            .cursor(CursorStyle::IBeam)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.focus_note_editor(window, cx);
                                }),
                            )
                            .child(editor.field.clone()),
                    )
                    .into_any_element()
            } else {
                div()
                    .id("presenter-compact-notes")
                    .track_scroll(&self.compact_notes_scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(20.0))
                    .py(px(18.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            if event.click_count >= 2 && can_edit_notes {
                                cx.stop_propagation();
                                this.enter_note_editing(window, cx);
                            }
                        }),
                    )
                    .child(notes_body)
                    .into_any_element()
            })
            // 2. Subtle mirrored-display warning pill when toolbar is hidden
            .when(self.display_mirrored && !show_controls, |el| {
                let mirror_amber = gpui::hsla(36.0 / 360.0, 0.90, 0.46, 1.0);
                el.child(
                    div()
                        .id("presenter-compact-mirror-pill")
                        .absolute()
                        .bottom(px(8.0))
                        .right(px(10.0))
                        .h(px(22.0))
                        .px(px(7.0))
                        .rounded(px(6.0))
                        .bg(mirror_amber.opacity(0.14))
                        .border_1()
                        .border_color(mirror_amber.opacity(0.42))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .tooltip(hover_tooltip(lang.tip_presenter_mirrored(), None, ui))
                        .child(icon_eye(11.5, mirror_amber))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(mirror_amber)
                                .child(lang.presenter_mirrored_badge()),
                        ),
                )
            })
            // 3. Hover-revealed (or edit-pinned) overlay toolbar
            .when(show_controls, |el| el.child(toolbar))
            .into_any_element()
    }

    fn render_full(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let ui = self.ui_theme;
        let lang = self.lang;
        let hover_bg = ui.hover;
        let pressed_bg = ui.pressed;
        let vp = window.viewport_size();
        let vw = f32::from(vp.width).max(680.0);
        let vh = f32::from(vp.height).max(440.0);

        let info = build_presenter_step_info(&self.snapshot.board, &self.player);
        let elapsed = self.timer.elapsed_secs(self.now_secs()).floor() as u64;
        let timer_text = PresenterTimer::format_duration(elapsed);
        let timer_running = self.timer.is_running();
        let can_prev = self.player.can_prev();
        let stealth = self.stealth;
        let in_overview = self.player.overview;

        let step_badge = format!(
            "{:02} / {:02}",
            info.step_index + 1,
            info.total_steps.max(1)
        );
        let header_title = if info.is_ending_overview {
            lang.presenter_ending_overview_title().to_string()
        } else if !info.step_title.is_empty() {
            info.step_title.clone()
        } else {
            self.board_title.clone()
        };

        // Compute clean exact 16:9 (stacked) or 9:16 (side-by-side) preview box dimensions
        // matching the host playback window's live orientation.
        let stage_portrait = self.snapshot.stage_portrait;
        let body_h = (vh - 46.0 - 48.0 - 32.0).max(260.0);
        let left_col_w = ((vw - 48.0) * 0.45).clamp(270.0, 520.0);
        let (cur_size, next_size) =
            compute_presenter_preview_boxes(left_col_w, body_h, stage_portrait);

        let snap_ref = self.snapshot.clone();
        let current_player = self.player.clone();
        self.current_preview_view.update(cx, |preview, cx| {
            preview.sync(&snap_ref, &current_player, cur_size, ui, cx);
        });
        let current_preview = self
            .current_preview_view
            .clone()
            .cached(StyleRefinement::default().w(px(cur_size.w)).h(px(cur_size.h)))
            .into_any_element();

        let next_player = simulated_next_player(&self.snapshot.board, &current_player);
        let next_preview: AnyElement = if let Some(np) = next_player {
            self.next_preview_view.update(cx, |preview, cx| {
                preview.sync(&snap_ref, &np, next_size, ui, cx);
            });
            let preview = self
                .next_preview_view
                .clone()
                .cached(
                    StyleRefinement::default()
                        .w(px(next_size.w))
                        .h(px(next_size.h)),
                );
            div()
                .id("presenter-next-preview-btn")
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.step_nav(PresenterCommand::Next, cx);
                    }),
                )
                .child(preview)
                .into_any_element()
        } else {
            div()
                .w(px(next_size.w))
                .h(px(next_size.h))
                .rounded(px(9.0))
                .bg(ui.panel)
                .border_1()
                .border_color(ui.border)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(ui.text_3)
                .child(lang.presenter_end_of_deck())
                .into_any_element()
        };

        let next_subtitle = if info.is_ending_overview {
            String::new()
        } else if info.next_step_is_ending {
            lang.presenter_ending_overview_title().to_string()
        } else {
            info.next_step_title.clone().unwrap_or_default()
        };

        let is_editing = self.note_editor.is_some();
        let can_edit_notes = !info.is_ending_overview && info.total_steps > 0;
        let notes_body = if info.is_ending_overview {
            self.render_notes_paragraphs("", lang.presenter_ending_overview_title(), false)
        } else {
            self.render_notes_paragraphs(
                self.step_note(info.step_index),
                lang.presenter_live_empty_note_hint(),
                false,
            )
        };

        let mono_font = self.snapshot.template.fonts.mono;
        let can_dec_font = self.font_size > MIN_PRESENTER_FONT_SIZE;
        let can_inc_font = self.font_size < MAX_PRESENTER_FONT_SIZE;
        let edit_notes_btn = self.render_edit_notes_button(false, can_edit_notes, cx);
        let auto_scroll_controls = self.render_auto_scroll_controls(false, cx);

        let full_header = self
            .attach_titlebar_drag(
                div()
                    .h(px(46.0))
                    .w_full()
                    .pl(px(16.0))
                    .pr(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .bg(ui.panel)
                    .border_b_1()
                    .border_color(ui.separator),
                true,
                cx,
            )
            // Left: step counter + optional chapter pill + title
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(ui.accent_soft_bg())
                            .font_family(mono_font)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ui.accent)
                            .child(step_badge),
                    )
                    .when_some(info.chapter_title.clone(), |el, ch| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(ui.control_bg)
                                .border_1()
                                .border_color(ui.border)
                                .text_size(px(11.5))
                                .text_color(ui.text_2)
                                .child(ch),
                        )
                    })
                    .when(in_overview && !info.is_ending_overview, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(ui.pressed)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ui.accent)
                                .child(lang.presenter_overview_active()),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(header_title),
                    ),
            )
            // Right: timer + font size + stealth pill + Compact switch + close
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .flex_shrink_0()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Timer cluster
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .px(px(6.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .bg(ui.control_bg)
                            .border_1()
                            .border_color(ui.border)
                            .child(
                                div()
                                    .px(px(4.0))
                                    .font_family(mono_font)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if timer_running {
                                        ui.text
                                    } else {
                                        ui.text_3
                                    })
                                    .child(timer_text),
                            )
                            .child(
                                div()
                                    .id("presenter-timer-toggle")
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .tooltip(hover_tooltip(
                                        lang.tip_presenter_timer_toggle(timer_running),
                                        None,
                                        ui,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            let now = this.now_secs();
                                            this.timer.toggle(now);
                                            cx.notify();
                                        }),
                                    )
                                    .child(if timer_running {
                                        icon_pause(12.5, ui.text_2)
                                    } else {
                                        icon_play(12.5, ui.accent)
                                    }),
                            )
                            .child(
                                div()
                                    .id("presenter-timer-reset")
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .tooltip(hover_tooltip(
                                        lang.tip_presenter_timer_reset(),
                                        None,
                                        ui,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            let now = this.now_secs();
                                            this.timer.reset(now);
                                            this.last_displayed_sec = 0;
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_reset(12.5, ui.text_3)),
                            ),
                    )
                    // Font size A- / A+
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(28.0))
                            .px(px(2.0))
                            .rounded(px(7.0))
                            .bg(ui.control_bg)
                            .border_1()
                            .border_color(ui.border)
                            .child(
                                div()
                                    .id("presenter-full-font-dec")
                                    .px(px(6.0))
                                    .h(px(22.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .cursor(if can_dec_font {
                                        CursorStyle::PointingHand
                                    } else {
                                        CursorStyle::Arrow
                                    })
                                    .opacity(if can_dec_font { 1.0 } else { 0.32 })
                                    .when(can_dec_font, |b| b.hover(move |s| s.bg(hover_bg)))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text_2)
                                    .tooltip(hover_tooltip(
                                        lang.tip_presenter_font_dec(),
                                        Some("⌘-"),
                                        ui,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.adjust_font_size(-2, cx);
                                        }),
                                    )
                                    .child("A-"),
                            )
                            .child(
                                div()
                                    .id("presenter-full-font-inc")
                                    .px(px(6.0))
                                    .h(px(22.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .cursor(if can_inc_font {
                                        CursorStyle::PointingHand
                                    } else {
                                        CursorStyle::Arrow
                                    })
                                    .opacity(if can_inc_font { 1.0 } else { 0.32 })
                                    .when(can_inc_font, |b| b.hover(move |s| s.bg(hover_bg)))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text_2)
                                    .tooltip(hover_tooltip(
                                        lang.tip_presenter_font_inc(),
                                        Some("⌘+"),
                                        ui,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.adjust_font_size(2, cx);
                                        }),
                                    )
                                    .child("A+"),
                            ),
                    )
                    // Stealth toggle pill
                    .child({
                        let mirrored = self.display_mirrored;
                        let mirror_amber = gpui::hsla(36.0 / 360.0, 0.90, 0.46, 1.0);
                        div()
                            .id("presenter-full-stealth")
                            .h(px(28.0))
                            .px(px(9.0))
                            .rounded(px(7.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .cursor(CursorStyle::PointingHand)
                            .bg(if mirrored {
                                mirror_amber.opacity(0.14)
                            } else if stealth {
                                ui.accent_soft_bg()
                            } else {
                                ui.control_bg
                            })
                            .border_1()
                            .border_color(if mirrored {
                                mirror_amber.opacity(0.45)
                            } else if stealth {
                                ui.accent.opacity(0.36)
                            } else {
                                ui.border
                            })
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                if mirrored {
                                    lang.tip_presenter_mirrored()
                                } else {
                                    lang.tip_presenter_stealth(stealth)
                                },
                                None,
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_stealth(window, cx);
                                }),
                            )
                            .child(if mirrored {
                                icon_eye(13.5, mirror_amber)
                            } else if stealth {
                                icon_eye_off(13.5, ui.accent)
                            } else {
                                icon_eye(13.5, ui.text_2)
                            })
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if mirrored {
                                        mirror_amber
                                    } else if stealth {
                                        ui.accent
                                    } else {
                                        ui.text_2
                                    })
                                    .child(if mirrored {
                                        lang.presenter_mirrored_badge()
                                    } else if stealth {
                                        lang.presenter_stealth_on()
                                    } else {
                                        lang.presenter_stealth_off()
                                    }),
                            )
                    })
                    // Compact mode switch
                    .child(
                        div()
                            .id("presenter-switch-compact")
                            .h(px(28.0))
                            .px(px(9.0))
                            .rounded(px(7.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .cursor(CursorStyle::PointingHand)
                            .bg(ui.control_bg)
                            .border_1()
                            .border_color(ui.border)
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_compact(),
                                Some("T"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.toggle_mode(window, cx);
                                }),
                            )
                            .child(icon_layout_compact(13.5, ui.text_2))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text_2)
                                    .child(lang.presenter_mode_compact()),
                            ),
                    )
                    // Close button (no traffic lights)
                    .child(
                        div()
                            .id("presenter-full-close")
                            .w(px(28.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .bg(ui.control_bg)
                            .border_1()
                            .border_color(ui.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .tooltip(hover_tooltip(
                                lang.tip_presenter_close(),
                                Some("P"),
                                ui,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.close_self(window, cx);
                                }),
                            )
                            .child(icon_close(12.0, ui.text_2)),
                    ),
            );

        div()
            .id("presenter-full-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(ui.window_bg)
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                if this.notes_hovered {
                    this.notes_hovered = false;
                    this.auto_scroll_last_tick = None;
                    if this.auto_scroll {
                        cx.notify();
                    }
                }
            }))
            // 1. Top Console Header Bar (46px, draggable)
            .child(full_header)
            // 2. Main Split Content: Left (Current + Up Next Previews) | Right (Speaker Notes)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(16.0))
                    .p(px(16.0))
                    // Left column: Current + Next live canvas previews
                    // (stacked vertically in 16:9 landscape; placed side-by-side in 9:16 portrait)
                    .child(
                        div()
                            .w(px(left_col_w))
                            .flex_shrink_0()
                            .h_full()
                            .flex()
                            .when(!stage_portrait, |el| el.flex_col().gap(px(14.0)))
                            .when(stage_portrait, |el| {
                                el.flex_row().items_start().gap(px(12.0))
                            })
                            // Current preview block
                            .child(
                                div()
                                    .when(stage_portrait, |el| el.w(px(cur_size.w)))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ui.text_2)
                                                    .child(lang.presenter_current_label()),
                                            ),
                                    )
                                    .child(current_preview),
                            )
                            // Up-next preview block
                            .child(
                                div()
                                    .when(stage_portrait, |el| el.w(px(next_size.w)))
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(ui.text_3)
                                                    .child(lang.presenter_next_label()),
                                            )
                                            .when(!next_subtitle.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .min_w_0()
                                                        .flex_1()
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .text_size(px(11.5))
                                                        .text_color(ui.text_3)
                                                        .child(next_subtitle),
                                                )
                                            }),
                                    )
                                    .child(next_preview),
                            ),
                    )
                    // Right column: Large scrollable Speaker Notes pane
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .rounded(px(11.0))
                            .bg(ui.panel)
                            .border_1()
                            .border_color(if is_editing {
                                ui.accent.opacity(0.65)
                            } else {
                                ui.border
                            })
                            .overflow_hidden()
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px(px(16.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .border_b_1()
                                    .border_color(ui.separator)
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text_2)
                                            .child(lang.presenter_notes_heading()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(edit_notes_btn)
                                            .child(
                                                div()
                                                    .w(px(1.0))
                                                    .h(px(12.0))
                                                    .bg(ui.separator),
                                            )
                                            .child(auto_scroll_controls)
                                            .child(
                                                div()
                                                    .w(px(1.0))
                                                    .h(px(12.0))
                                                    .bg(ui.separator),
                                            )
                                            .child(
                                                div()
                                                    .font_family(mono_font)
                                                    .text_size(px(11.0))
                                                    .text_color(ui.text_3)
                                                    .child(format!("{}pt", self.font_size)),
                                            ),
                                    ),
                            )
                            .child(if let Some(editor) = &self.note_editor {
                                div()
                                    .id("presenter-full-notes-scroll")
                                    .track_scroll(&self.full_notes_scroll)
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scroll()
                                    .px(px(20.0))
                                    .py(px(16.0))
                                    .cursor(CursorStyle::IBeam)
                                    .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                                        cx.stop_propagation();
                                        if !this.notes_hovered {
                                            this.notes_hovered = true;
                                            this.auto_scroll_last_tick = None;
                                        }
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.focus_note_editor(window, cx);
                                        }),
                                    )
                                    .child(editor.field.clone())
                                    .into_any_element()
                            } else {
                                div()
                                    .id("presenter-full-notes-scroll")
                                    .track_scroll(&self.full_notes_scroll)
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_y_scroll()
                                    .px(px(20.0))
                                    .py(px(16.0))
                                    .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                                        cx.stop_propagation();
                                        if !this.notes_hovered {
                                            this.notes_hovered = true;
                                            this.auto_scroll_last_tick = None;
                                        }
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                            if event.click_count >= 2 && can_edit_notes {
                                                cx.stop_propagation();
                                                this.enter_note_editing(window, cx);
                                            }
                                        }),
                                    )
                                    .child(notes_body)
                                    .into_any_element()
                            }),
                    ),
            )
            // 3. Bottom Navigation Controls Bar (48px)
            .child(
                div()
                    .h(px(48.0))
                    .w_full()
                    .px(px(16.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .bg(ui.panel)
                    .border_t_1()
                    .border_color(ui.separator)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child("← / →  ·  Space  ·  E  ·  S  ·  F  ·  P"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("presenter-full-prev")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(ui.control_bg)
                                    .border_1()
                                    .border_color(ui.border)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor(if can_prev {
                                        CursorStyle::PointingHand
                                    } else {
                                        CursorStyle::Arrow
                                    })
                                    .opacity(if can_prev { 1.0 } else { 0.35 })
                                    .when(can_prev, |el| el.hover(move |s| s.bg(hover_bg)))
                                    .tooltip(hover_tooltip(lang.tip_hud_prev(), Some("←"), ui))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            if can_prev {
                                                this.step_nav(PresenterCommand::Prev, cx);
                                            }
                                        }),
                                    )
                                    .child(icon_chevron_left(14.0, ui.text)),
                            )
                            .child(
                                div()
                                    .id("presenter-full-overview")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(if in_overview { pressed_bg } else { ui.control_bg })
                                    .border_1()
                                    .border_color(if in_overview {
                                        ui.accent.opacity(0.55)
                                    } else {
                                        ui.border
                                    })
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .tooltip(hover_tooltip(
                                        lang.tip_hud_overview(),
                                        Some("F"),
                                        ui,
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.send_command(PresenterCommand::ToggleOverview, cx);
                                        }),
                                    )
                                    .child(icon_overview(
                                        14.0,
                                        if in_overview { ui.accent } else { ui.text },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if in_overview {
                                                ui.accent
                                            } else {
                                                ui.text
                                            })
                                            .child(lang.presenter_overview_active()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("presenter-full-next")
                                    .h(px(32.0))
                                    .px(px(14.0))
                                    .rounded(px(8.0))
                                    .bg(ui.accent)
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .tooltip(hover_tooltip(lang.tip_hud_next(), Some("→"), ui))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.step_nav(PresenterCommand::Next, cx);
                                        }),
                                    )
                                    .child(icon_chevron_right(14.0, gpui::white())),
                            ),
                    )
                    // Right spacer balancing left legend so controls stay optically centered
                    .child(div().w(px(120.0))),
            )
            .into_any_element()
    }
}

impl Focusable for PresenterView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PresenterView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_note_editor_layout(window, cx);
        self.tick_auto_scroll(window);
        let body = match self.mode {
            PresenterLayoutMode::Compact => self.render_compact(cx),
            PresenterLayoutMode::Full => self.render_full(window, cx),
        };

        div()
            .id("presenter-root")
            .key_context("Presenter")
            .size_full()
            .relative()
            .track_focus(&self.focus_handle)
            .on_hover(|hovered, _, _| {
                if *hovered {
                    platform::set_cursor_always_hidden(false);
                }
            })
            .on_mouse_move(|_, _, _| {
                platform::set_cursor_always_hidden(false);
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    if this.note_editor.is_none() {
                        window.focus(&this.focus_handle, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &TogglePresenterView, window, cx| {
                this.close_self(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSpeakerNotes, window, cx| {
                this.toggle_note_editing(window, cx);
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(body)
            .child({
                let weak = cx.entity().downgrade();
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let weak = weak.clone();
                        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = weak.update(cx, |this, cx| {
                                    this.clear_hover_state(cx);
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_0()
            })
    }
}

/// Open an independent Presenter window linked bidirectionally to `host_window`:
/// - On 2+ displays: opens in [`PresenterLayoutMode::Full`] on a secondary display (never covering
///   the host playback display);
/// - On 1 display: opens in [`PresenterLayoutMode::Compact`] anchored top-center near the camera,
///   floating & hidden from screen capture (`NSWindowSharingNone`).
#[allow(clippy::too_many_arguments)]
pub fn open_presenter_window(
    host_window: WindowHandle<CanvasView>,
    host_display_id: Option<gpui::DisplayId>,
    host_is_fullscreen: bool,
    snapshot: Arc<PresenterBoardSnapshot>,
    player: PlayerState,
    board_title: String,
    start_editing_notes: bool,
    cx: &mut gpui::App,
) -> Task<gpui::Result<WindowHandle<PresenterView>>> {
    let displays = cx.displays();
    let host_idx = host_display_id
        .and_then(|hid| displays.iter().position(|d| d.id() == hid))
        .unwrap_or(0);
    let display_rects: Vec<DisplayRect> = displays
        .iter()
        .map(|d| {
            let b = d.visible_bounds();
            DisplayRect {
                x: f32::from(b.origin.x),
                y: f32::from(b.origin.y),
                w: f32::from(b.size.width),
                h: f32::from(b.size.height),
            }
        })
        .collect();
    let placement = choose_initial_presenter_placement(&display_rects, host_idx);
    let target_display_id = displays.get(placement.display_idx).map(|d| d.id());

    let (stealth, font_size, compact_size, scroll_speed) = global_settings(cx)
        .map(|s| {
            let pb = s.read(cx).settings().playback;
            (
                pb.presenter_stealth,
                pb.clamped_presenter_font_size(),
                pb.clamped_compact_presenter_size(),
                pb.clamped_presenter_scroll_speed(),
            )
        })
        .unwrap_or((
            true,
            crate::model::DEFAULT_PRESENTER_FONT_SIZE,
            (COMPACT_PRESENTER_WIDTH, COMPACT_PRESENTER_HEIGHT),
            crate::model::DEFAULT_PRESENTER_SCROLL_SPEED,
        ));
    let placement_bounds = if placement.mode.is_compact() {
        display_rects
            .get(placement.display_idx)
            .copied()
            .map(|disp| placement_for_compact_size(disp, compact_size.0, compact_size.1))
            .unwrap_or(placement.bounds)
    } else {
        placement.bounds
    };

    let lang = current_lang(cx);
    let win_title = lang.presenter_window_title().to_string();
    let bounds: Bounds<Pixels> = Bounds::new(
        point(px(placement_bounds.x), px(placement_bounds.y)),
        size(px(placement_bounds.w), px(placement_bounds.h)),
    );
    let mode = placement.mode;

    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: target_display_id,
            // Use an NSPanel (`NonactivatingPanel`) kept hidden until native stealth,
            // tabbing-disallowed, and fullscreen-auxiliary attributes are configured so opening
            // Presenter over a native macOS Fullscreen Space floats right on top without jumping
            // Spaces or promoting Presenter into a fullscreen tab/window.
            kind: WindowKind::PopUp,
            show: !platform::presenter_window_defers_show(),
            app_owns_titlebar_drag: true,
            titlebar: Some(TitlebarOptions {
                title: Some(win_title.clone().into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(
                px(MIN_COMPACT_PRESENTER_WIDTH as f32),
                px(MIN_COMPACT_PRESENTER_HEIGHT as f32),
            )),
            // Keep keyboard focus on the main playback window when opening normally so playback flow never
            // hitches; activate immediately when opened specifically for live note editing (`⌥⌘N`).
            focus: start_editing_notes,
            inactive_frame_interval: None,
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title(&win_title);
            let view = cx.new(|cx| {
                PresenterView::new(
                    host_window,
                    host_display_id,
                    host_is_fullscreen,
                    snapshot,
                    player,
                    board_title,
                    mode,
                    stealth,
                    font_size,
                    scroll_speed,
                    window,
                    cx,
                )
            });
            // Always seed GPUI's internal focus inside the Presenter window so shortcuts like `P`,
            // arrows, and `Esc` work immediately if the user clicks into Presenter, without stealing
            // OS key focus from the main playback window unless live note editing was requested.
            window.focus(&view.focus_handle(cx), cx);
            if start_editing_notes {
                let entered = view.update(cx, |this, cx| this.enter_note_editing(window, cx));
                if !entered {
                    window.activate_window();
                }
            } else if platform::presenter_window_defers_show() {
                view.read(cx).order_front_without_activating(window);
            }
            window
                .observe_window_appearance(|_, cx| {
                    refresh_ui_theme(cx);
                })
                .detach();
            let view_for_close = view.clone();
            window.on_window_should_close(cx, move |win, cx| {
                let _ = view_for_close.update(cx, |this, cx| {
                    this.mark_closed();
                    this.flush_note_editor(cx);
                    this.note_editor = None;
                    this.save_compact_size_if_needed(win, cx);
                });
                cx.defer(move |cx| {
                    let _ = host_window.update(cx, |canvas, _, cx| {
                        canvas.on_presenter_window_closed(cx);
                    });
                });
                true
            });
            view
        },
    )
}
