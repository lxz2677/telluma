//! Export Telluma's 1024×1024 macOS app icon PNG for `iconutil` `.icns` generation.
//!
//! Usage: `cargo run --release --example export_icon -- /path/to/icon-1024.png`

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "AppIcon-1024.png".to_string());

    let png = telluma::platform::render_app_icon_png(1024)
        .expect("failed to render Telluma 1024x1024 app icon (supported on macOS)");
    if let Some(parent) = std::path::Path::new(&out_path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).expect("failed to create output directory");
    }
    std::fs::write(&out_path, png).expect("failed to write icon PNG");
}
