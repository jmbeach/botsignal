pub mod daemon;
pub mod icon;
pub mod models;
pub mod notify;
pub mod pane;
pub mod platform;
pub mod process_discovery;
pub mod reaper;
pub mod routes;
pub mod settings;
pub mod state_poller;
pub mod tmux;

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::Request,
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use models::{AppState, NotifyRequest};
use subtle::ConstantTimeEq;

/// Truncate a string to `max` characters, appending "..." if truncated.
// @spec CLI-020
pub fn truncate_message(s: &str, max: usize) -> String {
    let char_count = s.chars().count();
    if char_count > max {
        let truncated: String = s.chars().take(max - 3).collect();
        format!("{truncated}...")
    } else {
        s.to_string()
    }
}

/// Build a `NotifyRequest` from a raw hook JSON payload.
///
/// Returns `None` for `PreToolUse` events that are not `AskUserQuestion`.
/// For all other recognized hook events, returns `Some(NotifyRequest)`.
// @spec CLI-015, CLI-016, CLI-017, CLI-018, CLI-019
pub fn build_notify_request(raw: &serde_json::Value) -> Option<NotifyRequest> {
    let hook_event = raw.get("hook_event_name").and_then(|v| v.as_str());
    match hook_event {
        Some("Stop") => {
            let session_id = raw["session_id"].as_str().unwrap_or("unknown").to_string();
            let last_msg = raw
                .get("last_assistant_message")
                .and_then(|v| v.as_str())
                .unwrap_or("Task completed");
            let message = truncate_message(last_msg, 200);
            Some(NotifyRequest {
                session_id,
                title: "Claude finished".to_string(),
                message,
                notification_type: Some("stop".to_string()),
                tmux_pane: None,
            })
        }
        Some("PreToolUse") => {
            let tool_name = raw.get("tool_name").and_then(|v| v.as_str()).unwrap_or("");
            if tool_name != "AskUserQuestion" {
                return None;
            }
            let session_id = raw["session_id"].as_str().unwrap_or("unknown").to_string();
            let question_opt = raw
                .get("tool_input")
                .and_then(|v| v.get("question"))
                .and_then(|v| v.as_str());

            let title = match question_opt {
                Some(q) => {
                    let prefixed = format!("Q: {}", q);
                    truncate_message(&prefixed, 80)
                }
                None => "Claude has a question".to_string(),
            };

            let message_source = question_opt.unwrap_or("Claude has a question");
            let message = truncate_message(message_source, 200);

            Some(NotifyRequest {
                session_id,
                title,
                message,
                notification_type: None,
                tmux_pane: None,
            })
        }
        _ => match serde_json::from_value(raw.clone()) {
            Ok(req) => Some(req),
            Err(e) => {
                eprintln!("Error: invalid hook JSON: {}", e);
                None
            }
        },
    }
}

/// Default port for the botsignal daemon
pub const DEFAULT_PORT: u16 = 3456;

/// Get the configured port with precedence:
/// 1. `BOTSIGNAL_PORT` environment variable
/// 2. `port` key in `~/.config/botsignal/settings.toml`
/// 3. Default: `3456`
// @spec CFG-022, CFG-023, CFG-024
pub fn get_port() -> u16 {
    if let Ok(val) = std::env::var("BOTSIGNAL_PORT") {
        match val.parse() {
            Ok(port) => return port,
            Err(_) => {
                eprintln!(
                    "Warning: invalid BOTSIGNAL_PORT '{}', using default {}",
                    val, DEFAULT_PORT
                );
                return DEFAULT_PORT;
            }
        }
    }

    let config_path = settings::config_path();
    let s = settings::load_settings(&config_path);
    s.port.unwrap_or(DEFAULT_PORT)
}

/// Create the route definitions (without state) so both public builders share them.
fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};

    axum::Router::new()
        .route("/session-add", post(routes::session_add))
        .route("/session-remove", post(routes::session_remove))
        .route("/notify", post(routes::notify))
        .route("/state-update", post(routes::state_update))
        .route("/navigate", post(routes::navigate))
        .route("/pin", post(routes::pin))
        .route("/status", get(routes::status))
        .route(
            "/sessions/{session_id}/messages-since-state-change",
            get(routes::messages_since_state_change),
        )
}

/// Build the axum router with shared state
pub fn build_router(state: AppState) -> axum::Router {
    routes().with_state(state)
}

/// Auth middleware: validates Bearer token from Authorization header.
// @spec AUTH-013, AUTH-014, AUTH-015, AUTH-016, AUTH-017, AUTH-018
async fn auth_middleware(
    Extension(api_key): Extension<Arc<String>>,
    request: Request,
    next: Next,
) -> Response {
    let auth_header = request.headers().get(header::AUTHORIZATION);

    let method = request.method().clone();
    let uri = request.uri().clone();

    let auth_value = match auth_header {
        Some(v) => match v.to_str() {
            Ok(s) => s.to_string(),
            Err(_) => {
                tracing::warn!(%method, %uri, "rejected request: invalid authorization format");
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({"error": "invalid authorization format"})),
                )
                    .into_response();
            }
        },
        None => {
            tracing::warn!(%method, %uri, "rejected request: missing authorization header");
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({"error": "missing authorization header"})),
            )
                .into_response();
        }
    };

    if !auth_value.starts_with("Bearer ") {
        tracing::warn!(%method, %uri, "rejected request: invalid authorization format");
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "invalid authorization format"})),
        )
            .into_response();
    }

    let token = &auth_value[7..];
    let matches: bool = token.as_bytes().ct_eq(api_key.as_bytes()).into();
    if !matches {
        tracing::warn!(%method, %uri, "rejected request: invalid api key");
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "invalid api key"})),
        )
            .into_response();
    }

    next.run(request).await
}

/// Build the axum router with auth middleware layer.
/// Defaults to loopback bind address for WebSocket access.
pub fn build_authenticated_router(state: AppState, api_key: impl Into<String>) -> axum::Router {
    build_authenticated_router_with_bind_addr(state, api_key, IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// Build the axum router with auth middleware layer and explicit bind address.
/// The bind_addr controls whether the WebSocket endpoint is accessible.
// @spec AUTH-012, WS-014
pub fn build_authenticated_router_with_bind_addr(
    state: AppState,
    api_key: impl Into<String>,
    bind_addr: IpAddr,
) -> axum::Router {
    use axum::http::HeaderValue;
    use axum::routing::get;
    use tower_http::cors::{AllowOrigin, Any, CorsLayer};

    let api_key: Arc<String> = Arc::new(api_key.into());
    let bind_addr: Arc<IpAddr> = Arc::new(bind_addr);

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin: &HeaderValue, _| {
            origin.to_str().is_ok_and(|s| {
                s.starts_with("http://localhost:") || s.starts_with("http://127.0.0.1:")
            })
        }))
        .allow_methods(Any)
        .allow_headers(Any);

    axum::Router::new()
        .route("/ws", get(routes::ws_handler))
        .merge(routes().layer(middleware::from_fn(auth_middleware)))
        .layer(Extension(api_key))
        .layer(Extension(bind_addr))
        .with_state(state)
        .layer(cors)
}
