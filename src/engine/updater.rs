//! Pure-logic software auto-updater engine (zero GPUI dependency).
//!
//! Responsibilities:
//! - Semantic version parsing & comparison (`SemVer`)
//! - Release manifest (`latest.json`) schema & strict filename validation
//! - Ed25519 canonical signature generation & verification + SHA-256 streaming digest
//! - HTTPS manifest fetch & archive download via `ureq` (with optional `Authorization: Bearer <key>`)
//! - Cross-platform safe `.zip` extraction (zip-slip defense + Unix executable bit preservation)
//! - Install-target eligibility inspection (macOS `.app` bundle vs read-only DMG vs dev build)
//! - `CHANGELOG.md` bilingual release-notes extractor (shared with `examples/release_sign.rs`)

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::engine::storage::{app_support_dir, decode_base64, encode_base64};
use crate::i18n::Lang;

/// Default update API base URL served by `telluma-web` (`GET /latest.json`, `GET /download/<file>`).
pub const DEFAULT_UPDATE_BASE_URL: &str = "https://telluma.app/api/updates";

/// Public web download page URL opened as manual fallback or for first-time installs.
pub const DEFAULT_DOWNLOAD_PAGE_URL: &str = "https://telluma.app/download";

/// Direct user support & feedback email address.
pub const DEFAULT_SUPPORT_EMAIL: &str = "support@telluma.app";

/// Public web changelog page URLs.
pub const DEFAULT_CHANGELOG_PAGE_URL_EN: &str = "https://telluma.app/changelog";
pub const DEFAULT_CHANGELOG_PAGE_URL_ZH: &str = "https://telluma.app/zh/changelog";

/// Compile-time embedded `CHANGELOG.md` (single source of truth for offline in-app changelog).
pub const EMBEDDED_CHANGELOG_MD: &str = include_str!("../../CHANGELOG.md");

/// Localized public changelog URL on `telluma.app`.
pub fn changelog_page_url(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => DEFAULT_CHANGELOG_PAGE_URL_ZH,
        Lang::En => DEFAULT_CHANGELOG_PAGE_URL_EN,
    }
}

/// Build a `mailto:` URL pre-filled with the current Telluma version for bug reports / feedback.
pub fn support_mailto_url() -> String {
    format!(
        "mailto:{DEFAULT_SUPPORT_EMAIL}?subject=Telluma%20v{}%20Feedback",
        current_app_version_str()
    )
}

/// Embedded Ed25519 public key (Base64-encoded 32 bytes) used to verify every update manifest
/// and downloaded archive before extraction or installation.
///
/// Replace this placeholder with the public key printed by:
///   `cargo run --example release_sign -- keygen`
/// Store the matching private key ONLY in GitHub Actions Secret `TELLUMA_SIGNING_PRIVATE_KEY`.
pub const DEFAULT_UPDATE_PUBLIC_KEY_B64: &str = "jtTrtB2+skDUKDAlMtGf85fub7iwlUmCv01uMJxVyLQ=";

/// Minimum elapsed seconds between automatic background startup update checks (12 hours).
pub const UPDATE_AUTO_CHECK_INTERVAL_SECS: u64 = 12 * 3600;

/// Safety cap for downloaded update archives (256 MiB).
pub const MAX_UPDATE_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;

/// Current manifest schema version understood by this client.
pub const UPDATE_MANIFEST_SCHEMA: u32 = 1;

const fn default_manifest_schema() -> u32 {
    UPDATE_MANIFEST_SCHEMA
}

/// Active update API base URL (honors `TELLUMA_UPDATE_URL` env override for local staging/testing).
pub fn configured_update_base_url() -> String {
    std::env::var("TELLUMA_UPDATE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_UPDATE_BASE_URL.to_string())
}

/// Web download page URL (honors `TELLUMA_DOWNLOAD_URL` env override).
pub fn configured_download_page_url() -> String {
    std::env::var("TELLUMA_DOWNLOAD_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_DOWNLOAD_PAGE_URL.to_string())
}

/// Active Ed25519 public key (honors `TELLUMA_UPDATE_PUBKEY` env override for local staging/testing).
pub fn configured_update_public_key_b64() -> String {
    std::env::var("TELLUMA_UPDATE_PUBKEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_UPDATE_PUBLIC_KEY_B64.to_string())
}

/// Returns `true` when `pubkey_b64` decodes into a valid 32-byte Ed25519 verifying key.
pub fn is_valid_public_key_b64(pubkey_b64: &str) -> bool {
    parse_verifying_key(pubkey_b64).is_ok()
}

/// Compile-time Telluma package version (`Cargo.toml`).
pub fn current_app_version_str() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Compile-time Telluma package version parsed as [`SemVer`].
pub fn current_app_version() -> SemVer {
    SemVer::parse(current_app_version_str()).unwrap_or(SemVer {
        major: 0,
        minor: 1,
        patch: 0,
        pre: None,
    })
}

/// Canonical platform key used in `latest.json` (`platforms` map) and Ed25519 signing payloads.
pub fn current_platform_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-aarch64",
        ("macos", "x86_64") => "macos-x86_64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        _ => "unsupported",
    }
}

/// Semantic version (`MAJOR.MINOR.PATCH[-PRERELEASE]`) following SemVer 2.0 ordering rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    /// Parse `"0.1.0"`, `"v0.1.0"`, `"0.2.0-beta.1"`, or `"0.2.0+build.5"`.
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let trimmed = raw.trim();
        let without_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        // Strip optional `+build` metadata per SemVer 2.0.
        let without_build = without_v.split('+').next().unwrap_or(without_v);
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_string())),
            Some((_, _)) => return Err(UpdateError::InvalidVersion(raw.to_string())),
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(|| UpdateError::InvalidVersion(raw.to_string()))?;
        let minor = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(|| UpdateError::InvalidVersion(raw.to_string()))?;
        let patch = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(|| UpdateError::InvalidVersion(raw.to_string()))?;
        if parts.next().is_some() {
            return Err(UpdateError::InvalidVersion(raw.to_string()));
        }
        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pre {
            Some(pre) => write!(f, "{}.{}.{}-{}", self.major, self.minor, self.patch, pre),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let mut ai = a.split('.');
    let mut bi = b.split('.');
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(sa), Some(sb)) => {
                let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => sa.cmp(sb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Top-level `latest.json` release manifest served by `updates.telluma.app`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    #[serde(default = "default_manifest_schema")]
    pub schema: u32,
    pub version: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub notes_zh: String,
    #[serde(default)]
    pub notes_en: String,
    #[serde(default)]
    pub platforms: BTreeMap<String, PlatformReleaseArtifact>,
}

impl UpdateManifest {
    /// Return localized release notes with graceful fallback to the other language.
    pub fn notes_for(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => {
                if !self.notes_zh.trim().is_empty() {
                    self.notes_zh.trim()
                } else {
                    self.notes_en.trim()
                }
            }
            Lang::En => {
                if !self.notes_en.trim().is_empty() {
                    self.notes_en.trim()
                } else {
                    self.notes_zh.trim()
                }
            }
        }
    }
}

