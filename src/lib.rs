pub mod models;
pub mod process_discovery;
pub mod routes;
pub mod tmux;

use models::AppState;

/// Default port for the claudewatch daemon
pub const DEFAULT_PORT: u16 = 3456;

/// Get the configured port from CLAUDEWATCH_PORT env var or default
pub fn get_port() -> u16 {
    match std::env::var("CLAUDEWATCH_PORT") {
        Ok(val) => match val.parse() {
            Ok(port) => port,
            Err(_) => {
                eprintln!(
                    "Warning: invalid CLAUDEWATCH_PORT '{}', using default {}",
                    val, DEFAULT_PORT
                );
                DEFAULT_PORT
            }
        },
        Err(_) => DEFAULT_PORT,
    }
}

/// Build the axum router with shared state
pub fn build_router(state: AppState) -> axum::Router {
    use axum::routing::{get, post};

    axum::Router::new()
        .route("/session-add", post(routes::session_add))
        .route("/session-remove", post(routes::session_remove))
        .route("/notify", post(routes::notify))
        .route("/status", get(routes::status))
        .with_state(state)
}
