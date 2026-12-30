//! Pure-logic board engine (depends only on `model`; no GPUI dependency).

pub mod camera;
pub mod editor;
pub mod export_html;
pub mod geometry;
pub mod highlight;
pub mod history;
pub mod layout;
pub mod ops;
pub mod player;
pub mod presenter;
pub mod storage;
pub mod updater;
pub mod voice;

pub use camera::{
    Camera, CameraTransition, ChapterProgressMetrics, CubicBezier, DotGridParams, MAX_ZOOM,
    MIN_ZOOM, OVERLAY_MAX_SCALE, OVERLAY_MIN_SCALE, OVERLAY_REF_HEIGHT, PLAY_PROGRESS_TOP_INSET,
    Point2, Rect, SignatureMetrics, Size2, overlay_viewport_scale,
};
pub use editor::{
    AlignAxis, DRAG_MOVE_THRESHOLD_SCREEN_PX, DistributeAxis, EDGE_HIT_DISTANCE_SCREEN_PX,
    EditTool, EditorState, FRAME_BORDER_HIT_SCREEN_PX, HitTarget, PORT_DRAG_THRESHOLD_SCREEN_PX,
    PastedTextKind, RESIZE_CORNER_INWARD_SCREEN_PX, RESIZE_CORNER_OUTWARD_SCREEN_PX,
    RESIZE_EDGE_INWARD_SCREEN_PX, ResizeHandle, SNAP_GUIDE_EXTEND_PX, SNAP_THRESHOLD_SCREEN_PX,
    SearchMatch, SearchTarget, Selectable, SnapGuide, SnapResult, active_port_source,
    aspect_fit_rect, classify_pasted_text, compute_align_deltas, compute_distribute_deltas,
    compute_resize_snap, compute_resized_rect, compute_snap, default_free_for_tool,
    default_node_for_tool, default_video_node, expand_item_group, format_video_duration,
    frame_title_pill_rect, hit_test, hit_test_edge, hit_test_frame, hit_test_marquee,
    hit_test_port, hit_test_resize, is_supported_image_extension, is_supported_video_extension,
    is_supported_video_path, merge_additive_selection, node_port_world_pos, point_in_rotated_rect,
    port_diameter_screen_px, port_hit_radius_screen_px, port_outset_screen_px,
    recommended_video_card_width, resize_edge_outward_screen_px, rotated_rect_aabb, search_board,
    selection_shared_group,
};
pub use export_html::{
    HtmlExportOptions, ensure_html_extension, export_board_to_html, suggested_html_filename,
    suggested_html_filename_for, write_board_html,
};
pub use geometry::{
    EDGE_SAMPLES, EdgeGeometry, ResolvedSide, compute_edges, lock_group_anchor_node,
    lock_group_bounds, nearest_node_for_free, node_rects_from_min_h,
};
pub use highlight::{
    CodeSpan, CodeTokenKind, InlineSpan, InlineStyle, InlineText, format_bare_url_display,
    format_markdown_link_paste, highlight_code, highlight_code_lines, is_safe_link_url,
    parse_inline_markup,
};
pub use history::{History, MAX_HISTORY_LEN};
pub use layout::{
    LayoutAnchors, LayoutMode, StepArrange, StepDirection, StepLayoutSpec, apply_layout,
    default_node_width, default_node_width_with_image, estimate_node_height,
    infer_existing_frame_wraps, min_node_height_floor,
};
pub use ops::{
    BoardClipboardPayload, BoardStore, TELLUMA_CLIPBOARD_MAGIC, are_nodes_connected_chain,
    are_nodes_in_same_step, extract_clipboard_payload, parse_clipboard_payload,
};
pub use player::{EdgePlayVisual, EscapeOutcome, NodePlayVisual, PlayerState};
pub use presenter::{
    COMPACT_PRESENTER_HEIGHT, COMPACT_PRESENTER_TOP_MARGIN, COMPACT_PRESENTER_WIDTH, DisplayRect,
    FULL_PRESENTER_HEIGHT, FULL_PRESENTER_WIDTH, PRESENTER_AUTO_SCROLL_LEAD_IN_SECS,
    PresenterLayoutMode, PresenterPlacement, PresenterStepInfo, PresenterTimer,
    VIRTUAL_PORTRAIT_PREVIEW_H, VIRTUAL_PORTRAIT_PREVIEW_W, VIRTUAL_PREVIEW_H, VIRTUAL_PREVIEW_W,
    advance_presenter_scroll, build_presenter_step_info, choose_initial_presenter_placement,
    compute_presenter_preview_boxes, format_presenter_scroll_speed, next_presenter_scroll_speed,
    next_presenter_stealth_on_toggle, placement_for_compact_size, placement_for_mode_on_display,
    presenter_scroll_px_per_sec, presenter_virtual_stage_size, preview_camera_for_player,
    simulated_next_player, step_display_title, step_presenter_font_size,
};
pub use voice::{
    ScriptToken, VOICE_READ_ANCHOR_RATIO, VOICE_STEP_COOLDOWN_SECS,
    VOICE_TAIL_ADVANCE_DELAY_SECS, VoiceFollowUpdate, VoiceFollower, VoiceHighlight,
    compute_voice_target_scroll_y, extract_contextual_hints, resolve_voice_locale,
    smooth_follow_scroll, tokenize_script,
};
pub use storage::{
    ARCHIVE_FORMAT_VERSION, ArchiveManifest, ArchiveMeta, AssetStore, DiskFileFingerprint,
    DocumentSession, ExternalChangeStatus, FILE_EXTENSION, StorageError, TellumaArchive,
    app_support_dir, decode_base64, default_documents_dir, display_name_from_path, drafts_dir,
    encode_base64, ensure_telluma_extension, import_signature_icon, import_signature_icon_for,
    is_draft_path, is_path_in_dir, load_archive, parse_open_url_to_path, peek_archive_board,
    peek_archive_meta, read_disk_fingerprint, rename_board_file, rename_board_file_for, save_archive,
    scan_draft_files, scan_draft_files_in, settings_file_path, signature_icons_dir,
    sniff_image_dimensions,
};
pub use updater::{
    AvailableUpdate, ChangelogEntry, DEFAULT_CHANGELOG_PAGE_URL_EN, DEFAULT_CHANGELOG_PAGE_URL_ZH,
    DEFAULT_DOWNLOAD_PAGE_URL, DEFAULT_SUPPORT_EMAIL, DEFAULT_UPDATE_BASE_URL,
    DEFAULT_UPDATE_PUBLIC_KEY_B64, EMBEDDED_CHANGELOG_MD, InstallTarget, PlatformReleaseArtifact,
    SemVer, StagedUpdate, UPDATE_AUTO_CHECK_INTERVAL_SECS, UPDATE_MANIFEST_SCHEMA,
    UpdateCheckOutcome, UpdateClientConfig, UpdateError, UpdateManifest, WhatsNewCheck,
    artifact_download_url, canonical_signing_message, changelog_page_url, check_for_update,
    clean_changelog_bullet, cleanup_stale_update_staging, configured_download_page_url,
    configured_update_base_url, configured_update_public_key_b64, current_app_version,
    current_app_version_str, current_platform_key, decide_whats_new_on_launch,
    download_and_stage_update, embedded_changelog_entries, evaluate_manifest,
    extract_changelog_notes, extract_macos_app_bundle_path, extract_macos_app_zip,
    generate_signing_keypair, hash_file_sha256, inspect_current_install_target,
    inspect_install_target, is_entry_new_since, is_safe_release_filename, is_valid_public_key_b64,
    manifest_url, parse_changelog_entries, public_key_from_private_b64, should_auto_check_now,
    sign_artifact, support_mailto_url, updates_staging_base_dir, verify_artifact_signature,
};
