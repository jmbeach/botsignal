use botsignal::models::*;
use clap::{Parser, Subcommand};
use std::io::Read;
use std::sync::{Arc, Mutex};
use tracing_subscriber::EnvFilter;

// @spec CLI-002
#[derive(Parser)]
#[command(name = "botsignal", about = "Monitor Claude Code sessions")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

// @spec CLI-001, CLI-009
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
    /// Debug utilities
    Debug {
        #[command(subcommand)]
        command: DebugCommands,
    },
}

#[derive(Subcommand)]
enum DebugCommands {
    /// Enumerate claude processes visible to sysinfo and print what was found
    GetClaudeProcesses,
}

/// Load API key and bind address from settings for CLI subcommands.
/// Precedence for API key: BOTSIGNAL_API_KEY env var > config file > auto-generate.
// @spec CLI-025, CLI-026, AUTH-019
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

// @spec DAEMON-001, DAEMON-002, DAEMON-003, DAEMON-004, DAEMON-005, DAEMON-006, DAEMON-007, DAEMON-008, DAEMON-009, DAEMON-010, DAEMON-011, AUTH-008, AUTH-009, AUTH-020, CLI-003, CLI-004, CLI-005, CLI-006, CLI-007, CLI-008, CLI-010, CLI-011, CLI-012, CLI-013, CLI-014, CLI-021, CLI-022, CLI-023, CLI-024, CLI-027, CLI-029, CLI-030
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

            // Installed before the bind, so a reachable daemon always drains.
            // @spec DAEMON-016, DAEMON-017
            let stop_signals = botsignal::daemon::report_failure(
                "could not install signal handlers",
                botsignal::daemon::StopSignals::install(),
                &mut std::io::stderr(),
            )
            .unwrap_or_else(|status| std::process::exit(status));

            let listener = match tokio::net::TcpListener::bind(&addr).await {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("Error: could not bind to {}: {}", addr, e);
                    std::process::exit(1);
                }
            };

            // @spec DAEMON-013, DAEMON-014, DAEMON-015, DAEMON-018
            let served = axum::serve(listener, app)
                .with_graceful_shutdown(stop_signals.received())
                .await;
            botsignal::daemon::report_failure("server failed", served, &mut std::io::stderr())
                .unwrap_or_else(|status| std::process::exit(status));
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
                pid: botsignal::process_discovery::find_claude_ancestor(),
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
                        eprintln!("Error: navigate failed with status {}", resp.status());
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
        Commands::Debug { command } => match command {
            DebugCommands::GetClaudeProcesses => {
                use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};
                let sys = System::new_with_specifics(
                    RefreshKind::nothing().with_processes(
                        ProcessRefreshKind::nothing()
                            .with_cwd(UpdateKind::Always)
                            .with_exe(UpdateKind::Always)
                            .with_cmd(UpdateKind::Always),
                    ),
                );
                let total = sys.processes().len();
                println!("sysinfo found {} total processes", total);
                println!();

                let matched = botsignal::process_discovery::enumerate_claude_processes();
                let print_process = |p: &sysinfo::Process| {
                    let name = p.name().to_string_lossy().into_owned();
                    let exe = p
                        .exe()
                        .map(|e| e.display().to_string())
                        .unwrap_or_else(|| "<none>".into());
                    let cmd: Vec<String> = p
                        .cmd()
                        .iter()
                        .map(|s| s.to_string_lossy().into_owned())
                        .collect();
                    let cwd = p
                        .cwd()
                        .map(|c| c.display().to_string())
                        .unwrap_or_else(|| "<none>".into());
                    let parent = p
                        .parent()
                        .map(|pp| pp.as_u32().to_string())
                        .unwrap_or_else(|| "<none>".into());
                    println!(
                        "  pid={}  parent={}  name={:?}",
                        p.pid().as_u32(),
                        parent,
                        name
                    );
                    println!("  exe={:?}", exe);
                    println!("  cmd={:?}", cmd);
                    println!("  cwd={:?}", cwd);
                    println!();
                };

                if matched.is_empty() {
                    println!("No claude processes found by enumerate_claude_processes().");
                    println!();
                    println!("Scanning all processes for anything named 'claude':");
                    for p in sys.processes().values() {
                        let name = p.name().to_string_lossy().into_owned();
                        let exe = p
                            .exe()
                            .map(|e| e.display().to_string())
                            .unwrap_or_else(|| "<none>".into());
                        let cmd0 = p
                            .cmd()
                            .first()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "<none>".into());
                        if name.contains("claude")
                            || exe.contains("claude")
                            || cmd0.contains("claude")
                        {
                            print_process(p);
                        }
                    }
                } else {
                    println!("Found {} claude process(es):", matched.len());
                    println!();
                    for info in &matched {
                        if let Some(p) = sys.process(sysinfo::Pid::from_u32(info.pid)) {
                            print_process(p);
                        }
                    }
                }
            }
        },
    }
}
