//! Infinite canvas viewport supporting both edit mode and playback mode, with GPU-tiled
//! dot-grid background, unified Retina card surfaces, Bezier edges, edit selection & snapping,
//! smooth camera flight, and playback HUD.


mod chrome;
mod inline;
mod input;
mod overlays;
mod persistence;
mod playback;
mod render;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, BoxShadow, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle, Entity,
    ExternalPaths, FocusHandle, Focusable, FontWeight, Hsla, ImageFormat, KeyBinding, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    PathPromptOptions, PinchEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta, ScrollEvent,
    Subscription, Task, Window, WindowControlArea, actions, canvas, div, fill, point, prelude::*,
    px, size,
};
use image::{Frame, RgbaImage};

use crate::engine::{
    AlignAxis, AssetStore, BoardStore, Camera, CameraTransition, CodeSpan,
    DRAG_MOVE_THRESHOLD_SCREEN_PX, DistributeAxis, DocumentSession, EditTool, EdgeGeometry,
    EdgePlayVisual, EditorState, EscapeOutcome, ExternalChangeStatus, HitTarget, HtmlExportOptions,
    PORT_DRAG_THRESHOLD_SCREEN_PX, PastedTextKind, PlayerState, Point2, Rect, ResizeHandle,
    Selectable, Size2, SnapGuide, active_port_source, are_nodes_connected_chain,
    are_nodes_in_same_step, classify_pasted_text, compute_align_deltas,
    compute_distribute_deltas, compute_edges, compute_resize_snap, compute_resized_rect,
    compute_snap, decode_base64, default_documents_dir, default_free_for_tool,
    default_node_for_tool, display_name_from_path, ensure_html_extension, ensure_telluma_extension,
    expand_item_group, extract_clipboard_payload, highlight_code_lines, hit_test, is_draft_path,
    is_supported_image_extension, load_archive, lock_group_anchor_node, lock_group_bounds,
    node_port_world_pos, parse_clipboard_payload, point_in_rotated_rect, read_disk_fingerprint,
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
        EditCopy,
        EditPaste,
        EditDuplicate,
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
        KeyBinding::new("cmd-c", EditCopy, Some("Edit")),
        KeyBinding::new("cmd-v", EditPaste, Some("Edit")),
        KeyBinding::new("cmd-d", EditDuplicate, Some("Edit")),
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
        alt_clone: bool,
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

    /// Attach window-scoped observers (cursor safety on activation, external reload & OS appearance).
    pub fn attach_window_observers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sub = cx.observe_window_activation(window, |this, window, cx| {
            this.sync_play_cursor_visibility(window, cx);
            if window.is_window_active() {
                this.reload_if_changed_on_disk(window, cx);
            }
        });
        self._window_subs.push(sub);
        let appearance_sub = window.observe_window_appearance(|_, cx| {
            refresh_ui_theme(cx);
        });
        self._window_subs.push(appearance_sub);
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
                self.doc_session.refresh_disk_fingerprint();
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

}

impl Focusable for CanvasView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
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
