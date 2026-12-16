//! Polls the frontmost app so `review` / `error` / `attention` clear once the
//! user has come to look (see `state::focus_tick`). No permissions needed.

use tauri::AppHandle;

#[cfg(target_os = "macos")]
fn frontmost() -> Option<String> {
    use objc2_app_kit::NSWorkspace;
    let ws = NSWorkspace::sharedWorkspace();
    let app = ws.frontmostApplication()?;
    app.bundleIdentifier().map(|s| s.to_string())
}

// Windows/Linux: no focus signal yet; the states fall back to their timeouts.
#[cfg(not(target_os = "macos"))]
fn frontmost() -> Option<String> {
    None
}

pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let front = std::panic::catch_unwind(frontmost).ok().flatten();
        crate::state::focus_tick(&app, front.as_deref());
    });
}
