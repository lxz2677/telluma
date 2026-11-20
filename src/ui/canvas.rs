//! Infinite canvas viewport supporting both edit mode and playback mode, with GPU-tiled
//! dot-grid background, unified Retina card surfaces, Bezier edges, edit selection & snapping,
//! smooth camera flight, and playback HUD.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, BoxShadow, Context, Corners, CursorStyle, FocusHandle, Focusable, FontWeight,
    Hsla, KeyBinding, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, PinchEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta,
    ScrollEvent, Task, Window, WindowControlArea, actions, canvas, div, fill, point, prelude::*,
    px, size,
};
use image::{Frame, RgbaImage};

use crate::engine::{
    BoardStore, Camera, CameraTransition, CodeSpan, DRAG_MOVE_THRESHOLD_SCREEN_PX, EditTool,
    EdgeGeometry, EdgePlayVisual, EditorState, EscapeOutcome, HitTarget,
    PORT_DRAG_THRESHOLD_SCREEN_PX, PlayerState, Point2, Rect, ResizeHandle, Selectable, Size2,
    SnapGuide, compute_edges, compute_resize_snap, compute_resized_rect, compute_snap,
    default_free_for_tool, default_node_for_tool, highlight_code_lines, hit_test,
    node_port_world_pos, point_in_node_port_halo, point_in_rotated_rect,
};
use crate::model::{Board, FreeContent, NodeContent, NodeId, Side};
use crate::theme::{Template, UiTheme};

use super::card_cache::{CardTextureCache, HIGH_ZOOM_THRESHOLD, RasterTier};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::edit_chrome::{
    FloatingToolbarKind, MenuEntry, ToolbarCallbacks, render_empty_canvas_hint,
    render_floating_toolbar, render_popup_menu, render_tool_strip,
};
use super::icons::{icon_minus, icon_play, icon_plus, icon_redo, icon_undo};
use super::node::{
    PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer,
    render_ports_layer, render_snap_guides_layer, render_wire_preview_layer,
};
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
/// Duration (seconds) a lightweight bottom status toast stays visible.
const TOAST_DURATION_SECS: f64 = 1.6;

