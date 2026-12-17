---
parent: high-level-design
prefix: PLAT
---

# Platform

## Context and Current State

This segment is the only place in the daemon that talks to the operating system's window manager, desktop notification service, or tmux. Everything above it — routes, state, the CLI — reaches the OS through one trait, `Platform`, held as `Arc<dyn Platform>` on `State`. Two real implementations exist (`src/platform/macos.rs`, `src/platform/linux.rs`), selected at compile time, plus `NoopPlatform` (`src/platform/mod.rs`) for every other target and for tests.

The segment carries the HLD's click-to-focus promise end to end: send a native notification, notice when the user clicks it, bring the terminal application forward, and drive tmux to the right pane. It also answers the inverse question — "is the user already looking at this pane?" — which the notifications segment uses to decide whether to send at all.

Alongside the trait implementations, `src/tmux.rs` holds the genuinely cross-platform pieces both backends share: the `CommandRunner` abstraction, pane-ID and app-name validation, the focus sequence, and the three-flag focus check. `src/icon.rs` materializes the bundled logo on disk because both notification backends want a file path rather than bytes.

## The Platform trait and compile-time selection

| Method | Contract |
|---|---|
| `check_prerequisites(&self)` | Warn about missing OS capabilities at daemon startup. No return value; never fatal. |
| `send_notification(title, subtitle, message, session_id, pane_id, terminal_app, sound)` | Deliver one desktop notification and retain whatever state is needed to handle a later click. No return value — delivery failure is logged, not reported. |
| `run_poll_loop(&self)` | Long-running click handler, spawned on a dedicated OS thread by `State::default()`. |
| `navigate_to_pane(app_name, pane_id) -> io::Result<()>` | Activate the terminal and focus the pane on demand (the `/navigate` route). |
| `should_suppress_notification(tmux_pane, terminal_app) -> bool` | True when the user is already looking at this pane. |

`DefaultPlatform` resolves via `cfg(target_os)`: `MacPlatform` on macOS, `LinuxPlatform` on Linux, `NoopPlatform` elsewhere. `NoopPlatform` is compiled unconditionally so tests can construct a `State` with no OS side effects at all; its contract is that every method is a genuine no-op — notably `should_suppress_notification` returns `false`, so a Noop build never *suppresses* a notification it would otherwise be asked about.

Each implementation owns its own working state. `State` holds no pending-notification list, no D-Bus IDs, no command runner and no activator — only `platform: Arc<dyn Platform>`. `MacPlatform` keeps `Arc<Mutex<VecDeque<InternalPendingNotification>>>` plus a `CommandRunner`; `LinuxPlatform` keeps a `NotificationMode` enum holding either the real D-Bus id map and mpsc channel pair or a recording buffer. `window_count` is deliberately *not* on the trait: it is a private method on `LinuxPlatform` and a free function `ax_window_count` on macOS, because only each backend's own suppression rule consumes it.

## macOS implementation

Notifications go through the `alerter` binary wrapper (`alerter_rs`). Each send first calls `Alerter::remove(session_id)` to dismiss any live notification and drops that session's entries from the pending queue, then builds a notification with `group(session_id)` — the group is what lets Notification Center replace rather than stack. Subtitle is a first-class field; the icon comes from `ensure_icon_on_disk`. The `sound` argument is passed through as an NSSound name unless it is literally `"none"`. On success the handle is pushed onto the pending queue, which is capped at `MAX_PENDING = 100` by dropping the oldest entry first.

`run_poll_loop` never returns. Each iteration:

1. Snapshot `frontmost_pid()` **before** anything else. This ordering is load-bearing: clicking a notification deactivates the terminal, so a PID read after the click would always report "not frontmost".
2. Under the pending lock, `try_wait()` each handle. `Ok(Some(resp))` means the notification is finished — the click counts as a focus request only when `activation_type == "@CONTENTCLICKED"`, so dismissals and action buttons do not steal focus. `Ok(None)` stays pending.
3. With the lock released, for each focus request: resolve the terminal PID (skip if the app is not running), re-run the suppression decision using the snapshotted PID, and if not suppressed call `activate_terminal` then `focus_tmux_pane`.
4. Sleep 100 ms when work is outstanding, 500 ms when idle.

