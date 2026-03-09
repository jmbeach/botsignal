## Context

Claudewatch sends macOS desktop notifications when Claude sessions need attention (permission prompts, task completion). Currently, clicking a notification does nothing — the user must manually navigate to the correct tmux pane. The `tmux_pane` ID is already tracked per session and resolved to session/window context in the `/notify` handler.

The current notification system uses the `mac-notification-sys` crate, which wraps `NSUserNotification`. This crate does not support click callbacks or actions.

## Goals / Non-Goals

**Goals:**
- Clicking a claudewatch notification focuses the correct tmux pane (switches session, selects window, selects pane)
- Clicking also activates the user's terminal application (Ghostty, iTerm2, Terminal, etc.)
- For non-tmux users, clicking a notification activates their terminal application
- Minimal changes to the existing notification flow

**Non-Goals:**
- Supporting non-macOS platforms
- Rich notification actions (buttons, reply fields)
- Handling cases where the tmux pane no longer exists at click time (best-effort)

## Decisions

### Decision 1: Use `alerter_rs` instead of `mac-notification-sys`

**Choice**: Replace `mac-notification-sys` with `alerter_rs` (`{ git = "https://github.com/jmbeach/alerter_rs.git" }`).

**Rationale**: `alerter_rs` wraps the `alerter` macOS notification tool, compiling it from source at build time and embedding the binary. No external tool install is needed. Notifications return an `AlerterResponse` with `activation_type` — when the user clicks the notification body, it returns `@CONTENTCLICKED`, which we can detect and act on.

**Alternatives considered**:
- **`terminal-notifier`**: Supports `-execute` for click actions, but requires users to `brew install` it separately. `alerter_rs` embeds the binary — zero external dependencies.
- **`mac-notification-sys`**: Current choice, but does not support click callbacks at all.
- **Native `UNUserNotificationCenter` via Rust FFI**: Maximum control but significant implementation effort.

### Decision 2: Single polling thread for all notification handles

**Choice**: Use `Alerter::send_async()` to send notifications non-blocking. Store each `NotificationHandle` (along with its pane_id and terminal_app context) in a shared `Vec` protected by a `Mutex`. A single dedicated thread (spawned once at daemon startup via `std::thread::spawn`) polls all handles in a loop using `try_wait()`, sleeping briefly (~100ms) between iterations. When a handle returns `@CONTENTCLICKED`, the thread executes the focus action and removes it from the list.

**Rationale**: One polling thread is simpler and more resource-efficient than spawning a blocking task per notification. The pattern matches the `alerter_rs` docs for managing multiple concurrent notifications. The `/notify` endpoint just pushes a handle onto the vec and returns immediately.

### Decision 3: Focus command uses `tmux select-pane`

**Choice**: On click, run: `tmux select-window -t <pane_id> && tmux select-pane -t <pane_id>` via `std::process::Command`.

**Rationale**: `select-window` with a pane target auto-selects the window containing that pane. `select-pane` then focuses the specific pane. This two-step approach handles multi-pane windows correctly.

### Decision 4: Add `focus_tmux_pane` helper to `tmux.rs`

**Choice**: Add a `focus_tmux_pane(pane_id: &str)` function that executes the tmux commands to focus a pane. Called from the click-handler task.

**Rationale**: Keeps tmux logic centralized in `tmux.rs`.

### Decision 5: Configurable terminal app via config file and env var

**Choice**: Support a settings file at `~/.config/claudewatch/settings.toml` with a `terminal` key. Also support the `CLAUDEWATCH_TERMINAL` environment variable as an override. Precedence: env var > config file > default (`"Terminal"`).

**Config file format**:
```toml
terminal = "Ghostty"
```

**Rationale**: Users run different terminal apps (Ghostty, iTerm2, Alacritty, Kitty, WezTerm, Terminal.app). There's no reliable way to auto-detect which terminal owns a tmux session. A config file at `~/.config/claudewatch/settings.toml` is the standard XDG-style location and only needs to be set once. The env var override is useful for per-session or CI overrides. Even for tmux users, the terminal app must be activated first — tmux commands select panes within tmux but don't raise the terminal window.

### Decision 6: Modify `Notifier` trait for async click handling

**Choice**: Change `Notifier::send` to accept an optional `pane_id: Option<&str>` and the configured terminal app name. The `MacNotifier` implementation handles the full flow: send via alerter, spawn click-handler task.

**Rationale**: The notifier owns the full notification lifecycle — send, detect click, execute action. This keeps the route handler simple.

## Risks / Trade-offs

- **Swift toolchain required at build time**: `alerter_rs` compiles the alerter binary from Swift source during `cargo build`. Xcode Command Line Tools must be installed. → Acceptable for a macOS-only tool.
- **Pane may be gone by click time**: If the tmux pane was closed between notification send and click, the tmux command will fail silently. → Acceptable; best-effort is fine.
- **Polling thread always running**: The polling thread runs for the daemon's lifetime, sleeping 100ms between polls even when no notifications are active. → Negligible overhead.
- **Breaking `Notifier` trait**: Adding parameters changes the trait signature. → All implementations are internal (`MacNotifier`, `NoopNotifier`), so this is safe to change.
