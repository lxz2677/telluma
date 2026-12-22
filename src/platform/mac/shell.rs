//! macOS AppKit / Cocoa desktop shell integration.
//!
//! Strictly contains macOS-specific OS integrations (locale, system accent observer,
//! `NSWindow` 16:9 sizing, `NSWindowSharingNone` capture stealth, Dock icon, `NSCursor`,
//! and `open -a Telluma`). All platform-independent geometry lives in `platform::common`.

use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use core_graphics::display::{CGDirectDisplayID, CGDisplay};
use gpui::{Hsla, Rgba, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, Message, msg_send};
use objc2_app_kit::{
    NSApplication, NSColor, NSColorSpace, NSCursor, NSEvent, NSFloatingWindowLevel, NSImage,
    NSNormalWindowLevel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowSharingType, NSWindowStyleMask, NSWindowTabbingMode,
};
use objc2_core_foundation::{CGFloat, CGPoint as OCGPoint, CGRect as OCGRect, CGSize as OCGSize};
use objc2_foundation::{
    NSData, NSLocale, NSNotification, NSNotificationCenter, NSObjectProtocol, NSOperationQueue,
    NSString,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::platform::common::{compute_max_aspect_rect, compute_presenter_reframe_rect};
use crate::platform::render_app_icon_png;

/// Tracks balanced `NSCursor::hide()` / `NSCursor::unhide()` state for "播放时始终隐藏鼠标".
static CURSOR_ALWAYS_HIDDEN: AtomicBool = AtomicBool::new(false);

fn ns_view_and_window_from_gpui(window: &Window) -> Option<(Retained<NSView>, Retained<NSWindow>)> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let ns_view_ref: &NSView = unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) };
    let ns_window = ns_view_ref.window()?;
    let ns_view = ns_view_ref.retain();
    Some((ns_view, ns_window))
}

fn ns_window_from_gpui(window: &Window) -> Option<Retained<NSWindow>> {
    ns_view_and_window_from_gpui(window).map(|(_, w)| w)
}

fn display_id_for_nsscreen(screen: &NSScreen) -> Option<CGDirectDisplayID> {
    unsafe {
        let desc: *mut AnyObject = msg_send![screen, deviceDescription];
        if desc.is_null() {
            return None;
        }
        let key = NSString::from_str("NSScreenNumber");
        let num: *mut AnyObject = msg_send![desc, objectForKey: &*key];
        if num.is_null() {
            return None;
        }
        let id: usize = msg_send![num, unsignedIntegerValue];
        Some(id as CGDirectDisplayID)
    }
}

/// Defer `setFrame` to the next AppKit main-runloop turn (matching `gpui_macos`'s own `resize`)
/// so GPUI's current action borrow unwinds before `windowDidResize:` fires and resizes the Metal
/// drawable cleanly with zero black unrendered margin.
fn defer_set_window_frame(ns_window: Retained<NSWindow>, target_frame: OCGRect) {
    struct MainThreadWindow(Retained<NSWindow>);
    unsafe impl Send for MainThreadWindow {}
    unsafe impl Sync for MainThreadWindow {}

    let win = MainThreadWindow(ns_window);
    let block = RcBlock::new(move || {
        win.0.setFrame_display_animate(target_frame, true, false);
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
}

/// Read macOS's preferred UI language (`NSLocale.preferredLanguages`).
pub fn system_language() -> crate::i18n::Lang {
    let langs = NSLocale::preferredLanguages();
    if let Some(first) = langs.firstObject() {
        return crate::i18n::Lang::parse_locale_tag(&first.to_string());
    }
    crate::i18n::Lang::En
}

/// Read macOS's live system accent color (`NSColor.controlAccentColor`) converted into sRGB.
pub fn system_accent_color() -> Option<Hsla> {
    let accent = NSColor::controlAccentColor();
    let srgb_space = NSColorSpace::sRGBColorSpace();
    let srgb = accent.colorUsingColorSpace(&srgb_space)?;
    let mut r: CGFloat = 0.0;
    let mut g: CGFloat = 0.0;
    let mut b: CGFloat = 0.0;
    let mut a: CGFloat = 1.0;
    unsafe {
        srgb.getRed_green_blue_alpha(&mut r, &mut g, &mut b, &mut a);
    }
    if !(r.is_finite() && g.is_finite() && b.is_finite() && a.is_finite()) {
        return None;
    }
    let rgba = Rgba {
        r: (r as f32).clamp(0.0, 1.0),
        g: (g as f32).clamp(0.0, 1.0),
        b: (b as f32).clamp(0.0, 1.0),
        a: (a as f32).clamp(0.0, 1.0),
    };
    Some(rgba.into())
}

/// Subscribe to `NSSystemColorsDidChangeNotification` for live macOS accent-color updates.
pub fn install_system_accent_observer(on_change: impl Fn() + Send + Sync + 'static) {
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSSystemColorsDidChangeNotification");
    let queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
        on_change();
    });
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            Some(&queue),
            &block,
        )
    };
    // Kept alive for the full lifetime of the Telluma process.
    std::mem::forget(token);
}