/// One platform-specific signed update artifact inside `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformReleaseArtifact {
    /// Auto-update archive filename in R2 (e.g. `Telluma-0.1.1-arm64.zip`).
    pub archive: String,
    /// Optional first-time installer filename in R2 (e.g. `Telluma-0.1.1-arm64.dmg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer: Option<String>,
    /// Optional installer byte length for web download button display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installer_size: Option<u64>,
    /// Exact byte length of `archive`.
    pub size: u64,
    /// Lowercase 64-char hex SHA-256 of `archive`.
    pub sha256: String,
    /// Base64-encoded 64-byte Ed25519 signature over [`canonical_signing_message`].
    pub signature: String,
}

/// Metadata describing an available newer version verified against our Ed25519 public key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub version: SemVer,
    pub pub_date: String,
    pub notes_zh: String,
    pub notes_en: String,
    pub platform_key: String,
    pub artifact: PlatformReleaseArtifact,
}

impl AvailableUpdate {
    pub fn notes_for(&self, lang: Lang) -> &str {
        match lang {
            Lang::Zh => {
                if !self.notes_zh.trim().is_empty() {
                    self.notes_zh.trim()
                } else {
                    self.notes_en.trim()
                }
            }
            Lang::En => {
                if !self.notes_en.trim().is_empty() {
                    self.notes_en.trim()
                } else {
                    self.notes_zh.trim()
                }
            }
        }
    }
}

/// Result of checking `latest.json` against the running Telluma version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate { latest_version: SemVer },
    Available(AvailableUpdate),
}

/// Verified, extracted update bundle ready for atomic in-place swap on restart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub version: SemVer,
    pub notes_zh: String,
    pub notes_en: String,
    /// Root temp folder (`.../updates/staging-<uuid>`) cleaned up after install or cancellation.
    pub staging_root: PathBuf,
    /// Extracted `Telluma.app` bundle directory inside `staging_root`.
    pub staged_app_path: PathBuf,
}

/// Configuration for [`check_for_update`] and [`download_and_stage_update`].
#[derive(Debug, Clone)]
pub struct UpdateClientConfig {
    pub base_url: String,
    /// Optional access/license key. When non-empty, sent via `Authorization: Bearer <key>`.
    /// When empty, requests are sent unauthenticated so the server can enforce access control
    /// during invite-only periods and later allow public updates with zero client changes.
    pub access_key: String,
    pub public_key_b64: String,
    pub platform_key: String,
    pub current_version: SemVer,
}

impl UpdateClientConfig {
    /// Build a live client config from the persisted user `access_key` and compiled defaults.
    pub fn from_runtime(access_key: impl Into<String>) -> Self {
        Self {
            base_url: configured_update_base_url(),
            access_key: access_key.into().trim().to_string(),
            public_key_b64: configured_update_public_key_b64(),
            platform_key: current_platform_key().to_string(),
            current_version: current_app_version(),
        }
    }
}

/// Eligibility of the currently running executable for atomic in-place replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallTarget {
    /// Running inside a writable macOS `.app` bundle (e.g. `/Applications/Telluma.app`).
    MacAppBundle(PathBuf),
    /// Running directly from a mounted read-only disk image (`/Volumes/.../Telluma.app`).
    ReadOnlyVolume(PathBuf),
    /// Running inside a `.app` bundle whose parent folder is not writable by the current user.
    NotWritable(PathBuf),
    /// Running outside an `.app` bundle (e.g. `cargo run` in `target/debug/Telluma`).
    DevelopmentBuild,
}

/// Structured error cases surfaced by the pure updater engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    SigningKeyNotConfigured,
    Unauthorized { had_key: bool },
    NoReleasePublished,
    UnsupportedPlatform(String),
    InvalidVersion(String),
    InvalidFilename(String),
    InvalidManifest(String),
    InvalidSignature,
    ChecksumMismatch,
    ArchiveTooLarge(u64),
    ArchiveCorrupt(String),
    Network(String),
    HttpStatus(u16),
    Io(String),
}

impl UpdateError {
    /// Produce a concise, user-friendly localized message for Settings / Home UI.
    pub fn localized_message(&self, lang: Lang) -> String {
        match (self, lang) {
            (Self::SigningKeyNotConfigured, Lang::Zh) => {
                "当前构建尚未写入正式更新公钥，无法校验远程更新包。".into()
            }
            (Self::SigningKeyNotConfigured, Lang::En) => {
                "This build has no release signing public key configured yet.".into()
            }

            (Self::Unauthorized { had_key: false }, Lang::Zh) => {
                "当前版本需要有效访问码才能获取更新，请在上方输入访问码。".into()
            }
            (Self::Unauthorized { had_key: false }, Lang::En) => {
                "An access key is currently required for updates. Enter your key above.".into()
            }

            (Self::Unauthorized { had_key: true }, Lang::Zh) => {
                "访问码无效或已停用，请核对后重试。".into()
            }
            (Self::Unauthorized { had_key: true }, Lang::En) => {
                "Access key is invalid or has been revoked. Please check and try again.".into()
            }

            (Self::NoReleasePublished, Lang::Zh) => "服务端尚未发布更新清单，请稍后再试。".into(),
            (Self::NoReleasePublished, Lang::En) => "No release manifest is published yet.".into(),

            (Self::UnsupportedPlatform(p), Lang::Zh) => format!("当前平台暂不支持自动更新（{p}）。"),
            (Self::UnsupportedPlatform(p), Lang::En) => format!("Automatic updates are not available for {p}."),

            (Self::InvalidSignature, Lang::Zh) => "更新包数字签名校验失败，已拒绝安装以保障安全。".into(),
            (Self::InvalidSignature, Lang::En) => "Update signature verification failed. Installation aborted.".into(),

            (Self::ChecksumMismatch, Lang::Zh) => "更新包完整性校验失败（文件损坏或未完整下载），请重试。".into(),
            (Self::ChecksumMismatch, Lang::En) => "Downloaded update failed integrity check. Please retry.".into(),

            (Self::ArchiveTooLarge(_), Lang::Zh) => "更新包体积异常，已中止下载。".into(),
            (Self::ArchiveTooLarge(_), Lang::En) => "Update package size exceeds safety limit.".into(),

            (Self::ArchiveCorrupt(e), Lang::Zh) => format!("解压更新包失败：{e}"),
            (Self::ArchiveCorrupt(e), Lang::En) => format!("Failed to extract update package: {e}"),

            (Self::Network(e), Lang::Zh) => format!("无法连接更新服务器：{e}"),
            (Self::Network(e), Lang::En) => format!("Could not reach update server: {e}"),

            (Self::HttpStatus(code), Lang::Zh) => format!("更新服务器返回异常状态（HTTP {code}）。"),
            (Self::HttpStatus(code), Lang::En) => format!("Update server returned HTTP {code}."),

            (Self::InvalidVersion(v), Lang::Zh) => format!("版本号格式无效：{v}"),
            (Self::InvalidVersion(v), Lang::En) => format!("Invalid version string: {v}"),

            (Self::InvalidFilename(f), Lang::Zh) => format!("更新包文件名不合法：{f}"),
            (Self::InvalidFilename(f), Lang::En) => format!("Invalid release filename: {f}"),

            (Self::InvalidManifest(e), Lang::Zh) => format!("更新清单解析失败：{e}"),
            (Self::InvalidManifest(e), Lang::En) => format!("Invalid update manifest: {e}"),

            (Self::Io(e), Lang::Zh) => format!("本地文件读写失败：{e}"),
            (Self::Io(e), Lang::En) => format!("Local file error: {e}"),
        }
    }
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.localized_message(Lang::En))
    }
}