actions!(
    canvas,
    [
        ZoomIn,
        ZoomOut,
        FitToWindow,
        PlayFromStart,
        PlayFromSelected,
        ToggleFullscreen,
        EditUndo,
        EditRedo,
        EditDelete,
        EditEscape,
        ToolSelect,
        ToolText,
        ToolImage,
        ToolCode,
        ToolSticky,
        ConnectSelected,
        MergeSelectedStep,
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
        KeyBinding::new("alt-cmd-enter", PlayFromSelected, Some("Edit")),
        KeyBinding::new("cmd-z", EditUndo, Some("Edit")),
        KeyBinding::new("shift-cmd-z", EditRedo, Some("Edit")),
        KeyBinding::new("backspace", EditDelete, Some("Edit")),
        KeyBinding::new("delete", EditDelete, Some("Edit")),
        KeyBinding::new("escape", EditEscape, Some("Edit")),
        KeyBinding::new("v", ToolSelect, Some("Edit")),
        KeyBinding::new("t", ToolText, Some("Edit")),
        KeyBinding::new("i", ToolImage, Some("Edit")),
        KeyBinding::new("c", ToolCode, Some("Edit")),
        KeyBinding::new("s", ToolSticky, Some("Edit")),
        KeyBinding::new("l", ConnectSelected, Some("Edit")),
        KeyBinding::new("g", MergeSelectedStep, Some("Edit")),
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

/// Active pointer drag gesture in edit mode.
enum DragSession {
    /// Dragging empty canvas space pans the viewport.
    Pan { last_screen: Point<Pixels> },
    /// Dragging selected nodes/frees moves them together with alignment snapping.
    MoveSelection {
        start_screen: Point<Pixels>,
        initial_bounds: Rect,
        clicked_item: Selectable,
        was_multi_before_click: bool,
        shift_held: bool,
        last_applied_dx: f32,
        last_applied_dy: f32,
        started_tx: bool,
    },
    /// Dragging out from a node's connection port to connect to another node or empty space.
    ConnectWire {
        from_node: NodeId,
        from_side: Side,
        start_screen: Point<Pixels>,
        current_screen: Point<Pixels>,
        started: bool,
        hover_target: Option<NodeId>,
    },
    /// Dragging a resize corner or border edge on any single-selected resizable element (`Node`, `Frame`, `Shape`).
    Resize {
        target: Selectable,
        handle: ResizeHandle,
        start_screen: Point<Pixels>,
        initial_rect: Rect,
        initial_min_h: f32,
        started_tx: bool,
    },
}

/// Active floating popup menu in edit mode ("新建并连上" or right-click context menu).
#[derive(Debug, Clone, Copy)]
enum ActiveMenu {
    NewAndConnect {
        from_node: NodeId,
        from_side: Side,
        screen_pos: Point2,
        world_pos: Point2,
    },
    ContextEmpty {
        screen_pos: Point2,
        world_pos: Point2,
    },
    ContextSelection {
        screen_pos: Point2,
    },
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
    camera_initialized: bool,
    last_viewport: Size2,
    dot_tile: Arc<RenderImage>,
    /// Revision tag for derived caches (`highlight_cache`, `node_rects_cache`, `edge_cache`, `card_cache`).
    caches_rev: u64,
    highlight_cache: HashMap<NodeId, Vec<Vec<CodeSpan>>>,
    node_rects_cache: HashMap<NodeId, Rect>,
    edge_cache: Vec<EdgeGeometry>,
    /// Unified single-source Retina texture cache for all cards and labels (content-hash keyed).
    card_cache: CardTextureCache,
    /// Edit-mode selection, hover, and tool state (never recorded in undo snapshots).
    editor: EditorState,
    /// Active edit-mode pointer drag session.
    drag: Option<DragSession>,
    /// Active floating popup / context menu in edit mode.
    active_menu: Option<ActiveMenu>,
    /// Active alignment snap guide lines while dragging or resizing.
    snap_guides: Vec<SnapGuide>,
    /// Whether playback step badges are overlaid on cards (enabled when ordering playback in Phase 4).
    show_step_badges: bool,
    /// Transient bottom-center status toast (e.g. `"已撤销"`, `"已重做"`).
    toast_message: Option<String>,
    _toast_timer: Option<Task<()>>,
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
            camera_initialized: false,
            last_viewport: Size2::new(0.0, 0.0),
            dot_tile,
            caches_rev,
            highlight_cache,
            node_rects_cache,
            edge_cache,
            card_cache,
            editor: EditorState::new(),
            drag: None,
            active_menu: None,
            snap_guides: Vec::new(),
            show_step_badges: false,
            toast_message: None,
            _toast_timer: None,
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
            self.highlight_cache = build_highlight_cache(self.store.board());
            // Per-node content-hash sync: moving cards re-bakes 0 GPU textures!
            self.node_rects_cache = self.card_cache.sync_board(
                self.store.board(),
                &self.template,
                &self.highlight_cache,
                window,
            );
            self.edge_cache = compute_edges(self.store.board(), &self.node_rects_cache);
            self.editor.prune_missing(self.store.board());
            self.caches_rev = rev;
        }
    }

    /// Fast position-only geometry refresh used while dragging (0 texture re-bakes).
    fn refresh_positions_only(&mut self) {
        for node in &self.store.board().nodes {
            if let Some(rect) = self.node_rects_cache.get_mut(&node.id) {
                rect.x = node.x;
                rect.y = node.y;
            }
        }
        self.edge_cache = compute_edges(self.store.board(), &self.node_rects_cache);
        self.caches_rev = self.store.revision();
    }

    fn show_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_message = Some(message.into());
        self._toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f64(TOAST_DURATION_SECS))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.toast_message = None;
                cx.notify();
            });
        }));
        cx.notify();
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

    fn is_dragging_selection(&self) -> bool {
        matches!(
            self.drag,
            Some(DragSession::MoveSelection {
                started_tx: true,
                ..
            })
        )
    }

    fn is_resizing(&self) -> bool {
        matches!(
            self.drag,
            Some(DragSession::Resize {
                started_tx: true,
                ..
            })
        )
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

        // Cancel any in-progress edit drag cleanly before entering playback.
        if self.store.is_editing_transaction() {
            self.store.cancel_edit();
        }
        self.drag = None;
        self.active_menu = None;
        self.snap_guides.clear();

        let now = self.now_secs();
        let saved_edit_camera = self.camera.sample(now);
        let viewport = Self::viewport_size2(window);
        let target = player.target_camera(self.store.board(), &self.node_rects_cache, viewport);
        let anim = PlayAnimState::new(self.store.board(), &self.node_rects_cache, &player, now);

        window.set_native_titlebar_visibility(false);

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

        for node in board.nodes.iter().rev() {
            let clickable =
                play.player.preview_all || play.player.is_node_revealed(board, node.id);
            if clickable
                && let Some(&rect) = self.node_rects_cache.get(&node.id)
                && crate::engine::point_in_rotated_rect(world, rect, node.rotation)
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

    fn on_play_from_selected(
        &mut self,
        _: &PlayFromSelected,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board = self.store.board();
        let start_step = self
            .editor
            .selected_nodes()
            .into_iter()
            .filter_map(|nid| board.rank(nid))
            .min()
            .unwrap_or(0);
        self.enter_play_mode(start_step, window, cx);
    }

    fn on_toggle_fullscreen(
        &mut self,
        _: &ToggleFullscreen,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        window.toggle_fullscreen();
    }

    fn perform_undo(&mut self, cx: &mut Context<Self>) {
        if self.store.undo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            self.show_toast("已撤销", cx);
        }
    }

    fn perform_redo(&mut self, cx: &mut Context<Self>) {
        if self.store.redo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            self.show_toast("已重做", cx);
        }
    }

    fn on_edit_undo(&mut self, _: &EditUndo, _window: &mut Window, cx: &mut Context<Self>) {
        self.perform_undo(cx);
    }

    fn on_edit_redo(&mut self, _: &EditRedo, _window: &mut Window, cx: &mut Context<Self>) {
        self.perform_redo(cx);
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.active_menu = None;
        if let Some(edge_id) = self.editor.selected_edge.take() {
            if self.store.delete_edge(edge_id) {
                cx.notify();
            }
            return;
        }
        let node_ids = self.editor.selected_nodes();
        let free_ids = self.editor.selected_frees();
        if node_ids.is_empty() && free_ids.is_empty() {
            return;
        }
        self.store.begin_edit();
        if !node_ids.is_empty() {
            self.store.delete_nodes(&node_ids);
        }
        if !free_ids.is_empty() {
            self.store.delete_frees(&free_ids);
        }
        self.store.finish_edit();
        self.editor.clear_selection();
        self.snap_guides.clear();
        cx.notify();
    }

    fn on_edit_delete(&mut self, _: &EditDelete, _window: &mut Window, cx: &mut Context<Self>) {
        self.delete_selected(cx);
    }

    fn on_edit_escape(&mut self, _: &EditEscape, _window: &mut Window, cx: &mut Context<Self>) {
        let closed_menu = self.active_menu.take().is_some();
        let changed = self.editor.escape();
        if closed_menu || changed {
            cx.notify();
        }
    }

    fn set_edit_tool(&mut self, tool: EditTool, cx: &mut Context<Self>) {
        self.active_menu = None;
        if self.editor.tool != tool {
            self.editor.set_tool(tool);
            if tool.is_creation_tool() {
                self.editor.hovered_port = None;
                self.editor.hovered_resize = None;
            }
        }
        cx.notify();
    }

    fn on_tool_select(&mut self, _: &ToolSelect, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Select, cx);
    }

    fn on_tool_text(&mut self, _: &ToolText, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Text, cx);
    }

    fn on_tool_image(&mut self, _: &ToolImage, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Image, cx);
    }

    fn on_tool_code(&mut self, _: &ToolCode, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Code, cx);
    }

    fn on_tool_sticky(&mut self, _: &ToolSticky, _window: &mut Window, cx: &mut Context<Self>) {
        self.set_edit_tool(EditTool::Sticky, cx);
    }

    fn connect_selected_nodes(&mut self, cx: &mut Context<Self>) {
        self.active_menu = None;
        let nodes = self.editor.selected_nodes();
        if nodes.len() < 2 {
            self.show_toast("先按住 ⇧ 选中两个节点，再按 L", cx);
            return;
        }
        let created = self.store.connect_chain(&nodes);
        if created.is_empty() {
            self.show_toast("选中节点之间已有连线", cx);
        } else {
            self.show_toast(format!("已按顺序连好 {} 条线", created.len()), cx);
        }
    }

    fn merge_selected_into_step(&mut self, cx: &mut Context<Self>) {
        self.active_menu = None;
        let nodes = self.editor.selected_nodes();
        if nodes.len() < 2 {
            self.show_toast("先按住 ⇧ 选中两个以上节点，再按 G", cx);
            return;
        }
        let rev_before = self.store.revision();
        self.store.merge_into_one_step(&nodes);
        if self.store.revision() != rev_before {
            self.show_toast("已合成一步，播放时同时出现", cx);
        } else {
            self.show_toast("选中节点已在同一步中", cx);
        }
    }

    fn on_connect_selected(
        &mut self,
        _: &ConnectSelected,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connect_selected_nodes(cx);
    }

    fn on_merge_selected_step(
        &mut self,
        _: &MergeSelectedStep,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.merge_selected_into_step(cx);
    }

    /// Place a new node or free element for `tool` centered at `world_pt`, then return to Select.
    fn place_tool_at(&mut self, tool: EditTool, world_pt: Point2, cx: &mut Context<Self>) {
        self.active_menu = None;
        if let Some(node) = default_node_for_tool(tool, world_pt, true) {
            let id = self.store.add_node(node);
            self.editor.select_only(Selectable::Node(id));
        } else if let Some(free) = default_free_for_tool(tool, world_pt) {
            let id = self.store.add_free(free);
            self.editor.select_only(Selectable::Free(id));
        }
        self.editor.set_tool(EditTool::Select);
        cx.notify();
    }

    /// Create a new node at `world_pt` (top edge 30px above `world_pt`) and connect `from_node` to it
    /// in a single undo step (`docs/edit-mode.md`).
    fn create_and_connect_node(
        &mut self,
        from_node: NodeId,
        from_side: Side,
        tool: EditTool,
        world_pt: Point2,
        cx: &mut Context<Self>,
    ) {
        self.active_menu = None;
        let Some(node) = default_node_for_tool(tool, world_pt, false) else {
            return;
        };
        self.store.begin_edit();
        let new_id = self.store.add_node(node);
        self.store
            .add_edge(from_node, new_id, String::new(), from_side, Side::Auto);
        self.store.finish_edit();
        self.editor.select_only(Selectable::Node(new_id));
        self.editor.set_tool(EditTool::Select);
        cx.notify();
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
    // Pointer events (edit selection/drag/pan vs playback peek/jump/HUD trigger)
    // =========================================================================

    fn on_scroll(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        self.active_menu = None;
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
        self.active_menu = None;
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

        // Clicking outside an open popup menu simply dismisses it without accidental canvas edits.
        if self.active_menu.take().is_some() {
            cx.notify();
            return;
        }

        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));

        // Active creation tool: one click places the new element and switches back to Select.
        if self.editor.tool.is_creation_tool() {
            let world_pt = cam.screen_to_world(screen_pt);
            self.place_tool_at(self.editor.tool, world_pt, cx);
            return;
        }

        // Edit mode hit-testing.
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );

        let shift = event.modifiers.shift;
        match target {
            HitTarget::Port(nid, side) => {
                self.drag = Some(DragSession::ConnectWire {
                    from_node: nid,
                    from_side: side,
                    start_screen: event.position,
                    current_screen: event.position,
                    started: false,
                    hover_target: None,
                });
            }
            HitTarget::Resize(item, handle) => {
                let (initial_rect, initial_min_h) = match item {
                    Selectable::Node(nid) => (
                        self.node_rects_cache.get(&nid).copied(),
                        self.store.board().node(nid).map_or(0.0, |n| n.min_h),
                    ),
                    Selectable::Free(fid) => (
                        self.store
                            .board()
                            .free(fid)
                            .map(|f| Rect::new(f.x, f.y, f.w.max(1.0), f.h.max(1.0))),
                        0.0,
                    ),
                };
                if let Some(rect) = initial_rect {
                    self.drag = Some(DragSession::Resize {
                        target: item,
                        handle,
                        start_screen: event.position,
                        initial_rect: rect,
                        initial_min_h,
                        started_tx: false,
                    });
                }
            }
            HitTarget::Node(id) => {
                self.begin_selectable_press(Selectable::Node(id), event.position, shift);
            }
            HitTarget::Free(id) => {
                self.begin_selectable_press(Selectable::Free(id), event.position, shift);
            }
            HitTarget::Edge(eid) => {
                self.editor.select_edge(eid);
                self.drag = None;
            }
            HitTarget::Empty => {
                if event.click_count == 2 && !shift {
                    // Double-click empty canvas creates a new text card at the pointer.
                    let world_pt = cam.screen_to_world(screen_pt);
                    self.drag = None;
                    self.place_tool_at(EditTool::Text, world_pt, cx);
                    return;
                }
                if !shift {
                    self.editor.clear_selection();
                }
                self.drag = Some(DragSession::Pan {
                    last_screen: event.position,
                });
            }
        }
        cx.notify();
    }

    fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        window.focus(&self.focus_handle, cx);
        if self.store.is_editing_transaction() {
            self.store.cancel_edit();
        }
        self.drag = None;
        self.snap_guides.clear();

        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let world_pt = cam.screen_to_world(screen_pt);
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );

        match target {
            HitTarget::Node(nid)
            | HitTarget::Port(nid, _)
            | HitTarget::Resize(Selectable::Node(nid), _) => {
                if !self.editor.is_node_selected(nid) {
                    self.editor.select_only(Selectable::Node(nid));
                }
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Free(fid) | HitTarget::Resize(Selectable::Free(fid), _) => {
                if !self.editor.is_free_selected(fid) {
                    self.editor.select_only(Selectable::Free(fid));
                }
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Edge(eid) => {
                self.editor.select_edge(eid);
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Empty => {
                self.active_menu = Some(ActiveMenu::ContextEmpty {
                    screen_pos: screen_pt,
                    world_pos: world_pt,
                });
            }
        }
        cx.notify();
    }

    fn begin_selectable_press(
        &mut self,
        item: Selectable,
        screen_pos: Point<Pixels>,
        shift_held: bool,
    ) {
        let was_multi = self.editor.selected.len() > 1 && self.editor.selected.contains(&item);
        if shift_held {
            self.editor.toggle_select(item);
        } else if !self.editor.selected.contains(&item) {
            self.editor.select_only(item);
        }

        if let Some(bounds) = self
            .editor
            .selection_bounds(self.store.board(), &self.node_rects_cache)
            && self.editor.selected.contains(&item)
        {
            self.drag = Some(DragSession::MoveSelection {
                start_screen: screen_pos,
                initial_bounds: bounds,
                clicked_item: item,
                was_multi_before_click: was_multi,
                shift_held,
                last_applied_dx: 0.0,
                last_applied_dy: 0.0,
                started_tx: false,
            });
        } else {
            self.drag = None;
        }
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

        // Active edit drag (pan, multi-selection move with snapping, or port wire connect).
        if self.drag.is_some() {
            if !event.dragging() {
                self.finish_active_drag(cx);
                cx.notify();
                return;
            }

            let cam = self.current_camera();
            match self.drag.as_mut() {
                Some(DragSession::Pan { last_screen }) => {
                    let dx = f32::from(event.position.x - last_screen.x);
                    let dy = f32::from(event.position.y - last_screen.y);
                    *last_screen = event.position;
                    let next = cam.pan(dx, dy);
                    self.camera.snap_to(next);
                    cx.notify();
                }
                Some(DragSession::MoveSelection {
                    start_screen,
                    initial_bounds,
                    last_applied_dx,
                    last_applied_dy,
                    started_tx,
                    ..
                }) => {
                    let screen_dx = f32::from(event.position.x - start_screen.x);
                    let screen_dy = f32::from(event.position.y - start_screen.y);
                    if !*started_tx
                        && screen_dx.hypot(screen_dy) < DRAG_MOVE_THRESHOLD_SCREEN_PX
                    {
                        return;
                    }
                    if !*started_tx {
                        self.store.begin_edit();
                        *started_tx = true;
                    }

                    let raw_dx = screen_dx / cam.s;
                    let raw_dy = screen_dy / cam.s;
                    let proposed = Rect::new(
                        initial_bounds.x + raw_dx,
                        initial_bounds.y + raw_dy,
                        initial_bounds.w,
                        initial_bounds.h,
                    );
                    let snap = compute_snap(
                        self.store.board(),
                        &self.node_rects_cache,
                        &self.editor.selected,
                        proposed,
                        cam.s,
                        event.modifiers.platform,
                    );
                    let total_dx = raw_dx + snap.dx;
                    let total_dy = raw_dy + snap.dy;
                    let step_dx = total_dx - *last_applied_dx;
                    let step_dy = total_dy - *last_applied_dy;
                    *last_applied_dx = total_dx;
                    *last_applied_dy = total_dy;

                    self.snap_guides = snap.guides;
                    if step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4 {
                        let nodes = self.editor.selected_nodes();
                        let frees = self.editor.selected_frees();
                        self.store.move_elements(&nodes, &frees, step_dx, step_dy);
                        self.refresh_positions_only();
                    }
                    cx.notify();
                }
                Some(DragSession::ConnectWire {
                    from_node,
                    start_screen,
                    current_screen,
                    started,
                    hover_target,
                    ..
                }) => {
                    *current_screen = event.position;
                    let dist = f32::from(event.position.x - start_screen.x)
                        .hypot(f32::from(event.position.y - start_screen.y));
                    if !*started && dist >= PORT_DRAG_THRESHOLD_SCREEN_PX {
                        *started = true;
                    }
                    if *started {
                        let world_pt = cam.screen_to_world(Point2::new(
                            f32::from(event.position.x),
                            f32::from(event.position.y),
                        ));
                        let src = *from_node;
                        *hover_target = self
                            .store
                            .board()
                            .nodes
                            .iter()
                            .rev()
                            .find(|n| {
                                n.id != src
                                    && self.node_rects_cache.get(&n.id).is_some_and(|&r| {
                                        point_in_rotated_rect(world_pt, r, n.rotation)
                                    })
                            })
                            .map(|n| n.id);
                    }
                    cx.notify();
                }
                Some(DragSession::Resize {
                    target,
                    handle,
                    start_screen,
                    initial_rect,
                    initial_min_h,
                    started_tx,
                }) => {
                    let screen_dx = f32::from(event.position.x - start_screen.x);
                    let screen_dy = f32::from(event.position.y - start_screen.y);
                    if !*started_tx
                        && screen_dx.hypot(screen_dy) < DRAG_MOVE_THRESHOLD_SCREEN_PX
                    {
                        return;
                    }
                    if !*started_tx {
                        self.store.begin_edit();
                        *started_tx = true;
                    }

                    let target_item = *target;
                    let active_handle = *handle;
                    let init_rect = *initial_rect;
                    let init_min_h = *initial_min_h;
                    let (min_w, min_h, max_w) = match target_item {
                        Selectable::Node(nid) => {
                            let content_h = self
                                .card_cache
                                .node_content_height(nid)
                                .unwrap_or(100.0)
                                .max(60.0);
                            match self.store.board().node(nid) {
                                Some(n) if matches!(n.content, NodeContent::Sticky { .. }) => {
                                    (200.0, content_h, Some(600.0))
                                }
                                _ => (240.0, content_h, Some(960.0)),
                            }
                        }
                        Selectable::Free(fid) => match self.store.board().free(fid) {
                            Some(f) if matches!(f.content, FreeContent::Frame { .. }) => {
                                (160.0, 100.0, None)
                            }
                            _ => (40.0, 40.0, None),
                        },
                    };

                    let proposed = compute_resized_rect(
                        init_rect,
                        active_handle,
                        screen_dx / cam.s,
                        screen_dy / cam.s,
                        min_w,
                        min_h,
                        max_w,
                    );
                    let (snapped, guides) = compute_resize_snap(
                        self.store.board(),
                        &self.node_rects_cache,
                        target_item,
                        active_handle,
                        proposed,
                        min_w,
                        min_h,
                        max_w,
                        cam.s,
                        event.modifiers.platform,
                    );
                    self.snap_guides = guides;
                    match target_item {
                        Selectable::Node(nid) => {
                            let new_min_h =
                                if active_handle.moves_top() || active_handle.moves_bottom() {
                                    if snapped.h <= min_h + 1.0 {
                                        0.0
                                    } else {
                                        snapped.h
                                    }
                                } else {
                                    init_min_h
                                };
                            self.store.set_node_geometry(
                                nid, snapped.x, snapped.y, snapped.w, new_min_h,
                            );
                        }
                        Selectable::Free(fid) => {
                            self.store.set_free_geometry(
                                fid, snapped.x, snapped.y, snapped.w, snapped.h,
                            );
                        }
                    }
                    cx.notify();
                }
                None => {}
            }
            return;
        }

        // Hover tracking in edit mode (updates cursor over ports/resize/edges and reveals node ports).
        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let world_pt = cam.screen_to_world(screen_pt);
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );
        let (mut new_node, new_edge, new_port, new_resize) = match target {
            HitTarget::Port(nid, side) => (Some(nid), None, Some((nid, side)), None),
            HitTarget::Resize(item, handle) => {
                let hovered_n = match item {
                    Selectable::Node(nid) => Some(nid),
                    Selectable::Free(_) => None,
                };
                (hovered_n, None, None, Some((item, handle)))
            }
            HitTarget::Node(nid) => (Some(nid), None, None, None),
            HitTarget::Edge(eid) => (None, Some(eid), None, None),
            _ => (None, None, None, None),
        };
        // Hover bridge: keep `hovered_node` alive while crossing the 18px gap to its outer floating ports.
        if matches!(target, HitTarget::Empty)
            && let Some(prev_nid) = self.editor.hovered_node
            && let Some(node) = self.store.board().node(prev_nid)
            && let Some(&rect) = self.node_rects_cache.get(&prev_nid)
            && point_in_node_port_halo(world_pt, rect, node.rotation, cam.s)
        {
            new_node = Some(prev_nid);
        }
        if self.editor.hovered_node != new_node
            || self.editor.hovered_edge != new_edge
            || self.editor.hovered_port != new_port
            || self.editor.hovered_resize != new_resize
        {
            self.editor.hovered_node = new_node;
            self.editor.hovered_edge = new_edge;
            self.editor.hovered_port = new_port;
            self.editor.hovered_resize = new_resize;
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.finish_active_drag(cx) {
            cx.notify();
        }
    }

    fn finish_active_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(session) = self.drag.take() else {
            return false;
        };
        self.snap_guides.clear();
        match session {
            DragSession::Pan { .. } => {}
            DragSession::MoveSelection {
                clicked_item,
                was_multi_before_click,
                shift_held,
                started_tx,
                ..
            } => {
                if started_tx {
                    self.store.finish_edit();
                } else if was_multi_before_click && !shift_held {
                    // Pure click without dragging on an already-selected multi-selection narrows to it.
                    self.editor.select_only(clicked_item);
                }
            }
            DragSession::ConnectWire {
                from_node,
                from_side,
                current_screen,
                started,
                hover_target,
                ..
            } => {
                if !started {
                    // Pure click on a port without dragging selects the node.
                    self.editor.select_only(Selectable::Node(from_node));
                } else if let Some(target_id) = hover_target {
                    if self
                        .store
                        .add_edge(from_node, target_id, String::new(), from_side, Side::Auto)
                        .is_none()
                    {
                        self.show_toast("这两个节点之间已有连线", cx);
                    }
                } else {
                    let screen_pos = Point2::new(
                        f32::from(current_screen.x),
                        f32::from(current_screen.y),
                    );
                    let world_pos = self.current_camera().screen_to_world(screen_pos);
                    self.active_menu = Some(ActiveMenu::NewAndConnect {
                        from_node,
                        from_side,
                        screen_pos,
                        world_pos,
                    });
                }
            }
            DragSession::Resize { started_tx, .. } => {
                if started_tx {
                    self.store.finish_edit();
                }
            }
        }
        true
    }

    /// Build the menu entries for the currently open floating popup / context menu.
    fn build_active_menu_entries(
        &self,
        menu: ActiveMenu,
        cx: &Context<Self>,
    ) -> (Point2, Vec<MenuEntry>) {
        let entity = cx.entity().downgrade();
        let make_action = |id: &'static str,
                           label: &'static str,
                           shortcut: Option<&'static str>,
                           danger: bool,
                           f: Box<dyn Fn(&mut CanvasView, &mut Window, &mut Context<CanvasView>)>|
         -> MenuEntry {
            let weak = entity.clone();
            MenuEntry::Action {
                id,
                label,
                shortcut,
                danger,
                on_click: Box::new(move |window, cx| {
                    let _ = weak.update(cx, |view, cx| f(view, window, cx));
                }),
            }
        };

        match menu {
            ActiveMenu::NewAndConnect {
                from_node,
                from_side,
                screen_pos,
                world_pos,
            } => {
                let entries = vec![
                    MenuEntry::Header("新建并连上"),
                    make_action(
                        "menu-nc-text",
                        "文本卡",
                        Some("T"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Text,
                                world_pos,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-image",
                        "图片",
                        Some("I"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Image,
                                world_pos,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-code",
                        "代码",
                        Some("C"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Code,
                                world_pos,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-sticky",
                        "便签",
                        Some("S"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Sticky,
                                world_pos,
                                cx,
                            );
                        }),
                    ),
                ];
                (screen_pos, entries)
            }
            ActiveMenu::ContextEmpty {
                screen_pos,
                world_pos,
            } => {
                let entries = vec![
                    MenuEntry::Header("新建"),
                    make_action(
                        "menu-new-text",
                        "文本卡",
                        Some("T"),
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Text, world_pos, cx)),
                    ),
                    make_action(
                        "menu-new-image",
                        "图片",
                        Some("I"),
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Image, world_pos, cx)),
                    ),
                    make_action(
                        "menu-new-code",
                        "代码",
                        Some("C"),
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Code, world_pos, cx)),
                    ),
                    make_action(
                        "menu-new-sticky",
                        "便签",
                        Some("S"),
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Sticky, world_pos, cx)),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-new-label",
                        "纯文字",
                        None,
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Label, world_pos, cx)),
                    ),
                    make_action(
                        "menu-new-frame",
                        "分组框",
                        None,
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Frame, world_pos, cx)),
                    ),
                    make_action(
                        "menu-new-shape",
                        "形状",
                        None,
                        false,
                        Box::new(move |v, _, cx| v.place_tool_at(EditTool::Shape, world_pos, cx)),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-fit-window",
                        "适合窗口",
                        Some("⇧1"),
                        false,
                        Box::new(|v, window, cx| {
                            v.active_menu = None;
                            v.on_fit_to_window(&FitToWindow, window, cx);
                        }),
                    ),
                ];
                (screen_pos, entries)
            }
            ActiveMenu::ContextSelection { screen_pos } => {
                let mut entries = Vec::new();
                if let Some(edge_id) = self.editor.selected_edge {
                    entries.push(make_action(
                        "menu-edge-reverse",
                        "反转方向",
                        None,
                        false,
                        Box::new(move |v, _, cx| {
                            v.active_menu = None;
                            if !v.store.reverse_edge(edge_id) {
                                v.show_toast("反方向连线已存在", cx);
                            } else {
                                cx.notify();
                            }
                        }),
                    ));
                    entries.push(MenuEntry::Separator);
                    entries.push(make_action(
                        "menu-edge-delete",
                        "删除连线",
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                } else {
                    let selected_nodes = self.editor.selected_nodes();
                    if !selected_nodes.is_empty() {
                        entries.push(make_action(
                            "menu-play-here",
                            "从这里开始播放",
                            Some("⌥⌘⏎"),
                            false,
                            Box::new(|v, window, cx| {
                                v.on_play_from_selected(&PlayFromSelected, window, cx);
                            }),
                        ));
                    }

                    if selected_nodes.len() == 1 && self.editor.selected_frees().is_empty() {
                        let nid = selected_nodes[0];
                        let board = self.store.board();
                        let can_split = board
                            .rank(nid)
                            .is_some_and(|step| board.steps[step].len() > 1);
                        if can_split {
                            entries.push(make_action(
                                "menu-split-step",
                                "单独成为一步",
                                None,
                                false,
                                Box::new(move |v, _, cx| {
                                    v.active_menu = None;
                                    v.store.split_node_to_own_step(nid);
                                    v.show_toast("已单独成为一步", cx);
                                }),
                            ));
                        }
                    } else if selected_nodes.len() >= 2 {
                        entries.push(MenuEntry::Separator);
                        entries.push(make_action(
                            "menu-connect-chain",
                            "按选择顺序连线",
                            Some("L"),
                            false,
                            Box::new(|v, _, cx| v.connect_selected_nodes(cx)),
                        ));
                        entries.push(make_action(
                            "menu-merge-step",
                            "合成一步",
                            Some("G"),
                            false,
                            Box::new(|v, _, cx| v.merge_selected_into_step(cx)),
                        ));
                    }

                    if !entries.is_empty() {
                        entries.push(MenuEntry::Separator);
                    }
                    entries.push(make_action(
                        "menu-delete-sel",
                        "删除",
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                }
                (screen_pos, entries)
            }
        }
    }

    /// Build the dark floating selection toolbar if edit-mode selection is active and not dragging.
    fn build_floating_toolbar(
        &self,
        cam: Camera,
        viewport: Size2,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let is_moving = self.is_dragging_selection();
        let is_resizing = self.is_resizing();
        let is_wiring = matches!(
            self.drag,
            Some(DragSession::ConnectWire { started: true, .. })
        );
        let is_panning = matches!(self.drag, Some(DragSession::Pan { .. }));
        if self.play.is_some()
            || self.active_menu.is_some()
            || is_moving
            || is_resizing
            || is_wiring
            || is_panning
        {
            return None;
        }

        let board = self.store.board();
        let (world_bounds, kind) = if let Some(edge_id) = self.editor.selected_edge {
            let edge = board.edge(edge_id)?;
            let geo = self.edge_cache.iter().find(|g| g.edge_id == edge_id)?;
            let anchor_rect = Rect::new(
                geo.label_center.x - 16.0,
                geo.label_center.y - 16.0,
                32.0,
                32.0,
            );
            (
                anchor_rect,
                FloatingToolbarKind::Edge {
                    edge_id,
                    from_side: edge.from_side,
                    to_side: edge.to_side,
                },
            )
        } else if self.editor.selected.is_empty() {
            return None;
        } else {
            let bounds = self.editor.selection_bounds(board, &self.node_rects_cache)?;
            let kind = if self.editor.selected.len() == 1 {
                match self.editor.selected[0] {
                    Selectable::Node(nid) => {
                        let node = board.node(nid)?;
                        match &node.content {
                            NodeContent::Text { size, .. } => FloatingToolbarKind::SingleText {
                                node_id: nid,
                                style: node.style.clone(),
                                size: *size,
                            },
                            NodeContent::Sticky { .. } | NodeContent::Image { .. } => {
                                FloatingToolbarKind::SingleStyledCard {
                                    node_id: nid,
                                    style: node.style.clone(),
                                }
                            }
                            NodeContent::Code {
                                lang, line_numbers, ..
                            } => FloatingToolbarKind::SingleCode {
                                node_id: nid,
                                lang: *lang,
                                line_numbers: *line_numbers,
                            },
                        }
                    }
                    Selectable::Free(fid) => {
                        let _ = board.free(fid)?;
                        FloatingToolbarKind::SingleFree
                    }
                }
            } else {
                FloatingToolbarKind::Multi {
                    count: self.editor.selected.len(),
                    node_count: self.editor.selected_nodes().len(),
                }
            };
            (bounds, kind)
        };

        let target_screen = cam.world_rect_to_screen(world_bounds);
        let entity = cx.entity().downgrade();
        let e_style = entity.clone();
        let e_size = entity.clone();
        let e_lang = entity.clone();
        let e_ln = entity.clone();
        let e_sides = entity.clone();
        let e_rev = entity.clone();
        let e_conn = entity.clone();
        let e_merge = entity.clone();
        let e_play = entity.clone();
        let e_del = entity;

        Some(render_floating_toolbar(
            target_screen,
            viewport,
            kind,
            &self.template,
            &self.ui_theme,
            ToolbarCallbacks {
                on_set_style: Box::new(move |nid, style, _window, cx| {
                    let _ = e_style.update(cx, |view, cx| {
                        view.store.set_node_style(nid, style);
                        cx.notify();
                    });
                }),
                on_set_text_size: Box::new(move |nid, size, _window, cx| {
                    let _ = e_size.update(cx, |view, cx| {
                        view.store.set_text_size(nid, size);
                        cx.notify();
                    });
                }),
                on_set_code_lang: Box::new(move |nid, lang, _window, cx| {
                    let _ = e_lang.update(cx, |view, cx| {
                        view.store.set_code_lang(nid, lang);
                        cx.notify();
                    });
                }),
                on_toggle_line_numbers: Box::new(move |nid, show, _window, cx| {
                    let _ = e_ln.update(cx, |view, cx| {
                        view.store.set_code_line_numbers(nid, show);
                        cx.notify();
                    });
                }),
                on_set_edge_sides: Box::new(move |eid, from_side, to_side, _window, cx| {
                    let _ = e_sides.update(cx, |view, cx| {
                        view.store.set_edge_sides(eid, from_side, to_side);
                        cx.notify();
                    });
                }),
                on_reverse_edge: Box::new(move |eid, _window, cx| {
                    let _ = e_rev.update(cx, |view, cx| {
                        if !view.store.reverse_edge(eid) {
                            view.show_toast("反方向连线已存在", cx);
                        } else {
                            cx.notify();
                        }
                    });
                }),
                on_connect_chain: Box::new(move |_window, cx| {
                    let _ = e_conn.update(cx, |view, cx| {
                        view.connect_selected_nodes(cx);
                    });
                }),
                on_merge_step: Box::new(move |_window, cx| {
                    let _ = e_merge.update(cx, |view, cx| {
                        view.merge_selected_into_step(cx);
                    });
                }),
                on_play_from_here: Box::new(move |window, cx| {
                    let _ = e_play.update(cx, |view, cx| {
                        view.on_play_from_selected(&PlayFromSelected, window, cx);
                    });
                }),
                on_delete: Box::new(move |_window, cx| {
                    let _ = e_del.update(cx, |view, cx| {
                        view.delete_selected(cx);
                    });
                }),
            },
        ))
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
        let is_panning = matches!(self.drag, Some(DragSession::Pan { .. }));
        let is_dragging_cards = self.is_dragging_selection();
        let accent = self.ui_theme.accent;

        let board = self.store.board();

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
                let sel = !is_playing && self.editor.is_free_selected(f.id);
                (f, op, sel)
            })
            .collect();
        let frames_layer = render_frames_layer(
            &visible_frees,
            cam,
            tier,
            &self.template,
            accent,
            &mut self.card_cache,
        );
        let fg_frees_layer = render_fg_frees_layer(
            &visible_frees,
            cam,
            tier,
            &self.template,
            accent,
            &mut self.card_cache,
        );

        // 2. Visible board cards (unified single-source Retina textures in GPU canvas).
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

            let selected = !is_playing && self.editor.is_node_selected(node.id);
            let dragging = selected && is_dragging_cards;
            let step_badge = if !is_playing && self.show_step_badges {
                board.rank(node.id).and_then(|step_idx| {
                    let text = format!("{}", step_idx + 1);
                    self.card_cache
                        .get_or_bake_label(
                            &text,
                            false,
                            14.0,
                            FontWeight::SEMIBOLD,
                            1.15,
                            gpui::white(),
                            RasterTier::Standard,
                        )
                        .cloned()
                })
            } else {
                None
            };

            paintable_cards.push(PaintableCard {
                world_x: node.x,
                world_y: node.y + offset_y,
                opacity,
                play_visual,
                highlight_strength,
                selected,
                dragging,
                step_badge,
                baked,
                item_layers,
            });
        }
        let cards_layer = render_cards_layer(paintable_cards, cam, &self.template, &self.ui_theme);

        // 3. Edges, notched arrowheads, and label pills in GPU canvas.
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
                        selected_glow: None,
                        draw_progress: draw,
                        arrow_opacity: arrow,
                        label_opacity: label,
                    })
                } else {
                    let is_selected = self.editor.is_edge_selected(edge.id);
                    let connected_to_selected = self.editor.is_node_selected(edge.from)
                        || self.editor.is_node_selected(edge.to);
                    let color = if is_selected || connected_to_selected {
                        accent
                    } else {
                        self.template.edge
                    };
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: &edge.label,
                        color,
                        stroke_width: if is_selected { 3.0 } else { EDGE_STROKE_WIDTH },
                        selected_glow: is_selected.then(|| accent.opacity(0.22)),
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

        // 4. Alignment snap guides layer (visible only during edit drag).
        let snap_layer = if !is_playing && !self.snap_guides.is_empty() {
            Some(render_snap_guides_layer(
                self.snap_guides.clone(),
                cam,
                self.ui_theme.guide,
            ))
        } else {
            None
        };

        // 5. Outer floating connection ports & drag-out wire preview (edit mode only).
        let is_resizing = self.is_resizing();
        let is_wiring = matches!(
            self.drag,
            Some(DragSession::ConnectWire { started: true, .. })
        );
        let ports_layer = if !is_playing
            && !is_dragging_cards
            && !is_resizing
            && !is_wiring
            && self.editor.tool == EditTool::Select
        {
            let mut ports = Vec::new();
            for node in &board.nodes {
                if self.editor.ports_visible_for_node(node.id)
                    && let Some(&rect) = self.node_rects_cache.get(&node.id)
                {
                    for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                        let pos = node_port_world_pos(rect, node.rotation, side, cam.s);
                        let hovered = self.editor.hovered_port == Some((node.id, side));
                        ports.push((pos, hovered));
                    }
                }
            }
            (!ports.is_empty()).then(|| render_ports_layer(ports, cam, accent))
        } else {
            None
        };

        let wire_preview_layer = if !is_playing
            && let Some(DragSession::ConnectWire {
                from_node,
                from_side,
                current_screen,
                started: true,
                hover_target,
                ..
            }) = self.drag
            && let Some(src_node) = board.node(from_node)
            && let Some(&src_rect) = self.node_rects_cache.get(&from_node)
        {
            let from_world = node_port_world_pos(src_rect, src_node.rotation, from_side, cam.s);
            let to_screen = Point2::new(f32::from(current_screen.x), f32::from(current_screen.y));
            let target_info = hover_target.and_then(|tid| {
                let tnode = board.node(tid)?;
                let trect = *self.node_rects_cache.get(&tid)?;
                let radius = match tnode.content {
                    NodeContent::Code { .. } => self.template.code_theme.outer_radius,
                    _ => self.template.card_style(&tnode.style).radius,
                };
                Some((trect, tnode.rotation, radius))
            });
            Some(render_wire_preview_layer(
                from_world,
                to_screen,
                target_info,
                cam,
                accent,
            ))
        } else {
            None
        };

        let active_resize_handle = match self.drag {
            Some(DragSession::Resize { handle, .. }) => Some(handle),
            _ => self.editor.hovered_resize.map(|(_, h)| h),
        };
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
        } else if is_panning || is_dragging_cards {
            CursorStyle::ClosedHand
        } else if let Some(handle) = active_resize_handle {
            resize_cursor(handle)
        } else if self.editor.tool.is_creation_tool()
            || is_wiring
            || self.editor.hovered_port.is_some()
        {
            CursorStyle::Crosshair
        } else if self.editor.hovered_edge.is_some() {
            CursorStyle::PointingHand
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
            .on_action(cx.listener(Self::on_play_from_selected))
            .on_action(cx.listener(Self::on_toggle_fullscreen))
            .on_action(cx.listener(Self::on_edit_undo))
            .on_action(cx.listener(Self::on_edit_redo))
            .on_action(cx.listener(Self::on_edit_delete))
            .on_action(cx.listener(Self::on_edit_escape))
            .on_action(cx.listener(Self::on_tool_select))
            .on_action(cx.listener(Self::on_tool_text))
            .on_action(cx.listener(Self::on_tool_image))
            .on_action(cx.listener(Self::on_tool_code))
            .on_action(cx.listener(Self::on_tool_sticky))
            .on_action(cx.listener(Self::on_connect_selected))
            .on_action(cx.listener(Self::on_merge_selected_step))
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
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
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
            // 3. Directed Bezier edges, arrowheads, and label pills (underneath cards so lines
            //    never slash across card text when crossing other nodes).
            .child(edges_layer)
            // 4. Node cards (single unified Retina GPU surface layer + selection + step badges).
            .child(cards_layer)
            // 5. Foreground free elements (labels and shapes).
            .child(fg_frees_layer);

        if let Some(guides) = snap_layer {
            root = root.child(guides);
        }
        if let Some(ports) = ports_layer {
            root = root.child(ports);
        }
        if let Some(wire) = wire_preview_layer {
            root = root.child(wire);
        }
        if !is_playing && board.nodes.is_empty() && board.frees.is_empty() {
            root = root.child(render_empty_canvas_hint(&self.ui_theme));
        }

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
            let can_undo = self.store.can_undo();
            let can_redo = self.store.can_redo();
            let ui = self.ui_theme;
            let hover_bg = ui.hover;
            let pill_shadow = vec![BoxShadow {
                color: gpui::black().opacity(0.06),
                offset: point(px(0.0), px(2.0)),
                blur_radius: px(8.0),
                spread_radius: px(0.0),
                inset: false,
            }];

            // Edit-mode transparent titlebar drag region + compact top-right controls cluster.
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
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(ui.text_2)
                                .child("Telluma"),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(32.0))
                        .right(px(36.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        // Undo / Redo pill group
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .p(px(2.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow.clone())
                                .child(
                                    div()
                                        .id("toolbar-undo-btn")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(if can_undo { 1.0 } else { 0.35 })
                                        .cursor(if can_undo {
                                            CursorStyle::PointingHand
                                        } else {
                                            CursorStyle::Arrow
                                        })
                                        .when(can_undo, |el| {
                                            el.hover(move |s| s.bg(hover_bg))
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.perform_undo(cx);
                                            }),
                                        )
                                        .child(icon_undo(14.0, ui.text)),
                                )
                                .child(
                                    div()
                                        .id("toolbar-redo-btn")
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(if can_redo { 1.0 } else { 0.35 })
                                        .cursor(if can_redo {
                                            CursorStyle::PointingHand
                                        } else {
                                            CursorStyle::Arrow
                                        })
                                        .when(can_redo, |el| {
                                            el.hover(move |s| s.bg(hover_bg))
                                        })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.perform_redo(cx);
                                            }),
                                        )
                                        .child(icon_redo(14.0, ui.text)),
                                ),
                        )
                        // Zoom (- / % / +) pill group
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .p(px(2.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow)
                                .child(
                                    div()
                                        .id("toolbar-zoom-out")
                                        .w(px(26.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.zoom_by_step(0.8, window, cx);
                                            }),
                                        )
                                        .child(icon_minus(13.0, ui.text)),
                                )
                                .child(
                                    div()
                                        .id("toolbar-zoom-fit")
                                        .h(px(28.0))
                                        .px(px(6.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .font_family(self.template.fonts.mono)
                                        .text_size(px(11.5))
                                        .text_color(ui.text_2)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.on_fit_to_window(&FitToWindow, window, cx);
                                            }),
                                        )
                                        .child(format!("{zoom_percent}%")),
                                )
                                .child(
                                    div()
                                        .id("toolbar-zoom-in")
                                        .w(px(26.0))
                                        .h(px(28.0))
                                        .rounded(px(7.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.zoom_by_step(1.25, window, cx);
                                            }),
                                        )
                                        .child(icon_plus(13.0, ui.text)),
                                ),
                        )
                        // Play button (32x32 accent)
                        .child(
                            div()
                                .id("titlebar-play-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(8.0))
                                .bg(accent)
                                .shadow(vec![BoxShadow {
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
                        ),
                );

            // Left vertically-centered creation tool strip.
            let weak_tool = cx.entity().downgrade();
            root = root.child(render_tool_strip(
                self.editor.tool,
                &self.ui_theme,
                move |tool, _window, cx| {
                    let _ = weak_tool.update(cx, |view, cx| {
                        view.set_edit_tool(tool, cx);
                    });
                },
            ));

            // Dark floating selection toolbar (hidden while dragging, wiring, panning, or menu open).
            if let Some(toolbar) = self.build_floating_toolbar(cam, viewport, cx) {
                root = root.child(toolbar);
            }

            // Floating popup / right-click context menu (clamped inside viewport).
            if let Some(menu) = self.active_menu {
                let (anchor, entries) = self.build_active_menu_entries(menu, cx);
                root = root.child(render_popup_menu(anchor, viewport, entries, &self.ui_theme));
            }
        }

        // 7. Lightweight bottom-center toast notification (e.g. "已撤销" / "已重做").
        if let Some(msg) = &self.toast_message {
            let bottom_offset = if is_playing { 96.0 } else { 28.0 };
            root = root.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(bottom_offset))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded_full()
                            .bg(self.ui_theme.toolbar_dark.opacity(0.92))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(gpui::white())
                            .child(msg.clone()),
                    ),
            );
        }

        root
    }
}

fn resize_cursor(handle: ResizeHandle) -> CursorStyle {
    match handle {
        ResizeHandle::NorthWest | ResizeHandle::SouthEast => CursorStyle::ResizeUpLeftDownRight,
        ResizeHandle::NorthEast | ResizeHandle::SouthWest => CursorStyle::ResizeUpRightDownLeft,
        ResizeHandle::East | ResizeHandle::West => CursorStyle::ResizeLeftRight,
        ResizeHandle::North | ResizeHandle::South => CursorStyle::ResizeUpDown,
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
