use clap::{Parser, Subcommand};
use botsignal::models::*;
use std::io::Read;
use std::sync::{Arc, Mutex};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "botsignal", about = "Monitor Claude Code sessions")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the botsignal daemon
    Start,
    /// Register a new Claude session (reads hook JSON from stdin)
    SessionAdd {
        /// tmux pane ID (e.g. %42)
        tmux_pane: Option<String>,
    },
    /// Deregister a Claude session (reads hook JSON from stdin)
    SessionRemove {
        /// tmux pane ID (e.g. %42)
        tmux_pane: Option<String>,
    },
    /// Send a notification (reads hook JSON from stdin; handles both Notification and Stop hooks)
    Notify {
        /// tmux pane ID (e.g. %42)
        tmux_pane: Option<String>,
    },
    /// Set session state to active (reads hook JSON from stdin; for UserPromptSubmit hook)
    StateActive {
        /// tmux pane ID (e.g. %42)
        tmux_pane: Option<String>,
    },
    /// Navigate to a Claude session's tmux pane
    Navigate {
        /// Session ID to navigate to
        #[arg(long)]
        session_id: String,
    },
    /// Generate or regenerate an API key (stored as `api_key` in ~/.config/botsignal/settings.toml)
    Keygen,
}


/// Load API key and bind address from settings for CLI subcommands.
/// Precedence for API key: BOTSIGNAL_API_KEY env var > config file > auto-generate.
fn load_client_config() -> (String, String) {
    let config_path = botsignal::settings::config_path();
    let api_key = if let Ok(val) = std::env::var("BOTSIGNAL_API_KEY") {
        if !val.is_empty() {
            val
        } else {
            botsignal::settings::ensure_api_key(&config_path)
        }
    } else {
        botsignal::settings::ensure_api_key(&config_path)
    };
    let bind_addr = botsignal::settings::get_bind_address(&config_path, None);
    (api_key, bind_addr)
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    match cli.command {
        Commands::Start => {
            let state: AppState = Arc::new(Mutex::new(State::default()));

            // Discover pre-existing Claude sessions via process scanning
            let discovered = botsignal::process_discovery::discover_sessions();
            {
                let mut s = state.lock().unwrap();
                for session in discovered {
                    s.sessions
                        .entry(session.session_id.clone())
                        .or_insert(session);
                }
            }

            {
                let s = state.lock().unwrap();
                s.platform.check_prerequisites();
            }

            botsignal::reaper::spawn_reaper(state.clone());
            botsignal::state_poller::spawn_state_poller(state.clone());

            let config_path = botsignal::settings::config_path();
            let had_key = botsignal::settings::load_settings(&config_path)
                .api_key
                .is_some();
            let api_key = botsignal::settings::ensure_api_key(&config_path);
            if !had_key {
                eprintln!("Generated new API key: {}", api_key);
            }

            if let Err(msg) = botsignal::settings::check_config_permissions(&config_path) {
                eprintln!("Error: {}", msg);
                std::process::exit(1);
            }

            let bind_addr = botsignal::settings::get_bind_address(&config_path, None);
            let app = botsignal::build_authenticated_router(state, &api_key);
            let port = botsignal::get_port();
            let addr = format!("{}:{}", bind_addr, port);
            eprintln!("botsignal listening on {}", addr);

            let listener = match tokio::net::TcpListener::bind(&addr).await {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("Error: could not bind to {}: {}", addr, e);
                    std::process::exit(1);
                }
            };

            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await
                .unwrap();
        }
        Commands::SessionAdd { tmux_pane } => {
            let (api_key, bind_addr) = load_client_config();

            let mut input = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut input) {
                eprintln!("Error: failed to read from stdin: {}", e);
                std::process::exit(1);
            }
            let payload: HookPayload = match serde_json::from_str(&input) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: invalid hook JSON: {}", e);
                    std::process::exit(1);
                }
            };

            let terminal_app = if tmux_pane.is_some() {
                Some("tmux".to_string())
            } else {
                let auto_detected = botsignal::process_discovery::detect_terminal_app();
                Some(botsignal::settings::get_terminal_app(
                    &botsignal::settings::config_path(),
                    auto_detected.as_deref(),
                ))
            };

            let req = SessionAddRequest {
                session_id: payload.session_id,
                transcript_path: payload.transcript_path,
                cwd: payload.cwd,
                permission_mode: payload.permission_mode,
                tmux_pane,
                terminal_app,
            };

            let port = botsignal::get_port();
            let url = format!("http://{}:{}/session-add", bind_addr, port);
            let client = reqwest::Client::new();
            match client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&req)
                .send()
                .await
            {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to botsignal daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::SessionRemove { tmux_pane: _ } => {
            let (api_key, bind_addr) = load_client_config();

            let mut input = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut input) {
                eprintln!("Error: failed to read from stdin: {}", e);
                std::process::exit(1);
            }
            let payload: HookPayload = match serde_json::from_str(&input) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: invalid hook JSON: {}", e);
                    std::process::exit(1);
                }
            };

            let req = SessionRemoveRequest {
                session_id: payload.session_id,
            };

            let port = botsignal::get_port();
            let url = format!("http://{}:{}/session-remove", bind_addr, port);
            let client = reqwest::Client::new();
            match client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&req)
                .send()
                .await
            {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to botsignal daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::StateActive { tmux_pane: _ } => {
            let (api_key, bind_addr) = load_client_config();

            let mut input = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut input) {
                eprintln!("Error: failed to read from stdin: {}", e);
                std::process::exit(1);
            }
            let payload: HookPayload = match serde_json::from_str(&input) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("Error: invalid hook JSON: {}", e);
                    std::process::exit(1);
                }
            };

            let req = StateUpdateRequest {
                session_id: payload.session_id,
                state: "active".to_string(),
            };

            let port = botsignal::get_port();
            let url = format!("http://{}:{}/state-update", bind_addr, port);
            let client = reqwest::Client::new();
            match client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&req)
                .send()
                .await
            {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to botsignal daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Notify { tmux_pane } => {
            let (api_key, bind_addr) = load_client_config();

            let mut input = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut input) {
                eprintln!("Error: failed to read from stdin: {}", e);
                std::process::exit(1);
            }
            let raw: serde_json::Value = match serde_json::from_str(&input) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("Error: invalid hook JSON: {}", e);
                    std::process::exit(1);
                }
            };

            let mut req = match botsignal::build_notify_request(&raw) {
                Some(r) => r,
                None => {
                    // Non-AskUserQuestion PreToolUse, or invalid JSON (logged by build_notify_request)
                    return;
                }
            };
            req.tmux_pane = tmux_pane;

            let port = botsignal::get_port();
            let url = format!("http://{}:{}/notify", bind_addr, port);
            let client = reqwest::Client::new();
            match client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&req)
                .send()
                .await
            {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to botsignal daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Navigate { session_id } => {
            let (api_key, bind_addr) = load_client_config();

            let port = botsignal::get_port();
            let url = format!("http://{}:{}/navigate", bind_addr, port);
            let client = reqwest::Client::new();
            match client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&serde_json::json!({"session_id": session_id}))
                .send()
                .await
            {
                Ok(resp) => {
                    if resp.status().is_success() {
                        eprintln!("Navigated to session {}", session_id);
                    } else {
                        eprintln!(
                            "Error: navigate failed with status {}",
                            resp.status()
                        );
                        std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("Error: could not connect to botsignal daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Keygen => {
            let config_path = botsignal::settings::config_path();
            let key = botsignal::settings::regenerate_api_key(&config_path);
            println!("{}", key);
        }
    }
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to install CTRL+C handler");
    eprintln!("Shutting down gracefully...");
}
