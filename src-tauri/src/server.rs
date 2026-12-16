//! Local state server on 127.0.0.1:47821.
//!
//!   POST /state  {"source":"code"|"chat","state":"coding","detail":"main.rs"}
//!                optional: "session", "event", "tool", "tool_use_id" (session and agent counts)
//!   GET  /state  current state (diagnostics)
//!   GET  /health
//!
//! Security model: bound to loopback only, no CORS headers (so web pages in a
//! browser cannot read or write it), and requests whose `Host` header is not
//! the loopback address are rejected (DNS-rebinding guard). Any *local*
//! process can still post state; that is by design.

use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::{from_fn, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use tauri::AppHandle;

pub const PORT: u16 = 47821;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Source {
    Code,
    Chat,
}

#[derive(Deserialize)]
struct Payload {
    source: Source,
    state: String,
    detail: Option<String>,
    /// Bundle id of the host app (macOS), used to dismiss review/attention on focus.
    #[serde(default)]
    app: Option<String>,
    /// Claude Code session id and hook details, used to count sessions and sub-agents.
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    event: Option<String>,
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    tool_use_id: Option<String>,
}

async fn post_state(State(app): State<AppHandle>, Json(p): Json<Payload>) -> StatusCode {
    let source = match p.source {
        Source::Code => "code",
        Source::Chat => "chat",
    };
    let meta = crate::state::Meta {
        session: p.session,
        event: p.event,
        tool: p.tool,
        tool_use_id: p.tool_use_id,
    };
    if crate::state::apply_meta(&app, source, &p.state, p.detail, None, p.app, &meta) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::BAD_REQUEST
    }
}

async fn get_state(State(app): State<AppHandle>) -> Json<crate::state::StatePayload> {
    Json(crate::state::current(&app))
}

/// Reject requests that were not addressed to the loopback server, which is what
/// a DNS-rebinding page would send (`Host: attacker.example`).
async fn host_guard(req: Request, next: Next) -> Result<Response, StatusCode> {
    let ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(is_loopback_host);
    if ok {
        Ok(next.run(req).await)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

fn is_loopback_host(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let router = Router::new()
            .route("/state", post(post_state).get(get_state))
            .route("/health", get(|| async { "ok" }))
            .layer(from_fn(host_guard))
            .with_state(app);
        match tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await {
            Ok(listener) => {
                if let Err(e) = axum::serve(listener, router).await {
                    eprintln!("[ember] server stopped: {e}");
                }
            }
            Err(e) => eprintln!("[ember] cannot bind 127.0.0.1:{PORT} (already running?): {e}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::is_loopback_host;

    #[test]
    fn only_loopback_hosts_pass() {
        assert!(is_loopback_host("127.0.0.1:47821"));
        assert!(is_loopback_host("localhost:47821"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(!is_loopback_host("evil.example:47821"));
        assert!(!is_loopback_host("127.0.0.1.evil.example"));
        assert!(!is_loopback_host(""));
    }
}
