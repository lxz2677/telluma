//! Infinite canvas viewport supporting both edit mode and playback mode, with GPU-tiled
//! dot-grid background, unified Retina card surfaces, Bezier edges, smooth camera flight,
//! and playback HUD.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, Context, Corners, CursorStyle, FocusHandle, Focusable, Hsla, KeyBinding,
    KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    PinchEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta, ScrollEvent, Task, Window,
    WindowControlArea, actions, canvas, div, fill, point, prelude::*, px, size,
};
use image::{Frame, RgbaImage};

use crate::engine::{
    BoardStore, Camera, CameraTransition, CodeSpan, EdgeGeometry, EdgePlayVisual, EscapeOutcome,
    PlayerState, Point2, Rect, Size2, compute_edges, highlight_code_lines,
};
use crate::model::{Board, NodeContent, NodeId};
use crate::theme::{Template, UiTheme};

use super::card_cache::{CardTextureCache, HIGH_ZOOM_THRESHOLD, RasterTier};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::icons::icon_play;
use super::node::{PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer};
use super::play_anim::PlayAnimState;
use super::play_hud::{HudCallbacks, render_play_hud};

/// Number of dots per side in the pre-baked Retina GPU tile (`12 × 12 = 144` dots per sprite).
const TILE_DOT_COUNT: u32 = 12;
/// Texture pixels per dot cell (`12 × 64 = 768 × 768` texture for sharp Retina rendering).
const TILE_CELL_PX: u32 = 64;
/// Above this screen-space dot spacing, draw crisp vector quads instead of upscaling the tile.
const VECTOR_DOT_SPACING_THRESHOLD: f32 = 36.0;
/// Bottom trigger zone height (px) that reveals the playback HUD when the pointer enters.
const HUD_TRIGGER_BOTTOM_PX: f32 = 90.0;

actions!(
    canvas,
    [
        ZoomIn,
        ZoomOut,
        FitToWindow,
        PlayFromStart,
        ToggleFullscreen,
        PlayNext,
        PlayPrev,
        PlayHome,
        PlayEnd,
        PlayEscape,
    ]
);

/// Register all canvas edit and playback keybindings on the GPUI application.
pub fn register_canvas_keybindings(cx: &mut App) {
    cx.bind_keys([
        // Shared
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, Some("Canvas")),
        // Edit mode
        KeyBinding::new("cmd-=", ZoomIn, Some("Edit")),
        KeyBinding::new("cmd-+", ZoomIn, Some("Edit")),
        KeyBinding::new("cmd--", ZoomOut, Some("Edit")),
        KeyBinding::new("shift-1", FitToWindow, Some("Edit")),
        KeyBinding::new("cmd-enter", PlayFromStart, Some("Edit")),
        // Playback mode
        KeyBinding::new("right", PlayNext, Some("Play")),
        KeyBinding::new("down", PlayNext, Some("Play")),
        KeyBinding::new("space", PlayNext, Some("Play")),
        KeyBinding::new("pagedown", PlayNext, Some("Play")),
        KeyBinding::new("enter", PlayNext, Some("Play")),
        KeyBinding::new("left", PlayPrev, Some("Play")),
        KeyBinding::new("up", PlayPrev, Some("Play")),
        KeyBinding::new("pageup", PlayPrev, Some("Play")),
        KeyBinding::new("backspace", PlayPrev, Some("Play")),
        KeyBinding::new("home", PlayHome, Some("Play")),
        KeyBinding::new("end", PlayEnd, Some("Play")),
        KeyBinding::new("escape", PlayEscape, Some("Play")),
    ]);
}

/// Active playback runtime state (present only while in playback mode).
struct PlayRuntime {
    player: PlayerState,
    anim: PlayAnimState,
    saved_edit_camera: Camera,
    hud_hovered: bool,
    pointer_near_bottom: bool,
    hud_initial_locked: bool,
    _hud_timer: Option<Task<()>>,
    f_down: bool,
    f_hold_triggered: bool,
    f_hold_task: Option<Task<()>>,
    hovering_clickable_node: bool,
}