The suppression re-check at click time is a second, independent evaluation of the same rule the notification route already ran at send time — the window may have moved in between.

`activate_terminal` validates the app name (rejecting empty names and names starting with `-`, which `open -a` would read as flags), raises the window through the Accessibility API, then runs `open -a <app>` through the injected `CommandRunner` — `open` is what moves the user across Spaces. It synthesizes a title-bar click *only* when the terminal was already frontmost in the snapshot; if it was not, the activation was a Space switch and the synthetic click is unnecessary and can land on the wrong window.

The suppression decision itself (`should_suppress_notification_internal`) is a pure function of four inputs, evaluated in order: not frontmost → don't suppress; not on the current Space → don't suppress; with a tmux pane → the pane's focus state; without one → suppress only when the app has exactly one window. Space membership comes from `CGWindowListCopyWindowInfo`; window count from `kAXWindowsAttribute`. Accessibility permission is requested at startup with a prompting `AXIsProcessTrustedWithOptions` call, warned about when denied, and never fatal.

## Linux implementation

Notifications go over D-Bus via `notify-rust`. Content maps as: `title` → summary, `message` → body, and when a subtitle is present the body becomes `"{subtitle}\n{message}"` — X11 notification servers have no subtitle field, so it is folded in. The application name is always `"botsignal"`. Exactly one action is registered, `("focus", "Focus")`; unlike macOS there is no notion of a body click, so the user must press the action button.

Replacement works by reusing the D-Bus notification id: ids are recorded per session in `pending_ids`, and a prior id is passed to `notification.id(id)` so the server updates in place. Sound is richer than on macOS: `"none"` becomes a `SuppressSound(true)` hint, a value starting with `/` becomes `SoundFile`, `"default"` becomes the named sound `message-new-instant`, and anything else is used as a `SoundName`.

Click delivery is push-based rather than polled. Each successful send spawns a detached thread blocked in `wait_for_action`; when the action is `"focus"` it `try_send`s an `ActionEvent { pane_id, terminal_app }` onto a bounded (256) mpsc channel. `run_poll_loop` drains that channel on a flat 100 ms tick, re-checks suppression, and then activates the window and focuses the pane. The loop exits when the channel disconnects — the only implementation with a termination condition.

All window interaction goes through `xdotool`, invoked via the injected `CommandRunner`: `xdotool search --class <wm_class>` to find windows (first stdout line wins), `xdotool windowactivate <id>` to raise, and `xdotool getactivewindow getwindowclassname` to identify the frontmost app. Terminal app names map to WM_CLASS through a small table — Ghostty→`ghostty`, Alacritty→`Alacritty`, kitty→`kitty`, WezTerm→`org.wezfurlong.wezterm`, iTerm2→`iTerm2` — with unknown names passed through unchanged. The startup prerequisite check is `which xdotool`, warning (never failing) when the lookup errors.

`LinuxPlatform` also carries a `Recording` mode: `send_notification` appends a `SentNotification { summary, body, app_name }` instead of touching D-Bus, and `run_poll_loop` returns immediately. This is what makes notification content assertable on a build machine with no display server.

## Cross-platform tmux utilities

`src/tmux.rs` is shared by both backends and contains no OS-specific code.

- `CommandRunner` — the injection seam for every subprocess. `run` converts a non-zero exit into an `io::Error`; `run_with_output` returns the raw `Output` without status conversion. `RealCommandRunner` and `NoopCommandRunner` are the two shipped impls.
- `validate_pane_id` — accepts only `%<digits>`; the guard against a pane ID reaching a shell argument list as anything else.
- `validate_app_name` — rejects empty names and leading `-`.
- `focus_tmux_pane` — validate, then `switch-client`, `select-window`, `select-pane`, all targeting the pane ID, aborting on the first failure.
- `is_pane_focused` — one `tmux display-message -p -t <pane> "#{session_attached} #{window_active} #{pane_active}"`; focused only when the output splits into exactly three parts that are all `1`. Any failure returns `false`, which for suppression means "send the notification".
- `resolve_tmux_context` / `build_pane_pid_map` — pane→names and pane-shell-PID→pane-ID lookups used by registration and discovery.

