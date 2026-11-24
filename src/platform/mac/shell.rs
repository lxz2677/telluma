//! macOS AppKit / Cocoa desktop shell integration.
//!
//! Strictly contains macOS-specific OS integrations (locale, system accent observer,
//! `NSWindow` 16:9 sizing, `NSWindowSharingNone` capture stealth, Dock icon, `NSCursor`,
//! and `open -a Telluma`). All platform-independent geometry lives in `platform::common`.

use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use gpui::{Hsla, Rgba, Window};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSColor, NSColorSpace, NSCursor, NSFloatingWindowLevel, NSImage,
    NSNormalWindowLevel, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_foundation::{CGFloat, CGPoint as OCGPoint, CGRect as OCGRect, CGSize as OCGSize};
use objc2_foundation::{
    NSData, NSLocale, NSNotification, NSNotificationCenter, NSOperationQueue, NSString,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::platform::common::{compute_max_16_9_rect, compute_presenter_reframe_rect};
use crate::platform::render_app_icon_png;

/// Tracks balanced `NSCursor::hide()` / `NSCursor::unhide()` state for "播放时始终隐藏鼠标".
static CURSOR_ALWAYS_HIDDEN: AtomicBool = AtomicBool::new(false);

fn ns_window_from_gpui(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    let ns_view: &NSView = unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) };
    ns_view.window()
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

/// Resize & center `window` on its current `NSScreen.visibleFrame` so its content area is the
/// largest exact `16:9` frame (`⌥⌘R`, `docs/macos-and-gpui.md`).
pub fn resize_window_to_max_16_9(window: &Window) -> Option<(u32, u32)> {
    let mtm = MainThreadMarker::new()?;
    let ns_window = ns_window_from_gpui(window)?;

    // Never fight macOS native fullscreen.
    if ns_window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return None;
    }

    let screen = ns_window.screen().or_else(|| NSScreen::mainScreen(mtm))?;
    let visible = screen.visibleFrame();

    // Measure any non-content window chrome delta so the *content* rect is strictly 16:9.
    let probe = OCGRect::new(OCGPoint::new(0.0, 0.0), OCGSize::new(160.0, 90.0));
    let probe_frame = ns_window.frameRectForContentRect(probe);
    let chrome_w = (probe_frame.size.width - probe.size.width).max(0.0);
    let chrome_h = (probe_frame.size.height - probe.size.height).max(0.0);

    let avail_w = (visible.size.width - chrome_w).max(16.0);
    let avail_h = (visible.size.height - chrome_h).max(9.0);
    let (cx, cy, cw, ch) = compute_max_16_9_rect(
        visible.origin.x + chrome_w * 0.5,
        visible.origin.y + chrome_h * 0.5,
        avail_w,
        avail_h,
    );
    let content_rect = OCGRect::new(OCGPoint::new(cx, cy), OCGSize::new(cw, ch));
    let target_frame = ns_window.frameRectForContentRect(content_rect);
    defer_set_window_frame(ns_window, target_frame);
    Some((cw as u32, ch as u32))
}

/// Apply native macOS screen-capture stealth (`NSWindowSharingNone`) and floating window level
/// to the independent Presenter window.
pub fn configure_presenter_window(window: &Window, stealth: bool, floating: bool) {
    let Some(ns_window) = ns_window_from_gpui(window) else {
        return;
    };
    ns_window.setSharingType(if stealth {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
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
}
