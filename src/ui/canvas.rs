//! Infinite canvas viewport supporting both edit mode and playback mode, with GPU-tiled
//! dot-grid background, unified Retina card surfaces, Bezier edges, edit selection & snapping,
//! smooth camera flight, and playback HUD.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, BoxShadow, ClipboardEntry, Context, Corners, CursorStyle, Entity, ExternalPaths,
    FocusHandle, Focusable, FontWeight, Hsla, ImageFormat, KeyBinding, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, PathPromptOptions,
    PinchEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta, ScrollEvent, Subscription, Task,
    Window, WindowControlArea, actions, canvas, div, fill, point, prelude::*, px, size,
};
use image::{Frame, RgbaImage};

use crate::engine::{
    AlignAxis, AssetStore, BoardStore, Camera, CameraTransition, CodeSpan,
    DRAG_MOVE_THRESHOLD_SCREEN_PX, DistributeAxis, DocumentSession, EditTool, EdgeGeometry,
    EdgePlayVisual, EditorState, EscapeOutcome, HitTarget, HtmlExportOptions,
    PORT_DRAG_THRESHOLD_SCREEN_PX, PastedTextKind, PlayerState, Point2, Rect, ResizeHandle,
    Selectable, Size2, SnapGuide, active_port_source, classify_pasted_text, compute_align_deltas,
    compute_distribute_deltas, compute_edges, compute_resize_snap, compute_resized_rect,
    compute_snap, default_documents_dir, default_free_for_tool, default_node_for_tool,
    display_name_from_path, ensure_html_extension, ensure_telluma_extension, expand_item_group,
    highlight_code_lines, hit_test, is_draft_path, is_supported_image_extension, load_archive,
    lock_group_anchor_node, lock_group_bounds, node_port_world_pos, point_in_rotated_rect,
    rename_board_file_for, save_archive, selection_shared_group, suggested_html_filename_for,
    write_board_html,
};
use crate::i18n::Lang;
use crate::model::{
    Board, Corner, EdgeId, FreeContent, FreeId, Node, NodeContent, NodeId, Side, SignatureLayout,
    SignaturePlatform, StyleId, TemplateId, TextSize, ThemeMode,
};
use crate::platform;
use crate::theme::{Template, UiTheme};

use super::app_state::{
    ToggleShortcuts, current_lang, current_ui_theme, global_settings, global_ui_theme,
    open_settings_window, refresh_ui_theme, toggle_app_appearance,
};
use super::card_cache::{CardTextureCache, HIGH_ZOOM_THRESHOLD, RasterTier};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::edit_chrome::{
    FloatingToolbarKind, MenuEntry, ToolbarCallbacks, render_empty_canvas_hint,
    render_floating_toolbar, render_popup_menu, render_tool_strip,
};
use super::icons::{
    decode_icon_file, icon_close, icon_minus, icon_moon, icon_platform, icon_play, icon_plus,
    icon_redo, icon_settings, icon_sun, icon_undo, render_icon_image,
};
use super::inline_editor::{
    InlineEditFields, InlineEditSession, make_inline_field_config, markdown_card_metrics,
    render_inline_editor,
};
use super::node::{
    PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer,
    render_ports_layer, render_resize_affordance_layer, render_snap_guides_layer,
    render_wire_preview_layer,
};
use super::order_panel::{
    ORDER_DRAG_THRESHOLD_PX, ORDER_PANEL_LEFT, ORDER_PANEL_WIDTH, OrderDragKind, OrderDragState,
    OrderDropTarget, OrderEditTarget, OrderPanelCallbacks, OrderPanelLayout,
    TOOL_STRIP_LEFT_CLOSED, TOOL_STRIP_LEFT_OPEN, render_order_drag_ghost, render_order_panel,
    render_order_toggle_pill, render_revisit_pick_cursor,
};
use super::play_anim::PlayAnimState;
use super::play_hud::{HudCallbacks, render_play_chapter_progress, render_play_hud};
use super::settings_window::SettingsTab;
use super::text_field::{
    EnterMode, TextField, TextFieldConfig, TextFieldEvent, register_text_field_keybindings,
};
use super::thumbnail::render_board_thumbnail_png;

/// Number of dots per side in the pre-baked Retina GPU tile (`12 × 12 = 144` dots per sprite).
const TILE_DOT_COUNT: u32 = 12;
/// Texture pixels per dot cell (`12 × 64 = 768 × 768` texture for sharp Retina rendering).
const TILE_CELL_PX: u32 = 64;
/// Above this screen-space dot spacing, draw crisp vector quads instead of upscaling the tile.
const VECTOR_DOT_SPACING_THRESHOLD: f32 = 36.0;
/// Bottom trigger zone height (px) that reveals the playback HUD when the pointer enters.
const HUD_TRIGGER_BOTTOM_PX: f32 = 54.0;
/// Duration (seconds) a lightweight bottom status toast stays visible.
const TOAST_DURATION_SECS: f64 = 1.6;
/// Debounce delay (seconds) after the last edit before autosaving to disk (`docs/app-shell.md`).
const AUTOSAVE_DEBOUNCE_SECS: f64 = 1.0;
/// Maximum interval (seconds) during continuous edits before forcing an autosave flush.
const AUTOSAVE_MAX_DELAY_SECS: f64 = 10.0;

actions!(
    canvas,
    [
        NewBoard,
        OpenBoard,
        SaveBoard,
        SaveBoardAs,
        RenameBoard,
        ExportHtml,
        ZoomIn,
        ZoomOut,
        FitToWindow,
        PlayFromStart,
        PlayFromSelected,
        ResizeMax16By9,
        ToggleFullscreen,
        EditUndo,
        EditRedo,
        EditPaste,
        EditDelete,
        SelectAll,
        EditEscape,
        EditText,
        ToolSelect,
        ToolText,
        ToolImage,
        ToolCode,
        ToolSticky,
        ConnectSelected,
        MergeSelectedStep,
        ToggleLockGroup,
        UnlockGroup,
        ToggleOrderPanel,
        PlayNext,
        PlayPrev,
        PlayHome,
        PlayEnd,
        PlayEscape,
    ]
);