impl std::error::Error for UpdateError {}

/// Canonical UTF-8 payload signed by Ed25519 to bind version, platform, filename, size, and SHA-256.
pub fn canonical_signing_message(
    version: &str,
    platform: &str,
    archive: &str,
    size: u64,
    sha256_hex: &str,
) -> Vec<u8> {
    format!(
        "telluma-update-v1\nversion={}\nplatform={}\narchive={}\nsize={}\nsha256={}\n",
        version.trim(),
        platform.trim(),
        archive.trim(),
        size,
        sha256_hex.trim().to_ascii_lowercase(),
    )
    .into_bytes()
}

/// Generate a fresh cryptographically secure Ed25519 keypair: `(private_key_b64, public_key_b64)`.
pub fn generate_signing_keypair() -> Result<(String, String), UpdateError> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed)
        .map_err(|e| UpdateError::Io(format!("OS CSPRNG failure: {e}")))?;
    let signing = SigningKey::from_bytes(&seed);
    let verifying = signing.verifying_key();
    Ok((
        encode_base64(&signing.to_bytes()),
        encode_base64(&verifying.to_bytes()),
    ))
}

/// Derive the Base64 public key corresponding to a Base64 32-byte Ed25519 private key.
pub fn public_key_from_private_b64(private_key_b64: &str) -> Result<String, UpdateError> {
    let signing = parse_signing_key(private_key_b64)?;
    Ok(encode_base64(&signing.verifying_key().to_bytes()))
}

/// Sign an update artifact's canonical metadata with a Base64 32-byte Ed25519 private key.
pub fn sign_artifact(
    private_key_b64: &str,
    version: &str,
    platform: &str,
    archive: &str,
    size: u64,
    sha256_hex: &str,
) -> Result<String, UpdateError> {
    let signing = parse_signing_key(private_key_b64)?;
    let msg = canonical_signing_message(version, platform, archive, size, sha256_hex);
    let sig = signing.sign(&msg);
    Ok(encode_base64(&sig.to_bytes()))
}

/// Strictly verify an update artifact's Ed25519 signature against `public_key_b64`.
pub fn verify_artifact_signature(
    public_key_b64: &str,
    version: &str,
    platform: &str,
    archive: &str,
    size: u64,
    sha256_hex: &str,
    signature_b64: &str,
) -> Result<(), UpdateError> {
    let verifying = parse_verifying_key(public_key_b64)?;
    let sig_bytes = decode_base64(signature_b64.trim()).ok_or(UpdateError::InvalidSignature)?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidSignature)?;
    let sig = Signature::from_bytes(&sig_arr);
    let msg = canonical_signing_message(version, platform, archive, size, sha256_hex);
    verifying
        .verify_strict(&msg, &sig)
        .map_err(|_| UpdateError::InvalidSignature)
}

fn parse_signing_key(private_key_b64: &str) -> Result<SigningKey, UpdateError> {
    let bytes = decode_base64(private_key_b64.trim())
        .ok_or_else(|| UpdateError::InvalidManifest("invalid base64 private key".into()))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidManifest("private key must be 32 bytes".into()))?;
    Ok(SigningKey::from_bytes(&arr))
}

fn parse_verifying_key(public_key_b64: &str) -> Result<VerifyingKey, UpdateError> {
    let trimmed = public_key_b64.trim();
    if trimmed.is_empty() || trimmed.starts_with("REPLACE_WITH_") {
        return Err(UpdateError::SigningKeyNotConfigured);
    }
    let bytes = decode_base64(trimmed).ok_or(UpdateError::SigningKeyNotConfigured)?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| UpdateError::SigningKeyNotConfigured)?;
    VerifyingKey::from_bytes(&arr).map_err(|_| UpdateError::SigningKeyNotConfigured)
}

/// Strict filename allowlist matching the Cloudflare Worker (`^[A-Za-z0-9][A-Za-z0-9._-]{0,120}\.(dmg|zip|exe|msi|txt)$`).
pub fn is_safe_release_filename(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 || name.contains("..") {
        return false;
    }
    let Some(first) = name.as_bytes().first() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return false;
    }
    [".dmg", ".zip", ".exe", ".msi", ".txt"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

/// Compute lowercase hex SHA-256 and exact byte length of a file on disk.
pub fn hash_file_sha256(path: &Path) -> Result<(u64, String), UpdateError> {
    let mut file = File::open(path).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| UpdateError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}

/// One parsed version entry from `CHANGELOG.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangelogEntry {
    pub version: String,
    pub date: String,
    pub items_zh: Vec<String>,
    pub items_en: Vec<String>,
}

impl ChangelogEntry {
    pub fn items_for(&self, lang: Lang) -> &[String] {
        match lang {
            Lang::Zh => {
                if !self.items_zh.is_empty() {
                    &self.items_zh
                } else {
                    &self.items_en
                }
            }
            Lang::En => {
                if !self.items_en.is_empty() {
                    &self.items_en
                } else {
                    &self.items_zh
                }
            }
        }
    }
}

/// Decision for whether to show the post-upgrade "What's New" window on launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhatsNewCheck {
    Silent,
    ShowUpgrade { previous_version: Option<String> },
}

/// Strip inline Markdown emphasis/code markers from a `CHANGELOG.md` bullet for clean native UI display.
pub fn clean_changelog_bullet(raw: &str) -> String {
    let mut s = raw.trim();
    for prefix in ["- ", "* ", "• "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
            break;
        }
    }
    s.replace("**", "").replace('`', "").trim().to_string()
}

fn parse_changelog_heading(heading: &str) -> (String, String) {
    let trimmed = heading.trim();
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some((ver, after)) = rest.split_once(']')
    {
        let version = ver.trim().trim_start_matches(['v', 'V']).to_string();
        let date = after
            .trim()
            .strip_prefix('-')
            .map(|d| d.trim().to_string())
            .unwrap_or_default();
        return (version, date);
    }

    let mut parts = trimmed.split_whitespace();
    let version = parts
        .next()
        .unwrap_or("")
        .trim_start_matches(['v', 'V'])
        .to_string();
    let rest = parts.collect::<Vec<_>>().join(" ");
    let date = rest
        .trim()
        .strip_prefix('-')
        .map(|d| d.trim().to_string())
        .unwrap_or_default();
    (version, date)
}

fn split_changelog_subsections<'a>(lines: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>, Vec<&'a str>) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Sub {
        None,
        Zh,
        En,
    }
    let mut sub = Sub::None;
    let mut zh_lines = Vec::new();
    let mut en_lines = Vec::new();
    let mut generic_lines = Vec::new();

    for &line in lines {
        let trimmed = line.trim();
        if let Some(sub_heading) = trimmed.strip_prefix("### ") {
            let h = sub_heading.trim().to_ascii_lowercase();
            if h.contains("中文") || h == "zh" || h == "zh-cn" {
                sub = Sub::Zh;
                continue;
            }
            if h.contains("english") || h == "en" {
                sub = Sub::En;
                continue;
            }
        }
        match sub {
            Sub::Zh => zh_lines.push(line),
            Sub::En => en_lines.push(line),
            Sub::None => generic_lines.push(line),
        }
    }
    (zh_lines, en_lines, generic_lines)
}