/// Interactive infinite-canvas view supporting both edit and playback modes.
pub struct CanvasView {
    focus_handle: FocusHandle,
    store: BoardStore,
    template: Template,
    ui_theme: UiTheme,
    camera: CameraTransition,
    epoch: Instant,
    pan_drag_last: Option<Point<Pixels>>,
    camera_initialized: bool,
    last_viewport: Size2,
    dot_tile: Arc<RenderImage>,
    /// Revision tag for derived caches (`highlight_cache`, `node_rects_cache`, `edge_cache`, `card_cache`).
    caches_rev: u64,
    highlight_cache: HashMap<NodeId, Vec<Vec<CodeSpan>>>,
    node_rects_cache: HashMap<NodeId, Rect>,
    edge_cache: Vec<EdgeGeometry>,
    /// Unified single-source Retina texture cache for all cards and labels.
    card_cache: CardTextureCache,
    /// Present when playback mode is active.
    play: Option<PlayRuntime>,
}

impl CanvasView {
    pub fn new(board: Board, cx: &mut Context<Self>) -> Self {
        let template = Template::for_id(board.template);
        let dot_tile = build_dot_grid_tile(template.dot_color);
        let store = BoardStore::new(board);
        let highlight_cache = build_highlight_cache(store.board());
        let mut card_cache = CardTextureCache::new();
        let node_rects_cache = card_cache.node_rects(store.board(), &template, &highlight_cache);
        let edge_cache = compute_edges(store.board(), &node_rects_cache);
        let caches_rev = store.revision();

        Self {
            focus_handle: cx.focus_handle(),
            store,
            template,
            ui_theme: UiTheme::default(),
            camera: CameraTransition::new(Camera::default()),
            epoch: Instant::now(),
            pan_drag_last: None,
            camera_initialized: false,
            last_viewport: Size2::new(0.0, 0.0),
            dot_tile,
            caches_rev,
            highlight_cache,
            node_rects_cache,
            edge_cache,
            card_cache,
            play: None,
        }
    }

