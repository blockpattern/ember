//! Local state server on 127.0.0.1:47821.
//!
//!   POST /state  {"source":"code"|"chat","state":"coding","detail":"main.rs"}
//!   GET  /health

use axum::{
    extract::State,
    http::{HeaderValue, StatusCode},
    middleware::map_response,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use tauri::AppHandle;
use tower_http::cors::{Any, CorsLayer};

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
}

async fn post_state(State(app): State<AppHandle>, Json(p): Json<Payload>) -> StatusCode {
    let source = match p.source {
        Source::Code => "code",
        Source::Chat => "chat",
    };
    if crate::state::apply_full(&app, source, &p.state, p.detail, None, p.app) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::BAD_REQUEST
    }
}

async fn get_state(State(app): State<AppHandle>) -> Json<crate::state::StatePayload> {
    Json(crate::state::current(&app))
}

/// Chrome's Private Network Access: public sites (claude.ai) calling 127.0.0.1
/// need this on the preflight response.
async fn allow_private_network(mut res: Response) -> Response {
    res.headers_mut()
        .insert("access-control-allow-private-network", HeaderValue::from_static("true"));
    res
}

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);
        let router = Router::new()
            .route("/state", post(post_state).get(get_state))
            .route("/health", get(|| async { "ok" }))
            .layer(cors)
            .layer(map_response(allow_private_network))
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