## Platform asymmetries

The two backends are not feature-equivalent, and the gaps are not accidental in the same way. Recorded here as a first-class list because every one of them is a place where a bug reproduces on one OS only.

**macOS has, Linux lacks:** Space/virtual-desktop awareness (Linux suppression ignores workspaces entirely); an accessibility permission check with a user prompt; the frontmost-PID snapshot taken *before* the click is observed (Linux computes frontmost lazily, after focus has already moved); `validate_app_name` on the activation path; the synthetic title-bar click gated on already-being-active; a bounded pending queue with per-session cleanup on re-notify; an adaptive poll interval; explicit dismissal of the prior notification; a click-type distinction (`@CONTENTCLICKED` versus a dismissal); unit tests; and subtitle as a distinct notification field.

**Linux has, macOS lacks:** a recording mode with assertable notification content; a command log and structured prerequisite warnings; *all* OS interaction routed through the injected `CommandRunner` (macOS calls NSWorkspace and the AX API directly and is therefore not fakeable); push-based click delivery; a poll-loop exit condition; and rich sound handling (file paths, suppress hints, named defaults) against macOS's single `"none"` special case.

**Divergent behavior for the same decision:** suppression evaluates frontmost → Space → pane/window-count on macOS but pane → frontmost (or frontmost → count) on Linux, so the cheap check comes first on different sides. Replacement is active on macOS (dismiss, then send into the same group) and passive on Linux (reuse the id, which silently creates a fresh notification if the server has expired it). Window-count failures reach the same never-suppress outcome from different causes on each platform, and neither surfaces past the startup warning.

## Segment boundaries

