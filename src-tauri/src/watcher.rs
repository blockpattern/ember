//! Best-effort Claude Desktop log watcher -> `source: "chat"` states.
//!
//! Claude Desktop's log format is not a public contract, so the matching below
//! is heuristic and lives in `classify()` where it is easy to tune.

use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use tauri::AppHandle;

const MAX_CHUNK: u64 = 256 * 1024;

fn candidate_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if cfg!(target_os = "macos") {
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join("Library/Logs/Claude"));
        }
    } else if cfg!(target_os = "windows") {
        if let Some(a) = std::env::var_os("APPDATA") {
            v.push(PathBuf::from(a).join("Claude").join("logs"));
        }
        if let Some(a) = std::env::var_os("LOCALAPPDATA") {
            v.push(PathBuf::from(a).join("Claude").join("Logs"));
        }
    } else if let Some(h) = std::env::var_os("HOME") {
        v.push(PathBuf::from(h).join(".config/Claude/logs"));
    }
    v
}

/// Starts the watcher thread. If Claude Desktop is not installed (no log dir)
/// it just re-checks every 30s, so installing it later works without a restart.
pub fn spawn(app: AppHandle) {
    std::thread::spawn(move || loop {
        let dirs: Vec<PathBuf> = candidate_dirs()
            .into_iter()
            .filter(|d| d.is_dir())
            .collect();
        if dirs.is_empty() {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        }
        match run(&app, &dirs) {
            Ok(()) => return,
            Err(e) => {
                eprintln!("[ember] log watcher error: {e}");
                std::thread::sleep(Duration::from_secs(30));
            }
        }
    });
}

fn run(app: &AppHandle, dirs: &[PathBuf]) -> notify::Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })?;
    let mut offsets: HashMap<PathBuf, u64> = HashMap::new();
    for d in dirs {
        watcher.watch(d, RecursiveMode::Recursive)?;
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        offsets.insert(e.path(), m.len()); // start at the end: no replay
                    }
                }
            }
        }
    }
    for res in rx {
        let Ok(ev) = res else { continue };
        let created = matches!(ev.kind, EventKind::Create(_));
        if !(created || matches!(ev.kind, EventKind::Modify(_))) {
            continue;
        }
        for p in ev.paths {
            if let Some((state, detail)) = read_new_lines(&mut offsets, &p, created) {
                crate::state::apply(app, "chat", state, detail);
            }
        }
    }
    Ok(())
}

/// Reads bytes appended since the last offset; returns the classification of
/// the most recent interesting complete line.
fn read_new_lines(
    offsets: &mut HashMap<PathBuf, u64>,
    path: &Path,
    created: bool,
) -> Option<(&'static str, Option<String>)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let len = meta.len();
    let off = match offsets.get(path).copied() {
        Some(o) => o,
        None if created => 0,
        None => {
            offsets.insert(path.to_path_buf(), len);
            return None;
        }
    };
    let mut start = if len < off { 0 } else { off }; // truncated / rotated
    if len - start > MAX_CHUNK {
        start = len - MAX_CHUNK;
    }
    if len == start {
        offsets.insert(path.to_path_buf(), len);
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.take(len - start).read_to_end(&mut buf).ok()?;
    // Only consume complete lines; keep a partial tail for next time.
    let consumed = buf
        .iter()
        .rposition(|&b| b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    offsets.insert(path.to_path_buf(), start + consumed as u64);
    let text = String::from_utf8_lossy(&buf[..consumed]);
    let file = path.file_name()?.to_string_lossy().to_string();
    text.lines().rev().take(40).find_map(|l| classify(&file, l))
}

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

fn any_token(toks: &[String], words: &[&str]) -> bool {
    toks.iter().any(|t| words.contains(&t.as_str()))
}

/// Map one log line to a pet state.
pub fn classify(file: &str, line: &str) -> Option<(&'static str, Option<String>)> {
    let l = line.to_lowercase();

    // MCP tool invocation (mcp.log / mcp-server-<name>.log)
    if l.contains("tools/call") {
        let server = file
            .strip_prefix("mcp-server-")
            .map(|s| s.trim_end_matches(".log").to_string());
        let tool = line
            .find("\"name\"")
            .and_then(|i| line[i + 6..].split('"').nth(1))
            .map(String::from);
        let toks = tokens(&format!(
            "{} {}",
            tool.as_deref().unwrap_or(""),
            server.as_deref().unwrap_or("")
        ));
        let state = if any_token(&toks, &["test", "tests", "pytest", "jest"]) {
            "testing"
        } else if any_token(
            &toks,
            &[
                "search",
                "fetch",
                "browse",
                "browser",
                "web",
                "http",
                "url",
                "navigate",
                "puppeteer",
                "playwright",
                "brave",
                "chrome",
                "safari",
            ],
        ) {
            "browsing"
        } else if any_token(
            &toks,
            &[
                "write", "edit", "exec", "run", "shell", "bash", "command", "code", "create",
                "patch", "git", "commit",
            ],
        ) {
            "coding"
        } else if any_token(
            &toks,
            &[
                "read",
                "list",
                "get",
                "view",
                "find",
                "grep",
                "glob",
                "ls",
                "cat",
                "directory",
                "file",
                "files",
            ],
        ) {
            "reading"
        } else {
            "toolcall"
        };
        return Some((state, tool.or(server)));
    }

    // Errors end the activity.
    if file.starts_with("mcp") && (l.contains("[error]") || l.contains("\"level\":\"error\"")) {
        return Some(("idle", Some("error".into())));
    }

    // Active completion / streaming request.
    if l.contains("completion")
        && (l.contains("request")
            || l.contains("stream")
            || l.contains("send")
            || l.contains("start"))
    {
        return Some(("thinking", None));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_mcp_calls() {
        let l = r#"2026-01-01 [info] Message from client: {"method":"tools/call","params":{"name":"web_search","arguments":{}},"id":4}"#;
        assert_eq!(classify("mcp-server-brave.log", l).unwrap().0, "browsing");
        let l = r#"{"method":"tools/call","params":{"name":"read_file"}}"#;
        assert_eq!(
            classify("mcp-server-filesystem.log", l).unwrap().0,
            "reading"
        );
        let l = r#"{"method":"tools/call","params":{"name":"write_file"}}"#;
        assert_eq!(
            classify("mcp-server-filesystem.log", l).unwrap().0,
            "coding"
        );
    }

    #[test]
    fn classifies_errors_and_requests() {
        assert_eq!(
            classify("mcp-server-x.log", "x [error] boom").unwrap().0,
            "idle"
        );
        assert!(classify("main.log", "x [error] boom").is_none());
        assert_eq!(
            classify("main.log", "Starting completion request stream")
                .unwrap()
                .0,
            "thinking"
        );
        assert!(classify("main.log", "just chatting").is_none());
    }
}