fn collect_clean_bullets(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| {
            let t = line.trim();
            if t.starts_with("- ") || t.starts_with("* ") {
                let cleaned = clean_changelog_bullet(t);
                (!cleaned.is_empty()).then_some(cleaned)
            } else {
                None
            }
        })
        .collect()
}

/// Extract `(notes_zh, notes_en)` for `version` from a `CHANGELOG.md` document.
///
/// Recognizes `## [0.1.0]` (or `## 0.1.0` / `## v0.1.0`) sections and optional `### 中文` /
/// `### English` subsections; falls back to using the full section body for both if unsplit.
pub fn extract_changelog_notes(changelog: &str, version: &str) -> (String, String) {
    let target = version.trim().trim_start_matches(['v', 'V']);
    let mut in_section = false;
    let mut section_lines: Vec<&str> = Vec::new();

    for line in changelog.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            if in_section {
                break;
            }
            let (candidate, _) = parse_changelog_heading(rest);
            if candidate == target {
                in_section = true;
            }
            continue;
        }
        if in_section {
            section_lines.push(line);
        }
    }

    if section_lines.is_empty() {
        return (String::new(), String::new());
    }

    let (zh_lines, en_lines, generic_lines) = split_changelog_subsections(&section_lines);
    let zh = zh_lines.join("\n").trim().to_string();
    let en = en_lines.join("\n").trim().to_string();
    if !zh.is_empty() || !en.is_empty() {
        return (zh, en);
    }
    let generic = generic_lines.join("\n").trim().to_string();
    (generic.clone(), generic)
}

/// Parse all valid version sections in a `CHANGELOG.md` document in document order (newest first).
pub fn parse_changelog_entries(changelog: &str) -> Vec<ChangelogEntry> {
    let mut entries = Vec::new();
    let mut current_meta: Option<(String, String)> = None;
    let mut section_lines: Vec<&str> = Vec::new();

    let flush = |meta: Option<(String, String)>,
                 lines: &[&str],
                 out: &mut Vec<ChangelogEntry>| {
        let Some((version, date)) = meta else {
            return;
        };
        if SemVer::parse(&version).is_err() {
            return;
        }
        let (zh_lines, en_lines, generic_lines) = split_changelog_subsections(lines);
        let mut items_zh = collect_clean_bullets(&zh_lines);
        let mut items_en = collect_clean_bullets(&en_lines);
        if items_zh.is_empty() && items_en.is_empty() {
            let generic = collect_clean_bullets(&generic_lines);
            items_zh = generic.clone();
            items_en = generic;
        }
        if items_zh.is_empty() && items_en.is_empty() {
            return;
        }
        out.push(ChangelogEntry {
            version,
            date,
            items_zh,
            items_en,
        });
    };

    for line in changelog.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            flush(current_meta.take(), &section_lines, &mut entries);
            section_lines.clear();
            current_meta = Some(parse_changelog_heading(rest));
            continue;
        }
        if current_meta.is_some() {
            section_lines.push(line);
        }
    }
    flush(current_meta.take(), &section_lines, &mut entries);
    entries
}

/// Return all parsed entries from the compile-time embedded `CHANGELOG.md`.
pub fn embedded_changelog_entries() -> Vec<ChangelogEntry> {
    parse_changelog_entries(EMBEDDED_CHANGELOG_MD)
}

/// Decide whether the post-upgrade "What's New" window should open automatically on launch.
pub fn decide_whats_new_on_launch(
    settings_existed_on_disk: bool,
    last_seen_version: &str,
    current_version: &str,
) -> WhatsNewCheck {
    let Ok(current) = SemVer::parse(current_version) else {
        return WhatsNewCheck::Silent;
    };
    let seen = last_seen_version.trim();
    if !seen.is_empty() {
        if let Ok(prev) = SemVer::parse(seen)
            && current > prev
        {
            return WhatsNewCheck::ShowUpgrade {
                previous_version: Some(seen.trim_start_matches(['v', 'V']).to_string()),
            };
        }
        return WhatsNewCheck::Silent;
    }

    if settings_existed_on_disk {
        WhatsNewCheck::ShowUpgrade {
            previous_version: None,
        }
    } else {
        WhatsNewCheck::Silent
    }
}

/// Return `true` when `entry_version` should be highlighted as newly shipped in this upgrade.
pub fn is_entry_new_since(
    entry_version: &str,
    previous_version: Option<&str>,
    current_version: &str,
) -> bool {
    let (Ok(entry), Ok(current)) = (SemVer::parse(entry_version), SemVer::parse(current_version))
    else {
        return false;
    };
    if let Some(prev_str) = previous_version
        && let Ok(prev) = SemVer::parse(prev_str)
    {
        return entry > prev && entry <= current;
    }
    entry == current
}

/// Should an automatic background update check run right now?
pub fn should_auto_check_now(
    auto_check_enabled: bool,
    last_checked_epoch_secs: u64,
    now_epoch_secs: u64,
) -> bool {
    if !auto_check_enabled {
        return false;
    }
    if last_checked_epoch_secs == 0 {
        return true;
    }
    now_epoch_secs.saturating_sub(last_checked_epoch_secs) >= UPDATE_AUTO_CHECK_INTERVAL_SECS
}

/// Inspect the running executable path to decide whether atomic in-place `.app` swap is possible.
pub fn inspect_current_install_target() -> InstallTarget {
    let Ok(exe) = std::env::current_exe() else {
        return InstallTarget::DevelopmentBuild;
    };
    let canonical = fs::canonicalize(&exe).unwrap_or(exe);
    inspect_install_target(&canonical)
}

/// Inspect `exe_path` on disk (checks actual parent directory writability).
pub fn inspect_install_target(exe_path: &Path) -> InstallTarget {
    let Some(app_bundle) = extract_macos_app_bundle_path(exe_path) else {
        return InstallTarget::DevelopmentBuild;
    };
    let parent_writable = app_bundle.parent().is_some_and(is_directory_writable);
    classify_macos_app_target(app_bundle, parent_writable)
}

/// Pure deterministic classifier for unit tests.
pub fn classify_macos_app_target(app_bundle: PathBuf, parent_writable: bool) -> InstallTarget {
    if app_bundle.starts_with(Path::new("/Volumes")) {
        return InstallTarget::ReadOnlyVolume(app_bundle);
    }
    if parent_writable {
        InstallTarget::MacAppBundle(app_bundle)
    } else {
        InstallTarget::NotWritable(app_bundle)
    }
}

/// Extract `.../Telluma.app` from `.../Telluma.app/Contents/MacOS/Telluma`.
pub fn extract_macos_app_bundle_path(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let ext = app_dir.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("app") {
        return None;
    }
    Some(app_dir.to_path_buf())
}

fn is_directory_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".telluma-write-probe-{}", Uuid::new_v4()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Directory storing temporary downloaded/staged updates (`<app_support_dir>/updates`).
pub fn updates_staging_base_dir() -> PathBuf {
    app_support_dir().join("updates")
}