    fn now_secs(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    fn current_camera(&self) -> Camera {
        self.camera.sample(self.now_secs())
    }

    fn viewport_size2(window: &Window) -> Size2 {
        let vp = window.viewport_size();
        Size2::new(f32::from(vp.width), f32::from(vp.height))
    }

    fn ensure_caches(&mut self, window: &mut Window) {
        let rev = self.store.revision();
        if self.caches_rev != rev {
            self.card_cache.clear(window);
            self.highlight_cache = build_highlight_cache(self.store.board());
            self.node_rects_cache =
                self.card_cache
                    .node_rects(self.store.board(), &self.template, &self.highlight_cache);
            self.edge_cache = compute_edges(self.store.board(), &self.node_rects_cache);
            self.caches_rev = rev;
        }
    }

    fn board_bounds(&self) -> Option<Rect> {
        let board = self.store.board();
        let free_rects = board
            .frees
            .iter()
            .map(|f| Rect::new(f.x, f.y, f.w, f.h.max(1.0)));
        Rect::union_all(self.node_rects_cache.values().copied().chain(free_rects))
    }

    fn compute_fit_camera(&self, viewport: Size2) -> Camera {
        match self.board_bounds() {
            Some(bounds) => Camera::fit_edit_bounds(viewport, bounds, 80.0),
            None => Camera::centered_origin(viewport),
        }
    }

    // =========================================================================
    // Playback lifecycle & controls
    // =========================================================================

    fn enter_play_mode(&mut self, start_step: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        let Some(player) = PlayerState::start(self.store.board(), start_step) else {
            return;
        };

        let now = self.now_secs();
        let saved_edit_camera = self.camera.sample(now);
        let viewport = Self::viewport_size2(window);
        let target = player.target_camera(self.store.board(), &self.node_rects_cache, viewport);
        let anim = PlayAnimState::new(self.store.board(), &self.node_rects_cache, &player, now);

        // Hide native macOS titlebar and traffic lights cleanly via GPUI.
        window.set_native_titlebar_visibility(false);
        self.pan_drag_last = None;

        // Auto-hide HUD after 2.5s unless pointer is hovering the HUD or in the bottom 90px zone.
        let initial_secs = self.template.motion.hud_initial_show_secs;
        let hud_timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f64(initial_secs))
                .await;
            let _ = this.update(cx, |view, cx| {
                let now = view.now_secs();
                let motion = view.template.motion;
                if let Some(play) = &mut view.play {
                    play.hud_initial_locked = false;
                    let should_show = play.hud_hovered || play.pointer_near_bottom;
                    play.anim.set_hud_visible(should_show, now, &motion);
                    cx.notify();
                }
            });
        });

        self.play = Some(PlayRuntime {
            player,
            anim,
            saved_edit_camera,
            hud_hovered: false,
            pointer_near_bottom: false,
            hud_initial_locked: true,
            _hud_timer: Some(hud_timer),
            f_down: false,
            f_hold_triggered: false,
            f_hold_task: None,
            hovering_clickable_node: false,
        });

        let duration = saved_edit_camera.recommended_play_duration(
            target,
            viewport,
            self.template.motion.camera_play_secs,
        );
        self.camera.animate_to_viewport(
            target,
            viewport,
            now,
            duration,
            self.template.motion.camera_easing,
        );
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn exit_play_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(play) = self.play.take() else {
            return;
        };
        window.set_native_titlebar_visibility(true);

        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        self.camera.animate_to_viewport(
            play.saved_edit_camera,
            viewport,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
    }

    /// Reconcile animation timelines and fly the camera after mutating `PlayerState`.
    fn sync_playback(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        let motion = self.template.motion;
        let board = self.store.board();

        let Some(play) = &mut self.play else {
            return;
        };
        play.anim
            .sync(board, &self.node_rects_cache, &play.player, now, &motion);
        let target = play
            .player
            .target_camera(board, &self.node_rects_cache, viewport);
        let current = self.camera.sample(now);
        let duration =
            current.recommended_play_duration(target, viewport, motion.camera_play_secs);
        self.camera
            .animate_to_viewport(target, viewport, now, duration, motion.camera_easing);
        cx.notify();
    }

    fn refresh_hud_visibility(&mut self, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let motion = self.template.motion;
        if let Some(play) = &mut self.play {
            let should_show =
                play.hud_initial_locked || play.hud_hovered || play.pointer_near_bottom;
            if play.anim.hud_visible() != should_show {
                play.anim.set_hud_visible(should_show, now, &motion);
                cx.notify();
            }
        }
    }

    fn hit_test_play_node(&self, screen_pos: Point<Pixels>) -> Option<NodeId> {
        let play = self.play.as_ref()?;
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        let board = self.store.board();

        // Check front-most node first (reverse z-order).
        for node in board.nodes.iter().rev() {
            let clickable =
                play.player.preview_all || play.player.is_node_revealed(board, node.id);
            if clickable
                && let Some(&rect) = self.node_rects_cache.get(&node.id)
                && rect.contains(world)
            {
                return Some(node.id);
            }
        }
        None
    }

    // =========================================================================
    // Actions & keyboard events
    // =========================================================================

    fn zoom_by_step(&mut self, factor: f32, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let vp = Self::viewport_size2(window);
        let center = Point2::new(vp.w * 0.5, vp.h * 0.5);
        let target = self.camera.sample(now).zoom_around(center, factor);
        self.camera.animate_to_viewport(
            target,
            vp,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
    }

    fn on_zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by_step(1.25, window, cx);
    }

    fn on_zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_by_step(0.8, window, cx);
    }

    fn on_fit_to_window(&mut self, _: &FitToWindow, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now_secs();
        let vp = Self::viewport_size2(window);
        let target = self.compute_fit_camera(vp);
        self.camera.animate_to_viewport(
            target,
            vp,
            now,
            self.template.motion.camera_edit_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
    }

    fn on_play_from_start(
        &mut self,
        _: &PlayFromStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.enter_play_mode(0, window, cx);
    }

    fn on_toggle_fullscreen(
        &mut self,
        _: &ToggleFullscreen,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        window.toggle_fullscreen();
    }

    fn on_play_next(&mut self, _: &PlayNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.next(self.store.board());
            self.sync_playback(window, cx);
        }
    }

    fn on_play_prev(&mut self, _: &PlayPrev, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.prev(self.store.board());
            self.sync_playback(window, cx);
        }
    }

    fn on_play_home(&mut self, _: &PlayHome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_home();
            self.sync_playback(window, cx);
        }
    }

    fn on_play_end(&mut self, _: &PlayEnd, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_end(self.store.board());
            self.sync_playback(window, cx);
        }
    }

    fn on_play_escape(&mut self, _: &PlayEscape, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = self.play.as_mut().map(|p| p.player.escape());
        match outcome {
            Some(EscapeOutcome::Handled) => self.sync_playback(window, cx),
            Some(EscapeOutcome::ExitPlayMode) => self.exit_play_mode(window, cx),
            None => {}
        }
    }

    /// Handle `F` key down for short-press overview vs hold >= 450ms preview-all.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_none() {
            return;
        }
        let m = &event.keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return;
        }
        if event.keystroke.key.eq_ignore_ascii_case("f") {
            // Consume both initial press and macOS key-repeat events so AppKit's
            // NSTextInputContext / IME does not run 30x/sec while holding `F`.
            cx.stop_propagation();
            if event.is_held {
                return;
            }
            let hold_secs = self.template.motion.f_hold_threshold_secs;
            let viewport = Self::viewport_size2(window);
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(hold_secs))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    let now = view.now_secs();
                    let motion = view.template.motion;
                    let board = view.store.board();
                    if let Some(play) = &mut view.play
                        && play.f_down
                    {
                        play.f_hold_triggered = true;
                        play.player.begin_preview_all();
                        play.anim
                            .sync(board, &view.node_rects_cache, &play.player, now, &motion);
                        let target =
                            play.player
                                .target_camera(board, &view.node_rects_cache, viewport);
                        let current = view.camera.sample(now);
                        let duration = current.recommended_play_duration(
                            target,
                            viewport,
                            motion.camera_play_secs,
                        );
                        view.camera.animate_to_viewport(
                            target,
                            viewport,
                            now,
                            duration,
                            motion.camera_easing,
                        );
                        cx.notify();
                    }
                });
            });

            if let Some(play) = &mut self.play {
                play.f_down = true;
                play.f_hold_triggered = false;
                play.f_hold_task = Some(task);
            }
        }
    }

    fn on_key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_none() || !event.keystroke.key.eq_ignore_ascii_case("f") {
            return;
        }
        cx.stop_propagation();
        let should_sync = if let Some(play) = &mut self.play {
            if !play.f_down {
                false
            } else {
                play.f_down = false;
                play.f_hold_task = None;
                if play.f_hold_triggered {
                    play.f_hold_triggered = false;
                    play.player.end_preview_all();
                } else {
                    play.player.toggle_overview();
                }
                true
            }
        } else {
            false
        };
        if should_sync {
            self.sync_playback(window, cx);
        }
    }

    // =========================================================================
    // Pointer events (edit pan/zoom vs playback peek/jump/HUD trigger)
    // =========================================================================

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        let current = self.current_camera();

        let next = if event.modifiers.platform || event.modifiers.control {
            let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
            let factor = match event.delta {
                ScrollDelta::Pixels(delta) => (f32::from(delta.y) * 0.008).exp(),
                ScrollDelta::Lines(delta) => (delta.y * 0.12).exp(),
            };
            current.zoom_around(anchor, factor)
        } else {
            let delta = event.delta.pixel_delta(px(24.0));
            current.pan(f32::from(delta.x), f32::from(delta.y))
        };

        self.camera.snap_to(next);
        cx.notify();
    }

    fn on_pinch(&mut self, event: &PinchEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        let anchor = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let factor = event.delta.exp();
        let next = self.current_camera().zoom_around(anchor, factor);
        self.camera.snap_to(next);
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle, cx);

        if self.play.is_some() {
            let hit = self.hit_test_play_node(event.position);
            let changed = if let Some(play) = &mut self.play {
                match hit {
                    Some(node_id) => play.player.click_node(self.store.board(), node_id),
                    None => play.player.click_empty(),
                }
            } else {
                false
            };
            if changed {
                self.sync_playback(window, cx);
            }
            return;
        }

        self.pan_drag_last = Some(event.position);
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            let vh = f32::from(window.viewport_size().height);
            let near_bottom = f32::from(event.position.y) >= (vh - HUD_TRIGGER_BOTTOM_PX);
            let hovering_node = self.hit_test_play_node(event.position).is_some();

            let mut needs_notify = false;
            if let Some(play) = &mut self.play {
                if play.pointer_near_bottom != near_bottom {
                    play.pointer_near_bottom = near_bottom;
                    needs_notify = true;
                }
                if play.hovering_clickable_node != hovering_node {
                    play.hovering_clickable_node = hovering_node;
                    needs_notify = true;
                }
            }
            self.refresh_hud_visibility(cx);
            if needs_notify {
                cx.notify();
            }
            return;
        }

        let Some(last) = self.pan_drag_last else {
            return;
        };
        if !event.dragging() {
            self.pan_drag_last = None;
            cx.notify();
            return;
        }
        let dx = f32::from(event.position.x - last.x);
        let dy = f32::from(event.position.y - last.y);
        self.pan_drag_last = Some(event.position);

        let next = self.current_camera().pan(dx, dy);
        self.camera.snap_to(next);
        cx.notify();
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pan_drag_last.take().is_some() {
            cx.notify();
        }
    }
}

