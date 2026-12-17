//! Export bilingual unsigned interactive User Guide HTML demos (`guide-zh.html`, `guide-en.html`).
//!
//! Usage: `cargo run --example export_guides -- /path/to/output_dir`

use std::path::PathBuf;

use telluma::engine::export_html::{HtmlExportOptions, write_board_html};
use telluma::engine::storage::AssetStore;
use telluma::i18n::Lang;
use telluma::model::sample::{guide_board_for, guide_embedded_assets};

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("dist/demos"));

    let targets = [
        (Lang::Zh, "guide-zh.html", "Telluma 使用指南"),
        (Lang::En, "guide-en.html", "Telluma User Guide"),
    ];

    for (lang, filename, title) in targets {
        let board = guide_board_for(lang);
        let assets = AssetStore::from_embedded(guide_embedded_assets(lang));
        let options = HtmlExportOptions {
            title: title.to_string(),
            include_signature: false,
            signature: None,
            lang,
            theme_mode: None,
            include_notes: true,
            ..HtmlExportOptions::default()
        };
        let out_path = out_dir.join(filename);
        write_board_html(&out_path, &board, &assets, &options)
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
        println!("Exported {}", out_path.display());
    }
}