fn resize_window_to_max_aspect(window: &Window, ratio_w: u32, ratio_h: u32) -> Option<(u32, u32)> {
    let mtm = MainThreadMarker::new()?;
    let ns_window = ns_window_from_gpui(window)?;

    // Never fight macOS native fullscreen.
    if ns_window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return None;
    }

    let screen = ns_window.screen().or_else(|| NSScreen::mainScreen(mtm))?;
    let visible = screen.visibleFrame();

    // Measure any non-content window chrome delta so the *content* rect is strictly `ratio_w:ratio_h`.
    let rw = ratio_w.max(1) as f64;
    let rh = ratio_h.max(1) as f64;
    let probe = OCGRect::new(OCGPoint::new(0.0, 0.0), OCGSize::new(rw * 10.0, rh * 10.0));
    let probe_frame = ns_window.frameRectForContentRect(probe);
    let chrome_w = (probe_frame.size.width - probe.size.width).max(0.0);
    let chrome_h = (probe_frame.size.height - probe.size.height).max(0.0);
    let chrome_left = (-probe_frame.origin.x).max(0.0);
    let chrome_bottom = (-probe_frame.origin.y).max(0.0);

    let avail_w = (visible.size.width - chrome_w).max(rw);
    let avail_h = (visible.size.height - chrome_h).max(rh);
    let (cx, cy, cw, ch) = compute_max_aspect_rect(
        visible.origin.x + chrome_left,
        visible.origin.y + chrome_bottom,
        avail_w,
        avail_h,
        ratio_w,
        ratio_h,
    );
    let content_rect = OCGRect::new(OCGPoint::new(cx, cy), OCGSize::new(cw, ch));
    let target_frame = ns_window.frameRectForContentRect(content_rect);
    defer_set_window_frame(ns_window, target_frame);
    Some((cw as u32, ch as u32))
}

/// Resize & center `window` on its current `NSScreen.visibleFrame` so its content area is the
/// largest exact `16:9` frame (`⌥⌘R`, `docs/macos-and-gpui.md`).
pub fn resize_window_to_max_16_9(window: &Window) -> Option<(u32, u32)> {
    resize_window_to_max_aspect(window, 16, 9)
}

/// Resize & center `window` on its current `NSScreen.visibleFrame` so its content area is the
/// largest exact `9:16` portrait frame for vertical short-video recording.
pub fn resize_window_to_max_9_16(window: &Window) -> Option<(u32, u32)> {
    resize_window_to_max_aspect(window, 9, 16)
}

