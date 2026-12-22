//! Cross-platform `.telluma` single-file ZIP archive storage and document session state.
//!
//! Pure logic with zero GPUI dependency. Every `.telluma` file is a standard ZIP container:
//!
//! ```text
//! my-board.telluma
//! ├── manifest.json          # Archive container metadata (`format_version`, `board_version`, `app_version`)
//! ├── document.json          # Serialized `Board` (UTF-8 JSON with `version`)
//! ├── thumbnail.png          # Optional ~480x300 PNG preview for the Welcome window
//! └── assets/<sha256>.<ext>  # Deduplicated embedded images & videos stored uncompressed (`Stored`)
//! ```
//!
//! Works identically on macOS and Windows: single file in Finder / Explorer, native file
//! associations, forward-slash archive paths, and atomic temp-file replacement on save.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::i18n::Lang;
use crate::model::{BOARD_VERSION, Board, LoadError, NodeContent, TemplateId};

/// File extension (without leading dot) for Telluma canvas archives.
pub const FILE_EXTENSION: &str = "telluma";
/// Current `.telluma` ZIP container format version (independent of inner `BOARD_VERSION`).
pub const ARCHIVE_FORMAT_VERSION: u32 = 1;
/// Archive entry name for container version & app metadata.
pub const MANIFEST_ENTRY: &str = "manifest.json";
/// Archive entry name for the serialized [`Board`] JSON document.
pub const DOCUMENT_ENTRY: &str = "document.json";
/// Archive entry name for the optional Welcome-window preview thumbnail PNG.
pub const THUMBNAIL_ENTRY: &str = "thumbnail.png";
/// Archive directory prefix for embedded image assets (always forward-slash).
pub const ASSETS_PREFIX: &str = "assets/";
/// Default display title for untitled draft boards.
pub const UNTITLED_TITLE: &str = "未命名";

/// Top-level container metadata persisted as `manifest.json` inside every `.telluma` archive.
///
/// Enables clean forward/backward format migrations when Telluma's archive layout evolves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveManifest {
    #[serde(default = "default_archive_format_version")]
    pub format_version: u32,
    #[serde(default = "default_board_version")]
    pub board_version: u32,
    #[serde(default)]
    pub app_version: String,
}

const fn default_archive_format_version() -> u32 {
    ARCHIVE_FORMAT_VERSION
}

const fn default_board_version() -> u32 {
    BOARD_VERSION
}

impl Default for ArchiveManifest {
    fn default() -> Self {
        Self::current()
    }
}

impl ArchiveManifest {
    pub fn current() -> Self {
        Self {
            format_version: ARCHIVE_FORMAT_VERSION,
            board_version: BOARD_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

/// Errors returned when reading or writing a `.telluma` archive.
#[derive(Debug)]
pub enum StorageError {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    Json(serde_json::Error),
    Board(LoadError),
    MissingDocument,
    UnsupportedArchiveVersion { found: u32, supported: u32 },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "文件读写失败：{err}"),
            Self::Zip(err) => write!(f, "无法解析 .telluma 文件包：{err}"),
            Self::Json(err) => write!(f, "序列化画布失败：{err}"),
            Self::Board(err) => write!(f, "{err}"),
            Self::MissingDocument => write!(f, "文件包缺少 {DOCUMENT_ENTRY}，无法打开"),
            Self::UnsupportedArchiveVersion { found, supported } => write!(
                f,
                "这个文件包由更新版本的 Telluma 创建（文件包版本 {found}，当前仅支持至 {supported}），请升级后再打开"
            ),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<std::io::Error> for StorageError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<zip::result::ZipError> for StorageError {
    fn from(value: zip::result::ZipError) -> Self {
        Self::Zip(value)
    }
}

impl From<serde_json::Error> for StorageError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<LoadError> for StorageError {
    fn from(value: LoadError) -> Self {
        Self::Board(value)
    }
}

/// Content-addressed in-memory store for embedded binary assets (`assets/<sha256>.<ext>`).
///
/// Payloads are stored as [`Arc<[u8]>`] so cloning an [`AssetStore`] for off-thread background
/// autosaves only increments reference counts with zero video/image buffer copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetStore {
    entries: HashMap<String, Arc<[u8]>>,
}

impl AssetStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build an [`AssetStore`] pre-populated with static `(archive_path, bytes)` entries
    /// (such as built-in guide media from `model::sample::guide_embedded_assets`).
    pub fn from_embedded<'a>(entries: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Self {
        let mut store = Self::new();
        for (path, bytes) in entries {
            store.insert_raw(path.to_string(), bytes.to_vec());
        }
        store
    }

    /// Hash `bytes` with SHA-256 and store under `assets/<hash>.<ext>`, deduplicating identical
    /// payloads automatically. Returns the normalized forward-slash archive path.
    pub fn insert_bytes(&mut self, bytes: Vec<u8>, ext_hint: &str) -> String {
        let hash = hex::encode(Sha256::digest(&bytes));
        let ext = sanitize_extension(ext_hint);
        let key = format!("{ASSETS_PREFIX}{hash}.{ext}");
        self.entries
            .entry(key.clone())
            .or_insert_with(|| Arc::from(bytes));
        key
    }

    /// Insert an asset directly under a validated archive path (used when loading archives).
    pub fn insert_raw(&mut self, archive_path: String, bytes: Vec<u8>) {
        if let Some(clean) = normalize_asset_path(&archive_path) {
            self.entries.insert(clean, Arc::from(bytes));
        }
    }

    pub fn get(&self, archive_path: &str) -> Option<&[u8]> {
        let key = normalize_asset_path(archive_path)?;
        self.entries.get(&key).map(Arc::as_ref)
    }

    pub fn contains(&self, archive_path: &str) -> bool {
        normalize_asset_path(archive_path).is_some_and(|k| self.entries.contains_key(&k))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remove any stored assets no longer referenced by any image or video node in `board`.
    /// Returns the number of pruned assets.
    pub fn prune_unreferenced(&mut self, board: &Board) -> usize {
        let referenced = referenced_assets(board);
        let before = self.entries.len();
        self.entries.retain(|k, _| referenced.contains(k));
        before - self.entries.len()
    }

    /// Merge all entries from `other` into `self` (existing keys are preserved).
    pub fn merge_from(&mut self, other: &AssetStore) {
        for (key, bytes) in &other.entries {
            self.entries
                .entry(key.clone())
                .or_insert_with(|| bytes.clone());
        }
    }

    /// Sniff natural pixel dimensions `(width, height)` for all decodable image headers in store.
    pub fn image_dimensions(&self) -> HashMap<String, (u32, u32)> {
        let mut dims = HashMap::new();
        for (key, bytes) in &self.entries {
            if let Some(size) = sniff_image_dimensions(bytes) {
                dims.insert(key.clone(), size);
            }
        }
        dims
    }
}

/// Zero-dependency standard Base64 encoder (shared by HTML export and cross-window clipboard).
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Zero-dependency standard Base64 decoder (returns `None` on malformed input).
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    if clean.len() % 4 != 0 {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        if chunk[2] == b'=' {
            if chunk[3] != b'=' {
                return None;
            }
            out.push(((a << 2) | (b >> 4)) as u8);
        } else {
            let c = val(chunk[2])?;
            out.push(((a << 2) | (b >> 4)) as u8);
            out.push((((b & 0x0f) << 4) | (c >> 2)) as u8);
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((((c & 0x03) << 6) | d) as u8);
            }
        }
    }
    Some(out)
}