/// Remove any leftover temporary update staging directories from previous runs.
pub fn cleanup_stale_update_staging() {
    let base = updates_staging_base_dir();
    let Ok(entries) = fs::read_dir(&base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("staging-"))
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn build_http_agent(recv_timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(recv_timeout))
        .build()
        .into()
}

fn user_agent_header(version: &SemVer, platform: &str) -> String {
    format!("Telluma/{version} ({platform})")
}

/// Fetch `latest.json`, verify its Ed25519 signature, and compare against `cfg.current_version`.
pub fn check_for_update(cfg: &UpdateClientConfig) -> Result<UpdateCheckOutcome, UpdateError> {
    // Fail fast if this build has no valid signing public key embedded.
    parse_verifying_key(&cfg.public_key_b64)?;

    let access_key = cfg.access_key.trim();
    let had_key = !access_key.is_empty();
    let url = format!("{}/latest.json", cfg.base_url.trim_end_matches('/'));
    let agent = build_http_agent(Duration::from_secs(20));
    let mut req = agent
        .get(&url)
        .header(
            "User-Agent",
            &user_agent_header(&cfg.current_version, &cfg.platform_key),
        )
        .header("Accept", "application/json");
    if had_key {
        req = req.header("Authorization", &format!("Bearer {access_key}"));
    }
    let mut resp = req
        .call()
        .map_err(|e| UpdateError::Network(e.to_string()))?;

    let status = resp.status().as_u16();
    match status {
        200 => {}
        401 | 403 => return Err(UpdateError::Unauthorized { had_key }),
        404 => return Err(UpdateError::NoReleasePublished),
        other => return Err(UpdateError::HttpStatus(other)),
    }

    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| UpdateError::Network(e.to_string()))?;
    let manifest: UpdateManifest =
        serde_json::from_str(&body).map_err(|e| UpdateError::InvalidManifest(e.to_string()))?;

    evaluate_manifest(&manifest, cfg)
}

/// Pure manifest validation + SemVer comparison + Ed25519 signature pre-check.
pub fn evaluate_manifest(
    manifest: &UpdateManifest,
    cfg: &UpdateClientConfig,
) -> Result<UpdateCheckOutcome, UpdateError> {
    if manifest.schema != UPDATE_MANIFEST_SCHEMA {
        return Err(UpdateError::InvalidManifest(format!(
            "unsupported schema {}",
            manifest.schema
        )));
    }
    let remote_version = SemVer::parse(&manifest.version)?;
    let artifact = manifest
        .platforms
        .get(&cfg.platform_key)
        .ok_or_else(|| UpdateError::UnsupportedPlatform(cfg.platform_key.clone()))?;

    if !is_safe_release_filename(&artifact.archive) {
        return Err(UpdateError::InvalidFilename(artifact.archive.clone()));
    }
    if artifact.size == 0 || artifact.size > MAX_UPDATE_ARCHIVE_BYTES {
        return Err(UpdateError::ArchiveTooLarge(artifact.size));
    }

    verify_artifact_signature(
        &cfg.public_key_b64,
        &manifest.version,
        &cfg.platform_key,
        &artifact.archive,
        artifact.size,
        &artifact.sha256,
        &artifact.signature,
    )?;

    if remote_version > cfg.current_version {
        Ok(UpdateCheckOutcome::Available(AvailableUpdate {
            version: remote_version,
            pub_date: manifest.pub_date.clone(),
            notes_zh: manifest.notes_zh.clone(),
            notes_en: manifest.notes_en.clone(),
            platform_key: cfg.platform_key.clone(),
            artifact: artifact.clone(),
        }))
    } else {
        Ok(UpdateCheckOutcome::UpToDate {
            latest_version: remote_version,
        })
    }
}