/// Register all canvas edit, inline text-field, and playback keybindings on the GPUI application.
pub fn register_canvas_keybindings(cx: &mut App) {
    register_text_field_keybindings(cx);
    cx.bind_keys([
        // Shared file & window shortcuts
        KeyBinding::new("cmd-n", NewBoard, Some("Canvas")),
        KeyBinding::new("cmd-o", OpenBoard, Some("Canvas")),
        KeyBinding::new("cmd-s", SaveBoard, Some("Canvas")),
        KeyBinding::new("shift-cmd-s", SaveBoardAs, Some("Canvas")),
        KeyBinding::new("shift-cmd-e", ExportHtml, Some("Canvas")),
        KeyBinding::new("alt-cmd-r", ResizeMax16By9, Some("Canvas")),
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
        KeyBinding::new("cmd-v", EditPaste, Some("Edit")),
        KeyBinding::new("cmd-a", SelectAll, Some("Edit")),
        KeyBinding::new("backspace", EditDelete, Some("Edit")),
        KeyBinding::new("delete", EditDelete, Some("Edit")),
        KeyBinding::new("escape", EditEscape, Some("Edit")),
        KeyBinding::new("enter", EditText, Some("Edit")),
        KeyBinding::new("v", ToolSelect, Some("Edit")),
        KeyBinding::new("t", ToolText, Some("Edit")),
        KeyBinding::new("i", ToolImage, Some("Edit")),
        KeyBinding::new("c", ToolCode, Some("Edit")),
        KeyBinding::new("s", ToolSticky, Some("Edit")),
        KeyBinding::new("l", ConnectSelected, Some("Edit")),
        KeyBinding::new("g", MergeSelectedStep, Some("Edit")),
        KeyBinding::new("cmd-g", ToggleLockGroup, Some("Edit")),
        KeyBinding::new("shift-cmd-g", UnlockGroup, Some("Edit")),
        KeyBinding::new("cmd-\\", ToggleOrderPanel, Some("Edit")),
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
    f_down: bool,
    f_hold_triggered: bool,
    f_hold_task: Option<Task<()>>,
    hovering_clickable_node: bool,
}

/// Decoded GPU texture + natural pixel dimensions for one embedded `.telluma` image asset.
#[derive(Clone)]
struct DecodedAssetImage {
    image: Arc<RenderImage>,
    pixel_w: u32,
    pixel_h: u32,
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
    /// Active inline text-editing session (mounted over one card, free label/frame, or edge pill).
    inline_edit: Option<InlineEditSession>,
    /// Whether the collapsible left Playback Order panel (`⌘\`) is open.
    /// Also controls whether playback step badges appear on canvas cards.
    order_panel_open: bool,
    /// Active pointer-driven drag gesture inside the playback order panel.
    order_drag: Option<OrderDragState>,
    /// Active inline rename editor inside the playback order panel (step name or chapter title).
    order_edit: Option<(OrderEditTarget, Entity<TextField>, Vec<Subscription>)>,
    /// When `Some(after_step)`, the user is picking an earlier card/step to insert as a revisit
    /// step immediately after `after_step`.
    revisit_pick_after: Option<usize>,
    /// Eligible canvas card currently hovered during revisit target picking.
    revisit_hover_node: Option<NodeId>,
    /// Captured live screen-space bounds of rows & chips inside the playback order panel.
    order_layout: Rc<RefCell<OrderPanelLayout>>,
    /// Active alignment snap guide lines while dragging or resizing.
    snap_guides: Vec<SnapGuide>,
    /// Embedded image bytes for the open `.telluma` archive.
    assets: AssetStore,
    /// Decoded GPU textures for embedded image assets (keyed by `assets/<sha256>.<ext>`).
    decoded_images: HashMap<String, DecodedAssetImage>,
    /// Natural pixel dimensions `(w, h)` of decoded image assets (drives aspect-ratio layout).
    image_dims: HashMap<String, (u32, u32)>,
    /// Most recent pointer position in screen coordinates (used as `⌘V` paste anchor).
    last_pointer_screen: Option<Point<Pixels>>,
    /// Persistence state for the open document (file path, draft flag, saved revision).
    doc_session: DocumentSession,
    /// Timestamp when the current unsaved edit streak began (enforces the 10s autosave ceiling).
    dirty_since: Option<Instant>,
    /// Revision tag for which an autosave debounce timer was last scheduled.
    last_autosave_scheduled_rev: u64,
    /// Active 1-second debounce autosave timer.
    _autosave_timer: Option<Task<()>>,
    /// Active async file Open/Save dialog task (keeps receiver alive while modal is open).
    _file_dialog_task: Option<Task<()>>,
    /// Transient bottom-center status toast (e.g. `"已撤销"`, `"已重做"`).
    toast_message: Option<String>,
    _toast_timer: Option<Task<()>>,
    /// Active inline board-title rename field mounted inside the top titlebar.
    title_rename_field: Option<(Entity<TextField>, Vec<Subscription>)>,
    /// Whether the per-canvas signature settings popover is open (edit mode only).
    signature_popover_open: bool,
    /// Whether the centered keyboard-shortcuts cheatsheet overlay (`⌘/`) is open.
    shortcuts_modal_open: bool,
    /// Whether the single-file HTML presentation export modal (`⇧⌘E`) is open.
    export_modal_open: bool,
    /// Export modal toggle: include creator signature snapshot in exported HTML.
    export_include_signature: bool,
    /// Export modal toggle: automatically open exported HTML in the system default browser.
    export_open_in_browser: bool,
    /// Decoded custom logo textures referenced by global `AppSettings::signature`.
    signature_custom_icons: HashMap<PathBuf, Arc<RenderImage>>,
    /// Active UI language observed on last render (triggers placeholder & untitled title refresh).
    last_lang: Lang,
    /// Active theme mode observed on last cache sync (triggers GPU card texture rebake on Light ↔ Dark).
    last_theme_mode: ThemeMode,
    /// Live subscription to global `SettingsStore` so signature edits reflect immediately.
    _settings_sub: Option<Subscription>,
    /// Live subscription to OS accent-color [`UiThemeStore`].
    _theme_sub: Option<Subscription>,
    /// Window lifecycle observers (e.g. restore cursor when window deactivates in Play mode).
    _window_subs: Vec<Subscription>,
    /// Present when playback mode is active.
    play: Option<PlayRuntime>,
}

impl CanvasView {
    pub fn new(board: Board, cx: &mut Context<Self>) -> Self {
        let session = DocumentSession::new_draft(0, None);
        Self::new_with_session(board, AssetStore::new(), session, cx)
    }

    pub fn new_with_session(
        board: Board,
        assets: AssetStore,
        mut doc_session: DocumentSession,
        cx: &mut Context<Self>,
    ) -> Self {
        let lang = current_lang(cx);
        let ui_theme = current_ui_theme(cx);
        let template = Template::resolve(board.template, ui_theme.mode);
        let dot_tile = build_dot_grid_tile(template.dot_color);
        let store = BoardStore::new(board);
        let highlight_cache = build_highlight_cache(store.board());
        let mut card_cache = CardTextureCache::new();
        card_cache.set_lang(lang);
        let image_dims = HashMap::new();
        let node_rects_cache =
            card_cache.node_rects(store.board(), &template, &highlight_cache, &image_dims);
        let edge_cache = compute_edges(store.board(), &node_rects_cache);
        let caches_rev = store.revision();
        doc_session.saved_revision = caches_rev;

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            store,
            template,
            ui_theme,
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
            inline_edit: None,
            order_panel_open: false,
            order_drag: None,
            order_edit: None,
            revisit_pick_after: None,
            revisit_hover_node: None,
            order_layout: Rc::new(RefCell::new(OrderPanelLayout::default())),
            snap_guides: Vec::new(),
            assets,
            decoded_images: HashMap::new(),
            image_dims,
            last_pointer_screen: None,
            doc_session,
            dirty_since: None,
            last_autosave_scheduled_rev: caches_rev,
            _autosave_timer: None,
            _file_dialog_task: None,
            toast_message: None,
            _toast_timer: None,
            title_rename_field: None,
            signature_popover_open: false,
            shortcuts_modal_open: false,
            export_modal_open: false,
            export_include_signature: true,
            export_open_in_browser: true,
            signature_custom_icons: HashMap::new(),
            last_lang: lang,
            last_theme_mode: ui_theme.mode,
            _settings_sub: None,
            _theme_sub: None,
            _window_subs: Vec::new(),
            play: None,
        };
        if let Some(settings_store) = global_settings(cx) {
            let sub = cx.observe(&settings_store, |this, _, cx| {
                this.sync_signature_custom_icons(cx);
                if this.play.is_some() {
                    let always_hide = global_settings(cx)
                        .is_some_and(|s| s.read(cx).settings().playback.always_hide_cursor);
                    platform::set_cursor_always_hidden(always_hide);
                }
                cx.notify();
            });
            view._settings_sub = Some(sub);
        }
        if let Some(theme_store) = global_ui_theme(cx) {
            let sub = cx.observe(&theme_store, |this, store, cx| {
                let next_ui = store.read(cx).theme();
                let mode_changed = this.template.mode != next_ui.mode;
                this.ui_theme = next_ui;
                if mode_changed {
                    let tpl_id = this.store.board().template;
                    this.template = Template::resolve(tpl_id, next_ui.mode);
                    this.dot_tile = build_dot_grid_tile(this.template.dot_color);
                }
                if let Some((field, _)) = &this.title_rename_field {
                    field.update(cx, |f, cx| {
                        f.update_colors(
                            next_ui.text,
                            next_ui.text_3,
                            next_ui.accent,
                            next_ui.control_bg,
                            next_ui.accent,
                            cx,
                        );
                    });
                }
                if let Some((_, field, _)) = &this.order_edit {
                    field.update(cx, |f, cx| {
                        f.update_colors(
                            next_ui.text,
                            next_ui.text_3,
                            next_ui.accent,
                            next_ui.control_bg,
                            next_ui.accent,
                            cx,
                        );
                    });
                }
                cx.notify();
            });
            view._theme_sub = Some(sub);
        }
        view.sync_signature_custom_icons(cx);
        view
    }

    /// Toggle the centered keyboard-shortcuts cheatsheet overlay (`⌘/` or `帮助 › 快捷键`).
    pub fn toggle_shortcuts_modal(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.active_menu = None;
        self.signature_popover_open = false;
        self.export_modal_open = false;
        self.shortcuts_modal_open = !self.shortcuts_modal_open;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();
    }

    fn on_toggle_shortcuts(
        &mut self,
        _: &ToggleShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_shortcuts_modal(window, cx);
    }

    /// Pre-bake all board cards, free labels, frame titles, and edge labels at `Standard (2x)`
    /// right before entering playback so long-distance camera flights never hitch on first pass.
    fn prewarm_standard_textures(&mut self) {
        let board = self.store.board();
        for node in &board.nodes {
            let _ = self.card_cache.get_or_bake_card(
                node,
                RasterTier::Standard,
                &self.template,
                &self.highlight_cache,
                &self.image_dims,
            );
        }
        for free in &board.frees {
            match &free.content {
                FreeContent::Frame { title } if !title.is_empty() => {
                    let _ = self.card_cache.get_or_bake_label(
                        title,
                        false,
                        13.0,
                        FontWeight::MEDIUM,
                        1.35,
                        self.template.frame_label_text,
                        RasterTier::Standard,
                    );
                }
                FreeContent::Label { text } if !text.is_empty() => {
                    let _ = self.card_cache.get_or_bake_label(
                        text,
                        false,
                        self.template.free_label_size,
                        FontWeight::MEDIUM,
                        1.35,
                        self.template.free_label_text,
                        RasterTier::Standard,
                    );
                }
                _ => {}
            }
        }
        for edge in &board.edges {
            if !edge.label.is_empty() {
                let _ = self.card_cache.get_or_bake_label(
                    &edge.label,
                    false,
                    14.0,
                    FontWeight::MEDIUM,
                    1.35,
                    self.template.frame_label_text,
                    RasterTier::Standard,
                );
            }
        }
    }

    /// Attach window-scoped observers (cursor safety on activation & live OS appearance changes).
    pub fn attach_window_observers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.observe_window_activation(window, |this, window, cx| {
            this.sync_play_cursor_visibility(window, cx);
        });
        self._window_subs.push(sub);
        let appearance_sub = window.observe_window_appearance(|_, cx| {
            refresh_ui_theme(cx);
        });
        self._window_subs.push(appearance_sub);
    }

    fn playback_always_hide_cursor(&self, cx: &App) -> bool {
        global_settings(cx).is_some_and(|s| s.read(cx).settings().playback.always_hide_cursor)
    }

    fn sync_play_cursor_visibility(&self, window: &Window, cx: &App) {
        let hide = self.play.is_some()
            && !self.shortcuts_modal_open
            && !self.export_modal_open
            && window.is_window_active()
            && self.playback_always_hide_cursor(cx);
        platform::set_cursor_always_hidden(hide);
    }

    fn on_keyboard_play_flip(&self, cx: &App) {
        if !self.playback_always_hide_cursor(cx) {
            platform::hide_cursor_until_mouse_moves();
        }
    }

    /// Decode any custom logo files referenced by global `AppSettings::signature` into GPU cache.
    fn sync_signature_custom_icons(&mut self, cx: &mut Context<Self>) {
        let Some(store) = global_settings(cx) else {
            return;
        };
        let items = store.read(cx).settings().signature.items.clone();
        let svg_renderer = cx.svg_renderer();
        for item in &items {
            let Some(path) = &item.custom_icon else {
                continue;
            };
            if self.signature_custom_icons.contains_key(path) {
                continue;
            }
            if let Some(img) = decode_icon_file(path, svg_renderer.clone()) {
                self.signature_custom_icons.insert(path.clone(), img);
            }
        }
    }

    /// Begin inline renaming the board title right inside the top titlebar.
    fn start_title_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.signature_popover_open = false;

        let lang = current_lang(cx);
        let current = self.doc_session.display_title_for(lang);
        let ui = self.ui_theme;
        let cfg = TextFieldConfig {
            placeholder: lang.canvas_rename_placeholder().into(),
            multiline: false,
            enter_mode: EnterMode::EmitEvent,
            tab_spaces: None,
            font_family: ".SystemUIFont",
            font_size_px: 13.0,
            font_weight: FontWeight::MEDIUM,
            line_height_ratio: 1.3,
            text_color: ui.text,
            placeholder_color: ui.text_3,
            accent_color: ui.accent,
            borderless: false,
            field_bg: ui.control_bg,
            field_border: ui.accent,
            wrap_width_px: None,
            markdown_theme: None,
        };
        let field = cx.new(|cx| {
            let mut tf = TextField::new(current, cfg, cx);
            tf.select_all(cx);
            tf
        });
        let sub = cx.subscribe_in(&field, window, |this, _tf, ev, window, cx| match ev {
            TextFieldEvent::SubmitEnter => {
                this.commit_title_rename(window, cx);
            }
            TextFieldEvent::CommitEdit => {
                this.cancel_title_rename(window, cx);
            }
            TextFieldEvent::Changed(_) => {}
        });
        let fh = field.focus_handle(cx);
        self.title_rename_field = Some((field, vec![sub]));
        window.focus(&fh, cx);
        cx.notify();
    }

    fn cancel_title_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_rename_field.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn commit_title_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((field, _subs)) = self.title_rename_field.take() else {
            return false;
        };
        window.focus(&self.focus_handle, cx);
        let lang = current_lang(cx);
        let raw = field.read(cx).text().trim().to_string();
        if raw.is_empty() || raw == self.doc_session.display_title_for(lang) {
            cx.notify();
            return true;
        }

        if self.doc_session.is_draft {
            self.doc_session.draft_label = Some(raw.clone());
            window.set_window_title(&raw);
            if self.doc_session.written_to_disk
                && let Some(store) = global_settings(cx)
            {
                let draft_path = self.doc_session.path.clone();
                let new_label = raw.clone();
                store.update(cx, |s, cx| {
                    s.update_and_save(cx, |cfg| {
                        cfg.update_draft_label(&draft_path, new_label);
                    });
                });
            }
            self.show_toast(lang.toast_renamed(&raw), cx);
            cx.notify();
            return true;
        }

        // Flush any dirty edits before renaming the backing `.telluma` file on disk.
        self.flush_current_before_switch(cx);
        let old_path = self.doc_session.path.clone();
        match rename_board_file_for(&old_path, &raw, lang) {
            Ok(new_path) => {
                let new_title = display_name_from_path(&new_path);
                self.doc_session.path = new_path.clone();
                window.set_window_title(&new_title);
                if let Some(store) = global_settings(cx) {
                    let title_for_recent = new_title.clone();
                    store.update(cx, |s, cx| {
                        s.update_and_save(cx, |cfg| {
                            cfg.rename_recent_file(&old_path, new_path, title_for_recent);
                        });
                    });
                }
                self.show_toast(lang.toast_renamed(&new_title), cx);
            }
            Err(err) => {
                self.show_toast(err, cx);
            }
        }
        cx.notify();
        true
    }

    fn on_rename_board(&mut self, _: &RenameBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.start_title_rename(window, cx);
    }

    fn on_select_all(&mut self, _: &SelectAll, _window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some()
            || self.inline_edit.is_some()
            || self.title_rename_field.is_some()
            || self.order_edit.is_some()
        {
            return;
        }
        self.active_menu = None;
        self.signature_popover_open = false;
        let items: Vec<Selectable> = self
            .store
            .board()
            .nodes
            .iter()
            .map(|n| Selectable::Node(n.id))
            .chain(self.store.board().frees.iter().map(|f| Selectable::Free(f.id)))
            .collect();
        self.editor.select_many(items);
        cx.notify();
    }

    /// Render the screen-corner creator signature watermark (and in Edit mode, its clickable
    /// per-canvas visibility & corner override popover).
    fn render_signature_overlay(&self, is_playing: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let sig_settings = global_settings(cx)?.read(cx).settings().signature.clone();
        let active_items: Vec<_> = sig_settings
            .items
            .iter()
            .filter(|i| i.enabled && (!i.name.trim().is_empty() || !i.handle.trim().is_empty()))
            .collect();
        if active_items.is_empty() {
            return None;
        }

        let board_sig = self.store.board().signature;
        if is_playing && !board_sig.visible {
            return None;
        }

        let corner = board_sig.position.unwrap_or(sig_settings.default_position);
        let (font_px, icon_px, item_gap) = match sig_settings.size {
            TextSize::S => (12.0_f32, 15.0_f32, 10.0_f32),
            TextSize::M => (13.5_f32, 17.0_f32, 12.0_f32),
            TextSize::L => (15.5_f32, 20.0_f32, 14.0_f32),
        };
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let tmpl = &self.template;
        let ink = tmpl.card_style(&StyleId::default()).text;
        let sub_ink = tmpl.card_style(&StyleId::default()).tag;

        // Build the signature items stack (column by default, or horizontal row per Settings).
        let is_column = sig_settings.layout == SignatureLayout::Column;
        let icon_slot_w = (icon_px * 1.40).round();
        let has_any_icon = active_items.iter().any(|it| match it.platform {
            SignaturePlatform::TextOnly => false,
            SignaturePlatform::Custom => it
                .custom_icon
                .as_ref()
                .is_some_and(|p| self.signature_custom_icons.contains_key(p)),
            _ => true,
        });
        let mut badge_row = div()
            .id("canvas-signature-overlay")
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .flex();
        badge_row = if is_column {
            badge_row
                .flex_col()
                .items_start()
                .gap(px((item_gap * 0.55).max(5.0)))
        } else {
            badge_row.flex_row().items_center().gap(px(item_gap))
        };

        if !is_playing {
            let pill_bg = ui.canvas_pill_bg;
            badge_row = badge_row
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(pill_bg))
                .when(self.signature_popover_open, |el| {
                    el.bg(ui.panel.opacity(0.92))
                        .border_1()
                        .border_color(ui.border)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.active_menu = None;
                        this.signature_popover_open = !this.signature_popover_open;
                        cx.notify();
                    }),
                );
        }

        if board_sig.visible {
            for it in &active_items {
                let mut item_el = div().flex().flex_row().items_center().gap(px(6.0));
                let icon_opt = if it.platform == SignaturePlatform::Custom {
                    it.custom_icon
                        .as_ref()
                        .and_then(|p| self.signature_custom_icons.get(p))
                        .cloned()
                        .map(|img| render_icon_image(img, icon_px))
                } else if it.platform != SignaturePlatform::TextOnly {
                    Some(icon_platform(it.platform, icon_px))
                } else {
                    None
                };
                if is_column && has_any_icon {
                    let mut slot = div()
                        .w(px(icon_slot_w))
                        .h(px(icon_px))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center();
                    if let Some(icon) = icon_opt {
                        slot = slot.child(icon);
                    }
                    item_el = item_el.child(slot);
                } else if let Some(icon) = icon_opt {
                    item_el = item_el.child(icon);
                }
                if !it.name.trim().is_empty() {
                    item_el = item_el.child(
                        div()
                            .text_size(px(font_px))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ink)
                            .child(it.name.trim().to_string()),
                    );
                }
                if !it.handle.trim().is_empty() {
                    item_el = item_el.child(
                        div()
                            .text_size(px(font_px - 0.5))
                            .text_color(sub_ink)
                            .child(it.handle.trim().to_string()),
                    );
                }
                badge_row = badge_row.child(item_el);
            }
        } else {
            let lang = current_lang(cx);
            badge_row = badge_row
                .bg(ui.canvas_pill_bg)
                .border_1()
                .border_color(ui.border)
                .text_size(px(12.0))
                .text_color(ui.text_3)
                .child(lang.sig_hidden_badge());
        }

        // Compute screen-corner anchor (offset away from Edit-mode toolbars; crisp 22px in Play).
        let left_inset = if !is_playing && self.order_panel_open {
            ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 16.0
        } else {
            24.0
        };
        let top_inset = if is_playing {
            22.0
        } else {
            match corner {
                Corner::TopLeft => 92.0,
                Corner::TopRight => 76.0,
                _ => 22.0,
            }
        };
        let mut container = div().absolute().flex().flex_col().gap(px(8.0));
        container = match corner {
            Corner::BottomLeft => container.left(px(left_inset)).bottom(px(20.0)).items_start(),
            Corner::BottomRight => container.right(px(24.0)).bottom(px(20.0)).items_end(),
            Corner::TopLeft => container.left(px(left_inset)).top(px(top_inset)).items_start(),
            Corner::TopRight => container.right(px(24.0)).top(px(top_inset)).items_end(),
        };

        // Optional Edit-mode per-canvas signature popover.
        let popover = if !is_playing && self.signature_popover_open {
            let pop_shadow = vec![BoxShadow {
                color: gpui::black().opacity(0.14),
                offset: point(px(0.0), px(8.0)),
                blur_radius: px(24.0),
                spread_radius: px(0.0),
                inset: false,
            }];

            let vis_on = board_sig.visible;
            let toggle_vis = div()
                .id("sig-pop-vis")
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .bg(if vis_on { accent } else { ui.border })
                .p(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .when(vis_on, |el| el.justify_end())
                .when(!vis_on, |el| el.justify_start())
                .cursor(CursorStyle::PointingHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.store.set_signature_visible(!vis_on);
                        this.sync_autosave(cx);
                        cx.notify();
                    }),
                )
                .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()));

            let lang = current_lang(cx);
            let pos_opts: [(&str, Option<Corner>); 5] = [
                (lang.corner_default(), None),
                (lang.corner_short_bottom_left(), Some(Corner::BottomLeft)),
                (lang.corner_short_bottom_right(), Some(Corner::BottomRight)),
                (lang.corner_short_top_left(), Some(Corner::TopLeft)),
                (lang.corner_short_top_right(), Some(Corner::TopRight)),
            ];
            let mut pos_row = div()
                .w_full()
                .p(px(2.0))
                .rounded(px(8.0))
                .bg(ui.window_bg)
                .flex()
                .flex_row()
                .gap(px(2.0));
            for (idx, (lbl, pos_opt)) in pos_opts.into_iter().enumerate() {
                let active = board_sig.position == pos_opt;
                pos_row = pos_row.child(
                    div()
                        .id(("sig-pop-pos", idx))
                        .flex_1()
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor(CursorStyle::PointingHand)
                        .when(active, |el| el.bg(ui.control_bg).text_color(accent))
                        .when(!active, |el| el.text_color(ui.text_2))
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.store.set_signature_position(pos_opt);
                                this.sync_autosave(cx);
                                cx.notify();
                            }),
                        )
                        .child(lbl),
                );
            }

            Some(
                div()
                    .id("canvas-signature-popover")
                    .w(px(252.0))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(pop_shadow)
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui.text)
                                    .child(lang.sig_popover_show_on_board()),
                            )
                            .child(toggle_vis),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(ui.text_3)
                                    .child(lang.sig_popover_board_corner()),
                            )
                            .child(pos_row),
                    )
                    .child(div().w_full().h(px(1.0)).bg(ui.separator))
                    .child(
                        div()
                            .id("sig-pop-edit-global")
                            .h(px(28.0))
                            .px(px(8.0))
                            .rounded(px(7.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(hover_bg))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(accent)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.signature_popover_open = false;
                                    open_settings_window(SettingsTab::Signature, cx);
                                    cx.notify();
                                }),
                            )
                            .child(lang.sig_popover_edit_content()),
                    ),
            )
        } else {
            None
        };

        let is_bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
        if is_bottom {
            if let Some(pop) = popover {
                container = container.child(pop);
            }
            container = container.child(badge_row);
        } else {
            container = container.child(badge_row);
            if let Some(pop) = popover {
                container = container.child(pop);
            }
        }

        Some(container)
    }

    /// Render the centered keyboard-shortcuts cheatsheet modal (`⌘/` or `帮助 › 快捷键一览`).
    fn render_shortcuts_overlay(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let ui = self.ui_theme;
        let hover_bg = ui.hover;
        let modal_shadow = vec![BoxShadow {
            color: gpui::black().opacity(0.20),
            offset: point(px(0.0), px(18.0)),
            blur_radius: px(48.0),
            spread_radius: px(0.0),
            inset: false,
        }];

        let render_section = |title: &'static str, rows: &[(&'static str, &'static str)]| {
            let mut col = div().flex().flex_col().gap(px(7.0)).child(
                div()
                    .mb(px(2.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ui.text_3)
                    .child(title),
            );
            for (label, keys) in rows {
                col = col.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(ui.text)
                                .child(*label),
                        )
                        .child(
                            div()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(ui.window_bg)
                                .border_1()
                                .border_color(ui.border)
                                .font_family(self.template.fonts.mono)
                                .text_size(px(11.0))
                                .text_color(ui.text_2)
                                .flex_shrink_0()
                                .child(*keys),
                        ),
                );
            }
            col
        };

        let lang = current_lang(cx);
        let edit_rows: [(&str, &str); 10] = [
            (lang.sc_select_tool(), "V"),
            (lang.sc_new_cards(), "T / I / C / S"),
            (lang.sc_edit_card(), "⏎ (⌘⏎)"),
            (lang.sc_connect_order(), "L"),
            (lang.sc_group_step(), "G"),
            (lang.sc_lock_group(), "⌘G / ⇧⌘G"),
            (lang.sc_smart_paste(), "⌘V"),
            (lang.sc_undo_redo(), "⌘Z / ⇧⌘Z"),
            (lang.sc_select_all_delete(), "⌘A / ⌫"),
            (lang.sc_disable_snap(), lang.sc_hold_cmd()),
        ];

        let play_rows: [(&str, &str); 8] = [
            (lang.sc_play_start(), "⌘⏎"),
            (lang.sc_play_selected(), "⌥⌘⏎"),
            (lang.sc_next_step(), lang.sc_next_step_keys()),
            (lang.sc_prev_step(), "← / ⌫"),
            (lang.sc_toggle_overview(), lang.sc_tap_f()),
            (lang.sc_hold_overview(), lang.sc_hold_f()),
            (lang.sc_home_end(), "Home / End"),
            (lang.sc_exit_play(), "Esc"),
        ];

        let view_rows: [(&str, &str); 6] = [
            (lang.sc_zoom(), "⌘+ / ⌘−"),
            (lang.sc_fit_all(), "⇧1"),
            (lang.sc_toggle_order(), "⌘\\"),
            (lang.sc_max_16_9(), "⌥⌘R"),
            (lang.sc_fullscreen(), "⌃⌘F"),
            (lang.sc_toggle_shortcuts(), "⌘/"),
        ];

        let file_rows: [(&str, &str); 8] = [
            (lang.sc_new_board(), "⌘N"),
            (lang.sc_open_board(), "⌘O"),
            (lang.sc_save_as(), "⌘S / ⇧⌘S"),
            (lang.sc_export_html(), "⇧⌘E"),
            (lang.sc_close_window(), "⌘W"),
            (lang.menu_welcome(), "⇧⌘H"),
            (lang.sc_open_settings(), "⌘,"),
            (lang.sc_quit(), "⌘Q"),
        ];

        div()
            .id("shortcuts-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(ui.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.shortcuts_modal_open = false;
                    this.sync_play_cursor_visibility(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("shortcuts-modal-card")
                    .w(px(740.0))
                    .max_w(px(740.0))
                    .rounded(px(14.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(modal_shadow)
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .px(px(22.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text)
                                            .child(lang.shortcuts_modal_title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(5.0))
                                            .bg(ui.window_bg)
                                            .border_1()
                                            .border_color(ui.border)
                                            .font_family(self.template.fonts.mono)
                                            .text_size(px(11.0))
                                            .text_color(ui.text_3)
                                            .child("⌘/"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("shortcuts-modal-close")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.shortcuts_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_close(14.0, ui.text_2)),
                            ),
                    )
                    // 2x2 Grid Body
                    .child(
                        div()
                            .p(px(22.0))
                            .flex()
                            .flex_col()
                            .gap(px(20.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(28.0))
                                    .child(div().flex_1().child(render_section(lang.shortcuts_sec_edit(), &edit_rows)))
                                    .child(div().w(px(1.0)).bg(ui.separator))
                                    .child(div().flex_1().child(render_section(lang.shortcuts_sec_play(), &play_rows))),
                            )
                            .child(div().w_full().h(px(1.0)).bg(ui.separator))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(28.0))
                                    .child(div().flex_1().child(render_section(lang.shortcuts_sec_view(), &view_rows)))
                                    .child(div().w(px(1.0)).bg(ui.separator))
                                    .child(div().flex_1().child(render_section(lang.shortcuts_sec_file(), &file_rows))),
                            ),
                    ),
            )
    }

    /// 渲染单文件播放模式 HTML 导出确认弹窗（`文件 › 导出为 HTML 演示…` / `⇧⌘E`）。
    fn render_export_html_modal(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let lang = current_lang(cx);
        let ui = self.ui_theme;
        let accent = ui.accent;
        let hover_bg = ui.hover;
        let has_configured_sig = self.has_configured_signature(cx);
        let include_sig = has_configured_sig && self.export_include_signature;
        let open_browser = self.export_open_in_browser;

        let modal_shadow = vec![BoxShadow {
            color: gpui::black().opacity(0.20),
            offset: point(px(0.0), px(18.0)),
            blur_radius: px(48.0),
            spread_radius: px(0.0),
            inset: false,
        }];

        let render_switch = |id: &'static str, on: bool, enabled: bool| {
            div()
                .id(id)
                .w(px(36.0))
                .h(px(20.0))
                .rounded_full()
                .bg(if on { accent } else { ui.border })
                .p(px(2.0))
                .flex()
                .flex_row()
                .items_center()
                .when(on, |el| el.justify_end())
                .when(!on, |el| el.justify_start())
                .opacity(if enabled { 1.0 } else { 0.45 })
                .flex_shrink_0()
                .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()))
        };

        let sig_row = div()
            .id("export-opt-sig")
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(9.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .when(has_configured_sig, |el| {
                el.cursor(CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.export_include_signature = !this.export_include_signature;
                            cx.notify();
                        }),
                    )
            })
            .when(!has_configured_sig, |el| el.opacity(0.6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.export_include_sig_title()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(if has_configured_sig {
                                lang.export_include_sig_desc()
                            } else {
                                lang.export_include_sig_unconfigured()
                            }),
                    ),
            )
            .child(render_switch("export-sig-switch", include_sig, has_configured_sig));

        let open_row = div()
            .id("export-opt-open")
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(9.0))
            .bg(ui.window_bg)
            .border_1()
            .border_color(ui.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .cursor(CursorStyle::PointingHand)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.export_open_in_browser = !this.export_open_in_browser;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ui.text)
                            .child(lang.export_open_browser_title()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(ui.text_3)
                            .child(lang.export_open_browser_desc()),
                    ),
            )
            .child(render_switch("export-open-switch", open_browser, true));

        div()
            .id("export-html-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(ui.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.export_modal_open = false;
                    this.sync_play_cursor_visibility(window, cx);
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("export-html-modal-card")
                    .w(px(440.0))
                    .max_w(px(440.0))
                    .rounded(px(14.0))
                    .bg(ui.panel)
                    .border_1()
                    .border_color(ui.border)
                    .shadow(modal_shadow)
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    // Header
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(ui.text)
                                            .child(lang.export_modal_title()),
                                    )
                                    .child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(5.0))
                                            .bg(ui.window_bg)
                                            .border_1()
                                            .border_color(ui.border)
                                            .font_family(self.template.fonts.mono)
                                            .text_size(px(11.0))
                                            .text_color(ui.text_3)
                                            .child("⇧⌘E"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("export-modal-close")
                                    .w(px(26.0))
                                    .h(px(26.0))
                                    .rounded(px(7.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.export_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(icon_close(14.0, ui.text_2)),
                            ),
                    )
                    // Body
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(16.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(ui.text_2)
                                    .child(lang.export_modal_desc()),
                            )
                            .child(sig_row)
                            .child(open_row),
                    )
                    // Footer
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(12.0))
                            .border_t_1()
                            .border_color(ui.separator)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("export-modal-cancel")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .border_1()
                                    .border_color(ui.border)
                                    .text_size(px(13.0))
                                    .text_color(ui.text)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.export_modal_open = false;
                                            this.sync_play_cursor_visibility(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(lang.btn_cancel()),
                            )
                            .child(
                                div()
                                    .id("export-modal-confirm")
                                    .px(px(16.0))
                                    .py(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(accent)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(gpui::white())
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(accent.opacity(0.90)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.perform_export_html(window, cx);
                                        }),
                                    )
                                    .child(lang.btn_export()),
                            ),
                    ),
            )
    }

    fn has_configured_signature(&self, cx: &App) -> bool {
        global_settings(cx).is_some_and(|store| {
            store
                .read(cx)
                .settings()
                .signature
                .items
                .iter()
                .any(|i| i.enabled && (!i.name.trim().is_empty() || !i.handle.trim().is_empty()))
        })
    }

    /// Flush any unsaved edits before closing the window (or discard untouched untitled drafts).
    pub fn flush_before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        platform::set_cursor_always_hidden(false);
        self.commit_title_rename(window, cx);
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self._autosave_timer = None;

        if self.doc_session.should_discard_on_close() {
            if self.doc_session.written_to_disk {
                let _ = std::fs::remove_file(&self.doc_session.path);
            }
            return;
        }
        let rev = self.store.revision();
        if self.doc_session.is_dirty(rev) {
            let _ = self.persist_to_current_path(rev, cx);
        } else if self.doc_session.written_to_disk {
            self.record_session_in_settings(cx);
        }
    }

    /// Current display title for the window titlebar.
    pub fn window_title(&self) -> String {
        self.doc_session.display_title()
    }

    /// Backing `.telluma` file path when this canvas is tied to a saved document.
    pub fn document_path(&self) -> Option<&std::path::Path> {
        self.doc_session
            .written_to_disk
            .then_some(self.doc_session.path.as_path())
    }

    /// Mark this window's document as discarded so closing it won't flush deleted draft bytes back to disk.
    pub fn discard_without_saving(&mut self) {
        self._autosave_timer = None;
        self.dirty_since = None;
        self.doc_session.is_draft = true;
        self.doc_session.ever_modified = false;
        self.doc_session.written_to_disk = false;
    }

    fn record_session_in_settings(&self, cx: &mut Context<Self>) {
        let Some(store) = global_settings(cx) else {
            return;
        };
        let path = self.doc_session.path.clone();
        let is_draft = self.doc_session.is_draft;
        let draft_label = self.doc_session.draft_label.clone();
        let name = self.doc_session.display_title();
        let steps = self.store.board().steps.len();
        store.update(cx, |s, cx| {
            s.update_and_save(cx, |cfg| {
                if is_draft {
                    cfg.record_draft(path, draft_label, steps);
                } else {
                    cfg.record_recent_file(path, name, steps);
                }
            });
        });
    }

    fn persist_to_current_path(
        &mut self,
        rev: u64,
        cx: &mut Context<Self>,
    ) -> Result<(), crate::engine::StorageError> {
        let thumb = render_board_thumbnail_png(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.template,
        );
        save_archive(
            &self.doc_session.path,
            self.store.board(),
            &self.assets,
            thumb.as_deref(),
        )?;
        self.doc_session.mark_saved(rev);
        self.dirty_since = None;
        self.last_autosave_scheduled_rev = rev;
        self.record_session_in_settings(cx);
        Ok(())
    }

    /// Keep the 1s debounce / 10s max-latency autosave loop in sync with `BoardStore::revision()`.
    fn sync_autosave(&mut self, cx: &mut Context<Self>) {
        let rev = self.store.revision();
        if !self.doc_session.is_dirty(rev) || self.store.is_editing_transaction() {
            return;
        }
        self.doc_session.ever_modified = true;
        let now = Instant::now();
        let dirty_start = *self.dirty_since.get_or_insert(now);

        if now.duration_since(dirty_start).as_secs_f64() >= AUTOSAVE_MAX_DELAY_SECS {
            self._autosave_timer = None;
            if let Err(err) = self.persist_to_current_path(rev, cx) {
                let lang = current_lang(cx);
                self.show_toast(lang.toast_autosave_failed(&err.to_string()), cx);
            }
            return;
        }

        if self.last_autosave_scheduled_rev != rev {
            self.last_autosave_scheduled_rev = rev;
            self._autosave_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f64(AUTOSAVE_DEBOUNCE_SECS))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    if view.store.is_editing_transaction() {
                        return;
                    }
                    let current_rev = view.store.revision();
                    if view.doc_session.is_dirty(current_rev)
                        && let Err(err) = view.persist_to_current_path(current_rev, cx)
                    {
                        let lang = current_lang(cx);
                        view.show_toast(lang.toast_autosave_failed(&err.to_string()), cx);
                    }
                });
            }));
        }
    }

    /// Replace the active board, assets, and session in this window cleanly (used by `⌘N` / `⌘O`).
    fn load_board_into_view(
        &mut self,
        board: Board,
        assets: AssetStore,
        mut session: DocumentSession,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            self.exit_play_mode(window, cx);
        }
        self.inline_edit = None;
        self.active_menu = None;
        self.drag = None;
        self.order_drag = None;
        self.snap_guides.clear();
        self._autosave_timer = None;
        self.dirty_since = None;

        self.template = Template::resolve(board.template, self.ui_theme.mode);
        self.last_theme_mode = self.template.mode;
        self.dot_tile = build_dot_grid_tile(self.template.dot_color);
        self.store = BoardStore::new(board);
        self.assets = assets;
        for (_, decoded) in self.decoded_images.drain() {
            let _ = window.drop_image(decoded.image);
        }
        self.image_dims.clear();
        self.sync_decoded_images(cx);
        self.editor = EditorState::new();
        self.card_cache.clear(window);
        self.highlight_cache = build_highlight_cache(self.store.board());
        self.node_rects_cache = self.card_cache.node_rects(
            self.store.board(),
            &self.template,
            &self.highlight_cache,
            &self.image_dims,
        );
        self.edge_cache = compute_edges(self.store.board(), &self.node_rects_cache);
        self.caches_rev = self.store.revision();
        session.saved_revision = self.caches_rev;
        self.last_autosave_scheduled_rev = self.caches_rev;
        self.doc_session = session;

        let lang = current_lang(cx);
        let viewport = Self::viewport_size2(window);
        let fit = self.compute_fit_camera(viewport);
        self.camera.snap_to(fit);
        window.set_window_title(&self.doc_session.display_title_for(lang));
        cx.notify();
    }

    fn flush_current_before_switch(&mut self, cx: &mut Context<Self>) {
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self._autosave_timer = None;
        let rev = self.store.revision();
        if self.doc_session.ever_modified && self.doc_session.is_dirty(rev) {
            let _ = self.persist_to_current_path(rev, cx);
        } else if self.doc_session.should_discard_on_close() && self.doc_session.written_to_disk {
            let _ = std::fs::remove_file(&self.doc_session.path);
        }
    }

    fn on_new_board(&mut self, _: &NewBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        self.flush_current_before_switch(cx);
        let board = Board::empty(TemplateId::Beige);
        let session = DocumentSession::new_draft(0, None);
        self.load_board_into_view(board, AssetStore::new(), session, window, cx);
        let lang = current_lang(cx);
        self.show_toast(lang.toast_new_empty_board(), cx);
    }

    fn on_open_board(&mut self, _: &OpenBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_open_board().into()),
        });
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let load_result = load_archive(&path);
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |view, cx| match load_result {
                    Ok(archive) => {
                        let lang = current_lang(cx);
                        view.flush_current_before_switch(cx);
                        let session = if is_draft_path(&path) {
                            let label = global_settings(cx)
                                .and_then(|s| s.read(cx).settings().draft_label_for(&path));
                            DocumentSession::open_existing_draft(path, label, 0)
                        } else {
                            DocumentSession::from_file(path, 0)
                        };
                        let title = session.display_title_for(lang);
                        view.load_board_into_view(
                            archive.board,
                            archive.assets,
                            session,
                            window,
                            cx,
                        );
                        view.record_session_in_settings(cx);
                        view.show_toast(lang.toast_opened(&title), cx);
                    }
                    Err(err) => {
                        view.show_toast(err.to_string(), cx);
                    }
                });
            });
        }));
    }

    fn on_save_board(&mut self, _: &SaveBoard, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        if self.doc_session.is_draft {
            self.prompt_save_as(window, cx);
            return;
        }
        let lang = current_lang(cx);
        let rev = self.store.revision();
        match self.persist_to_current_path(rev, cx) {
            Ok(()) => self.show_toast(lang.toast_saved(), cx),
            Err(err) => self.show_toast(lang.toast_save_failed(&err.to_string()), cx),
        }
    }

    fn on_export_html(&mut self, _: &ExportHtml, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_title_rename(window, cx);
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        if self.store.board().steps.is_empty() {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_export_empty(), cx);
            return;
        }
        self.active_menu = None;
        self.signature_popover_open = false;
        self.shortcuts_modal_open = false;
        let has_sig = self.has_configured_signature(cx);
        self.export_include_signature = has_sig && self.store.board().signature.visible;
        self.export_modal_open = true;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();
    }

    fn perform_export_html(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.export_modal_open = false;
        self.sync_play_cursor_visibility(window, cx);
        cx.notify();

        let lang = current_lang(cx);
        let include_signature = self.has_configured_signature(cx) && self.export_include_signature;
        let open_in_browser = self.export_open_in_browser;
        let start_dir = if !self.doc_session.is_draft {
            self.doc_session
                .path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(default_documents_dir)
        } else {
            default_documents_dir()
        };
        let display_title = self.doc_session.display_title_for(lang);
        let suggested = suggested_html_filename_for(&display_title, lang);
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let window_handle = window.window_handle();

        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else {
                return;
            };
            let target_path = ensure_html_extension(&chosen);
            let _ = window_handle.update(cx, |_, _window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    let signature = global_settings(cx)
                        .map(|s| s.read(cx).settings().signature.clone());
                    let rgba: Rgba = view.ui_theme.accent.into();
                    let accent_css = format!(
                        "#{:02X}{:02X}{:02X}",
                        (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    );
                    let options = HtmlExportOptions {
                        title: display_title.clone(),
                        include_signature,
                        signature,
                        image_dims: view.image_dims.clone(),
                        accent_css,
                        lang,
                        theme_mode: None,
                    };
                    match write_board_html(&target_path, view.store.board(), &view.assets, &options)
                    {
                        Ok(()) => {
                            let file_name = target_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or_else(|| lang.export_fallback_filename());
                            view.show_toast(lang.toast_exported(file_name), cx);
                            if open_in_browser {
                                platform::open_file_in_browser(&target_path);
                            }
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_export_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
    }

    fn on_save_board_as(&mut self, _: &SaveBoardAs, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.finish_edit();
        }
        self.prompt_save_as(window, cx);
    }

    fn prompt_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let start_dir = if !self.doc_session.is_draft {
            self.doc_session
                .path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(default_documents_dir)
        } else {
            default_documents_dir()
        };
        let suggested = self.doc_session.suggested_save_filename_for(lang);
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else {
                return;
            };
            let target_path = ensure_telluma_extension(&chosen);
            let _ = window_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    let rev = view.store.revision();
                    let thumb = render_board_thumbnail_png(
                        view.store.board(),
                        &view.node_rects_cache,
                        &view.edge_cache,
                        &view.template,
                    );
                    match save_archive(
                        &target_path,
                        view.store.board(),
                        &view.assets,
                        thumb.as_deref(),
                    ) {
                        Ok(()) => {
                            if let Some(old_draft) =
                                view.doc_session.switch_to_user_path(target_path, rev)
                            {
                                let _ = std::fs::remove_file(&old_draft);
                                if let Some(store) = global_settings(cx) {
                                    store.update(cx, |s, cx| {
                                        s.update_and_save(cx, |cfg| {
                                            cfg.remove_recent_file(&old_draft);
                                        });
                                    });
                                }
                            }
                            view.dirty_since = None;
                            view.last_autosave_scheduled_rev = rev;
                            view.record_session_in_settings(cx);
                            let title = view.doc_session.display_title_for(lang);
                            window.set_window_title(&title);
                            view.show_toast(lang.toast_saved_named(&title), cx);
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_save_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
    }

    /// Lazily decode any referenced embedded image assets into GPU [`RenderImage`] textures.
    /// Returns `true` if any new image was decoded (requiring card rect recomputation).
    fn sync_decoded_images(&mut self, cx: &App) -> bool {
        let mut decoded_any = false;
        let svg_renderer = cx.svg_renderer();
        for node in &self.store.board().nodes {
            if let NodeContent::Image {
                asset: Some(key), ..
            } = &node.content
                && !self.decoded_images.contains_key(key)
                && let Some(bytes) = self.assets.get(key)
                && let Some(format) = image_format_from_key(key)
                && let Ok(render_img) =
                    gpui::Image::from_bytes(format, bytes.to_vec()).to_image_data(svg_renderer.clone())
            {
                let sz = render_img.size(0);
                let w = (sz.width.0.max(1)) as u32;
                let h = (sz.height.0.max(1)) as u32;
                self.image_dims.insert(key.clone(), (w, h));
                self.decoded_images.insert(
                    key.clone(),
                    DecodedAssetImage {
                        image: render_img,
                        pixel_w: w,
                        pixel_h: h,
                    },
                );
                decoded_any = true;
            }
        }
        decoded_any
    }

    fn on_edit_paste(&mut self, _: &EditPaste, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        let cam = self.current_camera();
        let screen_pt = if let Some(p) = self.last_pointer_screen {
            Point2::new(f32::from(p.x), f32::from(p.y))
        } else {
            let vp = Self::viewport_size2(window);
            Point2::new(vp.w * 0.5, vp.h * 0.5)
        };
        let world_pt = cam.screen_to_world(screen_pt);
        self.paste_at_world(world_pt, cx);
    }

    fn paste_at_world(&mut self, anchor_world: Point2, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };

        // 1. Pasted screenshot or copied image bitmap.
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry
                && !img.bytes.is_empty()
            {
                let ext = img.format.extension();
                let key = self.assets.insert_bytes(img.bytes.clone(), ext);
                self.attach_or_create_image_node(key, anchor_world, cx);
                let lang = current_lang(cx);
                self.show_toast(lang.toast_pasted_image(), cx);
                return;
            }
        }

        // 2. Copied local image file(s) from Finder.
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(paths) = entry {
                let imported = self.import_image_files(&paths.0, anchor_world, None, cx);
                if imported > 0 {
                    return;
                }
            }
        }

        // 3. Smart text / code paste.
        if let Some(text) = item.text()
            && !text.trim().is_empty()
        {
            let node = match classify_pasted_text(&text) {
                PastedTextKind::Code { lang, code } => Node {
                    id: NodeId::new(),
                    x: anchor_world.x - 240.0,
                    y: anchor_world.y - 100.0,
                    w: 480.0,
                    min_h: 0.0,
                    rotation: 0.0,
                    style: StyleId::dark(),
                    group_id: None,
                    content: NodeContent::Code {
                        lang,
                        code,
                        title: String::new(),
                        file: default_filename_for_lang(lang).into(),
                        line_numbers: true,
                    },
                },
                PastedTextKind::Text { markdown } => Node {
                    id: NodeId::new(),
                    x: anchor_world.x - 180.0,
                    y: anchor_world.y - 80.0,
                    w: 360.0,
                    min_h: 0.0,
                    rotation: 0.0,
                    style: StyleId::default_slot(),
                    group_id: None,
                    content: NodeContent::Text {
                        size: TextSize::M,
                        markdown,
                    },
                },
            };
            let id = self.store.add_node(node);
            self.editor.set_tool(EditTool::Select);
            self.editor.select_only(Selectable::Node(id));
            let lang = current_lang(cx);
            self.show_toast(lang.toast_pasted(), cx);
            cx.notify();
        }
    }

    fn attach_or_create_image_node(
        &mut self,
        asset_key: String,
        anchor_world: Point2,
        cx: &mut Context<Self>,
    ) {
        // If a single empty image placeholder card is selected, fill it directly.
        if let Some(nid) = self.editor.single_selected_node()
            && let Some(node) = self.store.board().node(nid)
            && matches!(node.content, NodeContent::Image { asset: None, .. })
        {
            self.store.set_image_asset(nid, Some(asset_key));
            self.sync_decoded_images(cx);
            cx.notify();
            return;
        }

        let node = Node {
            id: NodeId::new(),
            x: anchor_world.x - 210.0,
            y: anchor_world.y - 120.0,
            w: 420.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: Some(asset_key),
                markdown: String::new(),
                crop: None,
            },
        };
        let id = self.store.add_node(node);
        self.sync_decoded_images(cx);
        self.editor.set_tool(EditTool::Select);
        self.editor.select_only(Selectable::Node(id));
        cx.notify();
    }

    fn import_image_files(
        &mut self,
        paths: &[std::path::PathBuf],
        anchor_world: Point2,
        target_image_node: Option<NodeId>,
        cx: &mut Context<Self>,
    ) -> usize {
        let image_paths: Vec<&std::path::Path> = paths
            .iter()
            .map(std::path::PathBuf::as_path)
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(is_supported_image_extension)
            })
            .collect();
        if image_paths.is_empty() {
            return 0;
        }

        // Dropping a single image directly onto an existing Image card replaces its image.
        if image_paths.len() == 1
            && let Some(nid) = target_image_node
            && let Ok(bytes) = std::fs::read(image_paths[0])
        {
            let ext = image_paths[0]
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png");
            let key = self.assets.insert_bytes(bytes, ext);
            self.store.set_image_asset(nid, Some(key));
            self.sync_decoded_images(cx);
            self.editor.select_only(Selectable::Node(nid));
            let lang = current_lang(cx);
            self.show_toast(lang.toast_replaced_image(), cx);
            cx.notify();
            return 1;
        }

        let mut added_ids = Vec::new();
        for (idx, path) in image_paths.iter().enumerate() {
            let Ok(bytes) = std::fs::read(path) else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("png");
            let key = self.assets.insert_bytes(bytes, ext);
            let offset = idx as f32 * 28.0;
            let node = Node {
                id: NodeId::new(),
                x: anchor_world.x - 210.0 + offset,
                y: anchor_world.y - 120.0 + offset,
                w: 420.0,
                min_h: 0.0,
                rotation: 0.0,
                style: StyleId::default_slot(),
                group_id: None,
                content: NodeContent::Image {
                    asset: Some(key),
                    markdown: String::new(),
                    crop: None,
                },
            };
            added_ids.push(self.store.add_node(node));
        }

        if !added_ids.is_empty() {
            self.sync_decoded_images(cx);
            self.editor.set_tool(EditTool::Select);
            self.editor.clear_selection();
            for &id in &added_ids {
                self.editor.selected.push(Selectable::Node(id));
            }
            let lang = current_lang(cx);
            self.show_toast(lang.toast_imported_images(added_ids.len()), cx);
            cx.notify();
        }
        added_ids.len()
    }

    fn on_drop_external_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        self.commit_inline_edit(window, cx);
        let pos = window.mouse_position();
        let screen_pt = Point2::new(f32::from(pos.x), f32::from(pos.y));
        let cam = self.current_camera();
        let world_pt = cam.screen_to_world(screen_pt);
        let target_img_node = match hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        ) {
            HitTarget::Node(nid)
                if self
                    .store
                    .board()
                    .node(nid)
                    .is_some_and(|n| matches!(n.content, NodeContent::Image { .. })) =>
            {
                Some(nid)
            }
            _ => None,
        };
        let count = self.import_image_files(&paths.0, world_pt, target_img_node, cx);
        if count == 0 {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_drop_image_formats(), cx);
        }
    }

    fn pick_image_for_node(
        &mut self,
        node_id: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(lang.prompt_pick_image().into()),
        });
        let window_handle = window.window_handle();
        self._file_dialog_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string();
            if !is_supported_image_extension(&ext) {
                let _ = window_handle.update(cx, |_, _, cx| {
                    let _ = this.update(cx, |view, cx| {
                        let lang = current_lang(cx);
                        view.show_toast(lang.toast_unsupported_image(), cx);
                    });
                });
                return;
            }
            let read_res = std::fs::read(&path);
            let _ = window_handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |view, cx| {
                    let lang = current_lang(cx);
                    match read_res {
                        Ok(bytes) => {
                            let key = view.assets.insert_bytes(bytes, &ext);
                            view.store.set_image_asset(node_id, Some(key));
                            view.sync_decoded_images(cx);
                            view.show_toast(lang.toast_updated_image(), cx);
                            cx.notify();
                        }
                        Err(err) => {
                            view.show_toast(lang.toast_read_image_failed(&err.to_string()), cx);
                        }
                    }
                });
            });
        }));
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

    fn ensure_caches(&mut self, window: &mut Window, cx: &App) {
        let lang = current_lang(cx);
        let lang_changed = self.last_lang != lang;
        if lang_changed {
            self.last_lang = lang;
            self.card_cache.set_lang(lang);
            if self.doc_session.is_draft && self.doc_session.draft_label.is_none() {
                window.set_window_title(&self.doc_session.display_title_for(lang));
            }
        }
        let theme_changed = self.last_theme_mode != self.template.mode;
        if theme_changed {
            self.last_theme_mode = self.template.mode;
        }
        let decoded_new = self.sync_decoded_images(cx);
        let rev = self.store.revision();
        if self.caches_rev != rev || decoded_new || lang_changed || theme_changed {
            self.highlight_cache = build_highlight_cache(self.store.board());
            // Per-node content-hash sync: moving cards re-bakes 0 GPU textures!
            self.node_rects_cache = self.card_cache.sync_board(
                self.store.board(),
                &self.template,
                &self.highlight_cache,
                &self.image_dims,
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
        let left_inset = if self.order_panel_open { 330.0 } else { 80.0 };
        match self.board_bounds() {
            Some(bounds) => Camera::fit_edit_bounds(viewport, bounds, left_inset),
            None => Camera::centered_origin(viewport),
        }
    }

    /// Smoothly fly the edit-mode camera (`600ms`) so `node_ids` occupy ~60% of the visible canvas.
    fn focus_nodes_in_edit_mode(
        &mut self,
        node_ids: &[NodeId],
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = Rect::union_all(
            node_ids
                .iter()
                .filter_map(|id| self.node_rects_cache.get(id).copied()),
        ) else {
            return;
        };
        let viewport = Self::viewport_size2(window);
        let left_inset = if self.order_panel_open {
            ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 16.0
        } else {
            0.0
        };
        let avail_w = (viewport.w - left_inset).max(200.0);
        let avail_h = viewport.h.max(200.0);
        let s = (avail_w * 0.60 / bounds.w.max(1.0))
            .min(avail_h * 0.60 / bounds.h.max(1.0))
            .clamp(crate::engine::MIN_ZOOM, 1.35);
        let center = bounds.center();
        let target = Camera::new(
            s,
            left_inset + avail_w * 0.5 - center.x * s,
            avail_h * 0.5 - center.y * s,
        );
        let now = self.now_secs();
        self.camera.animate_to_viewport(
            target,
            viewport,
            now,
            0.60,
            self.template.motion.camera_easing,
        );
        cx.notify();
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

        // Commit any active inline text edit and cancel any in-progress edit drag cleanly.
        self.commit_title_rename(window, cx);
        self.commit_order_edit(window, cx);
        self.commit_inline_edit(window, cx);
        if self.store.is_editing_transaction() {
            self.store.cancel_edit();
        }
        self.drag = None;
        self.order_drag = None;
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        self.active_menu = None;
        self.signature_popover_open = false;
        self.shortcuts_modal_open = false;
        self.export_modal_open = false;
        self.snap_guides.clear();
        self.prewarm_standard_textures();

        let now = self.now_secs();
        let saved_edit_camera = self.camera.sample(now);
        let auto_16_9 = global_settings(cx)
            .is_some_and(|s| s.read(cx).settings().playback.auto_resize_16_9);
        let viewport = if auto_16_9
            && let Some((w, h)) = platform::resize_window_to_max_16_9(window)
        {
            Size2::new(w as f32, h as f32)
        } else {
            Self::viewport_size2(window)
        };
        let target = player.target_camera(self.store.board(), &self.node_rects_cache, viewport);
        let mut anim = PlayAnimState::new(self.store.board(), &self.node_rects_cache, &player, now);

        window.set_native_titlebar_visibility(false);
        if self.playback_always_hide_cursor(cx) && window.is_window_active() {
            platform::set_cursor_always_hidden(true);
        }

        let pointer_near_bottom =
            f32::from(window.mouse_position().y) >= (viewport.h - HUD_TRIGGER_BOTTOM_PX);
        if pointer_near_bottom {
            anim.set_hud_visible(true, now, &self.template.motion);
        }

        self.play = Some(PlayRuntime {
            player,
            anim,
            saved_edit_camera,
            hud_hovered: false,
            pointer_near_bottom,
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
        platform::set_cursor_always_hidden(false);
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
        self.sync_playback_inner(false, window, cx);
    }

    /// Snap all element visibility/reveal tracks immediately (zero intermediate card/edge animations)
    /// while flying the camera smoothly to the new target (used for direct jumps like long-press `F`
    /// click-jump, `Home`, and `End`).
    fn sync_playback_jump(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.sync_playback_inner(true, window, cx);
    }

    fn sync_playback_inner(
        &mut self,
        instant_elements: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_secs();
        let viewport = Self::viewport_size2(window);
        let motion = self.template.motion;
        let board = self.store.board();

        let Some(play) = &mut self.play else {
            return;
        };
        if instant_elements {
            play.anim
                .snap_to_state(board, &self.node_rects_cache, &play.player);
        } else {
            play.anim
                .sync(board, &self.node_rects_cache, &play.player, now, &motion);
        }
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
            let should_show = play.hud_hovered || play.pointer_near_bottom;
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

    fn on_resize_max_16_9(
        &mut self,
        _: &ResizeMax16By9,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lang = current_lang(cx);
        if window.is_fullscreen() {
            self.show_toast(lang.toast_fullscreen_no_16_9(), cx);
            return;
        }
        if let Some((w, h)) = platform::resize_window_to_max_16_9(window) {
            self.show_toast(lang.toast_resized_16_9(w, h), cx);
        }
    }

    fn on_toggle_fullscreen(
        &mut self,
        _: &ToggleFullscreen,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        window.toggle_fullscreen();
    }

    fn perform_undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.undo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            let lang = current_lang(cx);
            self.show_toast(lang.toast_undone(), cx);
        }
    }

    fn perform_redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_inline_edit(window, cx);
        if self.store.redo() {
            self.drag = None;
            self.active_menu = None;
            self.snap_guides.clear();
            self.editor.selected_edge = None;
            self.editor.prune_missing(self.store.board());
            let lang = current_lang(cx);
            self.show_toast(lang.toast_redone(), cx);
        }
    }

    fn on_edit_undo(&mut self, _: &EditUndo, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_undo(window, cx);
    }

    fn on_edit_redo(&mut self, _: &EditRedo, window: &mut Window, cx: &mut Context<Self>) {
        self.perform_redo(window, cx);
    }

    fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.active_menu = None;
        self.order_drag = None;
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
        if self.export_modal_open {
            self.export_modal_open = false;
            cx.notify();
            return;
        }
        if self.shortcuts_modal_open {
            self.shortcuts_modal_open = false;
            cx.notify();
            return;
        }
        if self.signature_popover_open {
            self.signature_popover_open = false;
            cx.notify();
            return;
        }
        if self.revisit_pick_after.take().is_some() {
            self.revisit_hover_node = None;
            cx.notify();
            return;
        }
        if self.order_drag.take().is_some() {
            cx.notify();
            return;
        }
        if self.active_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self.editor.escape() {
            cx.notify();
        }
    }

    fn toggle_order_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_order_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        self.order_panel_open = !self.order_panel_open;
        cx.notify();
    }

    /// Insert a revisit step immediately after `after_step` (staying inside the same chapter)
    /// and exit revisit-target pick mode.
    fn insert_revisit_after(
        &mut self,
        after_step: usize,
        node_ids: &[NodeId],
        cx: &mut Context<Self>,
    ) {
        let before_ch = self
            .store
            .board()
            .chapters
            .iter()
            .position(|c| c.start_step >= after_step + 1);
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;
        if let Some(idx) = self.store.add_revisit_step(node_ids, after_step + 1, before_ch) {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_added_revisit(idx + 1), cx);
        }
        cx.notify();
    }

    /// Hit-test visible canvas cards at `screen_pos` for revisit picking (ignores points over the
    /// left playback order panel).
    fn hit_test_revisit_canvas_node(&self, screen_pos: Point<Pixels>) -> Option<NodeId> {
        if self.order_panel_open
            && let Some(panel) = self.order_layout.borrow().panel_bounds
            && panel.contains(&screen_pos)
        {
            return None;
        }
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        for node in self.store.board().nodes.iter().rev() {
            let Some(&rect) = self.node_rects_cache.get(&node.id) else {
                continue;
            };
            if rect.contains(world) {
                return Some(node.id);
            }
        }
        None
    }

    fn is_node_eligible_revisit_target(&self, after_step: usize, nid: NodeId) -> bool {
        let board = self.store.board();
        board.rank(nid).is_some_and(|r| r <= after_step) && !board.is_node_in_step(after_step, nid)
    }

    fn on_toggle_order_panel(
        &mut self,
        _: &ToggleOrderPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_order_panel(window, cx);
    }

    fn start_order_edit(
        &mut self,
        target: OrderEditTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        self.commit_title_rename(window, cx);
        self.commit_inline_edit(window, cx);
        self.commit_order_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;

        let lang = current_lang(cx);
        let (initial, placeholder) = match target {
            OrderEditTarget::Step(step_idx) => {
                if step_idx >= self.store.board().steps.len() {
                    return;
                }
                (
                    self.store.board().step_custom_name(step_idx).to_string(),
                    lang.order_step_name_placeholder(),
                )
            }
            OrderEditTarget::Chapter(ch_id) => {
                let Some(ch) = self.store.board().chapters.iter().find(|c| c.id == ch_id) else {
                    return;
                };
                (ch.title.clone(), lang.order_chapter_placeholder())
            }
        };

        let ui = self.ui_theme;
        let cfg = TextFieldConfig {
            placeholder: placeholder.into(),
            multiline: false,
            enter_mode: EnterMode::EmitEvent,
            tab_spaces: None,
            font_family: ".SystemUIFont",
            font_size_px: 12.0,
            font_weight: match target {
                OrderEditTarget::Chapter(_) => FontWeight::SEMIBOLD,
                OrderEditTarget::Step(_) => FontWeight::MEDIUM,
            },
            line_height_ratio: 1.3,
            text_color: ui.text,
            placeholder_color: ui.text_3,
            accent_color: ui.accent,
            borderless: false,
            field_bg: ui.control_bg,
            field_border: ui.accent,
            wrap_width_px: None,
            markdown_theme: None,
        };
        let field = cx.new(|cx| {
            let mut tf = TextField::new(initial, cfg, cx);
            tf.select_all(cx);
            tf
        });
        let sub = cx.subscribe_in(&field, window, |this, _tf, ev, window, cx| match ev {
            TextFieldEvent::SubmitEnter => {
                this.commit_order_edit(window, cx);
            }
            TextFieldEvent::CommitEdit => {
                this.cancel_order_edit(window, cx);
            }
            TextFieldEvent::Changed(_) => {}
        });
        let fh = field.focus_handle(cx);
        let blur_sub = cx.on_blur(&fh, window, |this, window, cx| {
            this.commit_order_edit(window, cx);
        });
        self.order_edit = Some((target, field, vec![sub, blur_sub]));
        window.focus(&fh, cx);
        cx.notify();
    }

    fn cancel_order_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.order_edit.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn commit_order_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((target, field, _subs)) = self.order_edit.take() else {
            return false;
        };
        window.focus(&self.focus_handle, cx);
        let text = field.read(cx).text().trim().to_string();
        match target {
            OrderEditTarget::Step(step_idx) => {
                self.store.set_step_name(step_idx, text);
            }
            OrderEditTarget::Chapter(ch_id) => {
                self.store.rename_chapter(ch_id, text);
            }
        }
        cx.notify();
        true
    }

    fn add_chapter_from_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_order_edit(window, cx);
        let board = self.store.board();
        if board.steps.is_empty() {
            return;
        }
        // Place the new chapter above the earliest selected step; otherwise at step 0 if no
        // chapter exists yet, else right after the last chapter's first step (or at the last step).
        let selected_step = self
            .editor
            .selected
            .iter()
            .filter_map(|item| match *item {
                Selectable::Node(nid) => board.rank(nid),
                Selectable::Free(_) => None,
            })
            .min();
        let start_step = if let Some(s) = selected_step {
            s
        } else if board.chapters.is_empty() {
            0
        } else {
            let last_start = board.chapters.last().map(|c| c.start_step).unwrap_or(0);
            (last_start + 1).min(board.steps.len().saturating_sub(1))
        };
        let default_title = current_lang(cx).order_default_chapter_title().to_string();
        let ch_id = self.store.add_chapter(default_title, start_step);
        self.start_order_edit(OrderEditTarget::Chapter(ch_id), window, cx);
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
        let lang = current_lang(cx);
        self.active_menu = None;
        let raw_nodes = self.editor.selected_nodes();
        if raw_nodes.len() < 2 {
            self.show_toast(lang.toast_connect_need_two(), cx);
            return;
        }
        // When selecting a locked group alongside other card(s)/group(s), collapse each locked
        // group to one canonical anchor card so `L` connects whole groups instead of wiring
        // members inside the group to one another.
        let board = self.store.board();
        let all_one_group = selection_shared_group(board, &self.editor.selected).is_some();
        let nodes = if all_one_group {
            raw_nodes
        } else {
            let mut seen_groups = std::collections::HashSet::new();
            let mut collapsed = Vec::with_capacity(raw_nodes.len());
            for nid in raw_nodes {
                if let Some(gid) = board.node(nid).and_then(|n| n.group_id) {
                    if seen_groups.insert(gid) {
                        collapsed.push(lock_group_anchor_node(board, gid).unwrap_or(nid));
                    }
                } else {
                    collapsed.push(nid);
                }
            }
            collapsed
        };
        if nodes.len() < 2 {
            self.show_toast(lang.toast_connect_need_two(), cx);
            return;
        }
        let created = self.store.connect_chain(&nodes);
        if created.is_empty() {
            self.show_toast(lang.toast_edge_already_exists(), cx);
        } else {
            self.show_toast(lang.toast_connected_edges(created.len()), cx);
        }
    }

    fn merge_selected_into_step(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        self.active_menu = None;
        let nodes = self.editor.selected_nodes();
        if nodes.len() < 2 {
            self.show_toast(lang.toast_group_need_two(), cx);
            return;
        }
        let rev_before = self.store.revision();
        self.store.merge_into_one_step(&nodes);
        if self.store.revision() != rev_before {
            self.show_toast(lang.toast_grouped_step(), cx);
        } else {
            self.show_toast(lang.toast_already_same_step(), cx);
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

    /// Place a new node or free element for `tool` centered at `world_pt`, then return to Select
    /// and enter inline text editing immediately when the created type is text-editable (`docs/edit-mode.md`).
    fn place_tool_at(
        &mut self,
        tool: EditTool,
        world_pt: Point2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_menu = None;
        self.editor.set_tool(EditTool::Select);
        if let Some(node) = default_node_for_tool(tool, world_pt, true) {
            let should_edit = !matches!(node.content, NodeContent::Image { .. });
            let id = self.store.add_node(node);
            self.editor.select_only(Selectable::Node(id));
            if should_edit {
                self.begin_inline_edit_node(id, window, cx);
                return;
            }
        } else if let Some(free) = default_free_for_tool(tool, world_pt) {
            let should_edit = matches!(
                free.content,
                FreeContent::Label { .. } | FreeContent::Frame { .. }
            );
            let id = self.store.add_free(free);
            self.editor.select_only(Selectable::Free(id));
            if should_edit {
                self.begin_inline_edit_free(id, window, cx);
                return;
            }
        }
        cx.notify();
    }

    /// Create a new node at `world_pt` (top edge 30px above `world_pt`) and connect `from_node` to it
    /// in a single undo step, then enter inline text editing for text-editable card types.
    fn create_and_connect_node(
        &mut self,
        from_node: NodeId,
        from_side: Side,
        tool: EditTool,
        world_pt: Point2,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_menu = None;
        let Some(node) = default_node_for_tool(tool, world_pt, false) else {
            return;
        };
        let should_edit = !matches!(node.content, NodeContent::Image { .. });
        self.store.begin_edit();
        let new_id = self.store.add_node(node);
        self.store
            .add_edge(from_node, new_id, String::new(), from_side, Side::Auto);
        self.store.finish_edit();
        self.editor.select_only(Selectable::Node(new_id));
        self.editor.set_tool(EditTool::Select);
        if should_edit {
            self.begin_inline_edit_node(new_id, window, cx);
        } else {
            cx.notify();
        }
    }

    // =========================================================================
    // Inline text editing (cards, labels, frame titles, and edge labels)
    // =========================================================================

    fn on_edit_text(&mut self, _: &EditText, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_modal_open {
            self.perform_export_html(window, cx);
            return;
        }
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        if let Some(eid) = self.editor.selected_edge {
            self.begin_inline_edit_edge(eid, window, cx);
        } else if let Some(nid) = self.editor.single_selected_node() {
            self.begin_inline_edit_node(nid, window, cx);
        } else if let Some(fid) = self.editor.single_selected_free() {
            self.begin_inline_edit_free(fid, window, cx);
        }
    }

    fn subscribe_simple_field(
        &self,
        field: &Entity<TextField>,
        commit_on_enter: bool,
        next_focus: Option<Entity<TextField>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(field, window, move |view, _entity, event, window, cx| {
            match event {
                TextFieldEvent::Changed(_) => {
                    view.sync_inline_edit_to_store(cx);
                }
                TextFieldEvent::SubmitEnter => {
                    if let Some(next) = &next_focus {
                        let fh = next.read(cx).focus_handle(cx);
                        window.focus(&fh, cx);
                    } else if commit_on_enter {
                        view.commit_inline_edit(window, cx);
                    }
                }
                TextFieldEvent::CommitEdit => {
                    view.commit_inline_edit(window, cx);
                }
            }
        })
    }

    fn begin_inline_edit_node(
        &mut self,
        nid: NodeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_only(Selectable::Node(nid));

        let Some(node) = self.store.board().node(nid).cloned() else {
            return;
        };
        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        let mono = self.template.fonts.mono;

        self.store.begin_edit();

        let (fields, subs, focus_target) = match &node.content {
            NodeContent::Text { markdown, .. }
            | NodeContent::Sticky { markdown }
            | NodeContent::Image { markdown, .. } => {
                let Some((inner_w_world, md_theme)) =
                    markdown_card_metrics(&node, s, &self.template)
                else {
                    return;
                };
                let style = self.template.card_style(&node.style);
                let is_dark = style.bg.l < 0.35 || style.id.as_str() == StyleId::ACCENT_ID;
                let lang = current_lang(cx);
                let placeholder = match &node.content {
                    NodeContent::Image { .. } => lang.placeholder_image_caption(),
                    NodeContent::Sticky { .. } => lang.placeholder_sticky(),
                    _ => lang.placeholder_text_card(),
                };

                let md_field = cx.new(|cx| {
                    TextField::new(
                        markdown.clone(),
                        make_inline_field_config(
                            placeholder,
                            true,
                            EnterMode::Newline,
                            None,
                            sans,
                            md_theme.body_size_px,
                            FontWeight::MEDIUM,
                            md_theme.body_line_height,
                            md_theme.body_color,
                            is_dark,
                            accent,
                            Some(inner_w_world * s),
                            Some(md_theme),
                        ),
                        cx,
                    )
                });
                let sub = self.subscribe_simple_field(&md_field, false, None, window, cx);
                let focus = md_field.clone();
                (
                    InlineEditFields::MarkdownCard {
                        node_id: nid,
                        markdown: md_field,
                    },
                    vec![sub],
                    focus,
                )
            }
            NodeContent::Code {
                title, file, code, ..
            } => {
                let lang = current_lang(cx);
                let ct = &self.template.code_theme;

                let title_f = cx.new(|cx| {
                    TextField::new(
                        title.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_title(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            ct.title_size * s,
                            FontWeight::MEDIUM,
                            1.3,
                            ct.title_color,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let file_f = cx.new(|cx| {
                    TextField::new(
                        file.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_file(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            mono,
                            ct.file_size * s,
                            FontWeight::NORMAL,
                            1.3,
                            ct.file_color,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let code_f = cx.new(|cx| {
                    TextField::new(
                        code.clone(),
                        make_inline_field_config(
                            lang.placeholder_code_body(),
                            true,
                            EnterMode::Newline,
                            Some(4),
                            mono,
                            ct.font_size * s,
                            FontWeight::NORMAL,
                            ct.line_height_ratio,
                            ct.colors.default,
                            true,
                            accent,
                            None,
                            None,
                        ),
                        cx,
                    )
                });
                let subs = vec![
                    self.subscribe_simple_field(&title_f, false, Some(file_f.clone()), window, cx),
                    self.subscribe_simple_field(&file_f, false, Some(code_f.clone()), window, cx),
                    self.subscribe_simple_field(&code_f, false, None, window, cx),
                ];
                let focus = code_f.clone();
                (
                    InlineEditFields::Code {
                        node_id: nid,
                        title: title_f,
                        file: file_f,
                        code: code_f,
                    },
                    subs,
                    focus,
                )
            }
        };

        let fh = focus_target.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields,
            subscriptions: subs,
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    fn begin_inline_edit_free(
        &mut self,
        fid: FreeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(free) = self.store.board().free(fid).cloned() else {
            return;
        };
        if !matches!(
            free.content,
            FreeContent::Label { .. } | FreeContent::Frame { .. }
        ) {
            return;
        }
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_only(Selectable::Free(fid));

        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        self.store.begin_edit();

        let lang = current_lang(cx);
        let (fields, field) = match &free.content {
            FreeContent::Label { text } => {
                let f = cx.new(|cx| {
                    TextField::new(
                        text.clone(),
                        make_inline_field_config(
                            lang.placeholder_free_label(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            self.template.free_label_size * s,
                            FontWeight::SEMIBOLD,
                            1.3,
                            self.template.free_label_text,
                            false,
                            accent,
                            Some(420.0 * s),
                            None,
                        ),
                        cx,
                    )
                });
                (
                    InlineEditFields::FreeLabel {
                        free_id: fid,
                        text: f.clone(),
                    },
                    f,
                )
            }
            FreeContent::Frame { title } => {
                let f = cx.new(|cx| {
                    TextField::new(
                        title.clone(),
                        make_inline_field_config(
                            lang.placeholder_frame_title(),
                            false,
                            EnterMode::EmitEvent,
                            None,
                            sans,
                            13.0 * s,
                            FontWeight::MEDIUM,
                            1.35,
                            self.template.frame_label_text,
                            false,
                            accent,
                            Some(200.0 * s),
                            None,
                        ),
                        cx,
                    )
                });
                (
                    InlineEditFields::FreeFrame {
                        free_id: fid,
                        title: f.clone(),
                    },
                    f,
                )
            }
            FreeContent::Shape { .. } => return,
        };

        let sub = self.subscribe_simple_field(&field, true, None, window, cx);
        let fh = field.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields,
            subscriptions: vec![sub],
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    fn begin_inline_edit_edge(
        &mut self,
        eid: EdgeId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edge) = self.store.board().edge(eid).cloned() else {
            return;
        };
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.order_drag = None;
        self.drag = None;
        self.snap_guides.clear();
        self.editor.select_edge(eid);

        let s = self.current_camera().s;
        let accent = self.ui_theme.accent;
        let sans = self.template.fonts.sans;
        self.store.begin_edit();

        let lang = current_lang(cx);
        let field = cx.new(|cx| {
            TextField::new(
                edge.label.clone(),
                make_inline_field_config(
                    lang.placeholder_edge_label(),
                    false,
                    EnterMode::EmitEvent,
                    None,
                    sans,
                    (13.0 * s).clamp(11.0, 20.0),
                    FontWeight::MEDIUM,
                    1.3,
                    self.ui_theme.text,
                    false,
                    accent,
                    Some(160.0),
                    None,
                ),
                cx,
            )
        });
        let sub = self.subscribe_simple_field(&field, true, None, window, cx);
        let fh = field.read(cx).focus_handle(cx);
        self.inline_edit = Some(InlineEditSession {
            fields: InlineEditFields::EdgeLabel {
                edge_id: eid,
                label: field,
            },
            subscriptions: vec![sub],
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    fn sync_inline_edit_to_store(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.inline_edit else {
            return;
        };
        match &session.fields {
            InlineEditFields::MarkdownCard { node_id, markdown } => {
                let nid = *node_id;
                let md = markdown.read(cx).text().to_string();
                self.store.set_node_markdown(nid, md);
            }
            InlineEditFields::Code {
                node_id,
                title,
                file,
                code,
            } => {
                let nid = *node_id;
                let title_s = title.read(cx).text().to_string();
                let file_s = file.read(cx).text().to_string();
                let code_s = code.read(cx).text().to_string();
                self.store.set_code_fields(nid, title_s, file_s, code_s);
            }
            InlineEditFields::FreeLabel { free_id, text } => {
                let fid = *free_id;
                let text_s = text.read(cx).text().to_string();
                self.store.set_free_text(fid, text_s);
            }
            InlineEditFields::FreeFrame { free_id, title } => {
                let fid = *free_id;
                let title_s = title.read(cx).text().to_string();
                self.store.set_free_text(fid, title_s);
            }
            InlineEditFields::EdgeLabel { edge_id, label } => {
                let eid = *edge_id;
                let label_s = label.read(cx).text().to_string();
                self.store.set_edge_label(eid, label_s);
            }
        }
        cx.notify();
    }

    fn commit_inline_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.inline_edit.take().is_none() {
            return false;
        }
        self.store.finish_edit();
        window.focus(&self.focus_handle, cx);
        cx.notify();
        true
    }

    fn on_play_next(&mut self, _: &PlayNext, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.next(self.store.board());
            self.on_keyboard_play_flip(cx);
            self.sync_playback(window, cx);
        }
    }

    fn on_play_prev(&mut self, _: &PlayPrev, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.prev();
            self.on_keyboard_play_flip(cx);
            self.sync_playback(window, cx);
        }
    }

    fn on_play_home(&mut self, _: &PlayHome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_home();
            self.on_keyboard_play_flip(cx);
            self.sync_playback_jump(window, cx);
        }
    }

    fn on_play_end(&mut self, _: &PlayEnd, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(play) = &mut self.play {
            play.player.go_end(self.store.board());
            self.on_keyboard_play_flip(cx);
            self.sync_playback_jump(window, cx);
        }
    }

    fn on_play_escape(&mut self, _: &PlayEscape, window: &mut Window, cx: &mut Context<Self>) {
        if self.export_modal_open {
            self.export_modal_open = false;
            self.sync_play_cursor_visibility(window, cx);
            cx.notify();
            return;
        }
        if self.shortcuts_modal_open {
            self.shortcuts_modal_open = false;
            self.sync_play_cursor_visibility(window, cx);
            cx.notify();
            return;
        }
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
                        if play.player.enter_preview_all() {
                            play.anim.sync(
                                board,
                                &view.node_rects_cache,
                                &play.player,
                                now,
                                &motion,
                            );
                            let target = play.player.target_camera(
                                board,
                                &view.node_rects_cache,
                                viewport,
                            );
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
                    // Long-press `F` latches preview-all: releasing `F` leaves the full canvas
                    // overview open so the user can freely click any card or short-press `F` back.
                    play.f_hold_triggered = false;
                    false
                } else {
                    play.player.toggle_overview();
                    true
                }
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

    /// 命中检测画布卡片内的可点击 Markdown 链接，返回目标 URL（自动支持旋转卡片）。
    fn hit_test_card_link(&self, screen_pos: Point<Pixels>, revealed_only: bool) -> Option<String> {
        let cam = self.current_camera();
        let world = cam.screen_to_world(Point2::new(
            f32::from(screen_pos.x),
            f32::from(screen_pos.y),
        ));
        let board = self.store.board();

        for node in board.nodes.iter().rev() {
            if revealed_only
                && let Some(play) = &self.play
                && !play.player.is_node_revealed(board, node.id)
            {
                continue;
            }
            let links = self.card_cache.node_links(node.id);
            if links.is_empty() {
                continue;
            }
            let Some(&rect) = self.node_rects_cache.get(&node.id) else {
                continue;
            };
            let local = if node.rotation.abs() > 0.01 {
                let cx = rect.x + rect.w * 0.5;
                let cy = rect.y + rect.h * 0.5;
                let dx = world.x - cx;
                let dy = world.y - cy;
                let (sin_a, cos_a) = node.rotation.to_radians().sin_cos();
                Point2::new(
                    dx * cos_a + dy * sin_a + rect.w * 0.5,
                    -dx * sin_a + dy * cos_a + rect.h * 0.5,
                )
            } else {
                Point2::new(world.x - rect.x, world.y - rect.y)
            };
            for (hit_rect, url) in links {
                if hit_rect.contains(local) {
                    return Some(url.clone());
                }
            }
        }
        None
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
            // 播放态：优先触发已揭示卡片上的 Markdown 链接点击（预览全部全景时仍可点卡片跳转）
            let in_preview_all = self.play.as_ref().is_some_and(|p| p.player.preview_all);
            if !in_preview_all
                && let Some(url) = self.hit_test_card_link(event.position, true)
            {
                platform::open_url(&url);
                return;
            }
            let hit = self.hit_test_play_node(event.position);
            let was_preview_all = self.play.as_ref().is_some_and(|p| p.player.preview_all);
            let changed = if let Some(play) = &mut self.play {
                match hit {
                    Some(node_id) => play.player.click_node(self.store.board(), node_id),
                    None => play.player.click_empty(),
                }
            } else {
                false
            };
            if changed {
                if was_preview_all && hit.is_some() {
                    self.sync_playback_jump(window, cx);
                } else {
                    self.sync_playback(window, cx);
                }
            }
            return;
        }

        // Clicking outside an active titlebar rename, order panel rename, or inline editor commits cleanly.
        if self.commit_title_rename(window, cx) {
            return;
        }
        if self.commit_order_edit(window, cx) {
            return;
        }
        if self.commit_inline_edit(window, cx) {
            return;
        }

        // Clicking outside an open signature popover or popup menu simply dismisses it.
        if self.signature_popover_open {
            self.signature_popover_open = false;
            cx.notify();
            return;
        }
        if self.active_menu.take().is_some() {
            cx.notify();
            return;
        }

        // Active revisit-target pick mode: clicking an earlier canvas card inserts a revisit step
        // right after `after_step`; clicking empty space exits pick mode.
        if let Some(after_step) = self.revisit_pick_after {
            if let Some(nid) = self.hit_test_revisit_canvas_node(event.position) {
                if self.is_node_eligible_revisit_target(after_step, nid) {
                    self.insert_revisit_after(after_step, &[nid], cx);
                } else {
                    let lang = current_lang(cx);
                    self.show_toast(lang.toast_revisit_pick_earlier_only(), cx);
                }
            } else {
                self.revisit_pick_after = None;
                self.revisit_hover_node = None;
                cx.notify();
            }
            return;
        }

        // 编辑态：按住 ⌘ 点击卡片内的 Markdown 链接直接用默认浏览器打开
        if event.modifiers.platform
            && !self.editor.tool.is_creation_tool()
            && let Some(url) = self.hit_test_card_link(event.position, false)
        {
            platform::open_url(&url);
            let lang = current_lang(cx);
            self.show_toast(lang.toast_opened_link(), cx);
            return;
        }

        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));

        // Active creation tool: one click places the new element and switches back to Select.
        if self.editor.tool.is_creation_tool() {
            let world_pt = cam.screen_to_world(screen_pt);
            self.place_tool_at(self.editor.tool, world_pt, window, cx);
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
                self.begin_resize_press(item, handle, event.position);
            }
            HitTarget::Node(id) => {
                if event.click_count == 2 && !shift {
                    self.begin_inline_edit_node(id, window, cx);
                    return;
                }
                self.begin_selectable_press(Selectable::Node(id), event.position, shift);
            }
            HitTarget::Free(id) => {
                if event.click_count == 2
                    && !shift
                    && self.store.board().free(id).is_some_and(|f| {
                        matches!(
                            f.content,
                            FreeContent::Label { .. } | FreeContent::Frame { .. }
                        )
                    })
                {
                    self.begin_inline_edit_free(id, window, cx);
                    return;
                }
                self.begin_selectable_press(Selectable::Free(id), event.position, shift);
            }
            HitTarget::Edge(eid) => {
                if event.click_count == 2 {
                    self.begin_inline_edit_edge(eid, window, cx);
                    return;
                }
                self.editor.select_edge(eid);
                self.drag = None;
            }
            HitTarget::Empty => {
                if event.click_count == 2 && !shift {
                    // Double-click empty canvas creates a new text card at the pointer and edits it.
                    let world_pt = cam.screen_to_world(screen_pt);
                    self.drag = None;
                    self.place_tool_at(EditTool::Text, world_pt, window, cx);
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
        if self.revisit_pick_after.take().is_some() {
            self.revisit_hover_node = None;
            cx.notify();
            return;
        }
        self.commit_inline_edit(window, cx);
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
                    let grp = expand_item_group(self.store.board(), Selectable::Node(nid));
                    self.editor.select_many(grp);
                }
                self.active_menu = Some(ActiveMenu::ContextSelection {
                    screen_pos: screen_pt,
                });
            }
            HitTarget::Free(fid) | HitTarget::Resize(Selectable::Free(fid), _) => {
                if !self.editor.is_free_selected(fid) {
                    let grp = expand_item_group(self.store.board(), Selectable::Free(fid));
                    self.editor.select_many(grp);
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

    fn begin_resize_press(
        &mut self,
        item: Selectable,
        handle: ResizeHandle,
        start_screen: Point<Pixels>,
    ) {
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
                start_screen,
                initial_rect: rect,
                initial_min_h,
                started_tx: false,
            });
        }
    }

    fn begin_selectable_press(
        &mut self,
        item: Selectable,
        screen_pos: Point<Pixels>,
        shift_held: bool,
    ) {
        let group_members = expand_item_group(self.store.board(), item);
        let all_in_selection = group_members.iter().all(|m| self.editor.selected.contains(m));
        let was_multi = self.editor.selected.len() > group_members.len() && all_in_selection;
        if shift_held {
            self.editor.selected_edge = None;
            if all_in_selection {
                self.editor.selected.retain(|s| !group_members.contains(s));
            } else {
                for m in group_members {
                    if !self.editor.selected.contains(&m) {
                        self.editor.selected.push(m);
                    }
                }
            }
        } else if !all_in_selection {
            self.editor.select_many(group_members);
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
        self.last_pointer_screen = Some(event.position);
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

        // Active revisit-target pick mode: track hovered eligible canvas card & move cursor pill.
        if let Some(after_step) = self.revisit_pick_after {
            let hovered = self
                .hit_test_revisit_canvas_node(event.position)
                .filter(|&nid| self.is_node_eligible_revisit_target(after_step, nid));
            self.revisit_hover_node = hovered;
            cx.notify();
            return;
        }

        // Active pointer-driven drag inside the left Playback Order panel.
        if self.order_drag.is_some() {
            if !event.dragging() {
                self.finish_order_drag(window, cx);
                return;
            }
            let step_lens: Vec<usize> = self
                .store
                .board()
                .steps
                .iter()
                .map(|group| group.len())
                .collect();
            let chapter_count = self.store.board().chapters.len();
            if let Some(drag) = &mut self.order_drag {
                drag.current_pos = event.position;
                drag.copy_revisit = event.modifiers.alt
                    && !matches!(drag.kind, OrderDragKind::Chapter { .. });
                if !drag.started {
                    let dx = f32::from(event.position.x - drag.start_pos.x);
                    let dy = f32::from(event.position.y - drag.start_pos.y);
                    if dx.hypot(dy) >= ORDER_DRAG_THRESHOLD_PX {
                        drag.started = true;
                    }
                }
                if drag.started {
                    drag.target = self.order_layout.borrow().resolve_drop_target(
                        &drag.kind,
                        event.position,
                        &step_lens,
                        chapter_count,
                    );
                }
            }
            cx.notify();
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
                        let board = self.store.board();
                        let src = *from_node;
                        let src_gid = board.node(src).and_then(|n| n.group_id);
                        let node_hit = board
                            .nodes
                            .iter()
                            .rev()
                            .find(|n| {
                                n.id != src
                                    && !(src_gid.is_some() && n.group_id == src_gid)
                                    && self.node_rects_cache.get(&n.id).is_some_and(|&r| {
                                        point_in_rotated_rect(world_pt, r, n.rotation)
                                    })
                            })
                            .map(|n| {
                                n.group_id
                                    .and_then(|gid| lock_group_anchor_node(board, gid))
                                    .unwrap_or(n.id)
                            });
                        // Also allow dropping anywhere inside a locked group's union box or Frame title pill.
                        *hover_target = node_hit.or_else(|| {
                            let mut seen_groups = std::collections::HashSet::new();
                            for f in board.frees.iter().rev() {
                                let Some(gid) = f.group_id else {
                                    continue;
                                };
                                if Some(gid) == src_gid {
                                    continue;
                                }
                                if matches!(f.content, FreeContent::Frame { .. })
                                    && crate::engine::frame_title_pill_rect(f)
                                        .is_some_and(|p| p.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                                if seen_groups.insert(gid)
                                    && lock_group_bounds(board, &self.node_rects_cache, gid)
                                        .is_some_and(|gb| gb.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                            }
                            for n in board.nodes.iter().rev() {
                                let Some(gid) = n.group_id else {
                                    continue;
                                };
                                if Some(gid) == src_gid || !seen_groups.insert(gid) {
                                    continue;
                                }
                                if lock_group_bounds(board, &self.node_rects_cache, gid)
                                    .is_some_and(|gb| gb.contains(world_pt))
                                {
                                    return lock_group_anchor_node(board, gid);
                                }
                            }
                            None
                        });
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

        // Hover tracking in edit mode (highlights hovered port/edge and lights up border resize pill).
        let cam = self.current_camera();
        let screen_pt = Point2::new(f32::from(event.position.x), f32::from(event.position.y));
        let target = hit_test(
            self.store.board(),
            &self.node_rects_cache,
            &self.edge_cache,
            &self.editor,
            cam,
            screen_pt,
        );
        let (new_edge, new_port, new_resize) = match target {
            HitTarget::Port(nid, side) => (None, Some((nid, side)), None),
            HitTarget::Resize(item, handle) => (None, None, Some((item, handle))),
            HitTarget::Edge(eid) => (Some(eid), None, None),
            _ => (None, None, None),
        };
        if self.editor.hovered_edge != new_edge
            || self.editor.hovered_port != new_port
            || self.editor.hovered_resize != new_resize
        {
            self.editor.hovered_edge = new_edge;
            self.editor.hovered_port = new_port;
            self.editor.hovered_resize = new_resize;
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(drag) = &mut self.order_drag {
            drag.copy_revisit = event.modifiers.alt
                && !matches!(drag.kind, OrderDragKind::Chapter { .. });
            self.finish_order_drag(window, cx);
            return;
        }
        if self.finish_active_drag(cx) {
            cx.notify();
        }
    }

    fn finish_order_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.order_drag.take() else {
            return;
        };

        if !drag.started {
            // Pure click without dragging selects the node / step / chapter's first step.
            match drag.kind {
                OrderDragKind::Node { node_id, .. } => {
                    self.editor.set_tool(EditTool::Select);
                    self.editor.select_only(Selectable::Node(node_id));
                    self.focus_nodes_in_edit_mode(&[node_id], window, cx);
                }
                OrderDragKind::Step { from_step } => {
                    self.select_and_focus_step(from_step, window, cx);
                }
                OrderDragKind::Chapter { from_chapter } => {
                    if let Some((start, end)) = self.store.board().chapter_step_range(from_chapter)
                        && start < end
                    {
                        self.select_and_focus_step(start, window, cx);
                    }
                }
            }
            return;
        }

        let Some(target) = drag.target else {
            cx.notify();
            return;
        };

        let rev_before = self.store.revision();
        let lang = current_lang(cx);
        match (drag.kind, target) {
            (
                OrderDragKind::Node { node_id, from_step },
                OrderDropTarget::NewStepAt(slot),
            ) => {
                if drag.copy_revisit {
                    if let Some(idx) = self.store.add_revisit_step(
                        &[node_id],
                        slot.step_idx,
                        slot.before_chapter_idx,
                    ) {
                        self.show_toast(lang.toast_added_revisit(idx + 1), cx);
                    }
                } else {
                    let was_multi = self
                        .store
                        .board()
                        .steps
                        .get(from_step)
                        .is_some_and(|g| g.len() > 1);
                    self.store.move_node_from_step_to_new_step_at_slot(
                        from_step,
                        node_id,
                        slot.step_idx,
                        slot.before_chapter_idx,
                    );
                    if self.store.revision() != rev_before {
                        self.show_toast(
                            if was_multi {
                                lang.toast_split_step()
                            } else {
                                lang.toast_reordered_steps()
                            },
                            cx,
                        );
                    }
                }
            }
            (
                OrderDragKind::Node { node_id, from_step },
                OrderDropTarget::IntoStep { step, insert_pos },
            ) => {
                if drag.copy_revisit {
                    if self.store.add_revisit_into_step(node_id, step, insert_pos) {
                        self.show_toast(lang.toast_added_revisit(step + 1), cx);
                    }
                } else {
                    self.store
                        .move_node_from_step_into_step(from_step, node_id, step, insert_pos);
                    if self.store.revision() != rev_before {
                        self.show_toast(
                            if from_step == step {
                                lang.toast_reordered_in_step()
                            } else {
                                lang.toast_merged_into_step()
                            },
                            cx,
                        );
                    }
                }
            }
            (OrderDragKind::Step { from_step }, OrderDropTarget::MoveStepTo(slot)) => {
                if drag.copy_revisit {
                    let group = self
                        .store
                        .board()
                        .steps
                        .get(from_step)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(idx) = self.store.add_revisit_step(
                        &group,
                        slot.step_idx,
                        slot.before_chapter_idx,
                    ) {
                        self.show_toast(lang.toast_added_revisit(idx + 1), cx);
                    }
                } else {
                    self.store
                        .move_step_to_slot(from_step, slot.step_idx, slot.before_chapter_idx);
                    if self.store.revision() != rev_before {
                        self.show_toast(lang.toast_reordered_steps(), cx);
                    }
                }
            }
            (
                OrderDragKind::Chapter { from_chapter },
                OrderDropTarget::MoveChapterBefore(before_ch),
            ) => {
                self.store.move_chapter(from_chapter, before_ch);
                if self.store.revision() != rev_before {
                    self.show_toast(lang.toast_reordered_steps(), cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn select_and_focus_step(
        &mut self,
        step_idx: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.store.board().steps.get(step_idx).cloned() else {
            return;
        };
        if group.is_empty() {
            return;
        }
        self.editor.set_tool(EditTool::Select);
        self.editor.clear_selection();
        for &nid in &group {
            self.editor.selected.push(Selectable::Node(nid));
        }
        self.focus_nodes_in_edit_mode(&group, window, cx);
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
                    // Pure click without dragging on an already-selected multi-selection narrows to the clicked item/group.
                    let grp = expand_item_group(self.store.board(), clicked_item);
                    self.editor.select_many(grp);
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
                    // Pure click on a port without dragging keeps the node (or its locked group) selected.
                    let grp = expand_item_group(self.store.board(), Selectable::Node(from_node));
                    self.editor.select_many(grp);
                } else if let Some(target_id) = hover_target {
                    if self
                        .store
                        .add_edge(from_node, target_id, String::new(), from_side, Side::Auto)
                        .is_none()
                    {
                        let lang = current_lang(cx);
                        self.show_toast(lang.toast_two_nodes_already_connected(), cx);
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

        let lang = current_lang(cx);
        match menu {
            ActiveMenu::NewAndConnect {
                from_node,
                from_side,
                screen_pos,
                world_pos,
            } => {
                let entries = vec![
                    MenuEntry::Header(lang.ctx_new_and_connect()),
                    make_action(
                        "menu-nc-text",
                        lang.card_text_short(),
                        Some("T"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Text,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-image",
                        lang.card_image_short(),
                        Some("I"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Image,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-code",
                        lang.card_code_short(),
                        Some("C"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Code,
                                world_pos,
                                window,
                                cx,
                            );
                        }),
                    ),
                    make_action(
                        "menu-nc-sticky",
                        lang.card_sticky_short(),
                        Some("S"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.create_and_connect_node(
                                from_node,
                                from_side,
                                EditTool::Sticky,
                                world_pos,
                                window,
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
                    MenuEntry::Header(lang.ctx_new_header()),
                    make_action(
                        "menu-new-text",
                        lang.card_text_short(),
                        Some("T"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Text, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-image",
                        lang.card_image_short(),
                        Some("I"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Image, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-code",
                        lang.card_code_short(),
                        Some("C"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Code, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-sticky",
                        lang.card_sticky_short(),
                        Some("S"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Sticky, world_pos, window, cx);
                        }),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-new-label",
                        lang.free_label_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Label, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-frame",
                        lang.free_frame_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Frame, world_pos, window, cx);
                        }),
                    ),
                    make_action(
                        "menu-new-shape",
                        lang.free_shape_short(),
                        None,
                        false,
                        Box::new(move |v, window, cx| {
                            v.place_tool_at(EditTool::Shape, world_pos, window, cx);
                        }),
                    ),
                    MenuEntry::Separator,
                    make_action(
                        "menu-paste",
                        lang.menu_paste(),
                        Some("⌘V"),
                        false,
                        Box::new(move |v, _, cx| {
                            v.active_menu = None;
                            v.paste_at_world(world_pos, cx);
                        }),
                    ),
                    make_action(
                        "menu-fit-window",
                        lang.menu_fit_to_window(),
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
                    let has_label = self
                        .store
                        .board()
                        .edge(edge_id)
                        .is_some_and(|e| !e.label.is_empty());
                    entries.push(make_action(
                        "menu-edge-edit-label",
                        if has_label {
                            lang.ctx_edit_label()
                        } else {
                            lang.ctx_add_label()
                        },
                        Some("⏎"),
                        false,
                        Box::new(move |v, window, cx| {
                            v.begin_inline_edit_edge(edge_id, window, cx);
                        }),
                    ));
                    entries.push(make_action(
                        "menu-edge-reverse",
                        lang.ctx_reverse_edge(),
                        None,
                        false,
                        Box::new(move |v, _, cx| {
                            v.active_menu = None;
                            if !v.store.reverse_edge(edge_id) {
                                let lang = current_lang(cx);
                                v.show_toast(lang.toast_reverse_edge_exists(), cx);
                            } else {
                                cx.notify();
                            }
                        }),
                    ));
                    entries.push(MenuEntry::Separator);
                    entries.push(make_action(
                        "menu-edge-delete",
                        lang.ctx_delete_edge(),
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                } else {
                    let selected_nodes = self.editor.selected_nodes();
                    let selected_frees = self.editor.selected_frees();
                    if selected_nodes.len() == 1 && selected_frees.is_empty() {
                        let nid = selected_nodes[0];
                        entries.push(make_action(
                            "menu-edit-node-text",
                            lang.ctx_edit_text(),
                            Some("⏎"),
                            false,
                            Box::new(move |v, window, cx| {
                                v.begin_inline_edit_node(nid, window, cx);
                            }),
                        ));
                    } else if selected_nodes.is_empty()
                        && selected_frees.len() == 1
                        && self.store.board().free(selected_frees[0]).is_some_and(|f| {
                            matches!(
                                f.content,
                                FreeContent::Label { .. } | FreeContent::Frame { .. }
                            )
                        })
                    {
                        let fid = selected_frees[0];
                        entries.push(make_action(
                            "menu-edit-free-text",
                            lang.ctx_edit_text(),
                            Some("⏎"),
                            false,
                            Box::new(move |v, window, cx| {
                                v.begin_inline_edit_free(fid, window, cx);
                            }),
                        ));
                    }

                    if !selected_nodes.is_empty() {
                        entries.push(make_action(
                            "menu-play-here",
                            lang.ctx_play_from_here(),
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
                                lang.ctx_split_step(),
                                None,
                                false,
                                Box::new(move |v, _, cx| {
                                    v.active_menu = None;
                                    v.store.split_node_to_own_step(nid);
                                    let lang = current_lang(cx);
                                    v.show_toast(lang.toast_split_step(), cx);
                                }),
                            ));
                        }
                        entries.push(make_action(
                            "menu-add-revisit",
                            lang.ctx_add_revisit(),
                            None,
                            false,
                            Box::new(move |v, _, cx| {
                                v.active_menu = None;
                                let end = v.store.board().steps.len();
                                if let Some(idx) = v.store.add_revisit_step(&[nid], end, None) {
                                    let lang = current_lang(cx);
                                    v.show_toast(lang.toast_added_revisit(idx + 1), cx);
                                }
                            }),
                        ));
                    } else if selected_nodes.len() >= 2 {
                        entries.push(MenuEntry::Separator);
                        entries.push(make_action(
                            "menu-connect-chain",
                            lang.ctx_connect_in_order(),
                            Some("L"),
                            false,
                            Box::new(|v, _, cx| v.connect_selected_nodes(cx)),
                        ));
                        entries.push(make_action(
                            "menu-merge-step",
                            lang.ctx_combine_step(),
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
                        lang.menu_delete(),
                        Some("⌫"),
                        true,
                        Box::new(|v, _, cx| v.delete_selected(cx)),
                    ));
                }
                (screen_pos, entries)
            }
        }
    }

    /// Build the floating selection toolbar if edit-mode selection is active and not dragging.
    fn selected_item_rects(&self) -> Vec<(Selectable, Rect)> {
        let board = self.store.board();
        self.editor
            .selected
            .iter()
            .filter_map(|&item| match item {
                Selectable::Node(nid) => self
                    .node_rects_cache
                    .get(&nid)
                    .copied()
                    .map(|r| (item, r)),
                Selectable::Free(fid) => board
                    .free(fid)
                    .map(|f| (item, Rect::new(f.x, f.y, f.w, f.h))),
            })
            .collect()
    }

    fn align_selected(&mut self, axis: AlignAxis, cx: &mut Context<Self>) {
        let items = self.selected_item_rects();
        let deltas = compute_align_deltas(&items, axis);
        if self.store.apply_item_deltas(&deltas) {
            self.sync_autosave(cx);
            cx.notify();
        }
    }

    fn distribute_selected(&mut self, axis: DistributeAxis, cx: &mut Context<Self>) {
        let items = self.selected_item_rects();
        let deltas = compute_distribute_deltas(&items, axis);
        if self.store.apply_item_deltas(&deltas) {
            self.sync_autosave(cx);
            cx.notify();
        }
    }

    fn toggle_lock_selected(&mut self, cx: &mut Context<Self>) {
        if self.editor.selected.len() < 2 {
            return;
        }
        let lang = current_lang(cx);
        let selected = self.editor.selected.clone();
        if selection_shared_group(self.store.board(), &selected).is_some() {
            if self.store.ungroup_items(&selected) {
                self.sync_autosave(cx);
                self.show_toast(lang.toast_unlocked(), cx);
                cx.notify();
            }
        } else if self.store.group_items(&selected).is_some() {
            self.sync_autosave(cx);
            self.show_toast(lang.toast_locked(), cx);
            cx.notify();
        }
    }

    fn unlock_selected(&mut self, cx: &mut Context<Self>) {
        let lang = current_lang(cx);
        let selected = self.editor.selected.clone();
        if self.store.ungroup_items(&selected) {
            self.sync_autosave(cx);
            self.show_toast(lang.toast_unlocked(), cx);
            cx.notify();
        }
    }

    fn on_toggle_lock_group(
        &mut self,
        _: &ToggleLockGroup,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        self.toggle_lock_selected(cx);
    }

    fn on_unlock_group(
        &mut self,
        _: &UnlockGroup,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() || self.inline_edit.is_some() {
            return;
        }
        self.unlock_selected(cx);
    }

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
            || self.inline_edit.is_some()
            || self.active_menu.is_some()
            || self.revisit_pick_after.is_some()
            || self.order_drag.as_ref().is_some_and(|d| d.started)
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
                    has_label: !edge.label.is_empty(),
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
                            NodeContent::Sticky { .. } => FloatingToolbarKind::SingleStyledCard {
                                node_id: nid,
                                style: node.style.clone(),
                            },
                            NodeContent::Image { .. } => FloatingToolbarKind::SingleImage {
                                node_id: nid,
                                style: node.style.clone(),
                            },
                            NodeContent::Code {
                                lang, line_numbers, ..
                            } => FloatingToolbarKind::SingleCode {
                                node_id: nid,
                                lang: *lang,
                                line_numbers: *line_numbers,
                            },
                        }
                    }
                    Selectable::Free(_) => return None,
                }
            } else {
                let node_count = self.editor.selected_nodes().len();
                let is_locked = selection_shared_group(board, &self.editor.selected).is_some();
                FloatingToolbarKind::Multi {
                    count: self.editor.selected.len(),
                    node_count,
                    is_locked,
                }
            };
            (bounds, kind)
        };

        let target_screen = cam.world_rect_to_screen(world_bounds);
        // Leave clearance above the top floating connection port whenever ports are visible
        // (single selected card or single selected lock-group).
        let port_clearance =
            if active_port_source(board, &self.node_rects_cache, &self.editor).is_some() {
                crate::engine::port_outset_screen_px(cam.s)
                    + crate::engine::port_diameter_screen_px(cam.s) * 0.5
                    + 6.0
            } else {
                10.0
            };
        let entity = cx.entity().downgrade();
        let e_style = entity.clone();
        let e_size = entity.clone();
        let e_pick_img = entity.clone();
        let e_lang = entity.clone();
        let e_ln = entity.clone();
        let e_sides = entity.clone();
        let e_edge_lbl = entity.clone();
        let e_rev = entity.clone();
        let e_align = entity.clone();
        let e_dist = entity.clone();
        let e_lock = entity.clone();
        let e_conn = entity.clone();
        let e_merge = entity.clone();
        let e_play = entity;

        let ui_lang = current_lang(cx);
        Some(render_floating_toolbar(
            target_screen,
            port_clearance,
            viewport,
            kind,
            &self.template,
            &self.ui_theme,
            ui_lang,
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
                on_pick_image: Box::new(move |nid, window, cx| {
                    let _ = e_pick_img.update(cx, |view, cx| {
                        view.pick_image_for_node(nid, window, cx);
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
                on_edit_edge_label: Box::new(move |eid, window, cx| {
                    let _ = e_edge_lbl.update(cx, |view, cx| {
                        view.begin_inline_edit_edge(eid, window, cx);
                    });
                }),
                on_reverse_edge: Box::new(move |eid, _window, cx| {
                    let _ = e_rev.update(cx, |view, cx| {
                        if !view.store.reverse_edge(eid) {
                            let lang = current_lang(cx);
                            view.show_toast(lang.toast_reverse_edge_exists(), cx);
                        } else {
                            cx.notify();
                        }
                    });
                }),
                on_align: Box::new(move |axis, _window, cx| {
                    let _ = e_align.update(cx, |view, cx| {
                        view.align_selected(axis, cx);
                    });
                }),
                on_distribute: Box::new(move |axis, _window, cx| {
                    let _ = e_dist.update(cx, |view, cx| {
                        view.distribute_selected(axis, cx);
                    });
                }),
                on_toggle_lock: Box::new(move |_window, cx| {
                    let _ = e_lock.update(cx, |view, cx| {
                        view.toggle_lock_selected(cx);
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
        self.ensure_caches(window, cx);
        self.sync_autosave(cx);

        let viewport = Self::viewport_size2(window);
        if !self.camera_initialized {
            self.camera_initialized = true;
            self.last_viewport = viewport;
            let initial = self.compute_fit_camera(viewport);
            self.camera.snap_to(initial);
        } else if (self.last_viewport.w - viewport.w).abs() > 0.5
            || (self.last_viewport.h - viewport.h).abs() > 0.5
        {
            let prev_viewport = self.last_viewport;
            self.last_viewport = viewport;
            if let Some(play) = &self.play {
                let target = play.player.target_camera(
                    self.store.board(),
                    &self.node_rects_cache,
                    viewport,
                );
                self.camera.snap_to(target);
            } else {
                let now = self.now_secs();
                let rescaled = self
                    .camera
                    .sample(now)
                    .scale_for_viewport_resize(prev_viewport, viewport);
                self.camera.snap_to(rescaled);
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

        let tier = if !self.camera.is_animating(now) && cam.s > HIGH_ZOOM_THRESHOLD {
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
        let is_inline_editing = self.inline_edit.is_some()
            || self.title_rename_field.is_some()
            || self.order_edit.is_some();
        let accent = self.ui_theme.accent;

        // Keep active inline-editing font sizes & wrap widths synced to live camera zoom.
        if let Some(session) = &self.inline_edit {
            session.sync_scale(self.store.board(), cam, &self.template, cx);
        }
        let editing_node_id = self
            .inline_edit
            .as_ref()
            .and_then(|s| s.editing_node_id());
        let editing_free_label_id = self.inline_edit.as_ref().and_then(|s| match &s.fields {
            InlineEditFields::FreeLabel { free_id, .. } => Some(*free_id),
            _ => None,
        });
        let editing_frame_id = self.inline_edit.as_ref().and_then(|s| match &s.fields {
            InlineEditFields::FreeFrame { free_id, .. } => Some(*free_id),
            _ => None,
        });
        let editing_edge_id = self
            .inline_edit
            .as_ref()
            .and_then(|s| s.editing_edge_id());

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
            .filter(|f| {
                editing_free_label_id != Some(f.id)
                    && is_rect_visible(Rect::new(f.x, f.y, f.w, f.h))
            })
            .map(|f| {
                let op = self
                    .play
                    .as_ref()
                    .map_or(1.0, |p| p.anim.free_opacity(f.id, now, &motion));
                let sel = !is_playing && !is_inline_editing && self.editor.is_free_selected(f.id);
                (f, op, sel)
            })
            .collect();
        let frames_layer = render_frames_layer(
            &visible_frees,
            editing_frame_id,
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
            if editing_node_id == Some(node.id) {
                continue;
            }
            let world_rect = self
                .node_rects_cache
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| Rect::new(node.x, node.y, node.w, node.min_h.max(1.0)));
            if !is_rect_visible(world_rect) {
                continue;
            }

            let (opacity, offset_y, play_visual, highlight_strength) =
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
                    (op, oy, Some(effective_visual), hl)
                } else {
                    (1.0, 0.0, None, 0.0)
                };

            let Some(baked) = self
                .card_cache
                .get_or_bake_card(
                    node,
                    tier,
                    &self.template,
                    &self.highlight_cache,
                    &self.image_dims,
                )
                .cloned()
            else {
                continue;
            };

            let image_overlay = match &node.content {
                NodeContent::Image {
                    asset: Some(key), ..
                } => self
                    .decoded_images
                    .get(key)
                    .map(|d| (d.image.clone(), d.pixel_w, d.pixel_h)),
                _ => None,
            };

            let selected = !is_playing
                && (self.editor.is_node_selected(node.id)
                    || self.revisit_hover_node == Some(node.id));
            let dragging = self.revisit_pick_after.is_none() && selected && is_dragging_cards;
            let step_badge = if !is_playing && self.order_panel_open {
                let steps = board.node_steps(node.id);
                let badge_text = match steps.len() {
                    0 => None,
                    1 => Some(format!("{}", steps[0] + 1)),
                    2..=3 => Some(
                        steps
                            .iter()
                            .map(|s| (s + 1).to_string())
                            .collect::<Vec<_>>()
                            .join("·"),
                    ),
                    n => Some(format!("{}·{}…({n})", steps[0] + 1, steps[1] + 1)),
                };
                badge_text.and_then(|text| {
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
                focus_ring: self.template.node_focus_ring(node),
                selected,
                dragging,
                step_badge,
                image_overlay,
                baked,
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
                    let is_ghost_edge = matches!(
                        visual,
                        EdgePlayVisual::PendingGhost
                            | EdgePlayVisual::Hidden
                    ) && ghost > 0.005;
                    let color = match visual {
                        EdgePlayVisual::Highlighted => self.template.highlight,
                        EdgePlayVisual::PendingGhost => {
                            self.template.edge_pending.opacity(0.55 * ghost)
                        }
                        EdgePlayVisual::Hidden if ghost > 0.005 => {
                            self.template.edge_pending.opacity(0.55 * ghost)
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
                        dashed: is_ghost_edge,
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
                    let label_str = if editing_edge_id == Some(edge.id) {
                        ""
                    } else {
                        edge.label.as_str()
                    };
                    Some(EdgeRenderSpec {
                        geometry: geo,
                        label: label_str,
                        color,
                        stroke_width: if is_selected { 3.0 } else { EDGE_STROKE_WIDTH },
                        selected_glow: is_selected.then(|| accent.opacity(0.22)),
                        dashed: false,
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
            && !is_inline_editing
            && !is_dragging_cards
            && !is_resizing
            && !is_wiring
            && self.editor.tool == EditTool::Select
        {
            let mut ports = Vec::new();
            if let Some((anchor_id, rect, rotation)) =
                active_port_source(board, &self.node_rects_cache, &self.editor)
            {
                for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                    let pos = node_port_world_pos(rect, rotation, side, cam.s);
                    let hovered = self.editor.hovered_port == Some((anchor_id, side));
                    ports.push((pos, hovered));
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
            && let Some(&raw_src_rect) = self.node_rects_cache.get(&from_node)
        {
            let (src_rect, src_rot) = src_node
                .group_id
                .and_then(|gid| lock_group_bounds(board, &self.node_rects_cache, gid))
                .map_or((raw_src_rect, src_node.rotation), |gb| (gb, 0.0));
            let from_world = node_port_world_pos(src_rect, src_rot, from_side, cam.s);
            let to_screen = Point2::new(f32::from(current_screen.x), f32::from(current_screen.y));
            let target_info = hover_target.and_then(|tid| {
                let tnode = board.node(tid)?;
                if let Some(tgid) = tnode.group_id
                    && tnode.group_id != src_node.group_id
                    && let Some(gb) = lock_group_bounds(board, &self.node_rects_cache, tgid)
                {
                    return Some((gb, 0.0, 12.0));
                }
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

        let resize_affordance_layer = if !is_playing
            && !is_inline_editing
            && self.active_menu.is_none()
            && !is_panning
            && !is_dragging_cards
            && !is_wiring
        {
            let target_and_handle = match self.drag {
                Some(DragSession::Resize { target, handle, .. }) => Some((target, handle, true)),
                None => self.editor.hovered_resize.map(|(t, h)| (t, h, false)),
                _ => None,
            };
            target_and_handle.and_then(|(item, handle, active)| {
                let (rect, rotation) = match item {
                    Selectable::Node(nid) => {
                        let node = board.node(nid)?;
                        (*self.node_rects_cache.get(&nid)?, node.rotation)
                    }
                    Selectable::Free(fid) => {
                        let free = board.free(fid)?;
                        (
                            Rect::new(free.x, free.y, free.w.max(1.0), free.h.max(1.0)),
                            0.0,
                        )
                    }
                };
                Some(render_resize_affordance_layer(
                    rect, rotation, handle, active, cam, accent,
                ))
            })
        } else {
            None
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
        } else if is_panning
            || is_dragging_cards
            || self.order_drag.as_ref().is_some_and(|d| d.started)
        {
            CursorStyle::ClosedHand
        } else if self.revisit_pick_after.is_some()
            || self.editor.tool.is_creation_tool()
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
            } else if is_inline_editing {
                "Canvas"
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
            .on_action(cx.listener(Self::on_new_board))
            .on_action(cx.listener(Self::on_open_board))
            .on_action(cx.listener(Self::on_save_board))
            .on_action(cx.listener(Self::on_save_board_as))
            .on_action(cx.listener(Self::on_rename_board))
            .on_action(cx.listener(Self::on_export_html))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_fit_to_window))
            .on_action(cx.listener(Self::on_play_from_start))
            .on_action(cx.listener(Self::on_play_from_selected))
            .on_action(cx.listener(Self::on_resize_max_16_9))
            .on_action(cx.listener(Self::on_toggle_fullscreen))
            .on_action(cx.listener(Self::on_toggle_shortcuts))
            .on_action(cx.listener(Self::on_edit_undo))
            .on_action(cx.listener(Self::on_edit_redo))
            .on_action(cx.listener(Self::on_edit_paste))
            .on_action(cx.listener(Self::on_edit_delete))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_edit_escape))
            .on_action(cx.listener(Self::on_edit_text))
            .on_action(cx.listener(Self::on_tool_select))
            .on_action(cx.listener(Self::on_tool_text))
            .on_action(cx.listener(Self::on_tool_image))
            .on_action(cx.listener(Self::on_tool_code))
            .on_action(cx.listener(Self::on_tool_sticky))
            .on_action(cx.listener(Self::on_connect_selected))
            .on_action(cx.listener(Self::on_merge_selected_step))
            .on_action(cx.listener(Self::on_toggle_lock_group))
            .on_action(cx.listener(Self::on_unlock_group))
            .on_action(cx.listener(Self::on_toggle_order_panel))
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
            .on_drop::<ExternalPaths>(cx.listener(Self::on_drop_external_paths))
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
        if let Some(affordance) = resize_affordance_layer {
            root = root.child(affordance);
        }
        if let Some(wire) = wire_preview_layer {
            root = root.child(wire);
        }
        if !is_playing
            && let Some(session) = &self.inline_edit
        {
            let active_image = session.editing_node_id().and_then(|nid| {
                let node = board.node(nid)?;
                let NodeContent::Image {
                    asset: Some(key), ..
                } = &node.content
                else {
                    return None;
                };
                let decoded = self.decoded_images.get(key)?;
                let slot_h = self
                    .card_cache
                    .node_image_slot(nid)
                    .map_or(self.template.image_metrics.image_height, |(r, _)| r.h);
                Some((decoded.image.clone(), decoded.pixel_w, decoded.pixel_h, slot_h))
            });
            let lang = current_lang(cx);
            if let Some(editor_el) = render_inline_editor(
                session,
                board,
                &self.node_rects_cache,
                &self.edge_cache,
                active_image,
                cam,
                &self.template,
                &self.ui_theme,
                lang,
                window,
                cx,
            ) {
                root = root.child(editor_el);
            }
        }
        if !is_playing && board.nodes.is_empty() && board.frees.is_empty() {
            let lang = current_lang(cx);
            let hint_left = if self.order_panel_open {
                ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH
            } else {
                0.0
            };
            root = root.child(render_empty_canvas_hint(hint_left, &self.ui_theme, lang));
        }

        // 6. Mode-specific fixed screen-space chrome overlay.
        if let Some(play) = &self.play {
            if let Some(progress_snap) = board.playback_progress(play.player.step) {
                let anim_fills: Vec<f32> = progress_snap
                    .segments
                    .iter()
                    .map(|seg| play.anim.chapter_fill(seg.id, seg.fill, now, &motion))
                    .collect();
                root = root.child(render_play_chapter_progress(
                    &progress_snap,
                    &anim_fills,
                    &self.template,
                ));
            }
            let hud_op = play.anim.hud_opacity(now, &motion);
            if hud_op > 0.005 {
                let entity = cx.entity().downgrade();
                let entity_prev = entity.clone();
                let entity_next = entity.clone();
                let entity_over = entity.clone();
                let entity_prog = entity.clone();
                let entity_exit = entity.clone();
                let entity_hover = entity;

                let has_chapters = board.has_effective_chapters();
                let progress_visible = board.has_visible_progress();

                let hud = render_play_hud(
                    &play.player,
                    board.steps.len(),
                    has_chapters,
                    progress_visible,
                    zoom_percent,
                    hud_op,
                    &self.ui_theme,
                    &self.template,
                    HudCallbacks {
                        on_prev: Box::new(move |window, cx| {
                            let _ = entity_prev.update(cx, |view, cx| {
                                if let Some(p) = &mut view.play {
                                    p.player.prev();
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
                        on_toggle_progress: Box::new(move |window, cx| {
                            let _ = entity_prog.update(cx, |view, cx| {
                                let next = !view.store.board().show_progress;
                                view.store.set_show_progress(next);
                                view.sync_playback(window, cx);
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

            // Edit-mode transparent titlebar drag region + clickable rename title + top-right cluster.
            let title_el = if let Some((rename_tf, _)) = &self.title_rename_field {
                div()
                    .w(px(220.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .child(rename_tf.clone())
                    .into_any_element()
            } else {
                div()
                    .id("titlebar-board-name")
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(hover_bg))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ui.text_2)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.start_title_rename(window, cx);
                        }),
                    )
                    .child(self.doc_session.display_title_for(current_lang(cx)))
                    .into_any_element()
            };

            root = root
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(48.0))
                        .pl(px(80.0))
                        .flex()
                        .items_center()
                        .window_control_area(WindowControlArea::Drag)
                        .child(title_el),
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
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.perform_undo(window, cx);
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
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.perform_redo(window, cx);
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
                                .shadow(pill_shadow.clone())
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
                        // Quick appearance toggle button (Light ↔ Dark; edit mode only, hidden in Play)
                        .child(
                            div()
                                .id("titlebar-appearance-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow.clone())
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                    toggle_app_appearance(cx);
                                })
                                .child(if ui.is_dark() {
                                    icon_sun(15.0, ui.text_2)
                                } else {
                                    icon_moon(15.0, ui.text_2)
                                }),
                        )
                        // Settings button (`⌘,`)
                        .child(
                            div()
                                .id("titlebar-settings-btn")
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(9.0))
                                .bg(ui.panel.opacity(0.95))
                                .border_1()
                                .border_color(ui.border)
                                .shadow(pill_shadow)
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                    open_settings_window(SettingsTab::General, cx);
                                })
                                .child(icon_settings(15.0, ui.text_2)),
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

            // Left vertically-centered creation tool strip (shifts right when order panel is open).
            let tool_strip_left = if self.order_panel_open {
                TOOL_STRIP_LEFT_OPEN
            } else {
                TOOL_STRIP_LEFT_CLOSED
            };
            let weak_tool = cx.entity().downgrade();
            root = root.child(render_tool_strip(
                self.editor.tool,
                tool_strip_left,
                &self.ui_theme,
                move |tool, _window, cx| {
                    let _ = weak_tool.update(cx, |view, cx| {
                        view.set_edit_tool(tool, cx);
                    });
                },
            ));

            // Collapsible left Playback Order panel (`⌘\`) or compact top-left toggle pill.
            if self.order_panel_open {
                self.order_layout.borrow_mut().clear();
                let entity = cx.entity().downgrade();
                let e_close = entity.clone();
                let e_commit_edit = entity.clone();
                let e_add_ch = entity.clone();
                let e_toggle_prog = entity.clone();
                let e_click_step = entity.clone();
                let e_rename_step = entity.clone();
                let e_revisit_step = entity.clone();
                let e_pick_revisit = entity.clone();
                let e_cancel_revisit = entity.clone();
                let e_remove_step = entity.clone();
                let e_remove_node = entity.clone();
                let e_rename_ch = entity.clone();
                let e_del_ch = entity.clone();
                let e_press_step = entity.clone();
                let e_press_node = entity.clone();
                let e_press_ch = entity;
                let active_edit = self
                    .order_edit
                    .as_ref()
                    .map(|(target, field, _)| (*target, field.clone()));

                let lang = current_lang(cx);
                root = root.child(render_order_panel(
                    board,
                    &self.editor,
                    self.order_drag.as_ref(),
                    active_edit,
                    self.revisit_pick_after,
                    self.order_layout.clone(),
                    &self.ui_theme,
                    lang,
                    OrderPanelCallbacks {
                        on_close: Box::new(move |window, cx| {
                            let _ = e_close.update(cx, |view, cx| {
                                view.toggle_order_panel(window, cx);
                            });
                        }),
                        on_commit_edit: Box::new(move |window, cx| {
                            let _ = e_commit_edit.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                            });
                        }),
                        on_add_chapter: Box::new(move |window, cx| {
                            let _ = e_add_ch.update(cx, |view, cx| {
                                view.add_chapter_from_panel(window, cx);
                            });
                        }),
                        on_toggle_progress: Box::new(move |show, window, cx| {
                            let _ = e_toggle_prog.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.store.set_show_progress(show);
                                cx.notify();
                            });
                        }),
                        on_click_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_click_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.select_and_focus_step(step_idx, window, cx);
                            });
                        }),
                        on_rename_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_rename_step.update(cx, |view, cx| {
                                view.start_order_edit(OrderEditTarget::Step(step_idx), window, cx);
                            });
                        }),
                        on_revisit_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_revisit_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = None;
                                view.revisit_hover_node = None;
                                if view.revisit_pick_after == Some(step_idx) {
                                    view.revisit_pick_after = None;
                                } else if step_idx > 0 {
                                    view.revisit_pick_after = Some(step_idx);
                                }
                                cx.notify();
                            });
                        }),
                        on_pick_revisit_target: Box::new(move |node_ids, window, cx| {
                            let _ = e_pick_revisit.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                if let Some(after_step) = view.revisit_pick_after {
                                    view.insert_revisit_after(after_step, &node_ids, cx);
                                }
                            });
                        }),
                        on_cancel_revisit_pick: Box::new(move |_window, cx| {
                            let _ = e_cancel_revisit.update(cx, |view, cx| {
                                view.revisit_pick_after = None;
                                view.revisit_hover_node = None;
                                cx.notify();
                            });
                        }),
                        on_remove_step: Box::new(move |step_idx, window, cx| {
                            let _ = e_remove_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                if view.store.remove_step_if_redundant(step_idx) {
                                    let lang = current_lang(cx);
                                    view.show_toast(lang.toast_removed_revisit(), cx);
                                }
                                cx.notify();
                            });
                        }),
                        on_remove_node_in_step: Box::new(move |step_idx, nid, window, cx| {
                            let _ = e_remove_node.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                if view.store.remove_node_from_step(step_idx, nid) {
                                    let lang = current_lang(cx);
                                    view.show_toast(lang.toast_removed_revisit(), cx);
                                }
                                cx.notify();
                            });
                        }),
                        on_rename_chapter: Box::new(move |ch_id, window, cx| {
                            let _ = e_rename_ch.update(cx, |view, cx| {
                                view.start_order_edit(OrderEditTarget::Chapter(ch_id), window, cx);
                            });
                        }),
                        on_delete_chapter: Box::new(move |ch_id, window, cx| {
                            let _ = e_del_ch.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.store.delete_chapter(ch_id);
                                cx.notify();
                            });
                        }),
                        on_press_step: Box::new(move |from_step, label, pos, alt, window, cx| {
                            let _ = e_press_step.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = Some(OrderDragState {
                                    kind: OrderDragKind::Step { from_step },
                                    label,
                                    start_pos: pos,
                                    current_pos: pos,
                                    started: false,
                                    target: None,
                                    copy_revisit: alt,
                                });
                                cx.notify();
                            });
                        }),
                        on_press_node: Box::new(
                            move |node_id, from_step, label, pos, alt, window, cx| {
                                let _ = e_press_node.update(cx, |view, cx| {
                                    view.commit_order_edit(window, cx);
                                    view.active_menu = None;
                                    view.order_drag = Some(OrderDragState {
                                        kind: OrderDragKind::Node { node_id, from_step },
                                        label,
                                        start_pos: pos,
                                        current_pos: pos,
                                        started: false,
                                        target: None,
                                        copy_revisit: alt,
                                    });
                                    cx.notify();
                                });
                            },
                        ),
                        on_press_chapter: Box::new(move |from_chapter, label, pos, window, cx| {
                            let _ = e_press_ch.update(cx, |view, cx| {
                                view.commit_order_edit(window, cx);
                                view.active_menu = None;
                                view.order_drag = Some(OrderDragState {
                                    kind: OrderDragKind::Chapter { from_chapter },
                                    label,
                                    start_pos: pos,
                                    current_pos: pos,
                                    started: false,
                                    target: None,
                                    copy_revisit: false,
                                });
                                cx.notify();
                            });
                        }),
                    },
                ));
            } else {
                let lang = current_lang(cx);
                let weak_open = cx.entity().downgrade();
                root = root.child(render_order_toggle_pill(
                    board.steps.len(),
                    &self.ui_theme,
                    lang,
                    move |window, cx| {
                        let _ = weak_open.update(cx, |view, cx| {
                            view.toggle_order_panel(window, cx);
                        });
                    },
                ));
            }

            // Floating selection toolbar (hidden while dragging, wiring, panning, or menu open).
            if let Some(toolbar) = self.build_floating_toolbar(cam, viewport, cx) {
                root = root.child(toolbar);
            }

            // Floating popup / right-click context menu (clamped inside viewport).
            if let Some(menu) = self.active_menu {
                let (anchor, entries) = self.build_active_menu_entries(menu, cx);
                root = root.child(render_popup_menu(anchor, viewport, entries, &self.ui_theme));
            }

            // Floating ghost chip during active playback-order drag.
            if let Some(drag) = &self.order_drag
                && drag.started
            {
                root = root.child(render_order_drag_ghost(drag, &self.ui_theme));
            }

            // Floating crosshair hint pill while picking an earlier card to revisit.
            if self.revisit_pick_after.is_some()
                && let Some(pos) = self.last_pointer_screen
            {
                let lang = current_lang(cx);
                let hover_name = self
                    .revisit_hover_node
                    .and_then(|nid| board.node(nid))
                    .map(|n| n.display_name());
                root = root.child(render_revisit_pick_cursor(
                    pos,
                    hover_name.as_deref(),
                    &self.ui_theme,
                    lang,
                ));
            }
        }

        // 6b. Corner creator signature overlay (live-synced with global Settings + per-board override).
        if let Some(sig_layer) = self.render_signature_overlay(is_playing, cx) {
            root = root.child(sig_layer);
        }

        // 6c. Centered keyboard-shortcuts cheatsheet overlay (`⌘/` or `帮助 › 快捷键一览`).
        if self.shortcuts_modal_open {
            root = root.child(self.render_shortcuts_overlay(cx));
        }

        // 6d. Single-file HTML presentation export modal (`⇧⌘E` or `文件 › 导出为 HTML 演示…`).
        if self.export_modal_open {
            root = root.child(self.render_export_html_modal(cx));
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
                            .bg(self.ui_theme.toolbar_dark.opacity(0.94))
                            .border_1()
                            .border_color(self.ui_theme.toolbar_border)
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

fn image_format_from_key(asset_key: &str) -> Option<ImageFormat> {
    let ext = std::path::Path::new(asset_key)
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::Webp),
        "gif" => Some(ImageFormat::Gif),
        "bmp" => Some(ImageFormat::Bmp),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "ico" => Some(ImageFormat::Ico),
        "svg" => Some(ImageFormat::Svg),
        _ => None,
    }
}

fn default_filename_for_lang(lang: crate::model::CodeLang) -> &'static str {
    match lang {
        crate::model::CodeLang::Python => "snippet.py",
        crate::model::CodeLang::TypeScript => "snippet.ts",
        crate::model::CodeLang::JavaScript => "snippet.js",
        crate::model::CodeLang::Rust => "snippet.rs",
        crate::model::CodeLang::Shell => "script.sh",
        crate::model::CodeLang::Json => "data.json",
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
