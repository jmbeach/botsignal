---
parent: high-level-design
prefix: PLAT
---

# Platform

## Context and Current State

This segment is the only place in the daemon that talks to the operating system's window manager, desktop notification service, or tmux. Everything above it — routes, state, the CLI — reaches the OS through one trait, `Platform`, held as `Arc<dyn Platform>` on `State`. One real implementation exists, `MacPlatform` (`src/platform/macos.rs`), alongside `NoopPlatform` (`src/platform/mod.rs`) for every other target and for tests. macOS is the only supported platform; see `decisions/macos-only-platform-support.md`.

The segment carries the HLD's click-to-focus promise end to end: send a native notification, notice when the user clicks it, bring the terminal application forward, and drive tmux to the right pane. It also answers the inverse question — "is the user already looking at this pane?" — which the notifications segment uses to decide whether to send at all.

Alongside the trait implementations, `src/tmux.rs` holds the OS-neutral pieces: the `CommandRunner` abstraction, pane-ID and app-name validation, the focus sequence, and the three-flag focus check. Driving tmux is the same work on any OS that runs tmux, so this code is not `cfg`-gated and is reachable from every build. `src/icon.rs` materializes the bundled logo on disk because the notification API wants a file path rather than bytes.

## The Platform trait and compile-time selection

| Method | Contract |
|---|---|
| `check_prerequisites(&self)` | Announce at daemon startup whatever the OS will not let this build do — a missing capability, a denied permission, or the platform being unsupported outright. No return value; never fatal. |
| `send_notification(title, subtitle, message, session_id, pane_id, terminal_app, sound, state)` | Deliver one desktop notification, replacing the session's pending one, and retain whatever is needed to handle a later click and to answer `has_pending_notification`. `state` is the session state the notification announces. No return value — delivery failure is logged, not reported. |
| `dismiss_notification(session_id)` | Remove the session's pending notification from the screen and from the implementation's own bookkeeping, without sending another. A session with none is not an error. |
| `dismiss_notification_sent_before(session_id, before)` | Dismiss as `dismiss_notification` does, unless a send for this session began at or after `before`, in which case do nothing: that notification is newer than whatever the caller saw. A send for the session cannot start between that check and the dismissal. The dismissal also covers a send for the session that began before `before` and is still under way when the call runs: once that send has handed its notification to the OS, the notification is taken down. The trait's default dismisses unconditionally, for implementations that keep no send times; it cannot cover a send under way. |
| `has_pending_notification(session_id, state) -> bool` | True when a notification for this session, announcing this state, is still pending: sent, and not yet clicked, closed, dismissed or replaced. |
| `run_poll_loop(&self)` | Long-running click handler, spawned on a dedicated OS thread by `State::default()`. |
| `navigate_to_pane(app_name, pane_id) -> io::Result<()>` | Activate the terminal and focus the pane on demand (the `/navigate` route). |
| `should_suppress_notification(tmux_pane, terminal_app) -> bool` | True when the user is already looking at this pane. |

`DefaultPlatform` resolves via `cfg(target_os)` through exactly two arms: `MacPlatform` on macOS, `NoopPlatform` on everything else. `NoopPlatform` is compiled unconditionally so tests can construct a `State` with no OS side effects at all; its contract is that no method has an OS side effect beyond the startup warning described below — notably `should_suppress_notification` returns `false`, so a Noop build never *suppresses* a notification it would otherwise be asked about, and `has_pending_notification` returns `false`, since it never holds one.

Because the fallback arm is also what an unsupported target gets, a Noop build is a real, running daemon that discovers sessions and serves the whole API while notifying nobody. That silence is the one thing a user cannot diagnose from the outside, so `NoopPlatform::check_prerequisites` says it out loud at every startup: desktop notifications and click-to-focus are unavailable on this platform. The warning is written unconditionally to stderr rather than emitted through `tracing`, because a log line a level filter can discard is indistinguishable from no warning at all on the builds that need it most. The warning is emitted only off macOS: it is a claim about the target, not about the type, and a macOS test that constructs `NoopPlatform` must not report that macOS is unsupported. The decision and the wording live in `unsupported_platform_warning(target_os) -> Option<String>`, a pure function of the OS name that returns `None` for macOS, so both outcomes are testable on a macOS host.