- **notifications** owns *when* to notify: the `/notify` contract, the dedup policy, sound resolution from settings, and the suppression policy (that a focused pane suppresses at all). This segment owns each OS's mechanics for carrying those policies out — how a notification is replaced, what "frontmost" means, how a pane's focus is measured.
- **cli** and **daemon** own *when* platform entry points are called: `check_prerequisites` at startup, `navigate_to_pane` from the `/navigate` route and the `navigate` subcommand.
- **session-registry** owns `Session`, including `tmux_pane` and `terminal_app`; this segment consumes them as opaque arguments and resolves the `"tmux"` sentinel nowhere — that filtering happens in the routes.
- **discovery** owns terminal-app detection and pane→session matching; this segment owns the WM_CLASS mapping that turns a detected app name into something `xdotool` can search for.
- **settings** owns the `sound` and `terminal` config keys; this segment interprets the resolved `sound` string per OS.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|---|---|---|---|
| OS abstraction shape | One `Platform` trait, five methods, selected by `cfg(target_os)` | A portable notification crate; runtime dispatch on a detected OS | Click-to-focus needs AppKit/Accessibility on macOS and xdotool on X11, well past what a portable crate offers. Compile-time selection keeps each backend's dependencies out of the other's build. |
| Where platform state lives | Inside each implementation; `State` holds only `Arc<dyn Platform>` | Pending queues and command runners as `State` fields | The queue shape differs per OS (VecDeque of handles versus a D-Bus id map plus channel); hoisting them into `State` forces the union of both onto every build and leaks OS detail into the state layer. |
| `window_count` placement | Per-implementation, off the trait | A sixth trait method | Only each backend's own suppression rule reads it, and the failure semantics differ; a shared signature would imply a shared contract that does not exist. |
| `NoopPlatform` availability | Compiled on all targets, never `cfg`-gated | Test-only behind `#[cfg(test)]` | Integration tests build the real crate and need a platform with no side effects; it doubles as the unsupported-target fallback. |
| Noop suppression result | `false` (never suppress) | `true` | A no-op platform must not *silence* anything — its contract is "does nothing", and returning `true` would make it change delivery behavior. |
| macOS click detection | Poll `try_wait()` on retained handles | Blocking wait per notification | [inferred] `alerter` hands back a child process per notification; one loop reaping many handles avoids a thread per notification, which is exactly the cost the Linux side pays. |
| macOS PID snapshot timing | Before `try_wait` | At the moment the click is handled | The click itself deactivates the terminal, so a later read reports "not frontmost" unconditionally and the title-bar-click gate would never fire. |
| Title-bar click gating | Only when the terminal was already frontmost | Always click | [inferred] When the terminal was not frontmost, `open -a` performed a Space switch and the window is already forward; a synthetic click then risks landing on whatever is under the cursor. |
| macOS pending queue bound | `MAX_PENDING = 100`, drop oldest | Unbounded; drop newest | [inferred] A notification nobody clicks holds a live child process; a bound caps the leak, and the newest notification is the one most likely to still be on screen. |
| macOS poll cadence | Adaptive 100 ms busy / 500 ms idle | Flat interval | [inferred] The loop runs forever; the idle case is overwhelmingly common and 2 Hz is cheap, while a pending click wants sub-frame latency. |
| Linux click delivery | Thread per notification blocked in `wait_for_action`, forwarding over mpsc | Poll a D-Bus signal loop | `notify-rust`'s action API is blocking-per-handle; the channel converts it back into something one loop can drain. |
| Linux replacement | Reuse the stored D-Bus id | Explicitly close, then send | [inferred] Server-side replacement is the freedesktop-native mechanism and avoids the visible flicker of a close-then-show. |
| Suppression evaluated twice | At send time (route) and again at click time (poll loop) | Once, at send time | The two answer different questions: whether to bother notifying, and whether a click still needs focus work. State changes in between. |
| Subtitle on Linux | Folded into the body as `"{subtitle}\n{message}"` | Dropped | Freedesktop notifications have summary and body only; folding preserves the session identifier that makes a notification actionable. |
| `sound` as `Option<&str>` on the trait | Yes, interpretation left to the backend | A shared enum | [inferred] The meaningful values differ per OS (NSSound names versus file paths and freedesktop hints); a shared enum would have to be the union and would still need per-OS interpretation. |
| tmux focus as three commands | `switch-client`, `select-window`, `select-pane`, abort on first error | One combined invocation | tmux has no single command that moves client, window and pane together; the sequence is the only way to land on a pane in a detached session. |
| tmux failure semantics | `is_pane_focused` returns `false` on every error | Return `Option`/propagate | A missing answer must not silence a notification — the user-visible cost of a spurious notification is far below that of a missed one. |
| Dependency gating | macOS crates and `notify-rust` behind `[target.'cfg(target_os = …)'.dependencies]` | Optional features | [inferred] The right backend is a property of the target, not a user choice; target tables make it automatic and keep AppKit off Linux CI. |

## Open Questions & Future Decisions

1. **Should fail-open versus fail-closed be a stated policy?** Today it varies by call: `has_window_on_current_space` fails toward *suppressing* (returns `true` on a null window list) while `ax_window_count` and `find_app_pid` fail toward *notifying*. Both directions are defensible; neither is written down, so the next reader cannot tell which was intended.
2. **Should `NoopPlatform` warn at startup on an unsupported target?** A Windows or BSD build currently produces a daemon that silently never notifies.
3. **Is `window_count == 1` the right non-tmux rule?** A user with two terminal windows never gets a suppressed notification, however obviously they are looking at the session.

### Deferred

1. **Wayland support.** All Linux window inspection is `xdotool`, i.e. X11. Under Wayland `is_terminal_frontmost` returns `false` (suppression never fires) and activation silently fails. The HLD lists this as a non-goal; revisiting it means a second Linux activation strategy, not a patch to this one.
2. **Bounding Linux click threads.** The macOS `MAX_PENDING` equivalent does not exist on Linux; the fix is queued rather than attempted, since it interacts with how `notify-rust` handles cancellation.

## Technical Debt & Inconsistencies

