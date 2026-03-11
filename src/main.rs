use clap::{Parser, Subcommand};
use claudewatch::models::*;
use std::io::Read;
use std::sync::{Arc, Mutex};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "claudewatch", about = "Monitor Claude Code sessions")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the claudewatch daemon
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

            // Scan tmux panes on startup
            let sessions = claudewatch::tmux::scan_tmux_panes();
            {
                let mut s = state.lock().unwrap();
                for session in sessions {
                    s.sessions.insert(session.session_id.clone(), session);
                }
            }

            // Discover pre-existing Claude sessions via process scanning
            let discovered = claudewatch::process_discovery::discover_sessions();
            {
                let mut s = state.lock().unwrap();
                for session in discovered {
                    s.sessions
                        .entry(session.session_id.clone())
                        .or_insert(session);
                }
            }

            claudewatch::tmux::check_accessibility_permissions();

            claudewatch::reaper::spawn_reaper(state.clone());

            let app = claudewatch::build_router(state);
            let port = claudewatch::get_port();
            let addr = format!("127.0.0.1:{}", port);
            eprintln!("claudewatch listening on {}", addr);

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
                let auto_detected = claudewatch::process_discovery::detect_terminal_app();
                Some(claudewatch::settings::get_terminal_app(
                    &claudewatch::settings::config_path(),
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

            let port = claudewatch::get_port();
            let url = format!("http://127.0.0.1:{}/session-add", port);
            let client = reqwest::Client::new();
            match client.post(&url).json(&req).send().await {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::SessionRemove { tmux_pane: _ } => {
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

            let port = claudewatch::get_port();
            let url = format!("http://127.0.0.1:{}/session-remove", port);
            let client = reqwest::Client::new();
            match client.post(&url).json(&req).send().await {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::StateActive { tmux_pane: _ } => {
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

            let port = claudewatch::get_port();
            let url = format!("http://127.0.0.1:{}/state-update", port);
            let client = reqwest::Client::new();
            match client.post(&url).json(&req).send().await {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Notify { tmux_pane } => {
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

            // Detect Stop hook and map fields to a NotifyRequest
            let is_stop = raw.get("hook_event_name").and_then(|v| v.as_str()) == Some("Stop");
            let req = if is_stop {
                let session_id = raw["session_id"].as_str().unwrap_or("unknown").to_string();
                let last_msg = raw
                    .get("last_assistant_message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Task completed");
                let message = if last_msg.len() > 200 {
                    let truncated: String = last_msg.chars().take(197).collect();
                    format!("{truncated}...")
                } else {
                    last_msg.to_string()
                };
                NotifyRequest {
                    session_id,
                    title: "Claude finished".to_string(),
                    message,
                    notification_type: Some("stop".to_string()),
                    tmux_pane,
                }
            } else {
                let mut req: NotifyRequest = match serde_json::from_value(raw) {
                    Ok(r) => r,
                    Err(e) => {
                        eprintln!("Error: invalid hook JSON: {}", e);
                        std::process::exit(1);
                    }
                };
                req.tmux_pane = tmux_pane;
                req
            };

            let port = claudewatch::get_port();
            let url = format!("http://127.0.0.1:{}/notify", port);
            let client = reqwest::Client::new();
            match client.post(&url).json(&req).send().await {
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
    }
}

async fn shutdown_signal() {
    tokio::signal::ctrl_c()
        .await
        .expect("failed to install CTRL+C handler");
    eprintln!("Shutting down gracefully...");
}