impl Focusable for CanvasView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CanvasView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_caches(window);

        let viewport = Self::viewport_size2(window);
        if !self.camera_initialized {
            self.camera_initialized = true;
            self.last_viewport = viewport;
            let initial = self.compute_fit_camera(viewport);
            self.camera.snap_to(initial);
        } else if (self.last_viewport.w - viewport.w).abs() > 0.5
            || (self.last_viewport.h - viewport.h).abs() > 0.5
        {
            // Recompute playback framing cleanly when the window resizes (`docs/play-mode.md`).
            self.last_viewport = viewport;
            if let Some(play) = &self.play {
                let target = play.player.target_camera(
                    self.store.board(),
                    &self.node_rects_cache,
                    viewport,
                );
                self.camera.snap_to(target);
            }
        }

        let now = self.now_secs();
        let cam = self.camera.sample(now);
        let motion = self.template.motion;
        let is_playing = self.play.is_some();

        let anim_running = self.camera.is_animating(now)
            || self
                .play
                .as_ref()
                .is_some_and(|p| p.anim.is_animating(now, &motion));
        if anim_running {
            window.request_animation_frame();
        }

        // Stay on standard 2x Retina during camera scale flights; lazily upgrade to 4x when
        // zoomed in close (> 145%) once settled (exact same layout plan -> 0px shift).
        let tier = if !self.camera.is_scale_animating(now) && cam.s > HIGH_ZOOM_THRESHOLD {
            RasterTier::HighZoom
        } else {
            RasterTier::Standard
        };

        let bg = self.template.canvas_bg;
        let dot_color = self.template.dot_color;
        let dot_tile = self.dot_tile.clone();
        let grid_opacity = cam.dot_grid().opacity;
        let zoom_percent = (cam.s * 100.0).round() as i32;
        let is_dragging = self.pan_drag_last.is_some();

        let board = self.store.board();

        // Visible screen bounds with generous margin for viewport culling.
        let cull_margin = 180.0;
        let is_rect_visible = |world_rect: Rect| -> bool {
            let sr = cam.world_rect_to_screen(world_rect);
            sr.right() >= -cull_margin
                && sr.x <= viewport.w + cull_margin
                && sr.bottom() >= -cull_margin
                && sr.y <= viewport.h + cull_margin
        };

        // 1. Background & foreground free elements (pure GPU canvas layers).
        let visible_frees: Vec<_> = board
            .frees
            .iter()
            .filter(|f| is_rect_visible(Rect::new(f.x, f.y, f.w, f.h)))
            .map(|f| {
                let op = self
                    .play
                    .as_ref()
                    .map_or(1.0, |p| p.anim.free_opacity(f.id, now, &motion));
                (f, op)
            })
            .collect();
        let frames_layer = render_frames_layer(
            &visible_frees,
            cam,
            tier,
            &self.template,
            &mut self.card_cache,
        );
        let fg_frees_layer = render_fg_frees_layer(
            &visible_frees,
            cam,
            tier,
            &self.template,
            &mut self.card_cache,
        );

        // 2. Visible board cards (unified single-source Retina textures in one GPU canvas).
        let mut paintable_cards = Vec::with_capacity(board.nodes.len());
        for node in &board.nodes {
            let world_rect = self
                .node_rects_cache
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(1.0)));
            if !is_rect_visible(world_rect) {
                continue;
            }

            let (opacity, offset_y, play_visual, highlight_strength, item_states) =
                if let Some(play) = &self.play {
                    let visual = play.player.node_visual(board, node.id);
                    let (op, oy) = play.anim.node_transform(node.id, visual, now, &motion);
                    if op <= 0.005 {
                        continue;
                    }
                    let ghost_active = play.anim.ghost_factor(now, &motion) > 0.005;
                    let effective_visual =
                        if visual == crate::engine::NodePlayVisual::Hidden && ghost_active {
                            crate::engine::NodePlayVisual::Ghost
                        } else {
                            visual
                        };
                    let hl = play.anim.node_highlight_strength(node.id, now, &motion);
                    let item_count = node.item_count();
                    let states = if item_count > 0 {
                        let s = play.anim.node_item_states(
                            node.id,
                            item_count,
                            effective_visual,
                            now,
                            &motion,
                        );
                        // Only split into base + per-item layers when at least one item is hidden or moving.
                        let needs_split = s
                            .iter()
                            .any(|&(iop, ioy)| iop < 0.995 || ioy.abs() > 0.05);
                        needs_split.then_some(s)
                    } else {
                        None
                    };
                    (op, oy, Some(effective_visual), hl, states)
                } else {
                    (1.0, 0.0, None, 0.0, None)
                };

            let need_item_layers = item_states.is_some();
            let Some(baked) = self
                .card_cache
                .get_or_bake_card(
                    node,
                    tier,
                    need_item_layers,
                    &self.template,
                    &self.highlight_cache,
                )
                .cloned()
            else {
                continue;
            };

            let item_layers = item_states.and_then(|states| {
                let base = baked.base.clone()?;
                let paired = baked
                    .items
                    .iter()
                    .zip(states.into_iter())
                    .map(|(item, (iop, ioy))| (item.clone(), iop, ioy))
                    .collect();
                Some((base, paired))
            });

            paintable_cards.push(PaintableCard {
                world_x: node.x,
                world_y: node.y + offset_y,
                opacity,
                play_visual,
                highlight_strength,
                baked,
                item_layers,
            });
        }
        let cards_layer = render_cards_layer(paintable_cards, cam, &self.template);

        // 3. Edges, notched arrowheads, and label pills in one GPU canvas.
        let edge_specs: Vec<EdgeRenderSpec<'_>> = self
            .edge_cache
            .iter()
            .filter_map(|geo| {
                let edge = board.edge(geo.edge_id)?;
                if let Some(play) = &self.play {
                    let visual = play.player.edge_visual(board, edge);
                    let (draw, arrow, label) =
                        play.anim.edge_progress(edge.id, visual, now, &motion);
                    if draw <= 0.005 && arrow <= 0.005 && label <= 0.005 {
                        return None;
                    }
                    let ghost = play.anim.ghost_factor(now, &motion);
                    let color = match visual {
                        EdgePlayVisual::Highlighted => self.template.highlight,
                        EdgePlayVisual::PendingGhost => self.template.edge_pending.opacity(ghost),
                        EdgePlayVisual::Hidden if ghost > 0.005 => {
                            self.template.edge_pending.opacity(ghost)
                        }
                        EdgePlayVisual::Revealed | EdgePlayVisual::Hidden => {
                            self.template.highlight.opacity(0.42)
                        }
                    };
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: &edge.label,
                        color,
                        stroke_width: EDGE_STROKE_WIDTH,
                        draw_progress: draw,
                        arrow_opacity: arrow,
                        label_opacity: label,
                    })
                } else {
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: &edge.label,
                        color: self.template.edge,
                        stroke_width: EDGE_STROKE_WIDTH,
                        draw_progress: 1.0,
                        arrow_opacity: 1.0,
                        label_opacity: 1.0,
                    })
                }
            })
            .collect();
        let edges_layer = render_edges_layer(
            &edge_specs,
            cam,
            tier,
            &self.template,
            &mut self.card_cache,
        );

        let cursor = if is_playing {
            if self
                .play
                .as_ref()
                .is_some_and(|p| p.hovering_clickable_node)
            {
                CursorStyle::PointingHand
            } else {
                CursorStyle::Arrow
            }
        } else if is_dragging {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::Arrow
        };

        let mut root = div()
            .id("telluma-canvas-root")
            .key_context(if is_playing {
                "Canvas Play"
            } else {
                "Canvas Edit"
            })
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(bg)
            .font_family(self.template.fonts.sans)
            .cursor(cursor)
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_fit_to_window))
            .on_action(cx.listener(Self::on_play_from_start))
            .on_action(cx.listener(Self::on_toggle_fullscreen))
            .on_action(cx.listener(Self::on_play_next))
            .on_action(cx.listener(Self::on_play_prev))
            .on_action(cx.listener(Self::on_play_home))
            .on_action(cx.listener(Self::on_play_end))
            .on_action(cx.listener(Self::on_play_escape))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            // 1. Background dot-grid layer.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _cx| {
                        paint_dot_grid(bounds, cam, dot_color, &dot_tile, window);
                    },
                )
                .absolute()
                .inset_0()
                .opacity(grid_opacity),
            )
            // 2. Background free elements (grouping frames).
            .child(frames_layer)
            // 3. Node cards (single unified Retina GPU surface layer).
            .child(cards_layer)
            // 4. Directed Bezier edges, arrowheads, and label pills.
            .child(edges_layer)
            // 5. Foreground free elements (labels and shapes).
            .child(fg_frees_layer);

        // 6. Mode-specific fixed screen-space chrome overlay.
        if let Some(play) = &self.play {
            let hud_op = play.anim.hud_opacity(now, &motion);
            if hud_op > 0.005 {
                let entity = cx.entity().downgrade();
                let entity_prev = entity.clone();
                let entity_next = entity.clone();
                let entity_over = entity.clone();
                let entity_exit = entity.clone();
                let entity_hover = entity;

                let hud = render_play_hud(
                    &play.player,
                    board.steps.len(),
                    zoom_percent,
                    hud_op,
                    &self.ui_theme,
                    &self.template,
                    HudCallbacks {
                        on_prev: Box::new(move |window, cx| {
                            let _ = entity_prev.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.prev(view.store.board());
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_next: Box::new(move |window, cx| {
                            let _ = entity_next.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.next(view.store.board());
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_overview: Box::new(move |window, cx| {
                            let _ = entity_over.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.toggle_overview();
                                    view.sync_playback(window, cx);
                                }
                            });
                        }),
                        on_exit: Box::new(move |window, cx| {
                            let _ = entity_exit.update(cx, |view, cx| {
                                view.exit_play_mode(window, cx);
                            });
                        }),
                        on_hover: Box::new(move |hovered, _window, cx| {
                            let _ = entity_hover.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.hud_hovered = hovered;
                                }
                                view.refresh_hud_visibility(cx);
                            });
                        }),
                    },
                );
                root = root.child(hud);
            }
        } else {
            let can_play = !board.steps.is_empty();
            let accent = self.ui_theme.accent;
            let btn_radius = self.ui_theme.button_radius;

            // Edit-mode transparent titlebar drag region + detached floating Play button.
            root = root
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(48.0))
                        .pl(px(84.0))
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(self.ui_theme.text_2)
                                .child("Telluma"),
                        ),
                )
                .child(
                    div()
                        .id("titlebar-play-btn")
                        .absolute()
                        .top(px(36.0))
                        .right(px(36.0))
                        .w(px(32.0))
                        .h(px(32.0))
                        .rounded(px(8.0))
                        .bg(accent)
                        .shadow(vec![gpui::BoxShadow {
                            color: accent.opacity(0.28),
                            offset: point(px(0.0), px(2.0)),
                            blur_radius: px(8.0),
                            spread_radius: px(0.0),
                            inset: false,
                        }])
                        .opacity(if can_play { 1.0 } else { 0.4 })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(if can_play {
                            CursorStyle::PointingHand
                        } else {
                            CursorStyle::Arrow
                        })
                        .when(can_play, |el| el.hover(move |s| s.bg(accent.opacity(0.88))))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.enter_play_mode(0, window, cx);
                            }),
                        )
                        .child(icon_play(14.0, gpui::white())),
                )
                // Edit-mode zoom readout at bottom-right.
                .child(
                    div()
                        .absolute()
                        .right(px(24.0))
                        .bottom(px(24.0))
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(btn_radius))
                        .bg(self.ui_theme.panel)
                        .border_1()
                        .border_color(self.ui_theme.border)
                        .font_family(self.template.fonts.mono)
                        .text_size(px(12.0))
                        .text_color(self.ui_theme.text_2)
                        .child(format!("{zoom_percent}%")),
                );
        }

        root
    }
}