- `RecordingCommandRunner` wraps the command runner in **all** Linux modes, including production, appending every executed command to a `Vec` that nothing ever drains — a real memory leak proportional to daemon uptime. It also uses bare `.unwrap()` on its lock, unlike every other lock site in the crate.
- `pending_ids` on Linux never shrinks; it accumulates one entry per session id for the daemon's lifetime.
- One detached thread per Linux notification, blocked in `wait_for_action` and never joined. Notifications the user ignores leak threads with no cap.
- Linux `try_send` on the full 256-entry channel drops the click silently, with no log.
- macOS treats `Err` from `try_wait` as "done" and drops the notification, so a transient error loses the click with no retry.
- `linux_notification_content_tests.rs` does not compile: all four tests call `send_notification` with six arguments against the seven-argument trait (the trailing `sound`). `cfg(target_os = "linux")` hides this on macOS, so it fails only on Linux builds. The content mapping it was written to pin is therefore unverified.
- `LinuxPlatform` has no unit tests of its own; macOS has five, all of them against the pure suppression function. No FFI is tested on either side.
- Test-only API (`new_recording`, `drain_sent_notifications`, `recorded_commands`, `drain_prerequisite_warnings`) sits on the production `LinuxPlatform` type with no `#[cfg(test)]`, and `new`/`with_command_runner` are near-duplicates.
- macOS swallows mutex poisoning at four sites with `eprintln!` + `into_inner()`, and mixes two logging systems: `eprintln!("[botsignal] …")` on the hot paths against `tracing` in the focus logic.
- `InternalPendingNotification::handle` is `Option<NotificationHandle>` but is never `None`, leaving an unreachable branch.
- Hardcoded FFI literals on macOS: `ON_SCREEN_ONLY = 1`, the CG event constants, and `FALLBACK_TITLE_BAR_CENTER_Y = 14.0`.
- Linux `window_count` and `activate_window` each run an identical `xdotool search --class` without sharing the result.
- The `icon.rs` existence check is `!path.exists()` with no version or content comparison, so a user who cached an older logo keeps it forever; every failure collapses to `None` with nothing logged.
- `DefaultPlatform::new` discards its `CommandRunner` argument on unsupported targets (`NoopPlatform::new(_command_runner)`), so the constructor-shape parity is cosmetic — the injection point is not wired through on that path.
- `NoopCommandRunner` is documented "for tests" but is used from `platform/linux.rs`.
- `validate_app_name` lives in `tmux.rs` although it guards macOS's `open -a` and nothing tmux-related; Linux's activation path never calls it.
- `focus_tmux_pane` is not atomic: a failure at command two leaves the client switched to the session but on the wrong window.

## Behavioral Quirks

- **A macOS notification click is not a Linux notification click.** macOS focuses on a *body* click (`@CONTENTCLICKED`) and ignores dismissals; Linux only ever hears the explicit "Focus" action button, so clicking the notification body on Linux does nothing.
- **Suppression is decided twice per notification, from two different PID snapshots.** The send-time check and the click-time check can disagree, and that is intended.
- **The macOS accessibility check prompts.** `check_prerequisites` passes `kAXTrustedCheckOptionPrompt: true`, so a first daemon start on an untrusted binary raises a system dialog rather than merely logging.
- **`window_count` returning `0` is indistinguishable from "Accessibility denied".** Both produce `0`, both mean "do not suppress".
- **`xdotool search --class` picks the first window arbitrarily.** With several windows of the same terminal, activation lands on whichever the search returns first, and no ordering is guaranteed.
- **`is_pane_focused` returning `false` reads as fail-*open* here.** The name suggests a safety default; in suppression terms `false` means "go ahead and notify", which is the permissive outcome.
- **The Linux WM_CLASS table lists `iTerm2`.** iTerm2 does not run on X11; the entry is inert.
- **The poll loop thread is unstoppable.** `State::default()` spawns it detached with no shutdown handle, and the macOS loop has no exit condition at all — constructing `State` twice leaks a second loop.

## References

- `platform-specs.md` — this segment's EARS specs (`PLAT-*`).
- `docs/intent/notifications/` — the `/notify` contract, dedup and suppression *policy*, sound resolution (`NOTIF-*`).
- `docs/high-level-design.md` — the click-to-focus goal and the Wayland non-goal.
- `src/platform/mod.rs`, `src/platform/macos.rs`, `src/platform/linux.rs`, `src/tmux.rs`, `src/icon.rs`.