/// Apply native macOS screen-capture stealth (`NSWindowSharingNone`), tabbing opt-out,
/// fullscreen Space coexistence, and floating window level to the independent Presenter window.
///
/// Designed to be called while the window is still hidden (`WindowOptions { show: false, .. }`)
/// so `NSWindowSharingNone`, `NSWindowTabbingMode::Disallowed`, and `FullScreenAuxiliary` are all
/// active before the first `orderFront:` — preventing macOS from tabbing/promoting the Presenter
/// window into a separate fullscreen Space and eliminating any 1-frame screen-capture flash.
pub fn configure_presenter_window(window: &Window, stealth: bool, floating: bool) {
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return;
    };
    ns_window.setSharingType(if stealth {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
    ns_window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    ns_window.setHidesOnDeactivate(false);
    ns_window.setLevel(if floating {
        NSFloatingWindowLevel
    } else {
        NSNormalWindowLevel
    });
    ns_window.setCollectionBehavior(if floating {
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
    } else {
        NSWindowCollectionBehavior::FullScreenAuxiliary
    });
}

/// RAII guard for a macOS `NSApplicationDidChangeScreenParametersNotification` observer.
/// Automatically unregisters the observer on drop (no leaked notification tokens).
pub struct ScreenParametersObserver {
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for ScreenParametersObserver {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        let observer: &AnyObject = unsafe { &*(Retained::as_ptr(&self.token).cast::<AnyObject>()) };
        unsafe {
            center.removeObserver(observer);
        }
    }
}

/// Subscribe to `NSApplicationDidChangeScreenParametersNotification` (fired on display plug/unplug
/// and Mirror ⇄ Extended toggles in macOS System Settings). Unsubscribes automatically on drop.
pub fn observe_screen_parameters(
    on_change: impl Fn() + Send + Sync + 'static,
) -> ScreenParametersObserver {
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationDidChangeScreenParametersNotification");
    let queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
        on_change();
    });
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            Some(&queue),
            &block,
        )
    };
    ScreenParametersObserver { token }
}

/// Defer `orderFront(None)` for a non-activating Presenter panel to the next AppKit main-runloop
/// turn (matching `defer_set_window_frame`) so GPUI finishes `open_window` root setup, initial
/// draw, and releases all `App` borrows before AppKit displays the window.
///
/// Skips ordering front if `closed` was set before the deferred block executes.
pub fn order_front_presenter_window_deferred(window: &Window, closed: Arc<AtomicBool>) {
    let Some((ns_view, ns_window)) = ns_view_and_window_from_gpui(window) else {
        return;
    };
    struct MainThreadPanel(Retained<NSView>, Retained<NSWindow>);
    unsafe impl Send for MainThreadPanel {}
    unsafe impl Sync for MainThreadPanel {}

    let panel = MainThreadPanel(ns_view, ns_window);
    let block = RcBlock::new(move || {
        if closed.load(Ordering::Acquire) {
            return;
        }
        if !panel.1.isVisible() {
            panel.0.setNeedsDisplay(true);
        }
        panel.1.orderFront(None);
    });
    unsafe {
        NSOperationQueue::mainQueue().addOperationWithBlock(&block);
    }
}

/// Returns `true` when `window`'s current macOS display is part of a hardware mirror set
/// (e.g. a mirrored HDMI / AirPlay projector where `NSWindowSharingNone` cannot hide windows
/// from the audience).
pub fn is_window_on_mirrored_display(window: &Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let screen = ns_window_from_gpui(window)
        .and_then(|w| w.screen())
        .or_else(|| NSScreen::mainScreen(mtm));
    let Some(screen) = screen else {
        return false;
    };
    let Some(display_id) = display_id_for_nsscreen(&screen) else {
        return false;
    };
    CGDisplay::new(display_id).is_in_mirror_set()
}

