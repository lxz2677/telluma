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
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, BoxShadow, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle, Entity,
    ExternalPaths, FocusHandle, Focusable, FontWeight, Hsla, ImageFormat, KeyBinding, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad,
    PathPromptOptions, PinchEvent, Pixels, Point, RenderImage, Rgba, ScrollDelta, ScrollEvent,
    Subscription, Task, Window, WindowControlArea, WindowHandle, actions, canvas, div, fill, point,
    prelude::*, px, size,
};
use image::{Frame, RgbaImage};

use crate::engine::{
    AlignAxis, AssetStore, BoardStore, Camera, CameraTransition, ChapterProgressMetrics, CodeSpan,
    DRAG_MOVE_THRESHOLD_SCREEN_PX, DistributeAxis, DocumentSession, EditTool, EdgeGeometry,
    EdgePlayVisual, EditorState, EscapeOutcome, ExternalChangeStatus, HitTarget, HtmlExportOptions,
    PORT_DRAG_THRESHOLD_SCREEN_PX, PastedTextKind, PlayerState, Point2, Rect, ResizeHandle,
    SearchMatch, SearchTarget, Selectable, SignatureMetrics, Size2, SnapGuide, active_port_source,
    are_nodes_connected_chain, are_nodes_in_same_step, classify_pasted_text, compute_align_deltas,
    compute_distribute_deltas, compute_edges, compute_resize_snap, compute_resized_rect,
    compute_snap,
    decode_base64, default_documents_dir, default_free_for_tool, default_node_for_tool,
    display_name_from_path, ensure_html_extension, ensure_telluma_extension, expand_item_group,
    extract_clipboard_payload, format_video_duration, highlight_code_lines, hit_test,
    hit_test_marquee, is_draft_path, is_supported_image_extension, is_supported_video_extension,
    load_archive, lock_group_anchor_node, lock_group_bounds, merge_additive_selection,
    node_port_world_pos, parse_clipboard_payload, point_in_rotated_rect, read_disk_fingerprint,
    recommended_video_card_width, rename_board_file_for, save_archive, search_board,
    selection_shared_group, suggested_html_filename_for, write_board_html,
};
use crate::i18n::Lang;
use crate::model::{
    Board, Corner, EdgeId, FreeContent, FreeId, MIN_VIDEO_TRIM_SPAN_MS, Node, NodeContent, NodeId,
    Side, SignatureLayout, SignaturePlatform, StyleId, TemplateId, TextSize, ThemeMode, VideoFrame,
    VideoPlayback, effective_video_trim_range, is_video_trimmed, normalize_video_trim,
    video_poster_target_ms,
};
use crate::platform;
use crate::theme::{Template, UiTheme};

use super::app_state::{
    ToggleShortcuts, current_lang, current_ui_theme, global_settings, global_ui_theme,
    open_settings_window, refresh_ui_theme, toggle_app_appearance,
};
use super::card_cache::{
    CardBakeJob, CardTextureCache, HIGH_ZOOM_THRESHOLD, RasterTier,
    seamless_video_corner_radius,
};
use super::edge::{EDGE_STROKE_WIDTH, EdgeRenderSpec, render_edges_layer};
use super::edit_chrome::{
    FloatingToolbarKind, MenuEntry, ToolbarCallbacks, VideoTrimBarCallbacks, VideoTrimHandle,
    render_empty_canvas_hint, render_floating_toolbar, render_popup_menu, render_tool_strip,
    render_video_trim_bar,
};
use super::icons::{
    decode_icon_file, icon_chevron_left, icon_chevron_right, icon_close, icon_minus, icon_moon,
    icon_notes, icon_palette, icon_platform, icon_play, icon_plus, icon_redo, icon_search,
    icon_settings, icon_sun, icon_template_swatch, icon_undo, render_icon_image,
};
use super::inline_editor::{
    InlineEditFields, InlineEditSession, make_inline_field_config, markdown_card_metrics,
    render_inline_editor,
};
use super::node::{
    PaintableCard, render_cards_layer, render_fg_frees_layer, render_frames_layer,
    render_marquee_layer, render_ports_layer, render_resize_affordance_layer,
    render_snap_guides_layer, render_wire_preview_layer, video_preview_badge_screen_rect,
};
use super::order_panel::{
    ORDER_DRAG_THRESHOLD_PX, ORDER_PANEL_LEFT, ORDER_PANEL_TOP, ORDER_PANEL_TOP_NARROW,
    ORDER_PANEL_WIDTH, OrderDragKind, OrderDragState, OrderDropTarget, OrderEditTarget,
    OrderPanelCallbacks, OrderPanelLayout, TOOL_STRIP_LEFT_CLOSED, TOOL_STRIP_LEFT_OPEN,
    render_order_drag_ghost, render_order_panel, render_order_toggle_pill,
    render_revisit_pick_cursor,
};
use super::play_anim::PlayAnimState;
use super::play_hud::{
    ChapterProgressCallbacks, HudCallbacks, PlayHudVideoState, render_play_chapter_progress,
    render_play_hud,
};
use super::tooltip::hover_tooltip;
use super::presenter::{
    PresenterBoardSnapshot, PresenterCommand, PresenterView, open_presenter_window,
};
use super::settings_window::SettingsTab;
use super::text_field::{
    EnterMode, TextField, TextFieldConfig, TextFieldEvent, register_text_field_keybindings,
};
use super::thumbnail::render_board_thumbnail_png;

/// Number of dots per side in the pre-baked Retina GPU tile (`12 × 12 = 144` dots per sprite).
const TILE_DOT_COUNT: u32 = 12;
/// Texture pixels per dot cell (`12 × 96 = 1152 × 1152` texture: stays >= 1:1 Retina crisp up to
/// the `1.6x` playback framing cap without falling back to 1,000+ per-frame vector quads).
const TILE_CELL_PX: u32 = 96;
/// Above this screen-space dot spacing (`~186%` edit zoom), draw crisp vector quads instead of upscaling the tile.
const VECTOR_DOT_SPACING_THRESHOLD: f32 = 52.0;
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
        ResizeMax9By16,
        ToggleFullscreen,
        EditUndo,
        EditRedo,
        EditCopy,
        EditPaste,
        EditDuplicate,
        EditDelete,
        SelectAll,
        OpenSearch,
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
        ToggleSpeakerNotes,
        NotesPrevStep,
        NotesNextStep,
        PlayNext,
        PlayPrev,
        PlayHome,
        PlayEnd,
        PlayEscape,
        PlayZoomIn,
        PlayZoomOut,
        PlayResetCamera,
        PlayVideoReplay,
        PlayVideoTogglePause,
        PlayVideoToggleMute,
        TogglePresenterView,
        SetTemplateBeige,
        SetTemplateSlate,
        SetTemplateEditorial,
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
        KeyBinding::new("shift-alt-cmd-r", ResizeMax9By16, Some("Canvas")),
        KeyBinding::new("ctrl-cmd-f", ToggleFullscreen, Some("Canvas")),
        KeyBinding::new("cmd-f", OpenSearch, Some("Canvas")),
        KeyBinding::new("alt-cmd-n", ToggleSpeakerNotes, Some("Canvas")),
        KeyBinding::new("alt-cmd-[", NotesPrevStep, Some("Canvas")),
        KeyBinding::new("alt-cmd-]", NotesNextStep, Some("Canvas")),
        KeyBinding::new("shift-cmd-p", TogglePresenterView, Some("Canvas")),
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
        KeyBinding::new("=", PlayZoomIn, Some("Play")),
        KeyBinding::new("+", PlayZoomIn, Some("Play")),
        KeyBinding::new("cmd-=", PlayZoomIn, Some("Play")),
        KeyBinding::new("cmd-+", PlayZoomIn, Some("Play")),
        KeyBinding::new("-", PlayZoomOut, Some("Play")),
        KeyBinding::new("_", PlayZoomOut, Some("Play")),
        KeyBinding::new("cmd--", PlayZoomOut, Some("Play")),
        KeyBinding::new("0", PlayResetCamera, Some("Play")),
        KeyBinding::new("cmd-0", PlayResetCamera, Some("Play")),
        KeyBinding::new("r", PlayVideoReplay, Some("Play")),
        KeyBinding::new("k", PlayVideoTogglePause, Some("Play")),
        KeyBinding::new("m", PlayVideoToggleMute, Some("Play")),
        KeyBinding::new("p", TogglePresenterView, Some("Play")),
    ]);
}