/// Pure-Rust zero-dependency header sniffer for PNG / GIF / JPEG / WebP / BMP pixel dimensions.
pub fn sniff_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG: IHDR chunk starts at byte 16..24 (big-endian u32 w, h).
    if bytes.len() >= 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // GIF: logical screen descriptor at bytes 6..10 (little-endian u16 w, h).
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        if w > 0 && h > 0 {
            return Some((w, h));
        }
    }
    // WebP: RIFF....WEBP + VP8X / VP8L / VP8  chunk.
    if bytes.len() >= 25 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        match &bytes[12..16] {
            b"VP8X" if bytes.len() >= 30 => {
                let w = 1
                    + (bytes[24] as u32
                        | ((bytes[25] as u32) << 8)
                        | ((bytes[26] as u32) << 16));
                let h = 1
                    + (bytes[27] as u32
                        | ((bytes[28] as u32) << 8)
                        | ((bytes[29] as u32) << 16));
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            b"VP8L" if bytes[20] == 0x2f => {
                let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
                let w = (bits & 0x3fff) + 1;
                let h = ((bits >> 14) & 0x3fff) + 1;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            b"VP8 " if bytes.len() >= 30
                && (bytes[20] & 0x01) == 0
                && bytes[23..26] == [0x9d, 0x01, 0x2a] =>
            {
                let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff) as u32;
                let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            _ => {}
        }
    }
    // BMP: DIB BITMAPINFOHEADER width/height at bytes 18..26 (little-endian i32).
    if bytes.len() >= 26 && &bytes[0..2] == b"BM" {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
        if w > 0 && h != 0 {
            return Some((w as u32, h.unsigned_abs()));
        }
    }
    // JPEG: scan SOF markers for frame dimensions.
    if bytes.len() >= 4 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xff {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xff {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xd9 || marker == 0xda {
                break;
            }
            // Standalone restart/TEM markers carry no length payload.
            if matches!(marker, 0x01 | 0xd0..=0xd7) {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            if matches!(
                marker,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
            ) && seg_len >= 7
            {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                if w > 0 && h > 0 {
                    return Some((w, h));
                }
            }
            i += seg_len;
        }
    }
    None
}

/// Full decoded contents of a `.telluma` archive.
#[derive(Debug, Clone)]
pub struct TellumaArchive {
    pub manifest: ArchiveManifest,
    pub board: Board,
    pub assets: AssetStore,
    pub thumbnail_png: Option<Vec<u8>>,
}

/// Lightweight metadata extracted from a `.telluma` archive for the Welcome window recent list.
#[derive(Debug, Clone)]
pub struct ArchiveMeta {
    pub manifest: ArchiveManifest,
    pub template: TemplateId,
    pub node_count: usize,
    pub step_count: usize,
    pub thumbnail_png: Option<Vec<u8>>,
}

/// Lightweight on-disk metadata fingerprint used to detect external modifications (e.g. MCP edits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskFileFingerprint {
    pub len: u64,
    pub modified_nanos: Option<u128>,
}

/// Read the current file size and nanosecond modification timestamp for `path`.
pub fn read_disk_fingerprint(path: &Path) -> Option<DiskFileFingerprint> {
    let meta = fs::metadata(path).ok()?;
    let modified_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos());
    Some(DiskFileFingerprint {
        len: meta.len(),
        modified_nanos,
    })
}

/// Result of comparing a [`DocumentSession`]'s last-known disk fingerprint against the file on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChangeStatus {
    /// On-disk file matches the last load/save (or session is not backed by disk yet).
    Unchanged,
    /// On-disk file changed externally while there are no unsaved local edits -> safe to auto-reload.
    ReloadClean,
    /// On-disk file changed externally AND local edits are unsaved -> pause silent autosave overwrite.
    ConflictDirty,
}

/// Pure-logic persistence state for the board currently open in a window.
#[derive(Debug, Clone)]
pub struct DocumentSession {
    /// Target `.telluma` file path (inside `drafts_dir()` while untitled, or user-chosen path).
    pub path: PathBuf,
    /// `true` for untitled drafts (first `⌘S` opens Save panel; closing an untouched draft discards it).
    pub is_draft: bool,
    /// Optional custom display label used before the user saves (e.g. `"示例画布"` in debug mode).
    pub draft_label: Option<String>,
    /// `BoardStore::revision()` at the last successful disk save (or initial load).
    pub saved_revision: u64,
    /// Whether this document has ever been edited since creation/open.
    pub ever_modified: bool,
    /// Whether a file for `self.path` has actually been written to disk at least once.
    pub written_to_disk: bool,
    /// Last-observed disk fingerprint from load or Telluma's own save (for external-edit detection).
    pub disk_fingerprint: Option<DiskFileFingerprint>,
}

impl DocumentSession {
    /// Start a new untitled draft session (does not touch disk until the user edits or saves).
    pub fn new_draft(initial_revision: u64, draft_label: Option<String>) -> Self {
        Self {
            path: new_draft_path(),
            is_draft: true,
            draft_label,
            saved_revision: initial_revision,
            ever_modified: false,
            written_to_disk: false,
            disk_fingerprint: None,
        }
    }

    /// Start a session backed by an existing user `.telluma` file on disk.
    pub fn from_file(path: PathBuf, initial_revision: u64) -> Self {
        let disk_fingerprint = read_disk_fingerprint(&path);
        Self {
            path,
            is_draft: false,
            draft_label: None,
            saved_revision: initial_revision,
            ever_modified: false,
            written_to_disk: true,
            disk_fingerprint,
        }
    }

