//! ember-hook: Claude Code hook -> pet state.
//!
//! Reads the hook JSON on stdin, maps it to a pet state, POSTs it (50ms budget)
//! and ALWAYS exits 0 so it can never block or break Claude Code.
//!
//!   ember-hook --install | --uninstall   edit ~/.claude/settings.json
//!   ember-hook --send <state> [detail]   manual test

#[path = "../shared.rs"]
mod shared;

use serde_json::Value;
use std::io::{IsTerminal, Read};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--install") => exit_with(install()),
        Some("--uninstall") => exit_with(uninstall()),
        _ => {}
    }
    std::panic::set_hook(Box::new(|_| {}));
    let _ = std::panic::catch_unwind(|| run(&args));
    std::process::exit(0);
}

fn exit_with(r: Result<String, String>) -> ! {
    match r {
        Ok(msg) => {
            println!("{msg}");
            std::process::exit(0)
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1)
        }
    }
}

fn run(args: &[String]) {
    if args.first().map(String::as_str) == Some("--send") {
        let state = args.get(1).map(String::as_str).unwrap_or("idle");
        shared::post_state("code", state, args.get(2).map(String::as_str));
        return;
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return;
    }
    let mut buf = String::new();
    if stdin.lock().read_to_string(&mut buf).is_err() {
        return;
    }
    let Ok(v) = serde_json::from_str::<Value>(&buf) else {
        return;
    };
    if let Some((state, detail)) = map_event(&v) {
        // macOS sets this for processes started from a GUI app (Terminal, VS Code, ...).
        let host = std::env::var("__CFBundleIdentifier").ok();
        let extra = event_meta(&v);
        shared::post_event("code", state, detail.as_deref(), host.as_deref(), &extra);
    }
}

// ---------------------------------------------------------------- mapping

/// Facts the pet uses to count sessions and sub-agents.
fn event_meta(v: &Value) -> Value {
    let get = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    serde_json::json!({
        "session": get("session_id"),
        "event": get("hook_event_name"),
        "tool": get("tool_name"),
        "tool_use_id": get("tool_use_id"),
    })
}

fn map_event(v: &Value) -> Option<(&'static str, Option<String>)> {
    match v.get("hook_event_name")?.as_str()? {
        "UserPromptSubmit" => Some(("thinking", None)),
        "PreToolUse" => tool_state(v),
        // Between tools the model is thinking again.
        "PostToolUse" => Some(("thinking", None)),
        "PostToolUseFailure" | "StopFailure" => Some(("error", None)),
        "PermissionRequest" => {
            let tool = v.get("tool_name").and_then(Value::as_str).unwrap_or("tool");
            Some(("attention", Some(format!("Approve {tool}?"))))
        }
        "Notification" => {
            let msg = v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Needs you");
            let kind = v
                .get("notification_type")
                .and_then(Value::as_str)
                .unwrap_or("");
            // "Claude is waiting for your input" arrives ~1 min after Stop: the
            // pet is already in `review`, don't knock it out of it.
            if kind == "idle_prompt" || msg.to_lowercase().contains("waiting for your input") {
                return None;
            }
            Some(("attention", Some(shared::clip(msg, 80))))
        }
        // Reply finished: the user should go look at the result.
        "Stop" => Some(("review", None)),
        "SessionEnd" => Some(("idle", None)),
        _ => None,
    }
}

fn tool_state(v: &Value) -> Option<(&'static str, Option<String>)> {
    let name = v.get("tool_name")?.as_str()?;
    let null = Value::Null;
    let input = v.get("tool_input").unwrap_or(&null);
    let s = |k: &str| input.get(k).and_then(Value::as_str);
    let base = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();

    Some(match name {
        "Read" | "NotebookRead" | "LS" => (
            "reading",
            s("file_path")
                .or(s("notebook_path"))
                .or(s("path"))
                .map(base),
        ),
        "Grep" | "Glob" => ("searching", s("pattern").map(|p| shared::clip(p, 60))),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => {
            ("coding", s("file_path").or(s("notebook_path")).map(base))
        }
        "WebSearch" => ("browsing", s("query").map(|q| shared::clip(q, 60))),
        "WebFetch" => ("browsing", s("url").map(host_of)),
        "Bash" | "BashOutput" | "KillShell" => {
            let cmd = s("command").unwrap_or("");
            let state = if is_test_command(cmd) {
                "testing"
            } else {
                "running"
            };
            (state, Some(format!("$ {}", shared::clip(cmd, 60))))
        }
        "Task" | "Agent" => ("delegating", s("description").map(|d| shared::clip(d, 60))),
        "TodoWrite" | "ExitPlanMode" | "EnterPlanMode" | "TaskCreate" | "TaskUpdate" => {
            ("planning", None)
        }
        "AskUserQuestion" => ("attention", Some("Question for you".to_string())),
        n if n.starts_with("mcp__") => {
            let mut parts = n.splitn(3, "__").skip(1);
            let server = parts.next().unwrap_or("mcp");
            let tool = parts.next().unwrap_or(n);
            ("toolcall", Some(format!("{server}: {tool}")))
        }
        n => ("toolcall", Some(n.to_string())),
    })
}

fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest).to_string()
}

fn is_test_command(cmd: &str) -> bool {
    const WORDS: [&str; 13] = [
        "test",
        "tests",
        "pytest",
        "jest",
        "vitest",
        "mocha",
        "rspec",
        "phpunit",
        "playwright",
        "cypress",
        "tox",
        "unittest",
        "nextest",
    ];
    cmd.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|t| WORDS.contains(&t))
}

// -------------------------------------------------------------- installer

fn install() -> Result<String, String> {
    shared::hook_install(&shared::quoted_exe()?)
}

fn uninstall() -> Result<String, String> {
    shared::hook_uninstall()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(v: Value) -> (&'static str, Option<String>) {
        map_event(&v).expect("mapped")
    }

    #[test]
    fn extracts_session_and_agent_metadata() {
        let m = event_meta(&json!({
            "hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Task","tool_use_id":"tu_9"
        }));
        assert_eq!(m["session"], "s1");
        assert_eq!(m["event"], "PreToolUse");
        assert_eq!(m["tool"], "Task");
        assert_eq!(m["tool_use_id"], "tu_9");
        assert!(event_meta(&json!({}))["session"].is_null());
    }

    #[test]
    fn maps_events() {
        assert_eq!(
            ev(json!({"hook_event_name":"UserPromptSubmit"})).0,
            "thinking"
        );
        assert_eq!(ev(json!({"hook_event_name":"Stop"})).0, "review");
        assert_eq!(ev(json!({"hook_event_name":"PostToolUse"})).0, "thinking");
        assert_eq!(
            ev(json!({"hook_event_name":"PostToolUseFailure"})).0,
            "error"
        );
        assert_eq!(ev(json!({"hook_event_name":"StopFailure"})).0, "error");
        assert!(map_event(&json!({"hook_event_name":"Notification","notification_type":"idle_prompt","message":"x"})).is_none());
        assert_eq!(ev(json!({"hook_event_name":"SessionEnd"})).0, "idle");
        assert_eq!(
            ev(json!({"hook_event_name":"Notification","message":"hi"})).0,
            "attention"
        );
        assert_eq!(
            ev(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash"})).0,
            "attention"
        );
    }

    #[test]
    fn maps_tools() {
        let t = |name: &str, input: Value| {
            ev(json!({"hook_event_name":"PreToolUse","tool_name":name,"tool_input":input}))
        };
        assert_eq!(
            t("Read", json!({"file_path":"/a/b/main.rs"})),
            ("reading", Some("main.rs".into()))
        );
        assert_eq!(t("Grep", json!({"pattern":"foo"})).0, "searching");
        assert_eq!(t("Glob", json!({"pattern":"*.rs"})).0, "searching");
        assert_eq!(
            t("Task", json!({"description":"explore"})),
            ("delegating", Some("explore".into()))
        );
        assert_eq!(t("TodoWrite", json!({})).0, "planning");
        assert_eq!(
            t("mcp__github__list_prs", json!({})),
            ("toolcall", Some("github: list_prs".into()))
        );
        assert_eq!(t("SomethingNew", json!({})).0, "toolcall");
        assert_eq!(t("Edit", json!({"file_path":"x.rs"})).0, "coding");
        assert_eq!(t("Write", json!({"file_path":"x.rs"})).0, "coding");
        assert_eq!(t("WebSearch", json!({"query":"q"})).0, "browsing");
        assert_eq!(
            t("WebFetch", json!({"url":"https://a.com/x"})),
            ("browsing", Some("a.com".into()))
        );
        assert_eq!(
            t("Bash", json!({"command":"cargo test --all"})).0,
            "testing"
        );
        assert_eq!(
            t("Bash", json!({"command":"npm run test:unit"})).0,
            "testing"
        );
        assert_eq!(t("Bash", json!({"command":"ls -la"})).0, "running");
        assert_eq!(
            t("Bash", json!({"command":"git log --latest"})).0,
            "running"
        );
    }

    #[test]
    fn unknown_event_is_ignored() {
        assert!(map_event(&json!({"hook_event_name":"PreCompact"})).is_none());
        assert!(map_event(&json!({})).is_none());
    }
}
