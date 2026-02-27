## 1. Project Setup

- [ ] 1.1 Initialize Rust project with `cargo init` and set up Cargo.toml with dependencies (axum, tokio, serde, serde_json, reqwest with blocking feature, clap)
- [ ] 1.2 Define the data model structs: Session, HookPayload, NotificationPayload, and the shared AppState (Arc<Mutex<HashMap>>)

## 2. CLI Parsing

- [ ] 2.1 Implement CLI subcommand parsing with clap: `start`, `session-add <tmux_pane>`, `session-remove`
- [ ] 2.2 Implement stdin JSON reading for `session-add` and `session-remove` subcommands
- [ ] 2.3 Implement HTTP POST forwarding from CLI subcommands to daemon (using reqwest blocking client, respecting CLAUDEWATCH_PORT)

## 3. Daemon Core

- [ ] 3.1 Implement `claudewatch start` — launch axum HTTP server on configurable port (default 3456, CLAUDEWATCH_PORT env var)
- [ ] 3.2 Implement graceful shutdown on SIGINT/SIGTERM using tokio signal handling

## 4. Session Management Endpoints

- [ ] 4.1 Implement `POST /session-add` handler — parse JSON body, store/update session in AppState
- [ ] 4.2 Implement `POST /session-remove` handler — remove session from AppState (idempotent)
- [ ] 4.3 Implement `GET /status` handler — return `{"claudes": [...]}` with all active sessions

## 5. Notifications Endpoint

- [ ] 5.1 Implement `POST /notify` handler — parse notification payload and store associated with session_id

## 6. Tmux Scanning

- [ ] 6.1 Implement tmux pane scanning on startup — run `tmux list-panes -a -F "#{pane_id} #{pane_current_command}"`, filter for `claude`, add detected sessions to AppState
- [ ] 6.2 Handle tmux-not-available case gracefully (log warning, continue with empty state)

## 7. Documentation

- [ ] 7.1 Create README.md with project overview, installation instructions, usage examples, and API reference
- [ ] 7.2 Create docs/Endpoints.md with all REST endpoints, request/response schemas, and examples; link to it from README.md
- [ ] 7.3 Document how to wire up Claude Code hooks (SessionStart, SessionEnd, Notification) to call claudewatch CLI subcommands, including example ~/.claude/settings.json configuration

## 8. Testing

- [ ] 8.1 Add unit tests for data model serialization/deserialization
- [ ] 8.2 Add integration tests for session-add, session-remove, and status endpoints
- [ ] 8.3 Add integration test for notify endpoint
- [ ] 8.4 Add test for CLI stdin parsing and argument handling