Each implementation owns its own working state. `State` holds no pending-notification list, no command runner and no activator — only `platform: Arc<dyn Platform>`. `MacPlatform` keeps `Arc<Mutex<VecDeque<InternalPendingNotification>>>` plus a `CommandRunner`; `NoopPlatform` is a unit struct. `window_count` is deliberately *not* on the trait: it is a free function `ax_window_count` on macOS, because only the macOS suppression rule consumes it.

## macOS implementation

Notifications go through the `alerter` binary wrapper (`alerter_rs`). Each send first dismisses the session's pending notification exactly as `dismiss_notification` does — dropping that session's entries from the pending queue, then `Alerter::remove(session_id)` to take any live notification off the screen — and then builds a notification with `group(session_id)` — the group is what lets Notification Center replace rather than stack. Subtitle is a first-class field; the icon comes from `ensure_icon_on_disk`. The `sound` argument is passed through as an NSSound name unless it is literally `"none"`. On success the handle is pushed onto the pending queue, which is capped at `MAX_PENDING = 100` by dropping the oldest entry first. The push drops any entry for the same session under the same lock, because the dismissal ran under an earlier one: two sends for one session (a hook and a pane reading for the same event) can both dismiss before either is queued, and the queue must still hold at most one entry per session. Each send also records, before its own dismissal and under a lock of its own, the moment it began for its session. `dismiss_notification_sent_before` holds that lock while it compares and dismisses, so a send cannot start between the two.

**Dismissal order.** Dropping a queue entry drops its `NotificationHandle`, which kills the entry's `alerter` child. A child killed before it has posted never posts; a child killed after it has posted leaves its notification on screen, because the kill is a SIGKILL that `alerter` cannot catch to clean up. A dismissal therefore drops the session's entries first and runs `Alerter::remove(session_id)` second: once the children are dead nothing new can appear, and the removal takes down whatever had already appeared. In the other order, a child that posts while the removal runs would survive the dismissal.

**Sends under way at a late dismissal.** A send is under way from the moment it records its start until its handle is in the pending queue. That stretch includes the send's own dismissal, a subprocess, and spawning `alerter`. A `dismiss_notification_sent_before` that runs inside it finds nothing queued and, usually, nothing on screen yet, so on its own it would let the send's notification appear afterwards. To cover that case `MacPlatform` keeps, beside each session's latest send start and under the same lock, the time of the latest `dismiss_notification_sent_before` call that dismissed: the latest `before` it was given, among the calls that did not spare a send. Each send, once its handle is queued, takes that lock and checks whether a recorded dismissal for the session is later than the start of the session's latest send. Such a dismissal is later than every send for the session begun so far, so it covers whichever of them is finishing, including an older send that finishes after a newer one, or after a newer one whose `alerter` failed to start. When it holds, the send dismisses as `dismiss_notification` does, still holding the lock, so a newer send cannot start between the check and the dismissal. The queued child is killed and anything it has already posted is removed, by the dismissal order above. A send whose `alerter` failed to start queued nothing and has nothing to check. When a send began after the dismissal, the check is false for every send, and the newer send is spared as `dismiss_notification_sent_before` spares it; an older send still under way then shows until the newer one replaces it (see *Overlapping sends for one session can show the older one*).

The bookkeeping lives on `SendTimes`, the value behind the send-start lock: recording a send's start, deciding and recording a late dismissal, and the check a queued send runs, each taking the dismissal to run as a closure. Unit tests drive those steps through whole sequences of sends and dismissals without running `alerter`; `MacPlatform` only takes the lock and calls them.

A dismissal that runs after the check finds the send's entry in the queue and handles it as any queued notification. The check and a dismissal cannot interleave, because both hold the send-start lock.

The pending queue is how `MacPlatform` knows what is still on screen. An `alerter` child stays running while its notification is on screen or in Notification Center, and exits once the user clicks, closes or otherwise answers it, including when the user clears Notification Center in bulk; the poll loop drops each entry once its child finishes. `has_pending_notification` is therefore a lookup in the queue for an entry with that session ID and state, and runs no subprocess. The queue can lag reality by one poll interval (at most 500 ms), so a notification clicked or cleared a moment ago can still count as pending, and it forgets a notification evicted by the queue bound or sent before the daemon started. A send that fails leaves nothing pending, so the next report of that state tries again.

`run_poll_loop` never returns. Each iteration:

1. Snapshot `frontmost_pid()` **before** anything else. This ordering is load-bearing: clicking a notification deactivates the terminal, so a PID read after the click would always report "not frontmost".
2. Under the pending lock, `try_wait()` each handle. `Ok(Some(resp))` means the notification is finished — the click counts as a focus request only when `activation_type == "@CONTENTCLICKED"`, so dismissals and action buttons do not steal focus. `Ok(None)` stays pending. `Err` is handled as described under *Poll errors* below.
3. With the lock released, for each focus request: resolve the terminal PID (skip if the app is not running), re-run the suppression decision using the snapshotted PID, and if not suppressed call `activate_terminal` then `focus_tmux_pane`.
4. Sleep 100 ms when work is outstanding, 500 ms when idle.

**Poll errors.** Each pending entry counts its consecutive `try_wait()` errors. An error is *transient* while that count is below `MAX_POLL_ERRORS = 10`: the entry stays queued and is polled again on the next iteration. It is *terminal* when the count reaches 10, about one second at the busy cadence: the entry is discarded without a focus request. Any `Ok` resets the count. The first error of a run and the terminal discard are each reported on stderr with the session ID and the error; the retries between them are silent.

Persistence is the test because the error itself does not say which kind it is. `alerter_rs` reports every polling failure as `AlerterError::Runtime(String)`, covering three cases:

| Failure | What a retry sees |
|---|---|
| The status check (`waitpid`) fails | A fresh check. If it succeeds, the click is still readable. If the child was reaped elsewhere, the same error forever. |
| `alerter` exited non-zero | The same failure forever: the exit status is cached and the click was never reported. |
| `alerter` exited zero but reading its stdout failed | `Ok(Some)` with an empty activation type, because the pipe was consumed by the first attempt. The entry completes as a non-click. |

Only the first case can still yield a click, so retrying protects against a failed status check and nothing else. The bound is what keeps the other cases from holding a dead entry in the queue and the loop at its busy cadence.

The suppression re-check at click time is a second, independent evaluation of the same rule the notification route already ran at send time — the window may have moved in between.

`activate_terminal` validates the app name (rejecting empty names and names starting with `-`, which `open -a` would read as flags), raises the window through the Accessibility API, then runs `open -a <app>` through the injected `CommandRunner` — `open` is what moves the user across Spaces. It synthesizes a title-bar click *only* when the terminal was already frontmost in the snapshot; if it was not, the activation was a Space switch and the synthetic click is unnecessary and can land on the wrong window.

The suppression decision itself (`should_suppress_notification_internal`) is a pure function of four inputs, evaluated in order: not frontmost → don't suppress; not on the current Space → don't suppress; with a tmux pane → the pane's focus state; without one → suppress only when the app has exactly one window. Space membership comes from `CGWindowListCopyWindowInfo`; window count from `kAXWindowsAttribute`. Accessibility permission is requested at startup with a prompting `AXIsProcessTrustedWithOptions` call, warned about when denied, and never fatal.

## tmux utilities

`src/tmux.rs` contains no OS-specific code and is compiled into every build.

