//! Telluma release signing & manifest generator CLI.
//!
//! Subcommands:
//!   1. Generate a fresh Ed25519 keypair:
//!        cargo run --example release_sign -- keygen
//!
//!   2. Sign a packaged update archive and emit `latest.json`:
//!        TELLUMA_SIGNING_PRIVATE_KEY="<base64>" \
//!        cargo run --release --example release_sign -- build-manifest \
//!          --version 0.1.0 \
//!          --platform macos-aarch64 \
//!          --archive dist/Telluma-0.1.0-arm64.zip \
//!          --installer dist/Telluma-0.1.0-arm64.dmg \
//!          --changelog CHANGELOG.md \
//!          --output dist/latest.json

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use telluma::engine::{
    PlatformReleaseArtifact, SemVer, UPDATE_MANIFEST_SCHEMA, UpdateManifest,
    extract_changelog_notes, generate_signing_keypair, hash_file_sha256, is_safe_release_filename,
    public_key_from_private_b64, sign_artifact, verify_artifact_signature,
};

fn usage() -> ! {
    eprintln!(
        "Usage:\n  \
         release_sign keygen\n  \
         release_sign build-manifest --version <VER> --platform <KEY> --archive <ZIP> [--installer <DMG>] [--changelog <MD>] --output <JSON>"
    );
    process::exit(2);
}

fn utc_iso8601_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm, zero external deps).
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn run_keygen() {
    let (priv_b64, pub_b64) = generate_signing_keypair().unwrap_or_else(|e| {
        eprintln!("error: failed to generate keypair: {e}");
        process::exit(1);
    });
    println!("Telluma Ed25519 Update Signing Keypair generated:\n");
    println!("  PUBLIC KEY  (paste into src/engine/updater.rs DEFAULT_UPDATE_PUBLIC_KEY_B64):");
    println!("    {pub_b64}\n");
    println!("  PRIVATE KEY (store ONLY in GitHub Secret TELLUMA_SIGNING_PRIVATE_KEY — NEVER commit!):");
    println!("    {priv_b64}");
}

fn run_build_manifest(args: &[String]) {
    let mut version: Option<String> = None;
    let mut platform: Option<String> = None;
    let mut archive_path: Option<PathBuf> = None;
    let mut installer_path: Option<PathBuf> = None;
    let mut changelog_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let mut next = || -> String {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| usage())
        };
        match flag {
            "--version" => version = Some(next()),
            "--platform" => platform = Some(next()),
            "--archive" => archive_path = Some(PathBuf::from(next())),
            "--installer" => installer_path = Some(PathBuf::from(next())),
            "--changelog" => changelog_path = Some(PathBuf::from(next())),
            "--output" => output_path = Some(PathBuf::from(next())),
            _ => usage(),
        }
        i += 1;
    }

    let version = version.unwrap_or_else(|| usage());
    let platform = platform.unwrap_or_else(|| usage());
    let archive_path = archive_path.unwrap_or_else(|| usage());
    let output_path = output_path.unwrap_or_else(|| usage());

    if let Err(e) = SemVer::parse(&version) {
        eprintln!("error: invalid --version '{version}': {e}");
        process::exit(1);
    }

    let private_key_b64 = std::env::var("TELLUMA_SIGNING_PRIVATE_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            eprintln!("error: TELLUMA_SIGNING_PRIVATE_KEY environment variable is required");
            process::exit(1);
        });

    let archive_name = file_name_checked(&archive_path);
    let (size, sha256) = hash_file_sha256(&archive_path).unwrap_or_else(|e| {
        eprintln!("error: failed to hash {}: {e}", archive_path.display());
        process::exit(1);
    });

    let (installer, installer_size) = match installer_path {
        Some(p) if p.is_file() => {
            let name = file_name_checked(&p);
            let len = fs::metadata(&p).map(|m| m.len()).ok();
            (Some(name), len)
        }
        _ => (None, None),
    };

    let signature = sign_artifact(
        &private_key_b64,
        &version,
        &platform,
        &archive_name,
        size,
        &sha256,
    )
    .unwrap_or_else(|e| {
        eprintln!("error: failed to sign artifact: {e}");
        process::exit(1);
    });

    // Self-verify right away before emitting latest.json.
    let pub_b64 = public_key_from_private_b64(&private_key_b64).unwrap_or_else(|e| {
        eprintln!("error: invalid private key: {e}");
        process::exit(1);
    });
    if let Err(e) = verify_artifact_signature(
        &pub_b64,
        &version,
        &platform,
        &archive_name,
        size,
        &sha256,
        &signature,
    ) {
        eprintln!("error: self-verification failed: {e}");
        process::exit(1);
    }

    let (notes_zh, notes_en) = changelog_path
        .as_deref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|md| extract_changelog_notes(&md, &version))
        .unwrap_or_default();

    let mut platforms = BTreeMap::new();
    platforms.insert(
        platform.clone(),
        PlatformReleaseArtifact {
            archive: archive_name,
            installer,
            installer_size,
            size,
            sha256,
            signature,
        },
    );

    let manifest = UpdateManifest {
        schema: UPDATE_MANIFEST_SCHEMA,
        version: version.clone(),
        pub_date: utc_iso8601_now(),
        notes_zh,
        notes_en,
        platforms,
    };

    let json = serde_json::to_string_pretty(&manifest).unwrap_or_else(|e| {
        eprintln!("error: failed to serialize manifest: {e}");
        process::exit(1);
    });
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&output_path, format!("{json}\n")).unwrap_or_else(|e| {
        eprintln!("error: failed to write {}: {e}", output_path.display());
        process::exit(1);
    });
    println!(
        "Generated signed manifest {} (v{}, platform={}, pubkey={})",
        output_path.display(),
        version,
        platform,
        pub_b64
    );
}

fn file_name_checked(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    if !is_safe_release_filename(&name) {
        eprintln!("error: unsafe release filename '{}'", path.display());
        process::exit(1);
    }
    name
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
    };
    match cmd {
        "keygen" => run_keygen(),
        "build-manifest" => run_build_manifest(&args[1..]),
        _ => usage(),
    }
}