    /// Reopen an existing autosaved draft `.telluma` file inside [`drafts_dir`].
    ///
    /// Keeps `is_draft = true` (so the first `⌘S` still prompts for a user save location) and
    /// sets `ever_modified = true` (so viewing and closing it without new edits never deletes it).
    pub fn open_existing_draft(
        path: PathBuf,
        draft_label: Option<String>,
        initial_revision: u64,
    ) -> Self {
        let disk_fingerprint = read_disk_fingerprint(&path);
        Self {
            path,
            is_draft: true,
            draft_label,
            saved_revision: initial_revision,
            ever_modified: true,
            written_to_disk: true,
            disk_fingerprint,
        }
    }

    /// Whether the in-memory `BoardStore` has unsaved changes relative to disk.
    pub fn is_dirty(&self, current_revision: u64) -> bool {
        current_revision != self.saved_revision
    }

    /// Refresh the recorded disk fingerprint from `self.path`.
    pub fn refresh_disk_fingerprint(&mut self) {
        self.disk_fingerprint = read_disk_fingerprint(&self.path);
    }

    /// Compare `current_disk` against the last-known fingerprint to detect external modifications.
    pub fn check_external_change(
        &self,
        current_revision: u64,
        current_disk: Option<DiskFileFingerprint>,
    ) -> ExternalChangeStatus {
        if !self.written_to_disk {
            return ExternalChangeStatus::Unchanged;
        }
        let Some(disk) = current_disk else {
            return ExternalChangeStatus::Unchanged;
        };
        if self.disk_fingerprint == Some(disk) {
            return ExternalChangeStatus::Unchanged;
        }
        if self.is_dirty(current_revision) {
            ExternalChangeStatus::ConflictDirty
        } else {
            ExternalChangeStatus::ReloadClean
        }
    }

    /// Human-readable title displayed in the window titlebar.
    pub fn display_title(&self) -> String {
        self.display_title_for(Lang::Zh)
    }

    /// Localized display title for the window titlebar (`"未命名"` / `"Untitled"` for untitled drafts).
    pub fn display_title_for(&self, lang: Lang) -> String {
        if self.is_draft {
            return self
                .draft_label
                .clone()
                .unwrap_or_else(|| lang.untitled_board_name().to_string());
        }
        display_name_from_path(&self.path)
    }

    /// Suggested filename (with `.telluma`) pre-filled in the native Save dialog.
    pub fn suggested_save_filename(&self) -> String {
        self.suggested_save_filename_for(Lang::Zh)
    }

    /// Localized suggested filename (with `.telluma`) for the native Save dialog.
    pub fn suggested_save_filename_for(&self, lang: Lang) -> String {
        let base = if self.is_draft {
            self.draft_label
                .as_deref()
                .unwrap_or_else(|| lang.untitled_board_name())
                .to_string()
        } else {
            display_name_from_path(&self.path)
        };
        format!("{base}.{FILE_EXTENSION}")
    }

    /// Mark `revision` as persisted to `self.path`.
    pub fn mark_saved(&mut self, revision: u64) {
        self.saved_revision = revision;
        self.written_to_disk = true;
        self.refresh_disk_fingerprint();
    }

    /// Promote a draft (or Save As) to a user-selected `new_path`, returning the old draft path
    /// that should be deleted from `drafts_dir()` after the new file is written.
    pub fn switch_to_user_path(&mut self, new_path: PathBuf, revision: u64) -> Option<PathBuf> {
        let old_draft = if self.is_draft && self.written_to_disk && self.path != new_path {
            Some(self.path.clone())
        } else {
            None
        };
        self.path = new_path;
        self.is_draft = false;
        self.draft_label = None;
        self.saved_revision = revision;
        self.written_to_disk = true;
        self.refresh_disk_fingerprint();
        old_draft
    }

    /// Whether an untitled draft should be discarded (and any temp file deleted) on window close.
    pub fn should_discard_on_close(&self) -> bool {
        self.is_draft && !self.ever_modified
    }
}

/// Cross-platform Telluma application support directory:
/// - macOS: `~/Library/Application Support/Telluma`
/// - Windows: `%APPDATA%\Telluma`
/// - Linux: `$XDG_DATA_HOME/Telluma`
pub fn app_support_dir() -> PathBuf {
    dirs::data_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Telluma")
}

/// Directory storing autosaved untitled drafts before the user explicitly chooses a path (`⌘S`).
pub fn drafts_dir() -> PathBuf {
    app_support_dir().join("drafts")
}

/// Path to Telluma's persisted global `settings.json` file.
pub fn settings_file_path() -> PathBuf {
    app_support_dir().join("settings.json")
}

/// Directory storing user-uploaded custom signature icons (copied so external moves don't break them).
pub fn signature_icons_dir() -> PathBuf {
    app_support_dir().join("icons")
}

/// Copy an image file into [`signature_icons_dir`] under a content-addressed filename and return
/// the managed path. Supports PNG, JPEG, WebP, GIF, BMP, TIFF, ICO, and SVG.
pub fn import_signature_icon(source: &Path) -> Result<PathBuf, String> {
    import_signature_icon_for(source, Lang::Zh)
}

/// Localized variant of [`import_signature_icon`].
pub fn import_signature_icon_for(source: &Path, lang: Lang) -> Result<PathBuf, String> {
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(sanitize_extension)
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "ico" | "svg"
    ) {
        return Err(lang.err_icon_unsupported_format().to_string());
    }
    let bytes = fs::read(source).map_err(|e| lang.err_icon_read_failed(&e.to_string()))?;
    if bytes.is_empty() {
        return Err(lang.err_icon_empty().to_string());
    }
    let dir = signature_icons_dir();
    fs::create_dir_all(&dir).map_err(|e| lang.err_icon_save_failed(&e.to_string()))?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hex::encode(hasher.finalize());
    let dest = dir.join(format!("{}.{ext}", &digest[..16]));
    if !dest.exists() {
        let tmp = temp_sibling_path(&dest);
        fs::write(&tmp, &bytes).map_err(|e| lang.err_icon_save_failed(&e.to_string()))?;
        if let Err(err) = replace_file_atomically(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            return Err(lang.err_icon_save_failed(&err.to_string()));
        }
    }
    Ok(dest)
}

