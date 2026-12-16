//! claude-pet-hook: Claude Code hook -> pet state.
//!
//! Reads the hook JSON on stdin, maps it to a pet state, POSTs it (50ms budget)
//! and ALWAYS exits 0 so it can never block or break Claude Code.
//!
//!   claude-pet-hook --install | --uninstall   edit ~/.claude/settings.json
//!   claude-pet-hook --send <state> [detail]   manual test

#[path = "../shared.rs"]
mod shared;

use serde_json::{json, Value};
use std::io::{IsTerminal, Read};
use std::path::PathBuf;

const MARKER: &str = "claude-pet-hook";
/// (event, needs "*" matcher)
const EVENTS: [(&str, bool); 9] = [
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
    let Ok(v) = serde_json::from_str::<Value>(&buf) else { return };
    if let Some((state, detail)) = map_event(&v) {
        shared::post_state("code", state, detail.as_deref());
    }
}

// ---------------------------------------------------------------- mapping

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
            let msg = v.get("message").and_then(Value::as_str).unwrap_or("Needs you");
            let kind = v.get("notification_type").and_then(Value::as_str).unwrap_or("");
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
            s("file_path").or(s("notebook_path")).or(s("path")).map(base),
        ),
        "Grep" | "Glob" => ("searching", s("pattern").map(|p| shared::clip(p, 60))),
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => (
            "coding",
            s("file_path").or(s("notebook_path")).map(base),
        ),
        "WebSearch" => ("browsing", s("query").map(|q| shared::clip(q, 60))),
        "WebFetch" => ("browsing", s("url").map(host_of)),
        "Bash" | "BashOutput" | "KillShell" => {
            let cmd = s("command").unwrap_or("");
            let state = if is_test_command(cmd) { "testing" } else { "running" };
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
        "test", "tests", "pytest", "jest", "vitest", "mocha", "rspec", "phpunit", "playwright",
        "cypress", "tox", "unittest", "nextest",
    ];
    cmd.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|t| WORDS.contains(&t))
}

// -------------------------------------------------------------- installer

fn settings_path() -> Result<PathBuf, String> {
    Ok(shared::home().ok_or("cannot find home directory")?.join(".claude").join("settings.json"))
}

fn is_ours(group: &Value) -> bool {
    group
        .get("hooks")
        .and_then(Value::as_array)
        .map(|hs| {
            hs.iter().any(|h| {
                h.get("command").and_then(Value::as_str).is_some_and(|c| c.contains(MARKER))
            })
        })
        .unwrap_or(false)
}

fn install() -> Result<String, String> {
    let path = settings_path()?;
    let mut root = shared::read_json(&path)?;
    let cmd = shared::quoted_exe()?;
    let obj = root.as_object_mut().ok_or("settings.json is not a JSON object")?;
    let hooks = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"hooks\" in settings.json is not an object")?;

    for (event, matcher) in EVENTS {
        let arr = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{event} is not an array"))?;
        arr.retain(|g| !is_ours(g));
        let mut group = json!({ "hooks": [{ "type": "command", "command": cmd }] });
        if matcher {
            group["matcher"] = json!("*");
        }
        arr.push(group);
    }
    shared::write_json(&path, &root)?;
    Ok(format!("Registered {cmd} for {} hook events in {}", EVENTS.len(), path.display()))
}

fn uninstall() -> Result<String, String> {
    let path = settings_path()?;
    if !path.exists() {
        return Ok("Nothing to remove.".into());
    }
    let mut root = shared::read_json(&path)?;
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for arr in hooks.values_mut().filter_map(Value::as_array_mut) {
            arr.retain(|g| !is_ours(g));
        }
        hooks.retain(|_, v| v.as_array().map(|a| !a.is_empty()).unwrap_or(true));
    }
    if root.get("hooks").and_then(Value::as_object).is_some_and(|h| h.is_empty()) {
        root.as_object_mut().map(|o| o.remove("hooks"));
    }
    shared::write_json(&path, &root)?;
    Ok(format!("Removed claude-pet hooks from {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(v: Value) -> (&'static str, Option<String>) {
        map_event(&v).expect("mapped")
    }

    #[test]
    fn maps_events() {
        assert_eq!(ev(json!({"hook_event_name":"UserPromptSubmit"})).0, "thinking");
        assert_eq!(ev(json!({"hook_event_name":"Stop"})).0, "review");
        assert_eq!(ev(json!({"hook_event_name":"PostToolUse"})).0, "thinking");
        assert_eq!(ev(json!({"hook_event_name":"PostToolUseFailure"})).0, "error");
        assert_eq!(ev(json!({"hook_event_name":"StopFailure"})).0, "error");
        assert!(map_event(&json!({"hook_event_name":"Notification","notification_type":"idle_prompt","message":"x"})).is_none());
        assert_eq!(ev(json!({"hook_event_name":"SessionEnd"})).0, "idle");
        assert_eq!(ev(json!({"hook_event_name":"Notification","message":"hi"})).0, "attention");
        assert_eq!(ev(json!({"hook_event_name":"PermissionRequest","tool_name":"Bash"})).0, "attention");
    }

    #[test]
    fn maps_tools() {
        let t = |name: &str, input: Value| {
            ev(json!({"hook_event_name":"PreToolUse","tool_name":name,"tool_input":input}))
        };
        assert_eq!(t("Read", json!({"file_path":"/a/b/main.rs"})), ("reading", Some("main.rs".into())));
        assert_eq!(t("Grep", json!({"pattern":"foo"})).0, "searching");
        assert_eq!(t("Glob", json!({"pattern":"*.rs"})).0, "searching");
        assert_eq!(t("Task", json!({"description":"explore"})), ("delegating", Some("explore".into())));
        assert_eq!(t("TodoWrite", json!({})).0, "planning");
        assert_eq!(t("mcp__github__list_prs", json!({})), ("toolcall", Some("github: list_prs".into())));
        assert_eq!(t("SomethingNew", json!({})).0, "toolcall");
        assert_eq!(t("Edit", json!({"file_path":"x.rs"})).0, "coding");
        assert_eq!(t("Write", json!({"file_path":"x.rs"})).0, "coding");
        assert_eq!(t("WebSearch", json!({"query":"q"})).0, "browsing");
        assert_eq!(t("WebFetch", json!({"url":"https://a.com/x"})), ("browsing", Some("a.com".into())));
        assert_eq!(t("Bash", json!({"command":"cargo test --all"})).0, "testing");
        assert_eq!(t("Bash", json!({"command":"npm run test:unit"})).0, "testing");
        assert_eq!(t("Bash", json!({"command":"ls -la"})).0, "running");
        assert_eq!(t("Bash", json!({"command":"git log --latest"})).0, "running");
    }

    #[test]
    fn unknown_event_is_ignored() {
        assert!(map_event(&json!({"hook_event_name":"PreCompact"})).is_none());
        assert!(map_event(&json!({})).is_none());
    }
}
