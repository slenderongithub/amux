//! The few things the app asks of macOS directly: the Dock badge for pending approvals and a
//! notification when a long run ends while the window is in the background.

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