/// Default starting directory for native Open / Save file dialogs.
pub fn default_documents_dir() -> PathBuf {
    dirs::document_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Allocate a unique path inside [`drafts_dir`] for a new untitled board.
pub fn new_draft_path() -> PathBuf {
    drafts_dir().join(format!("draft-{}.{FILE_EXTENSION}", Uuid::new_v4()))
}

/// Return `true` when `path` is a direct child file inside `dir` (tolerant of symlinks/uncreated paths).
pub fn is_path_in_dir(path: &Path, dir: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if parent == dir {
        return true;
    }
    match (fs::canonicalize(parent), fs::canonicalize(dir)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Return `true` if `path` resides inside Telluma's managed [`drafts_dir`].
pub fn is_draft_path(path: &Path) -> bool {
    is_path_in_dir(path, &drafts_dir())
}

/// Scan `dir` for persisted `.telluma` draft files, returning `(path, modified_epoch_secs)`
/// sorted newest-first.
pub fn scan_draft_files_in(dir: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let is_telluma = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXTENSION));
        if !is_telluma || !path.is_file() {
            continue;
        }
        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        results.push((path, mtime));
    }
    results.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    results
}

/// Scan Telluma's managed [`drafts_dir`] for persisted `.telluma` drafts (newest first).
pub fn scan_draft_files() -> Vec<(PathBuf, u64)> {
    scan_draft_files_in(&drafts_dir())
}

/// Ensure `path` ends with `.telluma` (case-insensitive check).
pub fn ensure_telluma_extension(path: &Path) -> PathBuf {
    let has_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXTENSION));
    if has_ext {
        path.to_path_buf()
    } else {
        let mut os = path.as_os_str().to_os_string();
        os.push(".");
        os.push(FILE_EXTENSION);
        PathBuf::from(os)
    }
}

/// Safely rename an existing `.telluma` file within its current directory and return the new path.
pub fn rename_board_file(old_path: &Path, new_name: &str) -> Result<PathBuf, String> {
    rename_board_file_for(old_path, new_name, Lang::Zh)
}

/// Localized variant of [`rename_board_file`].
pub fn rename_board_file_for(old_path: &Path, new_name: &str, lang: Lang) -> Result<PathBuf, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(lang.err_name_empty().to_string());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains(':') || trimmed.contains("..") {
        return Err(lang.err_name_invalid_chars().to_string());
    }
    let parent = old_path.parent().unwrap_or_else(|| Path::new("."));
    let candidate = ensure_telluma_extension(&parent.join(trimmed));
    if candidate == old_path {
        return Ok(candidate);
    }
    let same_ci = candidate
        .file_name()
        .and_then(|s| s.to_str())
        .zip(old_path.file_name().and_then(|s| s.to_str()))
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    if candidate.exists() && !same_ci {
        return Err(lang.err_name_exists().to_string());
    }
    fs::rename(old_path, &candidate).map_err(|e| lang.err_rename_failed(&e.to_string()))?;
    Ok(candidate)
}

/// Extract a clean display title from a `.telluma` file path.
pub fn display_name_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(UNTITLED_TITLE)
        .to_string()
}

/// Parse an OS open-URL string (e.g. macOS Finder `file:///Users/.../%E6%BC%94%E7%A4%BA.telluma`)
/// or raw filesystem path into a `.telluma` [`PathBuf`].
///
/// Returns `None` for non-file URL schemes or files without a `.telluma` extension.
pub fn parse_open_url_to_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let path_str = if let Some(rest) = trimmed.strip_prefix("file://") {
        let raw_path = if let Some(after_host) = rest.strip_prefix("localhost/") {
            format!("/{after_host}")
        } else if rest.starts_with('/') {
            rest.to_string()
        } else {
            return None;
        };
        let without_query = raw_path
            .split(['?', '#'])
            .next()
            .unwrap_or(raw_path.as_str());
        percent_decode_utf8(without_query)?
    } else if trimmed.contains("://") {
        return None;
    } else {
        trimmed.to_string()
    };

    let path = PathBuf::from(path_str);
    let is_telluma = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(FILE_EXTENSION));
    is_telluma.then_some(path)
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Atomically write a `.telluma` single-file ZIP archive to `path`.
///
/// Only assets referenced by `board` are written (avoiding dead-asset bloat). Images and the
/// optional thumbnail are stored uncompressed (`Stored`) for sub-millisecond writes; `document.json`
/// uses fast `Deflated` compression.
pub fn save_archive(
    path: &Path,
    board: &Board,
    assets: &AssetStore,
    thumbnail_png: Option<&[u8]>,
) -> Result<(), StorageError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let manifest_json = serde_json::to_string_pretty(&ArchiveManifest::current())?;
    let json = board.to_json_pretty()?;
    let referenced = referenced_assets(board);
    let mut sorted_keys: BTreeSet<&String> = referenced.iter().collect();
    sorted_keys.retain(|k| assets.entries.contains_key(*k));

    let tmp_path = temp_sibling_path(path);
    let write_res = (|| -> Result<(), StorageError> {
        let file = File::create(&tmp_path)?;
        let mut zip = ZipWriter::new(file);

        let json_opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644);
        zip.start_file(MANIFEST_ENTRY, json_opts)?;
        zip.write_all(manifest_json.as_bytes())?;

        zip.start_file(DOCUMENT_ENTRY, json_opts)?;
        zip.write_all(json.as_bytes())?;

        let stored_opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .unix_permissions(0o644);

        if let Some(thumb) = thumbnail_png {
            zip.start_file(THUMBNAIL_ENTRY, stored_opts)?;
            zip.write_all(thumb)?;
        }

        for key in sorted_keys {
            if let Some(bytes) = assets.entries.get(key) {
                zip.start_file(key.as_str(), stored_opts)?;
                zip.write_all(bytes)?;
            }
        }

        let file = zip.finish()?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    replace_file_atomically(&tmp_path, path)?;
    Ok(())
}

/// Read and validate a `.telluma` single-file ZIP archive from `path`.
pub fn load_archive(path: &Path) -> Result<TellumaArchive, StorageError> {
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)?;

    let manifest = read_and_validate_manifest(&mut zip)?;
    let json = read_zip_string(&mut zip, DOCUMENT_ENTRY)?.ok_or(StorageError::MissingDocument)?;
    let board = Board::from_json_str(&json)?;

    let mut assets = AssetStore::new();
    let mut thumbnail_png = None;

    for idx in 0..zip.len() {
        let mut entry = zip.by_index(idx)?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().to_string();
        if raw_name == MANIFEST_ENTRY || raw_name == DOCUMENT_ENTRY {
            continue;
        }
        if raw_name == THUMBNAIL_ENTRY {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            thumbnail_png = Some(buf);
            continue;
        }
        if let Some(clean_key) = normalize_asset_path(&raw_name) {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            assets.entries.insert(clean_key, Arc::from(buf));
        }
    }

    Ok(TellumaArchive {
        manifest,
        board,
        assets,
        thumbnail_png,
    })
}

