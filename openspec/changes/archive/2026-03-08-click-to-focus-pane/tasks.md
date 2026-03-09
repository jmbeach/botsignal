## 1. Add tmux focus helper

- [ ] 1.1 Add `focus_tmux_pane(pane_id: &str)` to `src/tmux.rs` that runs `tmux select-window -t <pane_id>` and `tmux select-pane -t <pane_id>` via `std::process::Command`
- [ ] 1.2 Add a test for `focus_tmux_pane` verifying the correct commands are constructed

## 2. Add terminal app configuration

- [ ] 2.1 Add `toml` dependency to `Cargo.toml`
- [ ] 2.2 Add a `Settings` struct and `load_settings()` function that reads `~/.config/claudewatch/settings.toml`, parsing the `terminal` key. The file is optional (missing file is not an error; malformed file logs a warning).
- [ ] 2.3 Add `get_terminal_app()` function that resolves the terminal app name with precedence: `CLAUDEWATCH_TERMINAL` env var > config file `terminal` key > default `"Terminal"`. Store result on `State`.
- [ ] 2.4 Add `activate_terminal(app_name: &str)` helper that runs `open -a <app_name>` via `std::process::Command`
- [ ] 2.5 Add tests for settings loading: missing file returns default, valid file returns configured value, env var overrides file

## 3. Replace mac-notification-sys with alerter_rs

- [ ] 3.1 Replace `mac-notification-sys` with `alerter_rs = { git = "https://github.com/jmbeach/alerter_rs.git" }` in `Cargo.toml`
- [ ] 3.2 Create a `PendingNotification` struct that holds a `NotificationHandle`, optional `pane_id: String`, and `terminal_app: String`
- [ ] 3.3 Create a `NotificationPoller` that owns a `Arc<Mutex<Vec<PendingNotification>>>` and spawns a single `std::thread::spawn` polling thread at daemon startup. The thread loops, calling `try_wait()` on each handle, executing focus actions on `@CONTENTCLICKED`, and sleeping ~100ms between iterations.
- [ ] 3.4 Update `Notifier` trait in `src/models.rs`: change `send` to accept `pane_id: Option<&str>` and `terminal_app: &str`, and push a `PendingNotification` onto the shared vec
- [ ] 3.5 Replace `MacNotifier` implementation: use `Alerter::send_async()` and push the handle + context into the poller's vec
- [ ] 3.6 Update `NoopNotifier` to match the new trait signature

## 4. Wire click action into notify route

- [ ] 4.1 Store the `NotificationPoller`'s handle vec on `State` so the notifier can push to it
- [ ] 4.2 In `src/routes.rs` `notify` handler, pass `req.tmux_pane` and the configured terminal app name to `notifier.send`
- [ ] 4.3 Update existing notify tests to verify pane_id and terminal_app are passed through

## 5. Cleanup

- [ ] 5.1 Remove unused `mac-notification-sys` references from the codebase
- [ ] 5.2 Verify `cargo build` and `cargo test` pass
