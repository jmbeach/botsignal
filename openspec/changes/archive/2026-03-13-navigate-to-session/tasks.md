## 1. API Endpoint

- [x] 1.1 Add `NavigateRequest` struct with `session_id: String` field in `src/routes.rs`
- [x] 1.2 Implement `navigate` handler in `src/routes.rs` — look up session, clone data, drop lock, call `activate_terminal()` and `focus_tmux_pane()`, return 200/404/422
- [x] 1.3 Register `POST /navigate` route in `src/lib.rs` router

## 2. CLI Subcommand

- [x] 2.1 Add `Navigate { session_id: String }` variant to the CLI enum in `src/main.rs`
- [x] 2.2 Implement the `Navigate` command handler — send authenticated `POST /navigate` to the daemon, handle success/error responses

## 3. Tests

- [x] 3.1 Add integration test for successful navigation (session exists with tmux pane, verify 200 and correct tmux commands recorded)
- [x] 3.2 Add integration test for session not found (verify 404)
- [x] 3.3 Add integration test for session without tmux pane (verify 422)
