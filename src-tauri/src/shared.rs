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
    let body = json!({ "source": source, "state": state, "detail": detail }).to_string();
    let Ok(addr) = ADDR.parse::<SocketAddr>() else { return };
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
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON ({e}); fix it and re-run", path.display()))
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
