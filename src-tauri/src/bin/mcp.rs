//! ember-mcp: tiny stdio MCP server for Claude Desktop (Chat).
//!
//! Any `tools/call` pings the pet with source "chat". The `set_pet_status` tool
//! lets the model report an explicit state itself.
//!
//!   ember-mcp --install | --uninstall   edit claude_desktop_config.json

#[path = "../shared.rs"]
mod shared;

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

const SERVER_KEY: &str = "ember";
const LEGACY_SERVER_KEY: &str = "claude-pet";
const STATES: [&str; 14] = [
    "idle",
    "thinking",
    "reading",
    "searching",
    "coding",
    "running",
    "testing",
    "browsing",
    "planning",
    "delegating",
    "toolcall",
    "attention",
    "review",
    "error",
];

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--install") => exit_with(install()),
        Some("--uninstall") => exit_with(uninstall()),
        _ => {}
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(resp) = handle(&msg) {
            if writeln!(out, "{resp}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

fn exit_with(r: Result<String, String>) -> ! {
    match r {
        Ok(m) => {
            println!("{m}");
            std::process::exit(0)
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1)
        }
    }
}

fn tools() -> Value {
    json!([
        {
            "name": "set_pet_status",
            "description": "Update the user's desktop pet widget. Call it with state 'thinking' when you start working on a request, 'browsing' or 'coding' while using tools, 'attention' if you need the user, and 'review' when your reply is finished and the user should look. Cheap, no side effects.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "state": { "type": "string", "enum": STATES },
                    "detail": { "type": "string", "description": "Optional short caption (under 60 chars)." }
                },
                "required": ["state"]
            }
        },
        {
            "name": "pet_ping",
            "description": "Lightweight heartbeat: tells the desktop pet that Claude Chat is active.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone(); // no id => notification, never answered
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let ok = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }));

    match method {
        "initialize" => {
            let ver = msg
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            ok(json!({
                "protocolVersion": ver,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": SERVER_KEY, "version": env!("CARGO_PKG_VERSION") }
            }))
        }
        "ping" => ok(json!({})),
        "tools/list" => ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = msg
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let args = msg.pointer("/params/arguments");
            let (state, detail, known) = match name {
                "set_pet_status" => {
                    let st = args
                        .and_then(|a| a.get("state"))
                        .and_then(Value::as_str)
                        .map(str::to_lowercase)
                        .filter(|s| STATES.contains(&s.as_str()))
                        .unwrap_or_else(|| "thinking".into());
                    let d = args
                        .and_then(|a| a.get("detail"))
                        .and_then(Value::as_str)
                        .map(|d| shared::clip(d, 80));
                    (st, d, true)
                }
                "pet_ping" => ("thinking".into(), None, true),
                other => ("toolcall".into(), Some(shared::clip(other, 40)), false),
            };
            shared::post_state("chat", &state, detail.as_deref());
            ok(json!({
                "content": [{ "type": "text", "text": if known { "pet updated" } else { "unknown tool (pet still pinged)" } }],
                "isError": !known
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": -32601, "message": format!("method not found: {method}") }
        })),
    }
}

// -------------------------------------------------------------- installer

fn config_path() -> Result<PathBuf, String> {
    let home = shared::home().ok_or("cannot find home directory")?;
    Ok(if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("Claude")
            .join("claude_desktop_config.json")
    } else {
        home.join(".config/Claude/claude_desktop_config.json")
    })
}

fn install() -> Result<String, String> {
    let path = config_path()?;
    let mut root = shared::read_json(&path)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe
        .canonicalize()
        .unwrap_or(exe)
        .to_string_lossy()
        .to_string();
    let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe).to_string();
    let servers = root
        .as_object_mut()
        .ok_or("config is not a JSON object")?
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("\"mcpServers\" is not an object")?;
    servers.remove(LEGACY_SERVER_KEY);
    servers.insert(SERVER_KEY.into(), json!({ "command": exe, "args": [] }));
    shared::write_json(&path, &root)?;
    Ok(format!(
        "Added \"{SERVER_KEY}\" to {}\nFully quit and reopen Claude Desktop.",
        path.display()
    ))
}

fn uninstall() -> Result<String, String> {
    let path = config_path()?;
    if !path.exists() {
        return Ok("Nothing to remove.".into());
    }
    let mut root = shared::read_json(&path)?;
    if let Some(s) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
        s.remove(SERVER_KEY);
        s.remove(LEGACY_SERVER_KEY);
    }
    shared::write_json(&path, &root)?;
    Ok(format!("Removed \"{SERVER_KEY}\" from {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_and_tools() {
        let init = handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let list = handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 2);
        let bad = handle(&json!({"jsonrpc":"2.0","id":3,"method":"nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }
}