/// Resize and reposition the Presenter window on its current `NSScreen.visibleFrame` when toggling
/// between Compact (top-center near camera) and Full (centered console) layouts.
pub fn reframe_presenter_window(
    window: &Window,
    target_w: f64,
    target_h: f64,
    anchor_top_center: bool,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return;
    };
    if ns_window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let Some(screen) = ns_window.screen().or_else(|| NSScreen::mainScreen(mtm)) else {
        return;
    };
    let visible = screen.visibleFrame();
    let (offset_x, offset_y_from_top, w, h) = compute_presenter_reframe_rect(
        visible.size.width,
        visible.size.height,
        target_w,
        target_h,
        anchor_top_center,
    );
    // AppKit screen coordinates are bottom-up: `visible.origin.y + visible.size.height` is top edge.
    let x = visible.origin.x + offset_x;
    let y = (visible.origin.y + visible.size.height - offset_y_from_top - h).round();
    let target_frame = OCGRect::new(OCGPoint::new(x, y), OCGSize::new(w, h));
    defer_set_window_frame(ns_window, target_frame);
}

/// Set the macOS Dock & ⌘Tab app-switcher icon to Telluma's brand logo (replaces generic `EXEC`).
pub fn install_app_icon() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(png) = render_app_icon_png(512) else {
        return;
    };
    let data = NSData::with_bytes(&png);
    let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    unsafe {
        app.setApplicationIconImage(Some(&img));
    }
}

/// Hide the macOS mouse cursor until the pointer moves (used on keyboard playback flip).
pub fn hide_cursor_until_mouse_moves() {
    NSCursor::setHiddenUntilMouseMoves(true);
}

/// Balance-guarded hide/unhide of the macOS mouse cursor (used when "播放时始终隐藏鼠标" is on).
pub fn set_cursor_always_hidden(hidden: bool) {
    if hidden {
        if !CURSOR_ALWAYS_HIDDEN.swap(true, Ordering::SeqCst) {
            NSCursor::hide();
        }
    } else if CURSOR_ALWAYS_HIDDEN.swap(false, Ordering::SeqCst) {
        NSCursor::unhide();
    }
}

/// Returns `true` iff the macOS pointer is currently directly over `window` (and not occluded by
/// another window such as a floating PresenterWindow, Settings, menu bar, Dock, or another app).
pub fn is_cursor_over_window(window: &Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return false;
    };
    let mouse_loc = NSEvent::mouseLocation();
    let hit_win_num = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(mouse_loc, 0, mtm);
    hit_win_num == ns_window.windowNumber()
}

