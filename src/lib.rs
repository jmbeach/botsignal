pub mod models;
pub mod process_discovery;
pub mod reaper;
pub mod routes;
pub mod settings;
pub mod tmux;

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

/// Build the axum router with shared state
pub fn build_router(state: AppState) -> axum::Router {
    use axum::routing::{get, post};

    axum::Router::new()
        .route("/session-add", post(routes::session_add))
        .route("/session-remove", post(routes::session_remove))
        .route("/notify", post(routes::notify))
        .route("/state-update", post(routes::state_update))
        .route("/status", get(routes::status))
        .with_state(state)
}
