## 1. Dependencies and Models

- [ ] 1.1 Add `mac-notification-sys` crate to Cargo.toml dependencies
- [ ] 1.2 Add `NotifyRequest` struct to `src/models.rs` with fields: `session_id`, `message`, `title`, `notification_type`, `tmux_pane` (Option)

## 2. TMUX Context Resolution

- [ ] 2.1 Add `TmuxContext` struct to `src/tmux.rs` with fields `session_name: String` and `window_name: String`
- [ ] 2.2 Add `resolve_tmux_context(pane_id: &str) -> Option<TmuxContext>` function to `src/tmux.rs` that makes a single `tmux display-message -p -t <pane_id> "#{session_name} #{window_name}"` call and parses both values

## 3. Notify Endpoint

- [ ] 3.1 Add `notify` route handler in `src/routes.rs` that accepts `Json<NotifyRequest>`, resolves tmux context from the request's `tmux_pane` on-demand, sends macOS notification, returns 200
- [ ] 3.2 Format notification: title from `title`, subtitle from resolved tmux context (`{session_name} [{window_name}]` or session name only or none), body from `message`
- [ ] 3.3 Register `POST /notify` route in `src/lib.rs` router

## 4. CLI Notify Command

- [ ] 4.1 Add `Notify` variant to `Commands` enum in `src/main.rs` with optional `tmux_pane: Option<String>` argument
- [ ] 4.2 Implement `Notify` command handler: read stdin, parse hook JSON, add `tmux_pane` from CLI argument, POST to `/notify`

## 5. Tests

- [ ] 5.1 Add integration test for `POST /notify` with `tmux_pane` in the request
- [ ] 5.2 Add integration test for `POST /notify` without `tmux_pane`
- [ ] 5.3 Add integration test for `POST /notify` with missing required fields (expect 422)
- [ ] 5.4 Add CLI test for `claudewatch notify %42` with stdin JSON
- [ ] 5.5 Add CLI test for `claudewatch notify` when daemon is not running

## 6. Endpoint Documentation

- [ ] 6.1 Add `POST /notify` section to `docs/Endpoints.md` with request body table (`session_id`, `message`, `title`, `notification_type`, `tmux_pane`), response codes (200, 422), and curl example

## 7. CLI Documentation

- [ ] 7.1 Add `claudewatch notify` usage example to the Quick Start section of `README.md`
- [ ] 7.2 Add `POST /notify` row to the API Reference table in `README.md`

## 8. Hook Documentation

- [ ] 8.1 Add `Notification` hook event to the hook events table in `docs/HookSetup.md`
- [ ] 8.2 Add `Notification` entry to the hooks config JSON example in `docs/HookSetup.md` showing `claudewatch notify $TMUX_PANE`
- [ ] 8.3 Add example of the Notification hook stdin JSON payload to `docs/HookSetup.md`
- [ ] 8.4 Document valid `notification_type` values in `docs/HookSetup.md`