/// Download the signed `.zip` update archive, verify exact byte length + SHA-256 + Ed25519 signature,
/// extract into a fresh staging directory, and validate the extracted `Telluma.app` bundle.
pub fn download_and_stage_update(
    cfg: &UpdateClientConfig,
    available: &AvailableUpdate,
    staging_parent: &Path,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<StagedUpdate, UpdateError> {
    let access_key = cfg.access_key.trim();
    let had_key = !access_key.is_empty();
    if !is_safe_release_filename(&available.artifact.archive) {
        return Err(UpdateError::InvalidFilename(
            available.artifact.archive.clone(),
        ));
    }
    let expected_size = available.artifact.size;
    if expected_size == 0 || expected_size > MAX_UPDATE_ARCHIVE_BYTES {
        return Err(UpdateError::ArchiveTooLarge(expected_size));
    }

    // Re-verify manifest signature before opening the download connection.
    verify_artifact_signature(
        &cfg.public_key_b64,
        &available.version.to_string(),
        &available.platform_key,
        &available.artifact.archive,
        expected_size,
        &available.artifact.sha256,
        &available.artifact.signature,
    )?;

    fs::create_dir_all(staging_parent).map_err(|e| UpdateError::Io(e.to_string()))?;
    let staging_root = staging_parent.join(format!("staging-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_root).map_err(|e| UpdateError::Io(e.to_string()))?;

    let result = (|| -> Result<StagedUpdate, UpdateError> {
        let zip_path = staging_root.join(&available.artifact.archive);
        let url = format!(
            "{}/download/{}",
            cfg.base_url.trim_end_matches('/'),
            available.artifact.archive
        );
        let agent = build_http_agent(Duration::from_secs(60));
        let mut req = agent.get(&url).header(
            "User-Agent",
            &user_agent_header(&cfg.current_version, &cfg.platform_key),
        );
        if had_key {
            req = req.header("Authorization", &format!("Bearer {access_key}"));
        }
        let resp = req
            .call()
            .map_err(|e| UpdateError::Network(e.to_string()))?;

        let status = resp.status().as_u16();
        match status {
            200 => {}
            401 | 403 => return Err(UpdateError::Unauthorized { had_key }),
            404 => return Err(UpdateError::NoReleasePublished),
            other => return Err(UpdateError::HttpStatus(other)),
        }

        let body = resp.into_body();
        let total_hint = body.content_length().unwrap_or(expected_size).max(1);
        let reader = body.into_reader();
        verify_and_stage_archive_reader(
            cfg,
            available,
            &staging_root,
            &zip_path,
            reader,
            total_hint,
            &mut on_progress,
        )
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&staging_root);
    }
    result
}

/// Stream an archive from any [`Read`] source to `zip_path`, enforce exact size + SHA-256 +
/// Ed25519 signature verification, and extract the verified `Telluma.app` bundle.
pub fn verify_and_stage_archive_reader<R: Read>(
    cfg: &UpdateClientConfig,
    available: &AvailableUpdate,
    staging_root: &Path,
    zip_path: &Path,
    mut reader: R,
    total_hint: u64,
    on_progress: &mut impl FnMut(u64, u64),
) -> Result<StagedUpdate, UpdateError> {
    let expected_size = available.artifact.size;
    let mut out_file = File::create(zip_path).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    let mut downloaded = 0u64;
    let mut last_reported = 0u64;
    on_progress(0, total_hint);

    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_UPDATE_ARCHIVE_BYTES || downloaded > expected_size {
            return Err(UpdateError::ChecksumMismatch);
        }
        out_file
            .write_all(&buf[..n])
            .map_err(|e| UpdateError::Io(e.to_string()))?;
        hasher.update(&buf[..n]);

        if downloaded.saturating_sub(last_reported) >= 64 * 1024 || downloaded == total_hint {
            last_reported = downloaded;
            on_progress(downloaded, total_hint);
        }
    }
    out_file.flush().map_err(|e| UpdateError::Io(e.to_string()))?;
    drop(out_file);
    on_progress(downloaded, expected_size);

    let actual_sha256 = hex::encode(hasher.finalize());
    if downloaded != expected_size
        || actual_sha256 != available.artifact.sha256.trim().to_ascii_lowercase()
    {
        return Err(UpdateError::ChecksumMismatch);
    }

    // Verify signature against the actual observed size & hash of the bytes we just wrote.
    verify_artifact_signature(
        &cfg.public_key_b64,
        &available.version.to_string(),
        &available.platform_key,
        &available.artifact.archive,
        downloaded,
        &actual_sha256,
        &available.artifact.signature,
    )?;

    let extract_dir = staging_root.join("extracted");
    let staged_app_path = extract_macos_app_zip(zip_path, &extract_dir)?;
    let _ = fs::remove_file(zip_path);

    Ok(StagedUpdate {
        version: available.version.clone(),
        notes_zh: available.notes_zh.clone(),
        notes_en: available.notes_en.clone(),
        staging_root: staging_root.to_path_buf(),
        staged_app_path,
    })
}

/// Safely extract a Telluma macOS `.zip` update archive (zip-slip safe, preserves Unix permissions
/// and symlinks) and verify that `Telluma.app/Contents/MacOS/Telluma` + `Info.plist` exist.
pub fn extract_macos_app_zip(zip_path: &Path, dest_dir: &Path) -> Result<PathBuf, UpdateError> {
    fs::create_dir_all(dest_dir).map_err(|e| UpdateError::Io(e.to_string()))?;
    let file = File::open(zip_path).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| UpdateError::ArchiveCorrupt(e.to_string()))?;

    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| UpdateError::ArchiveCorrupt(e.to_string()))?;
        let Some(rel_path) = entry.enclosed_name() else {
            return Err(UpdateError::ArchiveCorrupt(
                "unsafe path inside update archive".into(),
            ));
        };
        // Skip macOS AppleDouble / __MACOSX metadata sidecars if present.
        if rel_path
            .components()
            .next()
            .is_some_and(|c| c.as_os_str() == "__MACOSX")
        {
            continue;
        }
        let out_path = dest_dir.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| UpdateError::Io(e.to_string()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| UpdateError::Io(e.to_string()))?;
        }

        #[cfg(unix)]
        if entry.is_symlink() {
            let mut target_str = String::new();
            entry
                .read_to_string(&mut target_str)
                .map_err(|e| UpdateError::ArchiveCorrupt(e.to_string()))?;
            let target_path = Path::new(target_str.trim());
            if target_path.is_absolute()
                || target_path
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(UpdateError::ArchiveCorrupt(
                    "unsafe symlink inside update archive".into(),
                ));
            }
            if out_path.exists() || out_path.symlink_metadata().is_ok() {
                let _ = fs::remove_file(&out_path);
            }
            std::os::unix::fs::symlink(target_path, &out_path)
                .map_err(|e| UpdateError::Io(e.to_string()))?;
            continue;
        }

        let mut out = File::create(&out_path).map_err(|e| UpdateError::Io(e.to_string()))?;
        io::copy(&mut entry, &mut out).map_err(|e| UpdateError::Io(e.to_string()))?;
        drop(out);

        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let perm_bits = mode & 0o777;
            if perm_bits != 0 {
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(perm_bits));
            }
        }
    }

    let app_bundle = dest_dir.join("Telluma.app");
    let exe = app_bundle.join("Contents/MacOS/Telluma");
    let plist = app_bundle.join("Contents/Info.plist");
    if !app_bundle.is_dir() || !exe.is_file() || !plist.is_file() {
        return Err(UpdateError::ArchiveCorrupt(
            "extracted archive is missing Telluma.app bundle".into(),
        ));
    }
    // Ensure main executable always has +x even if archive omitted Unix mode bits.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&exe, fs::Permissions::from_mode(0o755));
    }

    Ok(app_bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;
    use zip::write::SimpleFileOptions;

    #[test]
    fn support_mailto_url_includes_support_email_and_current_version() {
        let url = support_mailto_url();
        assert!(url.starts_with("mailto:support@telluma.app?subject=Telluma%20v"));
        assert!(url.contains(current_app_version_str()));
    }

    #[test]
    fn semver_parsing_and_ordering_follows_semver_2() {
        let v010 = SemVer::parse("0.1.0").unwrap();
        let v010_v = SemVer::parse("v0.1.0+build.9").unwrap();
        let v011_beta1 = SemVer::parse("0.1.1-beta.1").unwrap();
        let v011_beta2 = SemVer::parse("0.1.1-beta.2").unwrap();
        let v011_beta10 = SemVer::parse("0.1.1-beta.10").unwrap();
        let v011 = SemVer::parse("0.1.1").unwrap();
        let v020 = SemVer::parse("0.2.0").unwrap();

        assert_eq!(v010, v010_v);
        assert!(v010 < v011_beta1);
        assert!(v011_beta1 < v011_beta2);
        assert!(v011_beta2 < v011_beta10);
        assert!(v011_beta10 < v011);
        assert!(v011 < v020);
        assert!(SemVer::parse("0.1").is_err());
        assert!(SemVer::parse("0.1.0-").is_err());
    }

    #[test]
    fn ed25519_sign_and_verify_rejects_tampering_and_downgrade() {
        let (priv_b64, pub_b64) = generate_signing_keypair().unwrap();
        assert!(is_valid_public_key_b64(&pub_b64));
        assert!(is_valid_public_key_b64(DEFAULT_UPDATE_PUBLIC_KEY_B64));
        assert!(!is_valid_public_key_b64("REPLACE_WITH_ED25519_PUBLIC_KEY_BASE64"));
        assert_eq!(public_key_from_private_b64(&priv_b64).unwrap(), pub_b64);

        let sha = "a".repeat(64);
        let sig = sign_artifact(
            &priv_b64,
            "0.1.1",
            "macos-aarch64",
            "Telluma-0.1.1-arm64.zip",
            123456,
            &sha,
        )
        .unwrap();

        // Exact match passes.
        verify_artifact_signature(
            &pub_b64,
            "0.1.1",
            "macos-aarch64",
            "Telluma-0.1.1-arm64.zip",
            123456,
            &sha,
            &sig,
        )
        .unwrap();

        // Tampered version (downgrade / replay) fails.
        assert_eq!(
            verify_artifact_signature(
                &pub_b64,
                "0.1.2",
                "macos-aarch64",
                "Telluma-0.1.1-arm64.zip",
                123456,
                &sha,
                &sig,
            ),
            Err(UpdateError::InvalidSignature)
        );

        // Tampered SHA-256 fails.
        let bad_sha = "b".repeat(64);
        assert_eq!(
            verify_artifact_signature(
                &pub_b64,
                "0.1.1",
                "macos-aarch64",
                "Telluma-0.1.1-arm64.zip",
                123456,
                &bad_sha,
                &sig,
            ),
            Err(UpdateError::InvalidSignature)
        );

        // Wrong platform fails.
        assert_eq!(
            verify_artifact_signature(
                &pub_b64,
                "0.1.1",
                "windows-x86_64",
                "Telluma-0.1.1-arm64.zip",
                123456,
                &sha,
                &sig,
            ),
            Err(UpdateError::InvalidSignature)
        );
    }

    #[test]
    fn filename_validation_blocks_path_traversal() {
        assert!(is_safe_release_filename("Telluma-0.1.1-arm64.zip"));
        assert!(is_safe_release_filename("Telluma-0.1.1-arm64.dmg"));
        assert!(!is_safe_release_filename("../Telluma.zip"));
        assert!(!is_safe_release_filename("sub/Telluma.zip"));
        assert!(!is_safe_release_filename("Telluma..zip"));
        assert!(!is_safe_release_filename("Telluma.sh"));
    }

    #[test]
    fn extracts_bilingual_changelog_notes_for_specific_version() {
        let md = r#"# Changelog

## [0.1.1] - 2026-12-01

### 中文
- 修复了某问题
- 优化速度

### English
- Fixed a bug
- Faster startup

## [0.1.0] - 2026-11-25

### 中文
- 首个版本
"#;
        let (zh, en) = extract_changelog_notes(md, "0.1.1");
        assert_eq!(zh, "- 修复了某问题\n- 优化速度");
        assert_eq!(en, "- Fixed a bug\n- Faster startup");

        let (zh0, en0) = extract_changelog_notes(md, "0.1.0");
        assert_eq!(zh0, "- 首个版本");
        assert_eq!(en0, "");
    }

    #[test]
    fn clean_changelog_bullet_strips_markdown_markers_cleanly() {
        assert_eq!(
            clean_changelog_bullet("- **Settings › General**: run `npx skills add` now"),
            "Settings › General: run npx skills add now"
        );
        assert_eq!(clean_changelog_bullet("  * Simple item  "), "Simple item");
    }

    #[test]
    fn parses_embedded_changelog_entries_with_current_version_first() {
        let entries = embedded_changelog_entries();
        assert!(!entries.is_empty());
        let first = &entries[0];
        assert_eq!(first.version, current_app_version_str());
        assert!(!first.items_zh.is_empty());
        assert!(!first.items_en.is_empty());
        for entry in &entries {
            for item in entry.items_zh.iter().chain(entry.items_en.iter()) {
                assert!(!item.contains("**"));
                assert!(!item.contains('`'));
            }
        }
    }

    #[test]
    fn decide_whats_new_on_launch_handles_fresh_legacy_upgrade_and_repeat() {
        // Fresh install never shows upgrade modal.
        assert_eq!(
            decide_whats_new_on_launch(false, "", "0.1.4"),
            WhatsNewCheck::Silent
        );
        // Existing pre-0.1.4 user with settings.json on disk sees upgrade modal.
        assert_eq!(
            decide_whats_new_on_launch(true, "", "0.1.4"),
            WhatsNewCheck::ShowUpgrade {
                previous_version: None
            }
        );
        // Upgrading from 0.1.3 -> 0.1.4 shows upgrade with previous version.
        assert_eq!(
            decide_whats_new_on_launch(true, "0.1.3", "0.1.4"),
            WhatsNewCheck::ShowUpgrade {
                previous_version: Some("0.1.3".into())
            }
        );
        // Same version or downgrade stays silent.
        assert_eq!(
            decide_whats_new_on_launch(true, "0.1.4", "0.1.4"),
            WhatsNewCheck::Silent
        );
        assert_eq!(
            decide_whats_new_on_launch(true, "0.1.5", "0.1.4"),
            WhatsNewCheck::Silent
        );
    }

    #[test]
    fn is_entry_new_since_marks_skipped_versions_on_multi_hop_upgrade() {
        // Multi-hop upgrade 0.1.1 -> 0.1.4 marks 0.1.4, 0.1.3, 0.1.2 as new, not 0.1.1 or 0.1.0.
        assert!(is_entry_new_since("0.1.4", Some("0.1.1"), "0.1.4"));
        assert!(is_entry_new_since("0.1.3", Some("0.1.1"), "0.1.4"));
        assert!(is_entry_new_since("0.1.2", Some("0.1.1"), "0.1.4"));
        assert!(!is_entry_new_since("0.1.1", Some("0.1.1"), "0.1.4"));
        assert!(!is_entry_new_since("0.1.0", Some("0.1.1"), "0.1.4"));

        // Legacy upgrade with unknown previous version marks only current version as new.
        assert!(is_entry_new_since("0.1.4", None, "0.1.4"));
        assert!(!is_entry_new_since("0.1.3", None, "0.1.4"));
    }

    #[test]
    fn install_target_classification_handles_bundle_dmg_and_dev_paths() {
        let app_exe = Path::new("/Applications/Telluma.app/Contents/MacOS/Telluma");
        let extracted = extract_macos_app_bundle_path(app_exe).unwrap();
        assert_eq!(extracted, PathBuf::from("/Applications/Telluma.app"));
        assert_eq!(
            classify_macos_app_target(extracted.clone(), true),
            InstallTarget::MacAppBundle(extracted.clone())
        );
        assert_eq!(
            classify_macos_app_target(extracted.clone(), false),
            InstallTarget::NotWritable(extracted)
        );

        let dmg_exe = Path::new("/Volumes/Telluma 0.1.0/Telluma.app/Contents/MacOS/Telluma");
        let dmg_app = extract_macos_app_bundle_path(dmg_exe).unwrap();
        assert_eq!(
            classify_macos_app_target(dmg_app.clone(), false),
            InstallTarget::ReadOnlyVolume(dmg_app)
        );

        let dev_exe = Path::new("/Users/dev/telluma/target/debug/Telluma");
        assert!(extract_macos_app_bundle_path(dev_exe).is_none());
    }

    fn build_fake_app_zip(zip_path: &Path, binary_payload: &[u8]) {
        let file = File::create(zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let exe_opts = SimpleFileOptions::default().unix_permissions(0o755);
        writer
            .start_file("Telluma.app/Contents/MacOS/Telluma", exe_opts)
            .unwrap();
        writer.write_all(binary_payload).unwrap();
        let plist_opts = SimpleFileOptions::default().unix_permissions(0o644);
        writer
            .start_file("Telluma.app/Contents/Info.plist", plist_opts)
            .unwrap();
        writer.write_all(b"<plist></plist>").unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn manifest_evaluation_and_reader_staging_verify_and_reject_tampering() {
        let tmp = std::env::temp_dir().join(format!("telluma-updater-stage-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let zip_src = tmp.join("Telluma-0.2.0-arm64.zip");
        build_fake_app_zip(&zip_src, b"#!/bin/sh\necho telluma-0.2.0\n");

        let (size, sha256) = hash_file_sha256(&zip_src).unwrap();
        let zip_bytes = fs::read(&zip_src).unwrap();
        let (priv_b64, pub_b64) = generate_signing_keypair().unwrap();
        let sig = sign_artifact(
            &priv_b64,
            "0.2.0",
            "macos-aarch64",
            "Telluma-0.2.0-arm64.zip",
            size,
            &sha256,
        )
        .unwrap();

        let mut platforms = BTreeMap::new();
        platforms.insert(
            "macos-aarch64".to_string(),
            PlatformReleaseArtifact {
                archive: "Telluma-0.2.0-arm64.zip".into(),
                installer: Some("Telluma-0.2.0-arm64.dmg".into()),
                installer_size: Some(size),
                size,
                sha256,
                signature: sig,
            },
        );
        let manifest = UpdateManifest {
            schema: UPDATE_MANIFEST_SCHEMA,
            version: "0.2.0".into(),
            pub_date: "2026-12-01T00:00:00Z".into(),
            notes_zh: "- 新版上线".into(),
            notes_en: "- New release".into(),
            platforms,
        };

        let cfg = UpdateClientConfig {
            base_url: DEFAULT_UPDATE_BASE_URL.into(),
            access_key: "TLM-TEST".into(),
            public_key_b64: pub_b64,
            platform_key: "macos-aarch64".into(),
            current_version: SemVer::parse("0.1.0").unwrap(),
        };

        // Newer version detected & signature verified.
        let available = match evaluate_manifest(&manifest, &cfg).unwrap() {
            UpdateCheckOutcome::Available(u) => u,
            other => panic!("expected Available, got {other:?}"),
        };
        assert_eq!(available.notes_for(Lang::Zh), "- 新版上线");
        assert_eq!(available.notes_for(Lang::En), "- New release");

        // Same version reports UpToDate.
        let same_cfg = UpdateClientConfig {
            current_version: SemVer::parse("0.2.0").unwrap(),
            ..cfg.clone()
        };
        assert!(matches!(
            evaluate_manifest(&manifest, &same_cfg).unwrap(),
            UpdateCheckOutcome::UpToDate { .. }
        ));

        // Valid stream verifies SHA-256 + Ed25519 and extracts executable Telluma.app.
        let stage_ok = tmp.join("staging-ok");
        fs::create_dir_all(&stage_ok).unwrap();
        let mut progress_hits = 0usize;
        let staged = verify_and_stage_archive_reader(
            &cfg,
            &available,
            &stage_ok,
            &stage_ok.join("Telluma-0.2.0-arm64.zip"),
            io::Cursor::new(zip_bytes.clone()),
            size,
            &mut |_, _| progress_hits += 1,
        )
        .unwrap();
        assert!(progress_hits >= 1);
        assert!(staged.staged_app_path.join("Contents/MacOS/Telluma").is_file());
        assert!(staged.staged_app_path.join("Contents/Info.plist").is_file());

        // Tampered archive bytes are rejected immediately with ChecksumMismatch.
        let mut tampered = zip_bytes;
        tampered[0] ^= 0xFF;
        let stage_bad = tmp.join("staging-bad");
        fs::create_dir_all(&stage_bad).unwrap();
        let err = verify_and_stage_archive_reader(
            &cfg,
            &available,
            &stage_bad,
            &stage_bad.join("Telluma-0.2.0-arm64.zip"),
            io::Cursor::new(tampered),
            size,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, UpdateError::ChecksumMismatch);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    #[ignore = "requires loopback TCP socket permission (run with `cargo test --lib -- --ignored`)"]
    fn end_to_end_local_http_check_download_verify_and_extract() {
        let tmp = std::env::temp_dir().join(format!("telluma-updater-e2e-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let zip_src = tmp.join("Telluma-0.2.0-arm64.zip");
        build_fake_app_zip(&zip_src, b"#!/bin/sh\necho telluma-0.2.0\n");

        let (size, sha256) = hash_file_sha256(&zip_src).unwrap();
        let zip_bytes = fs::read(&zip_src).unwrap();
        let (priv_b64, pub_b64) = generate_signing_keypair().unwrap();
        let sig = sign_artifact(
            &priv_b64,
            "0.2.0",
            "macos-aarch64",
            "Telluma-0.2.0-arm64.zip",
            size,
            &sha256,
        )
        .unwrap();

        let mut platforms = BTreeMap::new();
        platforms.insert(
            "macos-aarch64".to_string(),
            PlatformReleaseArtifact {
                archive: "Telluma-0.2.0-arm64.zip".into(),
                installer: Some("Telluma-0.2.0-arm64.dmg".into()),
                installer_size: Some(size),
                size,
                sha256,
                signature: sig,
            },
        );
        let manifest_json = serde_json::to_string(&UpdateManifest {
            schema: UPDATE_MANIFEST_SCHEMA,
            version: "0.2.0".into(),
            pub_date: "2026-12-01T00:00:00Z".into(),
            notes_zh: "- 新版上线".into(),
            notes_en: "- New release".into(),
            platforms,
        })
        .unwrap();

        // Tiny local HTTP mock server verifying Bearer token auth (handles 3 requests).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let expected_key = "TLM-TEST-SECRET";
        let manifest_clone = manifest_json.clone();
        let zip_clone = zip_bytes.clone();
        let server = thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                let mut auth_header = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("authorization")
                    {
                        auth_header = v.trim().to_string();
                    }
                }
                if auth_header != format!("Bearer {expected_key}") {
                    let body = r#"{"error":"invalid_beta_key"}"#;
                    let resp = format!(
                        "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    continue;
                }
                if req_line.starts_with("GET /latest.json ") {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        manifest_clone.len(),
                        manifest_clone
                    );
                    let _ = stream.write_all(resp.as_bytes());
                } else if req_line.starts_with("GET /download/Telluma-0.2.0-arm64.zip ") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        zip_clone.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&zip_clone);
                }
            }
        });

        let base_url = format!("http://{addr}");

        // 1. Wrong access key is rejected with Unauthorized.
        let bad_cfg = UpdateClientConfig {
            base_url: base_url.clone(),
            access_key: "WRONG-KEY".into(),
            public_key_b64: pub_b64.clone(),
            platform_key: "macos-aarch64".into(),
            current_version: SemVer::parse("0.1.0").unwrap(),
        };
        assert_eq!(
            check_for_update(&bad_cfg),
            Err(UpdateError::Unauthorized { had_key: true })
        );

        // 2. Valid access key discovers v0.2.0.
        let ok_cfg = UpdateClientConfig {
            base_url,
            access_key: expected_key.into(),
            public_key_b64: pub_b64,
            platform_key: "macos-aarch64".into(),
            current_version: SemVer::parse("0.1.0").unwrap(),
        };
        let available = match check_for_update(&ok_cfg).unwrap() {
            UpdateCheckOutcome::Available(u) => u,
            other => panic!("expected Available, got {other:?}"),
        };
        assert_eq!(available.version.to_string(), "0.2.0");

        // 3. Download, verify SHA-256 + Ed25519, and extract Telluma.app cleanly.
        let staging_parent = tmp.join("staging-base");
        let mut progress_hits = 0usize;
        let staged = download_and_stage_update(&ok_cfg, &available, &staging_parent, |_, _| {
            progress_hits += 1;
        })
        .unwrap();
        assert!(progress_hits >= 1);
        assert!(staged.staged_app_path.join("Contents/MacOS/Telluma").is_file());
        assert!(staged.staged_app_path.join("Contents/Info.plist").is_file());

        server.join().unwrap();
        let _ = fs::remove_dir_all(&tmp);
    }
}