- `CommandRunner` — the injection seam for every subprocess. `run` converts a non-zero exit into an `io::Error`; `run_with_output` returns the raw `Output` without status conversion; `run_with_output_timeout` does the same but kills the process and returns a timeout error when it runs past the given time, or when its output is still not collected by then because a descendant holds the pipes open, so a hung `tmux` server cannot pile up stuck processes behind a caller that polls (the pane-reading segment's capture). A failed read of the output is returned as that error, never as partial output. `RealCommandRunner` and `NoopCommandRunner` are the two shipped impls. The trait's default for `run_with_output_timeout` ignores the timeout and calls `run_with_output`, so test fakes that answer at once need not implement it; `RealCommandRunner` overrides it.
- `validate_pane_id` — accepts only `%<digits>`; the guard against a pane ID reaching a shell argument list as anything else.
- `validate_app_name` — rejects empty names and leading `-`.
- `focus_tmux_pane` — validate, then `switch-client`, `select-window`, `select-pane`, all targeting the pane ID, aborting on the first failure.
- `is_pane_focused` — one `tmux display-message -p -t <pane> "#{session_attached} #{window_active} #{pane_active}"`; focused only when the output splits into exactly three parts that are all `1`. Any failure returns `false`, which for suppression means "send the notification".
- `resolve_tmux_context` / `build_pane_pid_map` — pane→names and pane-shell-PID→pane-ID lookups used by registration and discovery.

## Segment boundaries

- **notifications** owns *when* to notify: the `/notify` contract, the dedup policy, sound resolution from settings, and the suppression policy (that a focused pane suppresses at all). This segment owns each OS's mechanics for carrying those policies out — how a notification is replaced, what "frontmost" means, how a pane's focus is measured.
- **cli** and **daemon** own *when* platform entry points are called: `check_prerequisites` at startup, `navigate_to_pane` from the `/navigate` route and the `navigate` subcommand.
- **session-registry** owns `Session`, including `tmux_pane` and `terminal_app`; this segment consumes them as opaque arguments and resolves the `"tmux"` sentinel nowhere — that filtering happens in the routes.
- **discovery** owns terminal-app detection and pane→session matching; this segment owns what a detected app name is then used *for* — validating it and handing it to `open -a`.
- **settings** owns the `sound` and `terminal` config keys; this segment interprets the resolved `sound` string against the OS's own sound registry.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|---|---|---|---|
| Supported platforms | macOS only; every other target resolves to `NoopPlatform` and says so at startup | A second native backend; `compile_error!` off macOS | A notification backend nobody can exercise against a real desktop is asserted rather than verified. See `decisions/macos-only-platform-support.md`. |
| OS abstraction shape | One `Platform` trait, eight methods, selected by `cfg(target_os)` | A portable notification crate; runtime dispatch on a detected OS | Click-to-focus needs AppKit and the Accessibility API, well past what a portable crate offers. The trait is also what lets a side-effect-free platform stand in for the real one on unsupported targets and under test. |
| Where platform state lives | Inside the implementation; `State` holds only `Arc<dyn Platform>` | Pending queues and command runners as `State` fields | Pending-notification bookkeeping is a mechanism detail of one backend. Hoisting it into `State` leaks OS detail into the state layer and puts a queue on builds that never notify. |
| Pending-notification queries | `dismiss_notification` and `has_pending_notification` on the trait; on macOS, a lookup in the pending queue | Confirming with `alerter --list`; `alerter --list` alone; a list of sent notifications in `State` | The queue knows which session and state each notification announces, which Notification Center does not record, and each `alerter` child exits when its notification goes, so the queue follows what is on screen. `alerter --list` cannot see botsignal's notifications: alerter handles `--list` before it adopts the sender's identity, so it only reads notifications filed under alerter's own bundle ID, and notifications posted under that ID are not displayed. A list in `State` would break *where platform state lives*. |
| Announced state on `send_notification` | One more argument, `state` | A struct bundling the notification's fields; a separate call recording the state after sending | The trait's arguments are each a field of one notification, and the state is one more. A separate call would leave a window in which a pending notification has no state. |
| Late dismissals | `dismiss_notification_sent_before` compares the caller's observation time with when the session's last send began | Re-checking the session's state before dismissing; reordering `/notify` to write state before it sends; accepting the race | A re-check cannot see the race, because `/notify` sends before it writes state, so the session still reads `active` while the hook's notification is already out. Reordering `/notify` would undo NOTIF-022. Recording the send's start time lets the platform tell a notification older than the observation from a newer one, which is the distinction the caller needs. |
| Sends under way at a late dismissal | Record each session's latest late dismissal; each send checks it once its handle is queued and dismisses the session's notification when a dismissal later than the latest send's start has run | One lock per session held for the whole send, which a late dismissal waits on; stopping the send by signalling its `alerter` child with SIGTERM; accepting the race | A per-session lock held through the send makes every late dismissal wait for a send already under way, a few hundred milliseconds of subprocess work, and that delay falls on the state poller and on `/state-update` as well as on removals. Signalling needs the child's process ID, which `alerter_rs` does not expose, and dropping a handle sends SIGKILL, which `alerter` cannot clean up after. Accepting the race leaves a notification for a removed session, whose click lands on a dead pane or another session's, or one for a session already working again. The check costs one more `alerter --remove` only when the race actually happens. |
| Dismissal order | Drop the session's queue entries, killing their `alerter` children, then `Alerter::remove` | `Alerter::remove`, then drop the entries | A child killed before it posts never posts, and the removal that follows takes down whatever already had. The reverse order leaves a notification behind whenever its child posts while the removal runs. |
| `window_count` placement | A free function on macOS, off the trait | A sixth trait method | Only the macOS suppression rule reads it; a trait method would oblige every implementation to answer a question that has no meaning without a window server. |
| `NoopPlatform` availability | Compiled on all targets, never `cfg`-gated | Test-only behind `#[cfg(test)]` | Integration tests build the real crate and need a platform with no side effects; it doubles as the unsupported-target fallback. |
| Noop suppression result | `false` (never suppress) | `true` | A no-op platform must not *silence* anything — its contract is "does nothing", and returning `true` would make it change delivery behavior. |
| Unsupported-platform warning channel | Unconditional `eprintln!` to stderr | A `tracing::warn!`; a one-shot message on first notify attempt | A level filter can discard a `tracing` line, leaving exactly the unexplained silence the warning exists to prevent. Startup is also the only moment guaranteed to happen, since a Noop build may never be asked to notify at all. |
| Unsupported-platform warning scope | Emitted only off macOS, decided by a pure function of the OS name | Emitted by `NoopPlatform` on every target; wording that describes the build rather than the platform; `cfg`-gating the warning out of macOS builds | `NoopPlatform` also stands in for the real platform in macOS tests, where the claim would be false. Wording loose enough to be true in both cases would not tell a user on an unsupported OS what is wrong. Gating by `cfg` would leave the warning uncompiled and untested on the macOS hosts where development happens. |
| macOS click detection | Poll `try_wait()` on retained handles | Blocking wait per notification | [inferred] `alerter` hands back a child process per notification; one loop reaping many handles avoids paying a blocked thread per outstanding notification. |
| macOS terminal poll error | 10 consecutive `try_wait()` errors on one entry | Discard on the first error; retain until superseded or evicted; classify by matching the error message | Discarding at once loses a click that a later status check could still read. Retaining without a bound keeps an exited child's entry polling at 100 ms until another notification displaces it. The message text is the only thing that separates the cases, and it is not part of `alerter_rs`'s API, so a wording change would silently reclassify errors. |
| macOS PID snapshot timing | Before `try_wait` | At the moment the click is handled | The click itself deactivates the terminal, so a later read reports "not frontmost" unconditionally and the title-bar-click gate would never fire. |
| Title-bar click gating | Only when the terminal was already frontmost | Always click | [inferred] When the terminal was not frontmost, `open -a` performed a Space switch and the window is already forward; a synthetic click then risks landing on whatever is under the cursor. |
| macOS pending queue bound | `MAX_PENDING = 100`, drop oldest | Unbounded; drop newest | [inferred] A notification nobody clicks holds a live child process; a bound caps the leak, and the newest notification is the one most likely to still be on screen. |
| macOS poll cadence | Adaptive 100 ms busy / 500 ms idle | Flat interval | [inferred] The loop runs forever; the idle case is overwhelmingly common and 2 Hz is cheap, while a pending click wants sub-frame latency. |
| Suppression evaluated twice | At send time (route) and again at click time (poll loop) | Once, at send time | The two answer different questions: whether to bother notifying, and whether a click still needs focus work. State changes in between. |
| `sound` as `Option<&str>` on the trait | Yes, interpretation left to the implementation | A shared enum | The settings layer resolves a sound to a name the OS's own sound registry understands; the trait assigns meaning to exactly one value, `"none"`, and passes the rest through. An enum would have to enumerate a namespace the OS owns. |
| tmux focus as three commands | `switch-client`, `select-window`, `select-pane`, abort on first error | One combined invocation | tmux has no single command that moves client, window and pane together; the sequence is the only way to land on a pane in a detached session. |
| tmux failure semantics | `is_pane_focused` returns `false` on every error | Return `Option`/propagate | A missing answer must not silence a notification — the user-visible cost of a spurious notification is far below that of a missed one. |
| Dependency gating | The six macOS crates behind `[target.'cfg(target_os = "macos")'.dependencies]` | Unconditional dependencies; optional features | Which backend applies is a property of the target, not a user choice. The target table is what keeps the crate buildable on a non-macOS host, where AppKit and the Accessibility headers do not exist. |

## Open Questions & Future Decisions

1. **Should fail-open versus fail-closed be a stated policy?** Today it varies by call: `has_window_on_current_space` fails toward *suppressing* (returns `true` on a null window list) while `ax_window_count` and `find_app_pid` fail toward *notifying*. Both directions are defensible; neither is written down, so the next reader cannot tell which was intended.
2. **Is `window_count == 1` the right non-tmux rule?** A user with two terminal windows never gets a suppressed notification, however obviously they are looking at the session.
3. **Should a plain `dismiss_notification` cover a send under way?** Only `dismiss_notification_sent_before` is recorded for sends to check. The dismissal a suppressed notification makes goes through `dismiss_notification`, so a send for the same session that began just before it, from the other source, can still appear while the user is looking at the pane.

## Technical Debt & Inconsistencies

- `MacPlatform`'s unit tests cover only its pure functions: the suppression decision and `evaluate_poll`, which decides what a `try_wait()` result means for its entry. `run_poll_loop` itself is untested. No FFI is tested: `MacPlatform` calls NSWorkspace and the AX API directly rather than through the injected `CommandRunner`, so those paths are not fakeable.
- macOS swallows mutex poisoning at four sites with `eprintln!` + `into_inner()`, and mixes two logging systems: `eprintln!("[botsignal] …")` on the hot paths against `tracing` in the focus logic.
- `InternalPendingNotification::handle` is `Option<NotificationHandle>` but is never `None`, leaving an unreachable branch.
- Hardcoded FFI literals on macOS: `ON_SCREEN_ONLY = 1`, the CG event constants, and `FALLBACK_TITLE_BAR_CENTER_Y = 14.0`.
- The `icon.rs` existence check is `!path.exists()` with no version or content comparison, so a user who cached an older logo keeps it forever; every failure collapses to `None` with nothing logged.
- `DefaultPlatform::new` discards its `CommandRunner` argument on unsupported targets (`NoopPlatform::new(_command_runner)`), so the constructor-shape parity is cosmetic — the injection point is not wired through on that path.
- `validate_app_name` lives in `tmux.rs` although it guards macOS's `open -a` and nothing tmux-related.
- The per-session send-start and late-dismissal records in `MacPlatform` are never pruned. They grow by one small entry per session ID seen since the daemon started.
- `focus_tmux_pane` is not atomic: a failure at command two leaves the client switched to the session but on the wrong window.

## Behavioral Quirks

- **Only a body click focuses.** Focus happens on `@CONTENTCLICKED`; dismissing the notification or pressing an action button is deliberately not a focus request.
- **Suppression is decided twice per notification, from two different PID snapshots.** The send-time check and the click-time check can disagree, and that is intended.
- **The macOS accessibility check prompts.** `check_prerequisites` passes `kAXTrustedCheckOptionPrompt: true`, so a first daemon start on an untrusted binary raises a system dialog rather than merely logging.
- **`window_count` returning `0` is indistinguishable from "Accessibility denied".** Both produce `0`, both mean "do not suppress".
- **`is_pane_focused` returning `false` reads as fail-*open* here.** The name suggests a safety default; in suppression terms `false` means "go ahead and notify", which is the permissive outcome.
- **Overlapping sends for one session can show the older one.** Each send dismisses the session's notification before spawning `alerter`, so two sends that overlap (a hook and a pane reading for the same event) both dismiss before either posts. Whichever child posts last replaces the other in Notification Center through the shared group, and the pending queue keeps whichever entry was recorded last, so the notification on screen and the queued entry can belong to different sends, and either can be the older one.
- **A send caught by a late dismissal can flash.** When the dismissal runs while the send is under way, the send's notification may appear, with its sound, before the send's own check takes it down a moment later.
- **The poll loop thread is unstoppable.** `State::default()` spawns it detached with no shutdown handle, and the loop has no exit condition at all — constructing `State` twice leaks a second loop.

## References

- `platform-specs.md` — this segment's EARS specs (`PLAT-*`).
- `decisions/macos-only-platform-support.md` — why macOS is the only supported platform, and what an unsupported target does instead.
- `docs/intent/notifications/` — the `/notify` contract, dedup and suppression *policy*, sound resolution (`NOTIF-*`).
- `docs/high-level-design.md` — the click-to-focus goal and the not-a-cross-platform-tool non-goal.
- `src/platform/mod.rs`, `src/platform/macos.rs`, `src/tmux.rs`, `src/icon.rs`.