/// Quickly read summary metadata + optional thumbnail from a `.telluma` file without loading assets.
pub fn peek_archive_meta(path: &Path) -> Result<ArchiveMeta, StorageError> {
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)?;

    let manifest = read_and_validate_manifest(&mut zip)?;
    let json = read_zip_string(&mut zip, DOCUMENT_ENTRY)?.ok_or(StorageError::MissingDocument)?;
    let board = Board::from_json_str(&json)?;
    let thumbnail_png = read_zip_bytes(&mut zip, THUMBNAIL_ENTRY)?;

    Ok(ArchiveMeta {
        manifest,
        template: board.template,
        node_count: board.nodes.len(),
        step_count: board.steps.len(),
        thumbnail_png,
    })
}

/// Quickly read only `document.json` from a `.telluma` archive without loading embedded image assets.
pub fn peek_archive_board(path: &Path) -> Result<Board, StorageError> {
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)?;
    let _manifest = read_and_validate_manifest(&mut zip)?;
    let json = read_zip_string(&mut zip, DOCUMENT_ENTRY)?.ok_or(StorageError::MissingDocument)?;
    Ok(Board::from_json_str(&json)?)
}

fn read_and_validate_manifest(zip: &mut ZipArchive<File>) -> Result<ArchiveManifest, StorageError> {
    let Some(raw) = read_zip_string(zip, MANIFEST_ENTRY)? else {
        // Legacy `.telluma` files created before `manifest.json` default cleanly to v1.
        return Ok(ArchiveManifest::default());
    };
    #[derive(Deserialize)]
    struct VersionProbe {
        #[serde(default = "default_archive_format_version")]
        format_version: u32,
    }
    let probe: VersionProbe = serde_json::from_str(&raw)?;
    if probe.format_version > ARCHIVE_FORMAT_VERSION {
        return Err(StorageError::UnsupportedArchiveVersion {
            found: probe.format_version,
            supported: ARCHIVE_FORMAT_VERSION,
        });
    }
    let manifest: ArchiveManifest = serde_json::from_str(&raw)?;
    Ok(manifest)
}

