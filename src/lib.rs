pub mod models;
pub mod process_discovery;
pub mod reaper;
pub mod routes;
pub mod state_poller;
pub mod settings;
pub mod tmux;

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::{
    extract::Request,
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Extension, Json,
};
use models::AppState;

/// Default port for the claudewatch daemon
pub const DEFAULT_PORT: u16 = 3456;

/// Get the configured port with precedence:
/// 1. `CLAUDEWATCH_PORT` environment variable
/// 2. `port` key in `~/.config/claudewatch/settings.toml`
/// 3. Default: `3456`
pub fn get_port() -> u16 {
    if let Ok(val) = std::env::var("CLAUDEWATCH_PORT") {
        match val.parse() {
            Ok(port) => return port,
            Err(_) => {
                eprintln!(
                    "Warning: invalid CLAUDEWATCH_PORT '{}', using default {}",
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
}

/// Build the axum router with shared state
pub fn build_router(state: AppState) -> axum::Router {
    routes().with_state(state)
}

/// Auth middleware: validates Bearer token from Authorization header.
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
                    .into_response()
            }
        },
        None => {
            tracing::warn!(%method, %uri, "rejected request: missing authorization header");
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({"error": "missing authorization header"})),
            )
                .into_response()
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
    if token != api_key.as_str() {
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
    build_authenticated_router_with_bind_addr(
        state,
        api_key,
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    )
}

/// Build the axum router with auth middleware layer and explicit bind address.
/// The bind_addr controls whether the WebSocket endpoint is accessible.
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
        .merge(
            routes()
                .layer(middleware::from_fn(auth_middleware)),
        )
        .layer(Extension(api_key))
        .layer(Extension(bind_addr))
        .with_state(state)
        .layer(cors)
}
