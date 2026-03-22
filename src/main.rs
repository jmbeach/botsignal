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
    /// Navigate to a Claude session's tmux pane
    Navigate {
        /// Session ID to navigate to
        #[arg(long)]
        session_id: String,
    },
    /// Generate or regenerate an API key (stored as `api_key` in ~/.config/claudewatch/settings.toml)
    Keygen,
}

fn truncate_message(s: &str, max: usize) -> String {
    if s.len() > max {
        let truncated: String = s.chars().take(max - 3).collect();
        format!("{truncated}...")
    } else {
        s.to_string()
    }
}

/// Load API key and bind address from settings for CLI subcommands.
/// Precedence for API key: CLAUDEWATCH_API_KEY env var > config file > auto-generate.
fn load_client_config() -> (String, String) {
    let config_path = claudewatch::settings::config_path();
    let api_key = if let Ok(val) = std::env::var("CLAUDEWATCH_API_KEY") {
        if !val.is_empty() {
            val
        } else {
            claudewatch::settings::ensure_api_key(&config_path)
        }
    } else {
        claudewatch::settings::ensure_api_key(&config_path)
    };
    let bind_addr = claudewatch::settings::get_bind_address(&config_path, None);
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
            claudewatch::state_poller::spawn_state_poller(state.clone());

            let config_path = claudewatch::settings::config_path();
            let had_key = claudewatch::settings::load_settings(&config_path)
                .api_key
                .is_some();
            let api_key = claudewatch::settings::ensure_api_key(&config_path);
            if !had_key {
                eprintln!("Generated new API key: {}", api_key);
            }

            if let Err(msg) = claudewatch::settings::check_config_permissions(&config_path) {
                eprintln!("Error: {}", msg);
                std::process::exit(1);
            }

            let bind_addr = claudewatch::settings::get_bind_address(&config_path, None);
            let app = claudewatch::build_authenticated_router(state, &api_key);
            let port = claudewatch::get_port();
            let addr = format!("{}:{}", bind_addr, port);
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
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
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

            let port = claudewatch::get_port();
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
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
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

            let port = claudewatch::get_port();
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
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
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

            // Detect hook type and map fields to a NotifyRequest
            let hook_event = raw.get("hook_event_name").and_then(|v| v.as_str());
            let req = match hook_event {
                Some("Stop") => {
                    let session_id =
                        raw["session_id"].as_str().unwrap_or("unknown").to_string();
                    let last_msg = raw
                        .get("last_assistant_message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Task completed");
                    let message = truncate_message(last_msg, 200);
                    NotifyRequest {
                        session_id,
                        title: "Claude finished".to_string(),
                        message,
                        notification_type: Some("stop".to_string()),
                        tmux_pane,
                    }
                }
                Some("PreToolUse") => {
                    let tool_name = raw
                        .get("tool_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if tool_name != "AskUserQuestion" {
                        // Only AskUserQuestion needs a notification; exit silently for others
                        return;
                    }
                    let session_id =
                        raw["session_id"].as_str().unwrap_or("unknown").to_string();
                    let question = raw
                        .get("tool_input")
                        .and_then(|v| v.get("question"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Claude has a question");
                    let message = truncate_message(question, 200);
                    NotifyRequest {
                        session_id,
                        title: "Claude has a question".to_string(),
                        message,
                        notification_type: None,
                        tmux_pane,
                    }
                }
                _ => {
                    let mut req: NotifyRequest = match serde_json::from_value(raw) {
                        Ok(r) => r,
                        Err(e) => {
                            eprintln!("Error: invalid hook JSON: {}", e);
                            std::process::exit(1);
                        }
                    };
                    req.tmux_pane = tmux_pane;
                    req
                }
            };

            let port = claudewatch::get_port();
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
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Navigate { session_id } => {
            let (api_key, bind_addr) = load_client_config();

            let port = claudewatch::get_port();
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
                    eprintln!("Error: could not connect to claudewatch daemon: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Commands::Keygen => {
            let config_path = claudewatch::settings::config_path();
            let key = claudewatch::settings::regenerate_api_key(&config_path);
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
