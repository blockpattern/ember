//! Helpers shared by the two tiny helper binaries (hook + MCP bridge).
//! Included with `#[path]`, so it deliberately avoids heavy dependencies.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const ADDR: &str = "127.0.0.1:47821";

/// Fire-and-forget POST to the pet's local server. Never panics, never blocks
/// longer than ~50ms (connect) + ~50ms (write).
pub fn post_state(source: &str, state: &str, detail: Option<&str>) {
    post_state_app(source, state, detail, None)
}

/// Same, plus the bundle id of the app Claude is running in (so the pet knows
/// which window to watch for "the user came to look").
pub fn post_state_app(source: &str, state: &str, detail: Option<&str>, app: Option<&str>) {
    post_event(source, state, detail, app, &Value::Null)
}

/// Full form used by the hook. `extra` may carry `session`, `event`, `tool`,
/// `tool_use_id`; they let the pet count sessions and sub-agents.
pub fn post_event(
    source: &str,
    state: &str,
    detail: Option<&str>,
    app: Option<&str>,
    extra: &Value,
) {
    let mut body = json!({ "source": source, "state": state, "detail": detail, "app": app });
    if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            b.insert(k.clone(), v.clone());
        }
    }
    let body = body.to_string();
    let Ok(addr) = ADDR.parse::<SocketAddr>() else {
        return;
    };
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(50)) else {
        return;
    };
    let _ = s.set_write_timeout(Some(Duration::from_millis(50)));
    let _ = s.set_nodelay(true);
    let req = format!(
        "POST /state HTTP/1.1\r\nHost: {ADDR}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = s.write_all(req.as_bytes());
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Missing or empty file -> `{}`. Invalid JSON is an error so we never clobber it.
pub fn read_json(path: &Path) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "{} is not valid JSON ({e}); fix it and re-run",
            path.display()
        )
    })
}

/// Pretty-writes the file, keeping a `.bak` copy of the previous contents.
pub fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    }
    if path.exists() {
        let mut bak = path.as_os_str().to_owned();
        bak.push(".bak");
        let _ = std::fs::copy(path, PathBuf::from(bak));
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("write {}: {e}", path.display()))
}

/// Absolute path of the running binary, forward-slashed and quoted for a shell.
pub fn quoted_exe() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let s = exe.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string(); // Windows verbatim prefix
    Ok(format!("\"{s}\""))
}

pub fn clip(s: &str, max: usize) -> String {
    let one_line = s.lines().next().unwrap_or("").trim();
    if one_line.chars().count() <= max {
        one_line.to_string()
    } else {
        let mut t: String = one_line.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

// ------------------------------------------------ Claude Code hook (un)install

pub const HOOK_MARKER: &str = "ember-hook";
/// Pre-rename name: still recognised so old registrations are replaced / removed.
pub const LEGACY_HOOK_MARKER: &str = "claude-pet-hook";
/// (event, needs "*" matcher)
pub const HOOK_EVENTS: [(&str, bool); 9] = [
    ("UserPromptSubmit", false),
    ("PreToolUse", true),
    ("PostToolUse", true),
    ("PostToolUseFailure", true),
    ("PermissionRequest", true),
    ("Notification", false),
    ("Stop", false),
    ("StopFailure", false),
    ("SessionEnd", false),
];

pub fn claude_settings_path() -> Result<PathBuf, String> {
    Ok(home()
        .ok_or("cannot find home directory")?
        .join(".claude")
        .join("settings.json"))
}

/// Quote an executable path for a shell command (forward slashes, no \\?\ prefix).
pub fn quote_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s).to_string();
    format!("\"{s}\"")
}

fn is_ours(group: &Value) -> bool {
    group
        .get("hooks")
        .and_then(Value::as_array)
        .map(|hs| {
            hs.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.contains(HOOK_MARKER) || c.contains(LEGACY_HOOK_MARKER))
            })
        })
        .unwrap_or(false)
}

/// Register `command` for every pet hook event, replacing earlier pet entries
/// and leaving everything else in settings.json alone.
pub fn hook_install(command: &str) -> Result<String, String> {
    let path = claude_settings_path()?;
    let mut root = read_json(&path)?;
    let obj = root
        .as_object_mut()
        .ok_or("settings.json is not a JSON object")?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"hooks\" in settings.json is not an object")?;
    for (event, matcher) in HOOK_EVENTS {
        let arr = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{event} is not an array"))?;
        arr.retain(|g| !is_ours(g));
        let mut group = json!({ "hooks": [{ "type": "command", "command": command }] });
        if matcher {
            group["matcher"] = json!("*");
        }
        arr.push(group);
    }
    write_json(&path, &root)?;
    Ok(format!(
        "Registered {command} for {} hook events in {}",
        HOOK_EVENTS.len(),
        path.display()
    ))
}

pub fn hook_uninstall() -> Result<String, String> {
    let path = claude_settings_path()?;
    if !path.exists() {
        return Ok("Nothing to remove.".into());
    }
    let mut root = read_json(&path)?;
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for arr in hooks.values_mut().filter_map(Value::as_array_mut) {
            arr.retain(|g| !is_ours(g));
        }
        hooks.retain(|_, v| v.as_array().map(|a| !a.is_empty()).unwrap_or(true));
    }
    if root
        .get("hooks")
        .and_then(Value::as_object)
        .is_some_and(|h| h.is_empty())
    {
        root.as_object_mut().map(|o| o.remove("hooks"));
    }
    write_json(&path, &root)?;
    Ok(format!("Removed ember hooks from {}", path.display()))
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct HookStatus {
    /// ~/.claude exists (Claude Code has been used on this machine).
    pub claude_code_present: bool,
    /// How many of the pet events are registered.
    pub events: usize,
    pub expected_events: usize,
    /// The registered command, if any.
    pub command: Option<String>,
    /// The registered binary exists on disk.
    pub binary_ok: bool,
    /// settings.json explicitly disables hooks.
    pub hooks_disabled: bool,
    pub error: Option<String>,
}

pub fn hook_status() -> HookStatus {
    let mut st = HookStatus {
        expected_events: HOOK_EVENTS.len(),
        ..Default::default()
    };
    let Ok(path) = claude_settings_path() else {
        return st;
    };
    st.claude_code_present = path.parent().is_some_and(|d| d.is_dir());
    let root = match read_json(&path) {
        Ok(v) => v,
        Err(e) => {
            st.error = Some(e);
            return st;
        }
    };
    st.hooks_disabled = root
        .get("disableAllHooks")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(hooks) = root.get("hooks").and_then(Value::as_object) {
        for (event, _) in HOOK_EVENTS {
            let ours = hooks
                .get(event)
                .and_then(Value::as_array)
                .and_then(|a| a.iter().find(|g| is_ours(g)))
                .and_then(|g| g.pointer("/hooks/0/command"))
                .and_then(Value::as_str);
            if let Some(cmd) = ours.filter(|c| c.contains(HOOK_MARKER)) {
                st.events += 1;
                st.command = Some(cmd.to_string());
            }
        }
    }
    if let Some(cmd) = &st.command {
        st.binary_ok = Path::new(cmd.trim_matches('"')).exists();
    }
    st
}
