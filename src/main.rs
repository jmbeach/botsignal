use clap::{Parser, Subcommand};
use claudewatch::models::*;
use std::io::Read;
use std::sync::{Arc, Mutex};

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
    SessionRemove,
    /// Send a notification (reads hook JSON from stdin)
    Notify {
        /// tmux pane ID (e.g. %42)
        tmux_pane: Option<String>,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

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

            let req = SessionAddRequest {
                session_id: payload.session_id,
                transcript_path: payload.transcript_path,
                cwd: payload.cwd,
                permission_mode: payload.permission_mode,
                tmux_pane,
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
        Commands::SessionRemove => {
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
        Commands::Notify { tmux_pane } => {
            let mut input = String::new();
            if let Err(e) = std::io::stdin().read_to_string(&mut input) {
                eprintln!("Error: failed to read from stdin: {}", e);
                std::process::exit(1);
            }
            let mut req: NotifyRequest = match serde_json::from_str(&input) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Error: invalid hook JSON: {}", e);
                    std::process::exit(1);
                }
            };
            req.tmux_pane = tmux_pane;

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