fn read_zip_string(zip: &mut ZipArchive<File>, name: &str) -> Result<Option<String>, StorageError> {
    match zip.by_name(name) {
        Ok(mut entry) => {
            let mut s = String::with_capacity(entry.size() as usize);
            entry.read_to_string(&mut s)?;
            Ok(Some(s))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(err) => Err(StorageError::Zip(err)),
    }
}

fn read_zip_bytes(zip: &mut ZipArchive<File>, name: &str) -> Result<Option<Vec<u8>>, StorageError> {
    match zip.by_name(name) {
        Ok(mut entry) => {
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry.read_to_end(&mut buf)?;
            Ok(Some(buf))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(err) => Err(StorageError::Zip(err)),
    }
}

fn referenced_assets(board: &Board) -> HashSet<String> {
    let mut set = HashSet::new();
    for node in &board.nodes {
        match &node.content {
            NodeContent::Image {
                asset: Some(path), ..
            } => {
                if let Some(clean) = normalize_asset_path(path) {
                    set.insert(clean);
                }
            }
            NodeContent::Video { asset, poster, .. } => {
                if let Some(path) = asset
                    && let Some(clean) = normalize_asset_path(path)
                {
                    set.insert(clean);
                }
                if let Some(path) = poster
                    && let Some(clean) = normalize_asset_path(path)
                {
                    set.insert(clean);
                }
            }
            _ => {}
        }
    }
    set
}

fn sanitize_extension(ext_hint: &str) -> String {
    let cleaned: String = ext_hint
        .trim()
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(8)
        .collect();
    if cleaned.is_empty() {
        "png".to_string()
    } else {
        cleaned
    }
}

/// Normalize an archive asset key to forward-slash `assets/<filename>`, rejecting path traversal.
fn normalize_asset_path(raw: &str) -> Option<String> {
    let normalized = raw.replace('\\', "/");
    let rest = normalized.strip_prefix(ASSETS_PREFIX)?;
    if rest.is_empty() || rest.contains('/') || rest.contains("..") || rest.starts_with('.') {
        return None;
    }
    Some(format!("{ASSETS_PREFIX}{rest}"))
}

fn temp_sibling_path(dest: &Path) -> PathBuf {
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("board.telluma");
    parent.join(format!(".{stem}.{}.tmp", Uuid::new_v4()))
}

fn replace_file_atomically(tmp_path: &Path, dest: &Path) -> Result<(), std::io::Error> {
    #[cfg(windows)]
    {
        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
    }
    fs::rename(tmp_path, dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample::sample_board;
    use crate::model::{Node, NodeId, StyleId};

    fn unique_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("telluma-storage-{tag}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn roundtrips_single_file_zip_archive_with_assets_and_pruning() {
        let dir = unique_test_dir("roundtrip");
        let path = dir.join("demo.telluma");

        let mut board = sample_board();
        let mut assets = AssetStore::new();
        let img_bytes = vec![0x89, 0x50, 0x4E, 0x47, 1, 2, 3, 4];
        let used_key = assets.insert_bytes(img_bytes.clone(), "PNG");
        // Deduplication: inserting the exact same bytes returns the identical key.
        let dup_key = assets.insert_bytes(img_bytes.clone(), ".png");
        assert_eq!(used_key, dup_key);
        assert!(used_key.starts_with("assets/") && used_key.ends_with(".png"));

        // Add an unreferenced orphan asset that must be excluded on save.
        let orphan_key = assets.insert_bytes(vec![9, 9, 9], "jpg");
        assert_eq!(assets.len(), 2);

        // Attach `used_key` to an image node in the board.
        let img_id = NodeId::new();
        board.nodes.push(Node {
            id: img_id,
            x: 0.0,
            y: 0.0,
            w: 400.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Image {
                asset: Some(used_key.clone()),
                markdown: "# 架构图".into(),
                crop: None,
                frame: crate::model::ImageFrame::None,
            },
        });
        board.steps.push(vec![img_id]);

        let thumb = vec![0x89, 0x50, 0x4E, 0x47, 42, 43];
        save_archive(&path, &board, &assets, Some(&thumb)).expect("save archive");

        // Verify the saved file is a single file (not a directory) for macOS + Windows parity.
        assert!(path.is_file());

        let loaded = load_archive(&path).expect("load archive");
        assert_eq!(loaded.manifest.format_version, ARCHIVE_FORMAT_VERSION);
        assert_eq!(loaded.manifest.board_version, BOARD_VERSION);
        assert_eq!(loaded.manifest.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(loaded.board, board);
        assert_eq!(loaded.assets.get(&used_key), Some(img_bytes.as_slice()));
        assert!(
            !loaded.assets.contains(&orphan_key),
            "unreferenced orphan assets should not be written into saved archive"
        );
        assert_eq!(loaded.thumbnail_png.as_deref(), Some(thumb.as_slice()));

        let meta = peek_archive_meta(&path).expect("peek meta");
        assert_eq!(meta.node_count, board.nodes.len());
        assert_eq!(meta.step_count, board.steps.len());
        assert_eq!(meta.thumbnail_png.as_deref(), Some(thumb.as_slice()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_newer_format_version_with_friendly_error() {
        let dir = unique_test_dir("newer-ver");
        let path = dir.join("future.telluma");

        let file = File::create(&path).expect("create zip");
        let mut zip = ZipWriter::new(file);
        zip.start_file(
            DOCUMENT_ENTRY,
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .expect("start entry");
        zip.write_all(br#"{"version": 999, "template": "beige"}"#)
            .expect("write future json");
        zip.finish().expect("finish zip");

        let err = load_archive(&path).expect_err("must reject newer version");
        assert!(matches!(
            err,
            StorageError::Board(LoadError::UnsupportedVersion { found: 999, .. })
        ));
        assert!(err.to_string().contains("更新版本"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extension_display_name_and_session_lifecycle() {
        assert_eq!(
            ensure_telluma_extension(Path::new("/tmp/我的演示")),
            PathBuf::from("/tmp/我的演示.telluma")
        );
        assert_eq!(
            ensure_telluma_extension(Path::new("/tmp/demo.TELLUMA")),
            PathBuf::from("/tmp/demo.TELLUMA")
        );
        assert_eq!(
            display_name_from_path(Path::new("/tmp/AI Agent 原理.telluma")),
            "AI Agent 原理"
        );

        let mut session = DocumentSession::new_draft(0, None);
        assert!(session.is_draft);
        assert_eq!(session.display_title(), "未命名");
        assert_eq!(session.suggested_save_filename(), "未命名.telluma");
        assert!(session.should_discard_on_close());

        session.ever_modified = true;
        session.mark_saved(3);
        assert!(!session.is_dirty(3));
        assert!(session.is_dirty(4));
        assert!(!session.should_discard_on_close());

        let old_draft = session
            .switch_to_user_path(PathBuf::from("/tmp/正式稿.telluma"), 4)
            .expect("should return previous draft path for cleanup");
        assert!(old_draft.to_string_lossy().contains("draft-"));
        assert!(!session.is_draft);
        assert_eq!(session.display_title(), "正式稿");
        assert!(!session.is_dirty(4));
    }

    #[test]
    fn rename_board_file_validates_and_renames_in_place() {
        let dir = unique_test_dir("rename");
        let orig = dir.join("旧标题.telluma");
        let other = dir.join("已存在.telluma");
        fs::write(&orig, b"a").expect("write orig");
        fs::write(&other, b"b").expect("write other");

        assert!(rename_board_file(&orig, "   ").is_err());
        assert!(rename_board_file(&orig, "foo/bar").is_err());
        assert!(rename_board_file(&orig, "已存在").is_err());

        let same = rename_board_file(&orig, "旧标题").expect("same name is no-op");
        assert_eq!(same, orig);

        let renamed = rename_board_file(&orig, "新标题").expect("rename succeeds");
        assert_eq!(renamed, dir.join("新标题.telluma"));
        assert!(!orig.exists());
        assert!(renamed.is_file());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_roundtrip_future_rejection_and_legacy_fallback() {
        let dir = unique_test_dir("manifest");

        // 1. Saved archive contains `manifest.json` with current versions.
        let saved_path = dir.join("current.telluma");
        let board = sample_board();
        save_archive(&saved_path, &board, &AssetStore::new(), None).expect("save current archive");

        let loaded = load_archive(&saved_path).expect("load current archive");
        assert_eq!(loaded.manifest.format_version, ARCHIVE_FORMAT_VERSION);
        assert_eq!(loaded.manifest.board_version, BOARD_VERSION);
        assert_eq!(loaded.manifest.app_version, env!("CARGO_PKG_VERSION"));

        let meta = peek_archive_meta(&saved_path).expect("peek current archive");
        assert_eq!(meta.manifest, loaded.manifest);

        // 2. Future archive format_version in `manifest.json` is rejected cleanly.
        let future_path = dir.join("future-manifest.telluma");
        {
            let file = File::create(&future_path).expect("create future zip");
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file(MANIFEST_ENTRY, opts).expect("start manifest");
            zip.write_all(br#"{"format_version": 99, "board_version": 2, "app_version": "2.0.0"}"#)
                .expect("write future manifest");
            zip.start_file(DOCUMENT_ENTRY, opts).expect("start doc");
            zip.write_all(board.to_json_pretty().expect("board json").as_bytes())
                .expect("write doc");
            zip.finish().expect("finish future zip");
        }
        let err = load_archive(&future_path).expect_err("must reject newer archive manifest");
        assert!(matches!(
            err,
            StorageError::UnsupportedArchiveVersion {
                found: 99,
                supported: ARCHIVE_FORMAT_VERSION
            }
        ));
        assert!(err.to_string().contains("更新版本"));
        assert!(matches!(
            peek_archive_meta(&future_path),
            Err(StorageError::UnsupportedArchiveVersion { found: 99, .. })
        ));

        // 3. Legacy archive without `manifest.json` still loads cleanly as v1.
        let legacy_path = dir.join("legacy.telluma");
        {
            let file = File::create(&legacy_path).expect("create legacy zip");
            let mut zip = ZipWriter::new(file);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file(DOCUMENT_ENTRY, opts).expect("start doc");
            zip.write_all(board.to_json_pretty().expect("board json").as_bytes())
                .expect("write doc");
            zip.finish().expect("finish legacy zip");
        }
        let legacy = load_archive(&legacy_path).expect("legacy archive should load");
        assert_eq!(legacy.manifest.format_version, 1);
        assert_eq!(legacy.board.nodes.len(), board.nodes.len());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_file_urls_and_cli_paths_for_telluma_extension() {
        assert_eq!(
            parse_open_url_to_path("file:///Users/demo/My%20Board.telluma"),
            Some(PathBuf::from("/Users/demo/My Board.telluma"))
        );
        assert_eq!(
            parse_open_url_to_path(
                "file:///Users/demo/%E6%88%91%E7%9A%84%E7%94%BB%E5%B8%83.TELLUMA"
            ),
            Some(PathBuf::from("/Users/demo/我的画布.TELLUMA"))
        );
        assert_eq!(
            parse_open_url_to_path("file://localhost/tmp/deck.telluma"),
            Some(PathBuf::from("/tmp/deck.telluma"))
        );
        assert_eq!(
            parse_open_url_to_path("/tmp/direct/path.telluma"),
            Some(PathBuf::from("/tmp/direct/path.telluma"))
        );
        assert_eq!(parse_open_url_to_path("file:///tmp/image.png"), None);
        assert_eq!(
            parse_open_url_to_path("https://example.com/a.telluma"),
            None
        );
        assert_eq!(parse_open_url_to_path("file:///tmp/bad%2.telluma"), None);
    }

    #[test]
    fn open_existing_draft_and_scan_draft_files() {
        let dir = unique_test_dir("drafts");
        let other = unique_test_dir("other");
        let draft_a = dir.join(format!("draft-{}.telluma", Uuid::new_v4()));
        let draft_b = dir.join(format!("draft-{}.telluma", Uuid::new_v4()));
        let ignored_tmp = dir.join(".draft.telluma.tmp");
        let user_file = other.join("deck.telluma");

        fs::write(&draft_a, b"a").expect("write draft a");
        fs::write(&draft_b, b"b").expect("write draft b");
        fs::write(&ignored_tmp, b"tmp").expect("write tmp");
        fs::write(&user_file, b"u").expect("write user");

        assert!(is_path_in_dir(&draft_a, &dir));
        assert!(!is_path_in_dir(&user_file, &dir));

        let scanned = scan_draft_files_in(&dir);
        assert_eq!(scanned.len(), 2);
        let paths: Vec<PathBuf> = scanned.into_iter().map(|(p, _)| p).collect();
        assert!(paths.contains(&draft_a));
        assert!(paths.contains(&draft_b));

        // Reopening an existing draft keeps draft status (⌘S prompts Save As) while
        // never discarding the file on close without further edits.
        let reopened = DocumentSession::open_existing_draft(
            draft_a.clone(),
            Some("Telluma 使用指南".into()),
            0,
        );
        assert!(reopened.is_draft);
        assert!(reopened.ever_modified);
        assert!(reopened.written_to_disk);
        assert!(!reopened.should_discard_on_close());
        assert_eq!(reopened.display_title(), "Telluma 使用指南");
        assert_eq!(reopened.suggested_save_filename(), "Telluma 使用指南.telluma");

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn sniff_image_dimensions_supports_png_gif_jpeg_webp_and_bmp() {
        // Minimal PNG header (800x600)
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&800u32.to_be_bytes());
        png.extend_from_slice(&600u32.to_be_bytes());
        assert_eq!(sniff_image_dimensions(&png), Some((800, 600)));

        // Minimal GIF89a header (320x240)
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&240u16.to_le_bytes());
        assert_eq!(sniff_image_dimensions(&gif), Some((320, 240)));

        // Minimal JPEG SOI + SOF0 segment (1280x720)
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08];
        jpg.extend_from_slice(&720u16.to_be_bytes());
        jpg.extend_from_slice(&1280u16.to_be_bytes());
        jpg.extend_from_slice(&[0x03, 0x01, 0x11, 0x00]);
        assert_eq!(sniff_image_dimensions(&jpg), Some((1280, 720)));

        // Minimal WebP VP8X header (1920x1080)
        let mut webp_x = Vec::new();
        webp_x.extend_from_slice(b"RIFF");
        webp_x.extend_from_slice(&22u32.to_le_bytes());
        webp_x.extend_from_slice(b"WEBP");
        webp_x.extend_from_slice(b"VP8X");
        webp_x.extend_from_slice(&10u32.to_le_bytes());
        webp_x.extend_from_slice(&[0u8; 4]);
        let w_m1: u32 = 1920 - 1;
        let h_m1: u32 = 1080 - 1;
        webp_x.extend_from_slice(&[
            (w_m1 & 0xff) as u8,
            ((w_m1 >> 8) & 0xff) as u8,
            ((w_m1 >> 16) & 0xff) as u8,
            (h_m1 & 0xff) as u8,
            ((h_m1 >> 8) & 0xff) as u8,
            ((h_m1 >> 16) & 0xff) as u8,
        ]);
        assert_eq!(sniff_image_dimensions(&webp_x), Some((1920, 1080)));

        // Minimal WebP VP8L header (640x480)
        let mut webp_l = Vec::new();
        webp_l.extend_from_slice(b"RIFF");
        webp_l.extend_from_slice(&17u32.to_le_bytes());
        webp_l.extend_from_slice(b"WEBP");
        webp_l.extend_from_slice(b"VP8L");
        webp_l.extend_from_slice(&5u32.to_le_bytes());
        webp_l.push(0x2f);
        let packed: u32 = (640 - 1) | ((480 - 1) << 14);
        webp_l.extend_from_slice(&packed.to_le_bytes());
        assert_eq!(sniff_image_dimensions(&webp_l), Some((640, 480)));

        // Minimal WebP VP8 lossy header (512x256)
        let mut webp_v = Vec::new();
        webp_v.extend_from_slice(b"RIFF");
        webp_v.extend_from_slice(&22u32.to_le_bytes());
        webp_v.extend_from_slice(b"WEBP");
        webp_v.extend_from_slice(b"VP8 ");
        webp_v.extend_from_slice(&10u32.to_le_bytes());
        webp_v.extend_from_slice(&[0x00, 0x00, 0x00, 0x9d, 0x01, 0x2a]);
        webp_v.extend_from_slice(&512u16.to_le_bytes());
        webp_v.extend_from_slice(&256u16.to_le_bytes());
        assert_eq!(sniff_image_dimensions(&webp_v), Some((512, 256)));

        // Minimal BMP header (400x300, negative height top-down)
        let mut bmp = vec![0u8; 26];
        bmp[0] = b'B';
        bmp[1] = b'M';
        bmp[18..22].copy_from_slice(&400i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-300i32).to_le_bytes());
        assert_eq!(sniff_image_dimensions(&bmp), Some((400, 300)));

        // AssetStore::image_dimensions + merge_from
        let mut store_a = AssetStore::new();
        let k_jpg = store_a.insert_bytes(jpg, "jpg");
        let mut store_b = AssetStore::new();
        let k_webp = store_b.insert_bytes(webp_x, "webp");
        store_a.merge_from(&store_b);
        let dims = store_a.image_dimensions();
        assert_eq!(dims.get(&k_jpg), Some(&(1280, 720)));
        assert_eq!(dims.get(&k_webp), Some(&(1920, 1080)));
    }

    #[test]
    fn document_session_detects_external_disk_changes_and_dirty_conflicts() {
        let dir = unique_test_dir("external_reload");
        let path = dir.join("deck.telluma");
        fs::write(&path, b"initial-v1").unwrap();

        let mut session = DocumentSession::from_file(path.clone(), 0);
        let fp1 = read_disk_fingerprint(&path).expect("initial fingerprint");
        assert_eq!(session.disk_fingerprint, Some(fp1));
        assert_eq!(
            session.check_external_change(0, Some(fp1)),
            ExternalChangeStatus::Unchanged
        );

        // External process writes a longer payload (simulating MCP edit_board).
        fs::write(&path, b"external-mcp-update-v2").unwrap();
        let fp2 = read_disk_fingerprint(&path).expect("updated fingerprint");
        assert_ne!(fp1, fp2);

        // Clean in-memory revision -> safe to auto-reload.
        assert_eq!(
            session.check_external_change(0, Some(fp2)),
            ExternalChangeStatus::ReloadClean
        );
        // Dirty in-memory revision -> conflict, must not silently overwrite.
        assert_eq!(
            session.check_external_change(3, Some(fp2)),
            ExternalChangeStatus::ConflictDirty
        );

        // After mark_saved (or reload sync), fingerprint catches up -> Unchanged.
        session.mark_saved(3);
        assert_eq!(
            session.check_external_change(3, Some(fp2)),
            ExternalChangeStatus::Unchanged
        );

        // Unwritten draft never flags external change.
        let draft = DocumentSession::new_draft(0, None);
        assert_eq!(
            draft.check_external_change(0, Some(fp2)),
            ExternalChangeStatus::Unchanged
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_encode_decode_roundtrips_all_padding_cases() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            b"Telluma \x00\xff\x7f binary",
        ] {
            let encoded = encode_base64(sample);
            let decoded = decode_base64(&encoded).expect("valid base64");
            assert_eq!(decoded, sample);
        }
        assert!(decode_base64("not!valid").is_none());
        assert!(decode_base64("abc").is_none());
    }

    #[test]
    fn video_and_poster_assets_roundtrip_dedup_and_prune_correctly() {
        let dir = unique_test_dir("video-assets");
        let path = dir.join("video-board.telluma");

        let mut board = Board::empty(TemplateId::Beige);
        let mut assets = AssetStore::new();

        let mp4_bytes = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
        let mov_bytes = b"\x00\x00\x00\x14ftypqt  \x00\x00\x00\x00qt  ".to_vec();
        let m4v_bytes = b"\x00\x00\x00\x18ftypM4V \x00\x00\x00\x00M4V ".to_vec();

        // Minimal PNG header (1440x880) for poster dimension sniffing.
        let mut poster_png = vec![
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
        ];
        poster_png.extend_from_slice(&1440u32.to_be_bytes());
        poster_png.extend_from_slice(&880u32.to_be_bytes());

        let video_key = assets.insert_bytes(mp4_bytes.clone(), ".MP4");
        let dup_video_key = assets.insert_bytes(mp4_bytes.clone(), "mp4");
        assert_eq!(video_key, dup_video_key);
        assert!(video_key.starts_with("assets/") && video_key.ends_with(".mp4"));

        let poster_key = assets.insert_bytes(poster_png.clone(), "png");
        let orphan_mov = assets.insert_bytes(mov_bytes, "MOV");
        let orphan_m4v = assets.insert_bytes(m4v_bytes, ".m4v");
        assert!(orphan_mov.ends_with(".mov"));
        assert!(orphan_m4v.ends_with(".m4v"));
        assert_eq!(assets.len(), 4);

        let vid_id = NodeId::new();
        board.nodes.push(Node {
            id: vid_id,
            x: 0.0,
            y: 0.0,
            w: 560.0,
            min_h: 0.0,
            rotation: 0.0,
            style: StyleId::default_slot(),
            group_id: None,
            content: NodeContent::Video {
                asset: Some(video_key.clone()),
                poster: Some(poster_key.clone()),
                duration_ms: 6000,
                frame: crate::model::VideoFrame::Seamless,
                playback: crate::model::VideoPlayback::Hold,
                speed: crate::model::VideoSpeed::X1,
                trim_start_ms: 0,
                trim_end_ms: 0,
                muted: true,
                markdown: "# Demo".into(),
            },
        });
        board.steps.push(vec![vid_id]);

        // Image dimensions map sniffs poster PNG and safely skips MP4 binary.
        let dims = assets.image_dimensions();
        assert_eq!(dims.get(&poster_key), Some(&(1440, 880)));
        assert!(!dims.contains_key(&video_key));

        // Save archive writes ONLY referenced video + poster uncompressed (`Stored`).
        save_archive(&path, &board, &assets, None).expect("save video archive");

        // Verify ZIP compression method is Stored for both video and poster entries.
        {
            let file = File::open(&path).expect("open zip");
            let mut zip = ZipArchive::new(file).expect("parse zip");
            assert_eq!(
                zip.by_name(&video_key).expect("video entry").compression(),
                CompressionMethod::Stored
            );
            assert_eq!(
                zip.by_name(&poster_key).expect("poster entry").compression(),
                CompressionMethod::Stored
            );
            assert!(zip.by_name(&orphan_mov).is_err());
            assert!(zip.by_name(&orphan_m4v).is_err());
        }

        // Load roundtrip preserves both video & poster bytes.
        let loaded = load_archive(&path).expect("load video archive");
        assert_eq!(loaded.board, board);
        assert_eq!(loaded.assets.get(&video_key), Some(mp4_bytes.as_slice()));
        assert_eq!(loaded.assets.get(&poster_key), Some(poster_png.as_slice()));
        assert_eq!(loaded.assets.len(), 2);

        // In-memory prune_unreferenced retains BOTH video asset and poster, pruning orphans.
        let pruned = assets.prune_unreferenced(&board);
        assert_eq!(pruned, 2);
        assert!(assets.contains(&video_key));
        assert!(assets.contains(&poster_key));
        assert!(!assets.contains(&orphan_mov));
        assert!(!assets.contains(&orphan_m4v));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn asset_store_clone_shares_arc_buffers_with_zero_copy() {
        let mut store = AssetStore::new();
        let key = store.insert_bytes(vec![0xAB; 4096], "mp4");
        let cloned = store.clone();
        let orig_ptr = store.get(&key).expect("orig bytes").as_ptr();
        let clone_ptr = cloned.get(&key).expect("cloned bytes").as_ptr();
        assert_eq!(orig_ptr, clone_ptr, "AssetStore::clone must share Arc<[u8]> without memcpy");
    }
}