/// Active pointer drag gesture in edit mode.
enum DragSession {
    /// Dragging empty canvas space pans the viewport.
    Pan { last_screen: Point<Pixels> },
    /// `Shift + dragging` empty canvas space draws an additive intersecting marquee selection box.
    Marquee {
        start_screen: Point<Pixels>,
        current_screen: Point<Pixels>,
        base_selected: Vec<Selectable>,
        started: bool,
    },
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

/// Active floating edit-mode canvas search bar state (`⌘F`).
struct CanvasSearchState {
    field: Entity<TextField>,
    _subs: Vec<Subscription>,
    query: String,
    matches: Vec<SearchMatch>,
    active_index: usize,
}

/// Active bottom floating speaker-notes editor bar state (`⌥⌘N`, edit mode only).
struct SpeakerNotesState {
    step_index: usize,
    field: Entity<TextField>,
    _subs: Vec<Subscription>,
    /// `true` once typing begins for `step_index`, batching keystrokes into a single undo step.
    editing_tx: bool,
    last_wrap_w: f32,
}

/// Active left-button gesture in playback mode (distinguishes drag-to-pan from card/link click).
struct PlayDragState {
    start_screen: Point<Pixels>,
    last_screen: Point<Pixels>,
    dragging: bool,
    hit_node: Option<NodeId>,
    hit_link: Option<String>,
    was_preview_all: bool,
}

/// Active hardware-decoded video player instance (for edit-mode preview or active play step).
pub(super) struct ActiveVideoInstance {
    pub(super) node_id: NodeId,
    pub(super) player: platform::VideoPlayer,
    /// Optional delayed start timestamp (`now_secs() + 0.20` on play-mode reveal).
    pub(super) start_at_secs: Option<f64>,
    /// Most recently decoded video frame (or frame 0 during play-mode lead-in; kept on screen
    /// when paused or when `Hold` finishes).
    pub(super) latest_frame: Option<Arc<RenderImage>>,
    pub(super) frame_w: u32,
    pub(super) frame_h: u32,
}

/// Active drag gesture on one handle of the floating video trim bar.
struct VideoTrimDragState {
    node_id: NodeId,
    handle: VideoTrimHandle,
    duration_ms: u32,
    orig_stored_start_ms: u32,
    orig_stored_end_ms: u32,
    cur_start_ms: u32,
    cur_end_ms: u32,
    grab_offset_x: f32,
    moved: bool,
    last_scrub_at: f64,
}

static NEXT_VIDEO_TEMP_SCOPE: AtomicU64 = AtomicU64::new(1);

/// Active playback runtime state (present only while in playback mode).
struct PlayRuntime {
    player: PlayerState,
    anim: PlayAnimState,
    saved_edit_camera: Camera,
    saved_notes_step: Option<usize>,
    hud_hovered: bool,
    pointer_near_bottom: bool,
    f_down: bool,
    f_hold_triggered: bool,
    f_hold_task: Option<Task<()>>,
    hovering_clickable_node: bool,
    drag: Option<PlayDragState>,
    hovered_chapter: Option<usize>,
    /// Playback step index whose video cards currently have live `VideoPlayer` instances (`None` in overview).
    active_video_step: Option<usize>,
    /// Active hardware video players strictly for `NodeContent::Video` cards in `active_video_step`.
    active_videos: Vec<ActiveVideoInstance>,
    /// Temporary session mute override toggled via `M` / HUD mute button (never mutates `Board`).
    video_session_muted: Option<bool>,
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
    /// Guard preventing overlapping background autosave writes while one is already in flight.
    autosave_in_flight: bool,
    /// Active off-thread background autosave task.
    _autosave_write_task: Option<Task<()>>,
    /// Serializes background autosave writes against explicit synchronous saves (`⌘S` / window close).
    save_lock: Arc<Mutex<()>>,
    /// Monotonic generation bumped on sync saves, board switches, or discards to supersede older async autosaves.
    save_generation: Arc<AtomicU64>,
    /// Active async file Open/Save dialog task (keeps receiver alive while modal is open).
    _file_dialog_task: Option<Task<()>>,
    /// Transient bottom-center status toast (e.g. `"已撤销"`, `"已重做"`).
    toast_message: Option<String>,
    _toast_timer: Option<Task<()>>,
    /// Active inline board-title rename field mounted inside the top titlebar.
    title_rename_field: Option<(Entity<TextField>, Vec<Subscription>)>,
    /// Active floating canvas search bar (`⌘F`, edit mode only).
    search: Option<CanvasSearchState>,
    /// Active bottom floating speaker-notes bar (`⌥⌘N`, edit mode only).
    notes: Option<SpeakerNotesState>,
    /// Whether the per-canvas signature settings popover is open (edit mode only).
    signature_popover_open: bool,
    /// Whether the left tool strip `+` atomic mini-cards popover is open.
    widgets_popover_open: bool,
    /// Whether the top-right compact 3-dot canvas template picker popover is open.
    template_popover_open: bool,
    /// Whether the centered keyboard-shortcuts cheatsheet overlay (`⌘/`) is open.
    shortcuts_modal_open: bool,
    /// Whether the single-file HTML presentation export modal (`⇧⌘E`) is open.
    export_modal_open: bool,
    /// Export modal toggle: include creator signature snapshot in exported HTML.
    export_include_signature: bool,
    /// Export modal toggle: include speaker notes for offline `#presenter` view (only shown when board has notes).
    export_include_notes: bool,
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
    /// Linked independent Presenter window while open during playback (`Step C2`).
    presenter_window: Option<WindowHandle<PresenterView>>,
    /// In-flight async task opening `presenter_window` (dropping cancels the open request).
    presenter_open_task: Option<Task<()>>,
    /// Most recent host portrait orientation (`viewport.h > viewport.w`) synced to PresenterWindow.
    presenter_stage_portrait: bool,
    /// Set when Light/Dark theme or language changes during playback so Presenter previews refresh.
    presenter_snapshot_dirty: bool,
    /// `true` while live speaker-notes typing from `PresenterWindow` holds an open undo transaction.
    presenter_notes_tx: bool,
    /// Pending background `HighZoom` jobs for currently visible cards (not yet started).
    high_zoom_queue: VecDeque<CardBakeJob>,
    /// Node currently being rasterized on the background thread (at most one at a time).
    high_zoom_active: Option<NodeId>,
    /// Active single-stream background worker rasterizing `HighZoom` surfaces without blocking UI.
    _high_zoom_worker: Option<Task<()>>,
    /// One-shot batch of pre-baked `Standard` textures queued for GPU `MetalAtlas` upload on the
    /// first painted frame of playback so mid-flight card reveals never stall on texture upload.
    pending_gpu_prewarm: Vec<Arc<RenderImage>>,
    /// Active in-place edit-mode video preview player (dropped immediately on drag/click-away/play).
    edit_video_preview: Option<ActiveVideoInstance>,
    /// Video card currently showing the floating non-destructive Start/End trim bar in edit mode.
    trimming_video_node: Option<NodeId>,
    /// Captured screen-space `(left_x, width)` of the active trim slider track.
    video_trim_track_bounds: Rc<RefCell<(f32, f32)>>,
    /// Active drag state when dragging a trim start/end handle.
    video_trim_drag: Option<VideoTrimDragState>,
    /// Monotonic generation per video node to discard stale async trimmed-poster extractions.
    video_poster_gen: HashMap<NodeId, u64>,
    /// Old live video frame textures queued for release via `window.drop_image` on next render pass.
    pending_drop_images: Vec<Arc<RenderImage>>,
    /// Unique per-window scope ID for cached video temp filenames (`telluma-video-<pid>-w<scope>-<hash>.<ext>`).
    video_temp_scope: u64,
    /// Cached on-disk temp files keyed by content-hash asset key (`assets/<sha256>.<ext>`),
    /// written at most once per asset and cleaned up on board switch or [`Drop`].
    video_temp_files: HashMap<String, PathBuf>,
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
        let image_dims = assets.image_dimensions();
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
            autosave_in_flight: false,
            _autosave_write_task: None,
            save_lock: Arc::new(Mutex::new(())),
            save_generation: Arc::new(AtomicU64::new(0)),
            _file_dialog_task: None,
            toast_message: None,
            _toast_timer: None,
            title_rename_field: None,
            search: None,
            notes: None,
            signature_popover_open: false,
            widgets_popover_open: false,
            template_popover_open: false,
            shortcuts_modal_open: false,
            export_modal_open: false,
            export_include_signature: true,
            export_include_notes: true,
            export_open_in_browser: true,
            signature_custom_icons: HashMap::new(),
            last_lang: lang,
            last_theme_mode: ui_theme.mode,
            _settings_sub: None,
            _theme_sub: None,
            _window_subs: Vec::new(),
            play: None,
            presenter_window: None,
            presenter_open_task: None,
            presenter_stage_portrait: false,
            presenter_snapshot_dirty: false,
            presenter_notes_tx: false,
            high_zoom_queue: VecDeque::new(),
            high_zoom_active: None,
            _high_zoom_worker: None,
            pending_gpu_prewarm: Vec::new(),
            edit_video_preview: None,
            trimming_video_node: None,
            video_trim_track_bounds: Rc::new(RefCell::new((0.0, 0.0))),
            video_trim_drag: None,
            video_poster_gen: HashMap::new(),
            pending_drop_images: Vec::new(),
            video_temp_scope: NEXT_VIDEO_TEMP_SCOPE.fetch_add(1, Ordering::Relaxed),
            video_temp_files: HashMap::new(),
        };
        if let Some(settings_store) = global_settings(cx) {
            let sub = cx.observe(&settings_store, |this, _, cx| {
                this.sync_signature_custom_icons(cx);
                let lang = current_lang(cx);
                if let Some(search) = &this.search {
                    search.field.update(cx, |f, cx| {
                        f.set_placeholder(lang.search_placeholder(), cx);
                    });
                }
                if let Some(notes) = &this.notes {
                    notes.field.update(cx, |f, cx| {
                        f.set_placeholder(lang.notes_bar_placeholder(), cx);
                    });
                }
                if this.play.is_some() {
                    let always_hide = global_settings(cx)
                        .is_some_and(|s| s.read(cx).settings().playback.always_hide_cursor);
                    if !always_hide {
                        platform::set_cursor_always_hidden(false);
                    }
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
                if let Some(search) = &this.search {
                    search.field.update(cx, |f, cx| {
                        f.update_colors(
                            next_ui.text,
                            next_ui.text_3,
                            next_ui.accent,
                            gpui::transparent_black(),
                            gpui::transparent_black(),
                            cx,
                        );
                    });
                }
                if let Some(notes) = &this.notes {
                    notes.field.update(cx, |f, cx| {
                        f.update_colors(
                            next_ui.text,
                            next_ui.text_3,
                            next_ui.accent,
                            gpui::transparent_black(),
                            gpui::transparent_black(),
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
        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            this.sync_presenter_host_display_state(window, cx);
        });
        self._window_subs.push(bounds_sub);
    }

    /// Begin inline renaming the board title right inside the top titlebar.
    fn start_title_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.template_popover_open = false;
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
            TextFieldEvent::SubmitEnter | TextFieldEvent::SubmitShiftEnter => {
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

    pub(super) fn queue_drop_video_instance(&mut self, inst: ActiveVideoInstance) {
        if let Some(img) = inst.latest_frame {
            self.pending_drop_images.push(img);
        }
    }

    /// Materialize an embedded video asset to a cached temp file in `$TMPDIR` at most once per
    /// content-hash asset key and reuse it across every step revisit and edit-mode preview.
    pub(super) fn ensure_video_temp_file(&mut self, asset_key: &str) -> Option<PathBuf> {
        if let Some(existing) = self.video_temp_files.get(asset_key)
            && existing.is_file()
        {
            return Some(existing.clone());
        }
        let bytes = self.assets.get(asset_key)?;
        if bytes.is_empty() {
            return None;
        }
        let ext: String = std::path::Path::new(asset_key)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp4")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .take(8)
            .collect();
        let ext_final = if ext.is_empty() { "mp4" } else { ext.as_str() };
        let short_hash: String = std::path::Path::new(asset_key)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("clip")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(16)
            .collect();
        let short_hash = if short_hash.is_empty() {
            "clip"
        } else {
            short_hash.as_str()
        };
        let path = std::env::temp_dir().join(format!(
            "telluma-video-{}-w{}-{short_hash}.{ext_final}",
            std::process::id(),
            self.video_temp_scope,
        ));
        if std::fs::write(&path, bytes).is_err() {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        self.video_temp_files
            .insert(asset_key.to_string(), path.clone());
        Some(path)
    }

    /// Remove all cached video temp files owned by this view (called on board switch and `Drop`).
    pub(super) fn clear_video_temp_files(&mut self) {
        for (_, path) in self.video_temp_files.drain() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Immediately stop and drop any active in-place edit-mode video preview player.
    pub(super) fn stop_edit_video_preview(&mut self) -> bool {
        if let Some(inst) = self.edit_video_preview.take() {
            self.queue_drop_video_instance(inst);
            true
        } else {
            false
        }
    }

    /// Immediately drop all active play-mode video players (used on overview, exit, or step switch).
    ///
    /// Preserves `play.video_session_muted` so pressing `M` persists across steps within the
    /// current playback session (cleared automatically when `exit_play_mode` drops `self.play`).
    pub(super) fn stop_all_play_videos(&mut self) {
        let drained = if let Some(play) = &mut self.play {
            play.active_video_step = None;
            std::mem::take(&mut play.active_videos)
        } else {
            Vec::new()
        };
        for inst in drained {
            self.queue_drop_video_instance(inst);
        }
    }

    /// Toggle in-place edit-mode video preview on `nid` (clicking preview pill or double-clicking
    /// a populated `Seamless` video card).
    pub(super) fn toggle_edit_video_preview(&mut self, nid: NodeId, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        if let Some(existing) = &mut self.edit_video_preview
            && existing.node_id == nid
        {
            if !existing.player.is_paused() && !existing.player.has_ended() {
                self.stop_edit_video_preview();
            } else {
                existing.start_at_secs = None;
                existing.player.play_from_start();
            }
            cx.notify();
            return;
        }

        self.stop_edit_video_preview();
        let Some((key, looped, muted, speed, trim_start_ms, trim_end_ms)) =
            self.store.board().node(nid).and_then(|node| {
                let NodeContent::Video {
                    asset: Some(key),
                    playback,
                    speed,
                    trim_start_ms,
                    trim_end_ms,
                    muted,
                    ..
                } = &node.content
                else {
                    return None;
                };
                Some((
                    key.clone(),
                    *playback == VideoPlayback::Loop,
                    *muted,
                    *speed,
                    *trim_start_ms,
                    *trim_end_ms,
                ))
            })
        else {
            return;
        };
        let Some(temp_path) = self.ensure_video_temp_file(&key) else {
            return;
        };
        let Ok(mut player) = platform::VideoPlayer::from_file(&temp_path, looped, muted) else {
            return;
        };
        player.set_rate(speed.rate());
        player.set_trim(trim_start_ms, trim_end_ms);
        let (latest_frame, frame_w, frame_h) = match player.first_frame() {
            Some(img) => {
                let sz = img.size(0);
                (Some(img), sz.width.0.max(1) as u32, sz.height.0.max(1) as u32)
            }
            None => (None, 0, 0),
        };
        player.play_from_start();
        self.edit_video_preview = Some(ActiveVideoInstance {
            node_id: nid,
            player,
            start_at_secs: None,
            latest_frame,
            frame_w,
            frame_h,
        });
        cx.notify();
    }

    /// Live-sync `looped`, `muted`, `speed`, and trim bounds onto an active edit preview.
    pub(super) fn sync_edit_video_preview_settings(&mut self, nid: NodeId) {
        let Some(inst) = &mut self.edit_video_preview else {
            return;
        };
        if inst.node_id != nid {
            return;
        }
        if let Some(node) = self.store.board().node(nid)
            && let NodeContent::Video {
                playback,
                speed,
                trim_start_ms,
                trim_end_ms,
                muted,
                ..
            } = &node.content
        {
            inst.player.set_looped(*playback == VideoPlayback::Loop);
            inst.player.set_muted(*muted);
            inst.player.set_rate(speed.rate());
            inst.player.set_trim(*trim_start_ms, *trim_end_ms);
        }
    }

    /// Toggle the floating Start/End trim bar for `nid`.
    pub(super) fn toggle_video_trim_bar(&mut self, nid: NodeId, cx: &mut Context<Self>) {
        if self.trimming_video_node == Some(nid) {
            self.close_video_trim_bar();
        } else {
            self.video_trim_drag = None;
            self.trimming_video_node = Some(nid);
        }
        cx.notify();
    }

    /// Close the floating video trim bar and drop any paused scrub preview frame cleanly.
    pub(super) fn close_video_trim_bar(&mut self) {
        self.trimming_video_node = None;
        self.video_trim_drag = None;
        if self
            .edit_video_preview
            .as_ref()
            .is_some_and(|v| v.player.is_paused())
        {
            self.stop_edit_video_preview();
        }
    }

    /// Close the trim bar if its target node was deleted or no longer has a trimmable video asset.
    pub(super) fn prune_video_trim_state(&mut self) {
        self.video_trim_drag = None;
        if let Some(nid) = self.trimming_video_node {
            let valid = self.store.board().node(nid).is_some_and(|n| {
                matches!(
                    &n.content,
                    NodeContent::Video {
                        asset: Some(_),
                        duration_ms,
                        ..
                    } if *duration_ms > 0
                )
            });
            if !valid {
                self.close_video_trim_bar();
            }
        }
    }

    /// Bump all per-node video poster generations so any in-flight async poster extraction from
    /// before an undo/redo/board-switch is discarded cleanly.
    pub(super) fn invalidate_video_poster_generations(&mut self) {
        for slot in self.video_poster_gen.values_mut() {
            *slot = slot.wrapping_add(1);
        }
    }

    /// Ensure an `edit_video_preview` instance exists for `nid` (paused if newly created) and scrub
    /// its preview frame to `time_ms`.
    pub(super) fn scrub_edit_video_to_ms(&mut self, nid: NodeId, time_ms: u32, exact: bool) {
        let need_create = self
            .edit_video_preview
            .as_ref()
            .is_none_or(|v| v.node_id != nid);
        if need_create {
            self.stop_edit_video_preview();
            let Some((key, looped, muted, speed, trim_start_ms, trim_end_ms)) =
                self.store.board().node(nid).and_then(|node| {
                    let NodeContent::Video {
                        asset: Some(key),
                        playback,
                        speed,
                        trim_start_ms,
                        trim_end_ms,
                        muted,
                        ..
                    } = &node.content
                    else {
                        return None;
                    };
                    Some((
                        key.clone(),
                        *playback == VideoPlayback::Loop,
                        *muted,
                        *speed,
                        *trim_start_ms,
                        *trim_end_ms,
                    ))
                })
            else {
                return;
            };
            let Some(temp_path) = self.ensure_video_temp_file(&key) else {
                return;
            };
            let Ok(mut player) = platform::VideoPlayer::from_file(&temp_path, looped, muted) else {
                return;
            };
            player.set_rate(speed.rate());
            player.set_trim(trim_start_ms, trim_end_ms);
            self.edit_video_preview = Some(ActiveVideoInstance {
                node_id: nid,
                player,
                start_at_secs: None,
                latest_frame: None,
                frame_w: 0,
                frame_h: 0,
            });
        }
        if let Some(inst) = &mut self.edit_video_preview
            && inst.node_id == nid
            && let Some(frame) = inst.player.seek_paused_to_ms(time_ms, exact)
        {
            let sz = frame.size(0);
            inst.frame_w = sz.width.0.max(1) as u32;
            inst.frame_h = sz.height.0.max(1) as u32;
            if let Some(old) = inst.latest_frame.replace(frame) {
                self.pending_drop_images.push(old);
            }
        }
    }

    /// Begin dragging either the Start or End handle on the floating trim bar.
    pub(super) fn start_video_trim_drag(
        &mut self,
        nid: NodeId,
        handle: VideoTrimHandle,
        pointer_x: f32,
        cx: &mut Context<Self>,
    ) {
        let Some((duration_ms, orig_stored_start_ms, orig_stored_end_ms, start_ms, end_ms)) =
            self.store.board().node(nid).and_then(|n| {
                let NodeContent::Video {
                    duration_ms,
                    trim_start_ms,
                    trim_end_ms,
                    ..
                } = &n.content
                else {
                    return None;
                };
                if *duration_ms == 0 {
                    return None;
                }
                let (ns, ne) = normalize_video_trim(*duration_ms, *trim_start_ms, *trim_end_ms);
                let (s, e) = effective_video_trim_range(*duration_ms, *trim_start_ms, *trim_end_ms);
                Some((*duration_ms, ns, ne, s, e))
            })
        else {
            return;
        };
        let (track_left, track_w) = *self.video_trim_track_bounds.borrow();
        let handle_w = 10.0_f32;
        let usable_w = (track_w - handle_w).max(20.0);
        let dur = duration_ms.max(1) as f32;
        let handle_frac = match handle {
            VideoTrimHandle::Start => (start_ms as f32 / dur).clamp(0.0, 1.0),
            VideoTrimHandle::End => (end_ms as f32 / dur).clamp(0.0, 1.0),
        };
        let handle_center_x = track_left + handle_w * 0.5 + handle_frac * usable_w;
        let grab_offset_x = if track_w > 10.0 {
            (pointer_x - handle_center_x).clamp(-handle_w, handle_w)
        } else {
            0.0
        };
        let now = self.now_secs();
        self.video_trim_drag = Some(VideoTrimDragState {
            node_id: nid,
            handle,
            duration_ms,
            orig_stored_start_ms,
            orig_stored_end_ms,
            cur_start_ms: start_ms,
            cur_end_ms: end_ms,
            grab_offset_x,
            moved: false,
            last_scrub_at: now - 1.0,
        });
        cx.notify();
    }

    /// Update active trim handle position from pointer screen X and throttle live scrub frames.
    pub(super) fn update_video_trim_drag(&mut self, pointer_x: f32, cx: &mut Context<Self>) {
        let (track_left, track_w) = *self.video_trim_track_bounds.borrow();
        if track_w <= 10.0 {
            return;
        }
        let now = self.now_secs();
        let (nid, scrub_ms) = {
            let Some(drag) = &mut self.video_trim_drag else {
                return;
            };
            let handle_w = 10.0_f32;
            let usable_w = (track_w - handle_w).max(20.0);
            let adjusted_x = pointer_x - drag.grab_offset_x;
            let frac = ((adjusted_x - (track_left + handle_w * 0.5)) / usable_w).clamp(0.0, 1.0);
            let raw_ms = (frac * drag.duration_ms as f32).round() as u32;
            let step = if drag.duration_ms >= 60_000 { 100 } else { 50 };
            let snapped = if raw_ms <= step / 2 {
                0
            } else if raw_ms >= drag.duration_ms.saturating_sub(step / 2) {
                drag.duration_ms
            } else {
                ((raw_ms + step / 2) / step) * step
            };
            let min_span = MIN_VIDEO_TRIM_SPAN_MS.min(drag.duration_ms);
            let prev = (drag.cur_start_ms, drag.cur_end_ms);
            match drag.handle {
                VideoTrimHandle::Start => {
                    drag.cur_start_ms = snapped.min(drag.cur_end_ms.saturating_sub(min_span));
                }
                VideoTrimHandle::End => {
                    drag.cur_end_ms = snapped
                        .max(drag.cur_start_ms.saturating_add(min_span))
                        .min(drag.duration_ms);
                }
            }
            if (drag.cur_start_ms, drag.cur_end_ms) != prev {
                drag.moved = true;
            }
            let should_scrub = drag.moved && now - drag.last_scrub_at >= 0.055;
            let scrub = if should_scrub {
                drag.last_scrub_at = now;
                Some(match drag.handle {
                    VideoTrimHandle::Start => drag.cur_start_ms,
                    VideoTrimHandle::End => drag.cur_end_ms,
                })
            } else {
                None
            };
            (drag.node_id, scrub)
        };
        if let Some(ms) = scrub_ms {
            self.scrub_edit_video_to_ms(nid, ms, false);
        }
        cx.notify();
    }

    /// Commit an active trim handle drag as one atomic undo step and refresh the card poster async.
    pub(super) fn finish_video_trim_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.video_trim_drag.take() else {
            return;
        };
        let (norm_start, norm_end) =
            normalize_video_trim(drag.duration_ms, drag.cur_start_ms, drag.cur_end_ms);
        if norm_start == drag.orig_stored_start_ms && norm_end == drag.orig_stored_end_ms {
            cx.notify();
            return;
        }
        self.store
            .set_video_trim(drag.node_id, norm_start, norm_end);
        let final_scrub_ms = match drag.handle {
            VideoTrimHandle::Start => norm_start,
            VideoTrimHandle::End => {
                if norm_end == 0 {
                    drag.duration_ms
                } else {
                    norm_end
                }
            }
        };
        self.scrub_edit_video_to_ms(drag.node_id, final_scrub_ms, true);
        self.sync_edit_video_preview_settings(drag.node_id);
        self.refresh_video_poster_async(drag.node_id, cx);
        cx.notify();
    }

    /// Extract a crisp PNG poster at 95% of the video card's trimmed range on a background thread
    /// and apply it in-place without polluting undo history or leaking obsolete `AssetStore` entries.
    pub(super) fn refresh_video_poster_async(&mut self, nid: NodeId, cx: &mut Context<Self>) {
        let Some((asset_key, duration_ms, trim_start_ms, trim_end_ms)) =
            self.store.board().node(nid).and_then(|n| {
                let NodeContent::Video {
                    asset: Some(key),
                    duration_ms,
                    trim_start_ms,
                    trim_end_ms,
                    ..
                } = &n.content
                else {
                    return None;
                };
                Some((key.clone(), *duration_ms, *trim_start_ms, *trim_end_ms))
            })
        else {
            return;
        };
        let Some(temp_path) = self.ensure_video_temp_file(&asset_key) else {
            return;
        };
        let req_gen = {
            let entry = self.video_poster_gen.entry(nid).or_insert(0);
            *entry = entry.wrapping_add(1);
            *entry
        };
        let target_ms = video_poster_target_ms(duration_ms, trim_start_ms, trim_end_ms);
        cx.spawn(async move |this, cx| {
            let png_res = cx
                .background_executor()
                .spawn(async move { platform::extract_video_frame_png(&temp_path, target_ms) })
                .await;
            let Ok(png_bytes) = png_res else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                // Verify generation AND board trim state BEFORE inserting PNG bytes into `assets`.
                if view.video_poster_gen.get(&nid).copied() != Some(req_gen)
                    || !view.store.video_matches_poster_request(
                        nid,
                        &asset_key,
                        trim_start_ms,
                        trim_end_ms,
                    )
                {
                    return;
                }
                let poster_key = view.assets.insert_bytes(png_bytes, "png");
                if view.store.update_video_poster_if_matching(
                    nid,
                    &asset_key,
                    trim_start_ms,
                    trim_end_ms,
                    poster_key,
                ) {
                    view.sync_decoded_images(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Drain evicted GPU textures and poll all active hardware video players (play mode or edit
    /// preview) at display refresh rate. Returns `true` while any video needs the next frame tick.
    pub(super) fn tick_active_videos(&mut self, now: f64, window: &mut Window) -> bool {
        for img in self.pending_drop_images.drain(..) {
            let _ = window.drop_image(img);
        }

        let mut any_active = false;
        let tick_one = |inst: &mut ActiveVideoInstance, window: &mut Window| -> bool {
            if let Some(start_at) = inst.start_at_secs {
                if now >= start_at {
                    inst.start_at_secs = None;
                    inst.player.play_from_start();
                } else {
                    return true;
                }
            }
            if !inst.player.is_paused() && !inst.player.has_ended() {
                if let Some(new_frame) = inst.player.poll_frame() {
                    let sz = new_frame.size(0);
                    inst.frame_w = sz.width.0.max(1) as u32;
                    inst.frame_h = sz.height.0.max(1) as u32;
                    if let Some(old) = inst.latest_frame.replace(new_frame) {
                        let _ = window.drop_image(old);
                    }
                }
                !inst.player.is_paused() && !inst.player.has_ended()
            } else {
                false
            }
        };

        if let Some(play) = &mut self.play {
            for inst in &mut play.active_videos {
                if tick_one(inst, window) {
                    any_active = true;
                }
            }
        } else if let Some(inst) = &mut self.edit_video_preview
            && tick_one(inst, window)
        {
            any_active = true;
        }
        any_active
    }

    /// Cancel any queued background `HighZoom` jobs (used on content change, reload, or window close).
    pub(super) fn clear_high_zoom_jobs(&mut self) {
        self.high_zoom_queue.clear();
        self.high_zoom_active = None;
        self._high_zoom_worker = None;
    }

    /// Whether `node_id` is already queued or actively rasterizing on the background `HighZoom` worker.
    pub(super) fn is_high_zoom_pending(&self, node_id: NodeId) -> bool {
        self.high_zoom_active == Some(node_id)
            || self.high_zoom_queue.iter().any(|job| job.node_id == node_id)
    }

    /// Reconcile the pending background `HighZoom` queue with the cards currently visible on screen,
    /// dropping offscreen unstarted jobs so rapid pans/zooms never waste background CPU or LRU slots.
    pub(super) fn sync_high_zoom_jobs(
        &mut self,
        visible_missing: &[NodeId],
        new_jobs: Vec<CardBakeJob>,
        cx: &mut Context<Self>,
    ) {
        self.high_zoom_queue
            .retain(|job| visible_missing.contains(&job.node_id));
        for job in new_jobs {
            if !self.is_high_zoom_pending(job.node_id) {
                self.high_zoom_queue.push_back(job);
            }
        }
        if self._high_zoom_worker.is_some() || self.high_zoom_queue.is_empty() {
            return;
        }
        self._high_zoom_worker = Some(cx.spawn(async move |this, cx| {
            loop {
                let next_job = this
                    .update(cx, |view, _| {
                        let job = view.high_zoom_queue.pop_front();
                        view.high_zoom_active = job.as_ref().map(|j| j.node_id);
                        job
                    })
                    .ok()
                    .flatten();
                let Some(job) = next_job else {
                    let _ = this.update(cx, |view, _| {
                        view.high_zoom_active = None;
                        view._high_zoom_worker = None;
                    });
                    break;
                };
                let node_id = job.node_id;
                let content_hash = job.content_hash;
                let baked = cx
                    .background_executor()
                    .spawn(async move { job.execute() })
                    .await;
                let keep_going = this
                    .update(cx, |view, cx| {
                        if view.high_zoom_active == Some(node_id) {
                            view.high_zoom_active = None;
                        }
                        if let Some(card) = baked
                            && view
                                .card_cache
                                .insert_high_zoom_if_fresh(node_id, content_hash, card)
                        {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        }));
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
        let desired_tpl_id = self.store.board().template;
        let template_changed = self.template.id != desired_tpl_id;
        if template_changed {
            self.template = Template::resolve(desired_tpl_id, self.ui_theme.mode);
        }
        let theme_changed = self.last_theme_mode != self.template.mode || template_changed;
        if theme_changed {
            self.last_theme_mode = self.template.mode;
            let old_tile = std::mem::replace(
                &mut self.dot_tile,
                build_dot_grid_tile(self.template.dot_color),
            );
            let _ = window.drop_image(old_tile);
        }
        let decoded_new = self.sync_decoded_images(cx);
        let rev = self.store.revision();
        if self.caches_rev != rev || decoded_new || lang_changed || theme_changed {
            self.clear_high_zoom_jobs();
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
            if let Some(search) = &mut self.search {
                let prev_target = search.matches.get(search.active_index).map(|m| m.target);
                search.matches = search_board(self.store.board(), &search.query);
                search.active_index = prev_target
                    .and_then(|t| search.matches.iter().position(|m| m.target == t))
                    .unwrap_or(0);
            }
            self.caches_rev = rev;
            if (theme_changed || lang_changed)
                && self.play.is_some()
                && self.presenter_window.is_some()
            {
                self.presenter_snapshot_dirty = true;
            }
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
            Some(bounds) => compute_edit_fit_camera(viewport, bounds, self.order_panel_open),
            None => Camera::centered_origin(viewport),
        }
    }

    /// Smoothly fly the edit-mode camera so `bounds` occupies ~60% of the visible canvas.
    fn focus_bounds_in_edit_mode(
        &mut self,
        bounds: Rect,
        duration_secs: f64,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = Self::viewport_size2(window);
        let target = compute_edit_focus_camera(
            viewport,
            bounds,
            self.order_panel_open,
            self.notes.is_some(),
        );
        let now = self.now_secs();
        self.camera.animate_to_viewport(
            target,
            viewport,
            now,
            duration_secs,
            self.template.motion.camera_easing,
        );
        cx.notify();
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
        self.focus_bounds_in_edit_mode(bounds, 0.60, window, cx);
    }

    pub(super) fn on_open_search(
        &mut self,
        _: &OpenSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search(window, cx);
    }

    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return;
        }
        if let Some(search) = &self.search {
            let field = search.field.clone();
            field.update(cx, |f, cx| f.select_all(cx));
            let fh = field.focus_handle(cx);
            window.focus(&fh, cx);
            cx.notify();
            return;
        }

        self.commit_title_rename(window, cx);
        self.commit_order_edit(window, cx);
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.template_popover_open = false;
        self.signature_popover_open = false;
        self.revisit_pick_after = None;
        self.revisit_hover_node = None;

        let ui = self.ui_theme;
        let lang = current_lang(cx);
        let cfg = TextFieldConfig {
            placeholder: lang.search_placeholder().into(),
            multiline: false,
            enter_mode: EnterMode::EmitEvent,
            tab_spaces: None,
            font_family: ".SystemUIFont",
            font_size_px: 13.0,
            font_weight: FontWeight::NORMAL,
            line_height_ratio: 1.3,
            text_color: ui.text,
            placeholder_color: ui.text_3,
            accent_color: ui.accent,
            borderless: true,
            field_bg: gpui::transparent_black(),
            field_border: gpui::transparent_black(),
            wrap_width_px: None,
            markdown_theme: None,
        };
        let field = cx.new(|cx| TextField::new(String::new(), cfg, cx));
        let sub = cx.subscribe_in(&field, window, |this, _tf, ev, window, cx| match ev {
            TextFieldEvent::Changed(q) => {
                this.update_search_query(q.clone(), window, cx);
            }
            TextFieldEvent::SubmitEnter => {
                this.step_search_match(1, window, cx);
            }
            TextFieldEvent::SubmitShiftEnter => {
                this.step_search_match(-1, window, cx);
            }
            TextFieldEvent::CommitEdit => {
                this.close_search(window, cx);
            }
        });
        let fh = field.focus_handle(cx);
        self.search = Some(CanvasSearchState {
            field,
            _subs: vec![sub],
            query: String::new(),
            matches: Vec::new(),
            active_index: 0,
        });
        window.focus(&fh, cx);
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(super) fn update_search_query(
        &mut self,
        query: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let matches = search_board(self.store.board(), &query);
        let target_to_focus = if let Some(search) = &mut self.search {
            let prev_target = search.matches.get(search.active_index).map(|m| m.target);
            search.query = query;
            search.matches = matches;
            if search.matches.is_empty() {
                search.active_index = 0;
                None
            } else if let Some(idx) = prev_target
                .and_then(|t| search.matches.iter().position(|m| m.target == t))
            {
                search.active_index = idx;
                None
            } else {
                search.active_index = 0;
                Some(search.matches[0].target)
            }
        } else {
            None
        };
        if let Some(target) = target_to_focus {
            self.focus_search_target(target, window, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn step_search_match(
        &mut self,
        delta: isize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let target = if let Some(search) = &mut self.search {
            let len = search.matches.len();
            if len == 0 {
                return;
            }
            let next = ((search.active_index as isize + delta).rem_euclid(len as isize)) as usize;
            search.active_index = next;
            search.matches[next].target
        } else {
            return;
        };
        self.focus_search_target(target, window, cx);
    }

    fn focus_search_target(
        &mut self,
        target: SearchTarget,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.set_tool(EditTool::Select);
        let bounds = match target {
            SearchTarget::Node(nid) => {
                let grp = expand_item_group(self.store.board(), Selectable::Node(nid));
                self.editor.select_many(grp);
                self.node_rects_cache.get(&nid).copied()
            }
            SearchTarget::Free(fid) => {
                let grp = expand_item_group(self.store.board(), Selectable::Free(fid));
                self.editor.select_many(grp);
                self.store
                    .board()
                    .free(fid)
                    .map(|f| Rect::new(f.x, f.y, f.w.max(120.0), f.h.max(44.0)))
            }
            SearchTarget::Edge(eid) => {
                self.editor.select_edge(eid);
                self.edge_cache.iter().find(|g| g.edge_id == eid).map(|g| {
                    Rect::new(g.label_center.x - 140.0, g.label_center.y - 80.0, 280.0, 160.0)
                })
            }
        };
        if let Some(rect) = bounds {
            self.focus_bounds_in_edit_mode(rect, 0.42, window, cx);
        } else {
            cx.notify();
        }
    }

    // =========================================================================
    // Bottom floating Speaker Notes bar (`⌥⌘N`, edit mode only)
    // =========================================================================

    pub(super) fn finish_notes_tx(&mut self) {
        if let Some(notes) = &mut self.notes
            && notes.editing_tx
        {
            self.store.finish_edit();
            notes.editing_tx = false;
        }
    }

    pub(super) fn finish_presenter_notes_tx(&mut self) {
        if self.presenter_notes_tx {
            self.store.finish_edit();
            self.presenter_notes_tx = false;
        }
    }

    fn notes_bar_layout(&self, viewport: Size2) -> (f32, f32, f32) {
        let pad = 16.0_f32;
        let preferred_left = if self.order_panel_open {
            ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 56.0
        } else {
            68.0
        };
        let right_clearance = 24.0_f32;
        let max_full_w = (viewport.w - pad * 2.0).max(200.0);
        // When the window is narrow (e.g. 9:16 portrait) and left chrome leaves too little room,
        // span cleanly inside the viewport instead of overflowing past the right edge.
        let (left_clearance, avail_w) =
            if viewport.w - preferred_left - right_clearance >= 280.0 {
                (preferred_left, viewport.w - preferred_left - right_clearance)
            } else {
                (pad, max_full_w)
            };
        let bar_w = (avail_w - 16.0)
            .clamp(240.0_f32.min(avail_w), 640.0)
            .min(avail_w);
        let bar_left = (left_clearance + (avail_w - bar_w) * 0.5)
            .clamp(pad, (viewport.w - bar_w - pad).max(pad));
        let wrap_w = (bar_w - 32.0).max(160.0);
        (bar_left, bar_w, wrap_w)
    }

    fn make_notes_field(
        &self,
        step_index: usize,
        initial: String,
        wrap_w: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextField>, Vec<Subscription>) {
        let ui = self.ui_theme;
        let lang = current_lang(cx);
        let cfg = TextFieldConfig {
            placeholder: lang.notes_bar_placeholder().into(),
            multiline: true,
            enter_mode: EnterMode::Newline,
            tab_spaces: None,
            font_family: ".SystemUIFont",
            font_size_px: 13.5,
            font_weight: FontWeight::NORMAL,
            line_height_ratio: 1.55,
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
                let Some(active_step) = this.notes.as_ref().map(|n| n.step_index) else {
                    return;
                };
                if active_step != step_index {
                    return;
                }
                if let Some(notes) = &mut this.notes
                    && !notes.editing_tx
                {
                    this.store.begin_edit();
                    notes.editing_tx = true;
                }
                this.store.set_step_note(step_index, val.clone());
                this.sync_autosave(cx);
                cx.notify();
            }
            TextFieldEvent::CommitEdit => {
                this.close_speaker_notes(window, cx);
            }
            TextFieldEvent::SubmitEnter | TextFieldEvent::SubmitShiftEnter => {}
        });
        (field, vec![sub])
    }

    fn preferred_notes_step(&self) -> usize {
        let board = self.store.board();
        if board.steps.is_empty() {
            return 0;
        }
        self.editor
            .selected_nodes()
            .into_iter()
            .filter_map(|nid| board.rank(nid))
            .min()
            .unwrap_or(0)
            .min(board.steps.len() - 1)
    }

    pub(super) fn on_toggle_speaker_notes(
        &mut self,
        _: &ToggleSpeakerNotes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_speaker_notes(window, cx);
    }

    pub(super) fn on_notes_prev_step(
        &mut self,
        _: &NotesPrevStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.notes.is_some() {
            self.step_speaker_notes(-1, window, cx);
        }
    }

    pub(super) fn on_notes_next_step(
        &mut self,
        _: &NotesNextStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.notes.is_some() {
            self.step_speaker_notes(1, window, cx);
        }
    }

    pub(super) fn toggle_speaker_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.play.is_some() {
            self.open_presenter_for_note_editing(window, cx);
            return;
        }
        if self.notes.is_some() {
            self.close_speaker_notes(window, cx);
        } else {
            self.open_speaker_notes_at(None, true, true, window, cx);
        }
    }

    pub(super) fn open_speaker_notes_at(
        &mut self,
        step_opt: Option<usize>,
        focus_input: bool,
        fly_camera: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.play.is_some() {
            return;
        }
        let step_count = self.store.board().steps.len();
        if step_count == 0 {
            let lang = current_lang(cx);
            self.show_toast(lang.toast_notes_need_step(), cx);
            return;
        }
        let target_step = step_opt
            .unwrap_or_else(|| self.preferred_notes_step())
            .min(step_count - 1);

        self.commit_title_rename(window, cx);
        self.commit_order_edit(window, cx);
        self.commit_inline_edit(window, cx);
        self.active_menu = None;
        self.template_popover_open = false;
        self.signature_popover_open = false;

        let already_on_target = self
            .notes
            .as_ref()
            .is_some_and(|n| n.step_index == target_step);
        if !already_on_target {
            self.finish_notes_tx();
            let viewport = Self::viewport_size2(window);
            let (_, _, wrap_w) = self.notes_bar_layout(viewport);
            let initial = self.store.board().step_note(target_step).to_string();
            let (field, subs) = self.make_notes_field(target_step, initial, wrap_w, window, cx);
            self.notes = Some(SpeakerNotesState {
                step_index: target_step,
                field,
                _subs: subs,
                editing_tx: false,
                last_wrap_w: wrap_w,
            });
        }

        if focus_input && let Some(notes) = &self.notes {
            let fh = notes.field.focus_handle(cx);
            window.focus(&fh, cx);
        }
        if fly_camera {
            self.select_and_focus_step(target_step, window, cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn sync_notes_to_step(
        &mut self,
        step_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.notes.is_none() || self.play.is_some() {
            return;
        }
        let step_count = self.store.board().steps.len();
        if step_count == 0 {
            self.close_speaker_notes(window, cx);
            return;
        }
        let target = step_index.min(step_count - 1);
        if self.notes.as_ref().is_some_and(|n| n.step_index == target) {
            return;
        }
        self.finish_notes_tx();
        let viewport = Self::viewport_size2(window);
        let (_, _, wrap_w) = self.notes_bar_layout(viewport);
        let initial = self.store.board().step_note(target).to_string();
        let (field, subs) = self.make_notes_field(target, initial, wrap_w, window, cx);
        self.notes = Some(SpeakerNotesState {
            step_index: target,
            field,
            _subs: subs,
            editing_tx: false,
            last_wrap_w: wrap_w,
        });
        cx.notify();
    }

    pub(super) fn step_speaker_notes(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cur) = self.notes.as_ref().map(|n| n.step_index) else {
            return;
        };
        let step_count = self.store.board().steps.len();
        if step_count == 0 {
            self.close_speaker_notes(window, cx);
            return;
        }
        let next = (cur as isize + delta).clamp(0, step_count as isize - 1) as usize;
        if next == cur {
            return;
        }
        let was_focused = self
            .notes
            .as_ref()
            .is_some_and(|n| n.field.focus_handle(cx).is_focused(window));
        self.open_speaker_notes_at(Some(next), was_focused, true, window, cx);
    }

    pub(super) fn refresh_notes_after_board_change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cur_step) = self.notes.as_ref().map(|n| n.step_index) else {
            return;
        };
        self.finish_notes_tx();
        let step_count = self.store.board().steps.len();
        if step_count == 0 {
            self.notes = None;
            return;
        }
        let clamped = cur_step.min(step_count - 1);
        let expected = self.store.board().step_note(clamped).to_string();
        let needs_rebuild = self.notes.as_ref().is_some_and(|n| {
            n.step_index != clamped || n.field.read(cx).text() != expected.as_str()
        });
        if needs_rebuild {
            let was_focused = self
                .notes
                .as_ref()
                .is_some_and(|n| n.field.focus_handle(cx).is_focused(window));
            let viewport = Self::viewport_size2(window);
            let (_, _, wrap_w) = self.notes_bar_layout(viewport);
            let (field, subs) = self.make_notes_field(clamped, expected, wrap_w, window, cx);
            self.notes = Some(SpeakerNotesState {
                step_index: clamped,
                field,
                _subs: subs,
                editing_tx: false,
                last_wrap_w: wrap_w,
            });
            if was_focused && let Some(notes) = &self.notes {
                let fh = notes.field.focus_handle(cx);
                window.focus(&fh, cx);
            }
        }
    }

    pub(super) fn close_speaker_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_notes_tx();
        if self.notes.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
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

}

impl Focusable for CanvasView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Drop for CanvasView {
    fn drop(&mut self) {
        // Drop active hardware video players first so file handles close cleanly before removal.
        self.play = None;
        self.edit_video_preview = None;
        self.clear_video_temp_files();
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

pub(super) fn video_preview_badge_label(duration_ms: u32, is_previewing: bool) -> String {
    let icon = if is_previewing { "⏸" } else { "▶" };
    let dur = format_video_duration(duration_ms);
    if dur.is_empty() {
        icon.to_string()
    } else {
        format!("{icon} {dur}")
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
    let dot_radius = 4.0_f32;
    let aa_width = 1.25_f32;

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

/// Minimum remaining horizontal canvas width (px) before the open Order Panel is treated as a
/// floating drawer overlay instead of pushing edit-mode framing to the right.
const ORDER_PANEL_MIN_CANVAS_W: f32 = 260.0;

/// Compute the effective left inset for edit-mode fit (`⇧1`) or step focus.
///
/// On narrow portrait windows (e.g. `477×848`, `522×928`) where subtracting the open Order Panel
/// leaves `< 260px`, treat the panel as a floating drawer overlay so cards stay centered inside
/// the full viewport instead of being crushed or pushed past the right viewport edge.
fn edit_order_panel_left_inset(
    viewport_w: f32,
    order_panel_open: bool,
    open_inset: f32,
    closed_inset: f32,
    drawer_fallback_inset: f32,
) -> f32 {
    if !order_panel_open {
        return closed_inset;
    }
    if viewport_w - open_inset < ORDER_PANEL_MIN_CANVAS_W {
        drawer_fallback_inset
    } else {
        open_inset
    }
}

fn compute_edit_fit_camera(viewport: Size2, bounds: Rect, order_panel_open: bool) -> Camera {
    let left_inset = edit_order_panel_left_inset(viewport.w, order_panel_open, 330.0, 80.0, 24.0);
    Camera::fit_edit_bounds(viewport, bounds, left_inset)
}

fn compute_edit_focus_camera(
    viewport: Size2,
    bounds: Rect,
    order_panel_open: bool,
    notes_open: bool,
) -> Camera {
    let open_inset = ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 16.0;
    let left_inset =
        edit_order_panel_left_inset(viewport.w, order_panel_open, open_inset, 0.0, 0.0);
    let bottom_inset = if notes_open { 184.0 } else { 0.0 };
    let avail_w = (viewport.w - left_inset).max(200.0);
    let avail_h = (viewport.h - bottom_inset).max(200.0);
    let s = (avail_w * 0.60 / bounds.w.max(1.0))
        .min(avail_h * 0.60 / bounds.h.max(1.0))
        .clamp(crate::engine::MIN_ZOOM, 1.35);
    let center = bounds.center();
    Camera::new(
        s,
        left_inset + avail_w * 0.5 - center.x * s,
        avail_h * 0.5 - center.y * s,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_portrait_edit_fit_and_focus_treat_open_order_panel_as_floating_drawer() {
        let card = Rect::new(0.0, 0.0, 400.0, 260.0);

        for vp in [Size2::new(477.0, 848.0), Size2::new(522.0, 928.0)] {
            // Fit-to-window (`⇧1`): falls back to `left_inset = 24.0`, staying cleanly inside viewport.
            let fit_cam = compute_edit_fit_camera(vp, card, true);
            let fit_sr = fit_cam.world_rect_to_screen(card);
            assert!(
                fit_sr.x >= 23.5 && fit_sr.right() <= vp.w - 39.5,
                "fit rect {fit_sr:?} must stay inside portrait viewport {vp:?}"
            );
            assert!(
                fit_sr.w >= vp.w * 0.75,
                "card must not be crushed in portrait fit: {fit_sr:?} in {vp:?}"
            );

            // Step focus jump: falls back to `left_inset = 0.0`, centering card in full viewport.
            let focus_cam = compute_edit_focus_camera(vp, card, true, false);
            let focus_sr = focus_cam.world_rect_to_screen(card);
            let focus_cx = focus_sr.x + focus_sr.w * 0.5;
            assert!(
                (focus_cx - vp.w * 0.5).abs() < 1e-3,
                "focus center {focus_cx} must match viewport center {} for {vp:?}",
                vp.w * 0.5
            );
            assert!(
                focus_sr.x > 0.0 && focus_sr.right() < vp.w,
                "focus rect {focus_sr:?} must stay inside portrait viewport {vp:?}"
            );
        }

        // Wide desktop window still reserves the open Order Panel inset on the left.
        let wide_vp = Size2::new(1440.0, 900.0);
        let wide_fit = compute_edit_fit_camera(wide_vp, card, true);
        assert!(wide_fit.world_rect_to_screen(card).x >= 330.0);
        let wide_focus = compute_edit_focus_camera(wide_vp, card, true, false);
        let open_inset = ORDER_PANEL_LEFT + ORDER_PANEL_WIDTH + 16.0;
        let expected_cx = open_inset + (wide_vp.w - open_inset) * 0.5;
        let actual_cx = wide_focus.world_to_screen(card.center()).x;
        assert!((actual_cx - expected_cx).abs() < 1e-3);
    }
}