/// Launch or focus desktop Telluma on macOS to open (or hot-reload) a `.telluma` board file.
pub fn open_file_in_telluma(path: &Path) {
    let status = std::process::Command::new("open")
        .args(["-a", "Telluma"])
        .arg(path)
        .status();
    if !matches!(status, Ok(s) if s.success()) {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
}

/// Detached macOS `.app` atomic swap & relaunch helper script (all paths passed via `$1..$5`).
const MACOS_UPDATE_SWAP_SCRIPT: &str = r#"
OLD_PID="$1"
STAGED="$2"
TARGET="$3"
STAGING_ROOT="$4"
RELAUNCH="$5"
PARENT="$(dirname "$TARGET")"
BASE="$(basename "$TARGET")"
NEXT="$PARENT/.${BASE}.updating.$$"
BACKUP="$PARENT/.${BASE}.backup.$$"

# Wait up to 15s for the current Telluma process to flush and exit cleanly.
i=0
while kill -0 "$OLD_PID" 2>/dev/null && [ "$i" -lt 75 ]; do
    sleep 0.2
    i=$((i + 1))
done

rm -rf "$NEXT" "$BACKUP"

# Copy onto TARGET's filesystem first so the final swap `mv` is always atomic even across volumes.
if ! ditto "$STAGED" "$NEXT"; then
    rm -rf "$NEXT"
    exit 1
fi

if [ -e "$TARGET" ]; then
    if ! mv "$TARGET" "$BACKUP"; then
        rm -rf "$NEXT"
        exit 1
    fi
fi

if ! mv "$NEXT" "$TARGET"; then
    if [ -e "$BACKUP" ]; then
        mv "$BACKUP" "$TARGET" || true
    fi
    rm -rf "$NEXT"
    exit 1
fi

rm -rf "$BACKUP" "$STAGING_ROOT"
if [ "$RELAUNCH" = "1" ]; then
    open -n "$TARGET" || open "$TARGET"
fi
"#;

/// Spawn a detached macOS helper process that waits for `old_pid` to exit, atomically swaps
/// `target_app` with `staged_app` (rolling back on failure), cleans up `staging_root`, and
/// optionally relaunches `target_app`.
pub fn launch_staged_update_installer_for_pid(
    old_pid: u32,
    staged_app: &Path,
    staging_root: &Path,
    target_app: &Path,
    relaunch: bool,
) -> Result<(), String> {
    if !staged_app.is_dir() {
        return Err(format!("staged app bundle missing: {}", staged_app.display()));
    }
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(MACOS_UPDATE_SWAP_SCRIPT)
        .arg("telluma-updater")
        .arg(old_pid.to_string())
        .arg(staged_app)
        .arg(target_app)
        .arg(staging_root)
        .arg(if relaunch { "1" } else { "0" })
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to spawn updater helper: {e}"))
}

/// Spawn the detached macOS `.app` atomic swap helper for the current process PID.
/// Pass `relaunch = true` for "Restart & Update" or `false` for silent swap on normal quit.
pub fn launch_staged_update_installer(
    staged_app: &Path,
    staging_root: &Path,
    target_app: &Path,
    relaunch: bool,
) -> Result<(), String> {
    launch_staged_update_installer_for_pid(
        std::process::id(),
        staged_app,
        staging_root,
        target_app,
        relaunch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_macos_system_accent_color_in_valid_srgb_range() {
        let accent =
            system_accent_color().expect("macOS NSColor.controlAccentColor should resolve");
        assert!(accent.h.is_finite() && accent.s.is_finite() && accent.l.is_finite());
        assert!(accent.a > 0.9);
    }

    #[test]
    fn queries_core_graphics_mirror_state_without_error() {
        let _mirrored = CGDisplay::main().is_in_mirror_set();
    }

    #[test]
    fn atomic_macos_app_swap_replaces_bundle_and_cleans_staging() {
        let root = std::env::temp_dir().join(format!("telluma-swap-test-{}", uuid::Uuid::new_v4()));
        let apps_dir = root.join("Applications");
        let target_app = apps_dir.join("Telluma.app");
        let staging_root = root.join("staging-123");
        let staged_app = staging_root.join("extracted/Telluma.app");

        std::fs::create_dir_all(target_app.join("Contents/MacOS")).unwrap();
        std::fs::write(target_app.join("Contents/MacOS/Telluma"), b"old-v0.1.0").unwrap();

        std::fs::create_dir_all(staged_app.join("Contents/MacOS")).unwrap();
        std::fs::write(staged_app.join("Contents/MacOS/Telluma"), b"new-v0.2.0").unwrap();

        // Spawn a short-lived dummy process so the swap script waits for it to exit first.
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("0.2")
            .spawn()
            .unwrap();
        let child_pid = child.id();

        launch_staged_update_installer_for_pid(
            child_pid,
            &staged_app,
            &staging_root,
            &target_app,
            false,
        )
        .unwrap();
        let _ = child.wait();

        // Poll briefly for the detached swap helper to finish replacing and cleaning up.
        let mut replaced = false;
        for _ in 0..40 {
            if let Ok(bytes) = std::fs::read(target_app.join("Contents/MacOS/Telluma"))
                && bytes == b"new-v0.2.0"
                && !staging_root.exists()
            {
                replaced = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(replaced, "expected Telluma.app to be atomically replaced and staging cleaned");
        let _ = std::fs::remove_dir_all(&root);
    }
}
