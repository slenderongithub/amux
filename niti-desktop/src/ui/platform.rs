//! The few things the app asks of macOS directly: the Dock badge for pending approvals, a
//! notification when a long run ends while the window is in the background, and the window's size
//! as it moves from the welcome screens into a project.

/// Pending approvals on the Dock icon; 0 clears it.
pub fn set_badge(n: usize) {
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::NSApplication;
        use objc2_foundation::NSString;
        let Some(mtm) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(mtm);
        let tile = app.dockTile();
        let label = (n > 0).then(|| NSString::from_str(&n.to_string()));
        tile.setBadgeLabel(label.as_deref());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = n;
}

/// The native window behind a GPUI window, as an address to hand to [`fit`] once GPUI has let go
/// of the window (AppKit calls back into GPUI while it resizes).
pub fn native(window: &gpui::Window) -> Option<usize> {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(h) = h.as_raw()
        {
            return Some(h.ns_view.as_ptr() as usize);
        }
    }
    let _ = window;
    None
}

/// Animates the window to a content size about its centre, kept on its screen, and sets the
/// smallest size it can be dragged to. The welcome and setup screens are small; a project grows it.
pub fn fit(view: usize, size: (f64, f64), min: (f64, f64)) {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc2_app_kit::NSView;
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let view = &*(view as *const NSView);
        let Some(win) = view.window() else { return };
        win.setContentMinSize(NSSize::new(min.0, min.1));
        let frame = win.frame();
        let mut target = win.frameRectForContentRect(NSRect::new(NSPoint::new(0., 0.), NSSize::new(size.0, size.1))).size;
        let mut origin = NSPoint::new(frame.origin.x + (frame.size.width - target.width) / 2., frame.origin.y + (frame.size.height - target.height) / 2.);
        if let Some(screen) = win.screen() {
            let v = screen.visibleFrame();
            target.width = target.width.min(v.size.width);
            target.height = target.height.min(v.size.height);
            origin.x = origin.x.clamp(v.origin.x, v.origin.x + v.size.width - target.width);
            origin.y = origin.y.clamp(v.origin.y, v.origin.y + v.size.height - target.height);
        }
        let animate = std::env::var("NITI_DESKTOP_SMOKE").is_err();
        win.setFrame_display_animate(NSRect::new(origin, target), true, animate);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (view, size, min);
}

/// niti's logo on the Dock: run unbundled, the app would otherwise wear the generic binary's icon.
pub fn set_dock_icon(png: &'static [u8]) {
    #[cfg(target_os = "macos")]
    {
        use objc2::{AllocAnyThread, MainThreadMarker};
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;
        let Some(mtm) = MainThreadMarker::new() else { return };
        let data = NSData::with_bytes(png);
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
            unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = png;
}

/// A system notification. Unbundled, it goes through AppleScript; a bundled app will use
/// UserNotifications.
pub fn notify(title: &str, body: &str) {
    if std::env::var("NITI_DESKTOP_SMOKE").is_ok() || std::env::var("NITI_DESKTOP_TOUR").is_ok() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{}\" with title \"{}\"", esc(body), esc(title));
        let _ = std::process::Command::new("osascript").args(["-e", &script]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    }
}