fn build_highlight_cache(board: &Board) -> HashMap<NodeId, Vec<Vec<CodeSpan>>> {
    let mut map = HashMap::new();
    for node in &board.nodes {
        if let NodeContent::Code { lang, code, .. } = &node.content {
            map.insert(node.id, highlight_code_lines(*lang, code));
        }
    }
    map
}

/// Bake a reusable `12 × 12`-dot Retina BGRA texture tile once on startup.
fn build_dot_grid_tile(color: Hsla) -> Arc<RenderImage> {
    let rgba: Rgba = color.into();
    let r = (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let base_alpha = rgba.a.clamp(0.0, 1.0);

    let dim = TILE_DOT_COUNT * TILE_CELL_PX;
    let mut pixels = vec![0u8; (dim * dim * 4) as usize];

    let cell_center = TILE_CELL_PX as f32 * 0.5;
    let dot_radius = 3.0_f32;
    let aa_width = 1.0_f32;

    for cy in 0..TILE_CELL_PX {
        let dy = (cy as f32 + 0.5) - cell_center;
        for cx in 0..TILE_CELL_PX {
            let dx = (cx as f32 + 0.5) - cell_center;
            let dist = dx.hypot(dy);
            let coverage = ((dot_radius + aa_width - dist) / (2.0 * aa_width)).clamp(0.0, 1.0);
            let alpha = (coverage * base_alpha * 255.0).round() as u8;

            for ty in 0..TILE_DOT_COUNT {
                let y = ty * TILE_CELL_PX + cy;
                for tx in 0..TILE_DOT_COUNT {
                    let x = tx * TILE_CELL_PX + cx;
                    let idx = ((y * dim + x) * 4) as usize;
                    pixels[idx] = b;
                    pixels[idx + 1] = g;
                    pixels[idx + 2] = r;
                    pixels[idx + 3] = alpha;
                }
            }
        }
    }

    let img = RgbaImage::from_raw(dim, dim, pixels).expect("dot tile buffer size must match");
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

/// Paint the world-locked dot grid (monotonic spacing, smooth fade between 40% and 20%).
fn paint_dot_grid(
    bounds: Bounds<Pixels>,
    cam: Camera,
    color: Hsla,
    dot_tile: &Arc<RenderImage>,
    window: &mut Window,
) {
    let grid = cam.dot_grid();
    if grid.opacity <= 0.01 || grid.spacing <= 0.5 {
        return;
    }

    let spacing = grid.spacing;
    let ox = f32::from(bounds.origin.x);
    let oy = f32::from(bounds.origin.y);
    let bw = f32::from(bounds.size.width);
    let bh = f32::from(bounds.size.height);

    if spacing >= VECTOR_DOT_SPACING_THRESHOLD {
        let scale = window.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        let diameter = snap(2.5);
        let radius = diameter * 0.5;
        let radii = Corners::all(px(radius));

        let start_x = cam.tx.rem_euclid(spacing);
        let start_y = cam.ty.rem_euclid(spacing);

        let mut y = start_y;
        while y <= bh + radius {
            let py = snap(oy + y - radius);
            let mut x = start_x;
            while x <= bw + radius {
                let dot_bounds = Bounds::new(
                    point(px(snap(ox + x - radius)), px(py)),
                    size(px(diameter), px(diameter)),
                );
                window.paint_quad(PaintQuad {
                    corner_radii: radii,
                    ..fill(dot_bounds, color)
                });
                x += spacing;
            }
            y += spacing;
        }
        return;
    }

    let tile_extent = spacing * TILE_DOT_COUNT as f32;
    let start_x = (cam.tx - spacing * 0.5).rem_euclid(tile_extent) - tile_extent;
    let start_y = (cam.ty - spacing * 0.5).rem_euclid(tile_extent) - tile_extent;

    let tile_size = size(px(tile_extent), px(tile_extent));
    let mut y = start_y;
    while y < bh {
        let mut x = start_x;
        while x < bw {
            let tile_bounds = Bounds::new(point(px(ox + x), px(oy + y)), tile_size);
            let _ = window.paint_image(
                bounds,
                tile_bounds,
                Corners::default(),
                dot_tile.clone(),
                0,
                false,
            );
            x += tile_extent;
        }
        y += tile_extent;
    }
}
