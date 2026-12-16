//! Install / onboarding backend: stable hook install, connection health, permissions.

use crate::{chat_ax, shared, state, ui};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt as _;

/// Per-user folder that survives app moves/updates. Hooks point in here.
const DATA_DIR_NAME: &str = "Ember";

#[cfg(windows)]
const HOOK_EXE: &str = "ember-hook.exe";
#[cfg(not(windows))]
const HOOK_EXE: &str = "ember-hook";

fn data_bin_dir() -> Result<PathBuf, String> {
    let home = shared::home().ok_or("cannot find home directory")?;
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
    } else {
        home.join(".local/share")
    };
    Ok(base.join(DATA_DIR_NAME).join("bin"))
}

/// Copy the hook binary that ships next to the app into the stable folder.
fn install_hook_binary() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let src = exe.parent().ok_or("no exe dir")?.join(HOOK_EXE);
    if !src.exists() {
        return Err(format!("{} not found next to the app", src.display()));
    }
    let dir = data_bin_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let dest = dir.join(HOOK_EXE);
    let tmp = dir.join(format!("{HOOK_EXE}.new"));
    std::fs::copy(&src, &tmp).map_err(|e| format!("copy hook: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| format!("install hook: {e}"))?;
    Ok(dest)
}

pub fn connect_code_inner() -> Result<String, String> {
    let dest = install_hook_binary()?;
    shared::hook_install(&shared::quote_path(&dest))
}

#[derive(Serialize)]
pub struct Status {
    pub platform: &'static str,
    pub server_ok: bool,
    pub code: CodeStatus,
    pub chat: ChatStatus,
    pub autostart: bool,
    pub hide_details: bool,
    pub status_text: state::StatusText,
    pub color: state::PetColor,
    pub onboarded: bool,
}

#[derive(Serialize)]
pub struct CodeStatus {
    #[serde(flatten)]
    pub hook: shared::HookStatus,
    pub connected: bool,
    pub last_event_secs_ago: Option<u64>,
    pub settings_path: String,
    /// Events the connection will register (for the consent preview).
    pub events: Vec<&'static str>,
}

#[derive(Serialize)]
pub struct ChatStatus {
    pub supported: bool,
    pub claude_installed: bool,
    pub accessibility: Option<bool>,
    pub last_event_secs_ago: Option<u64>,
}

fn ago(t: Option<u64>) -> Option<u64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    t.map(|t| now.saturating_sub(t))
}

fn claude_desktop_installed() -> bool {
    if cfg!(target_os = "macos") {
        std::path::Path::new("/Applications/Claude.app").exists()
            || shared::home().is_some_and(|h| h.join("Applications/Claude.app").exists())
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .is_some_and(|p| p.join("AnthropicClaude").exists() || p.join("Claude").exists())
    } else {
        false
    }
}

#[tauri::command]
pub fn setup_status(app: AppHandle) -> Status {
    let hook = shared::hook_status();
    let (last_code, last_chat) = state::last_seen(&app);
    let s = state::settings(&app);
    let connected = hook.events == hook.expected_events && hook.binary_ok;
    Status {
        platform: std::env::consts::OS,
        server_ok: true, // this process is the server; a bind failure is logged at startup
        code: CodeStatus {
            connected,
            last_event_secs_ago: ago(last_code),
            settings_path: shared::claude_settings_path()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            events: shared::HOOK_EVENTS.iter().map(|e| e.0).collect(),
            hook,
        },
        chat: ChatStatus {
            supported: cfg!(target_os = "macos"),
            claude_installed: claude_desktop_installed(),
            accessibility: chat_ax::is_trusted(),
            last_event_secs_ago: ago(last_chat),
        },
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        hide_details: s.hide_details,
        status_text: s.status_text,
        color: s.color,
        onboarded: s.onboarded,
    }
}

#[tauri::command]
pub fn connect_code(app: AppHandle) -> Result<String, String> {
    let msg = connect_code_inner()?;
    state::update_settings(&app, |s| s.code_connected = true);
    Ok(msg)
}

#[tauri::command]
pub fn disconnect_code(app: AppHandle) -> Result<String, String> {
    let msg = shared::hook_uninstall()?;
    state::update_settings(&app, |s| s.code_connected = false);
    Ok(msg)
}

#[tauri::command]
pub fn request_accessibility() {
    chat_ax::request_prompt();
}

#[tauri::command]
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, on: bool) -> bool {
    let al = app.autolaunch();
    let _ = if on { al.enable() } else { al.disable() };
    let now = al.is_enabled().unwrap_or(false);
    ui::sync_autostart_item(&app, now);
    now
}

#[tauri::command]
pub fn set_hide_details(app: AppHandle, on: bool) {
    state::update_settings(&app, |s| s.hide_details = on);
    ui::sync_hide_item(&app, on);
}

#[tauri::command]
pub fn set_status_text(app: AppHandle, mode: state::StatusText) {
    ui::set_status_text(&app, mode);
}

#[tauri::command]
pub fn set_color(app: AppHandle, color: state::PetColor) {
    ui::set_color(&app, color);
}

#[tauri::command]
pub fn preview_state(app: AppHandle, state: String) {
    state::apply(&app, "preview", &state, None);
}

#[tauri::command]
pub fn finish_setup(app: AppHandle) {
    state::update_settings(&app, |s| s.onboarded = true);
    if let Some(w) = app.get_webview_window("setup") {
        let _ = w.close();
    }
}

#[tauri::command]
pub fn open_setup_window(app: AppHandle) {
    ui::open_setup_win(&app);
}

/// Called at launch: if the user connected Claude Code before but the hook entry
/// or binary has gone missing (app moved, settings rewritten), restore it quietly.
pub fn self_repair(app: &AppHandle) {
    let s = state::settings(app);
    if !s.code_connected {
        return;
    }
    let st = shared::hook_status();
    if st.error.is_some() {
        return; // settings.json unreadable: never touch it
    }
    let healthy = st.events == st.expected_events && st.binary_ok;
    // Always refresh the stable binary copy so app updates take effect;
    // only rewrite settings.json when the registration is actually broken.
    match install_hook_binary() {
        Ok(dest) if !healthy => match shared::hook_install(&shared::quote_path(&dest)) {
            Ok(_) => eprintln!("[ember] repaired Claude Code hook registration"),
            Err(e) => eprintln!("[ember] hook repair failed: {e}"),
        },
        Ok(_) => {}
        Err(e) => eprintln!("[ember] could not refresh hook binary: {e}"),
    }
}
