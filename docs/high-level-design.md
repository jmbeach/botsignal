# High-Level Design: botsignal

## Problem

Developers who run multiple Claude Code sessions at once — typically across tmux panes — have no single place to see what each session is doing. Each session signals only through its own terminal: you don't know a session finished, is waiting on a question, or died until you switch to its pane. The cost grows with session count; running a fleet of agents means constantly cycling panes to check for ones that need attention.

## Approach

A local daemon aggregates all Claude Code sessions on the machine and exposes their state through one HTTP API (REST endpoints and a live event stream), plus native desktop notifications that jump you to the right pane when clicked.

Four mechanisms feed the daemon. Hooks are the fastest. The pane decides a tmux session's current state.

**Session states.** Every session is in one of four states: `active` (Claude is working), `idle` (Claude has finished and waits for a new prompt), `waiting_for_user` (Claude asks the user a question or for a decision on a plan), and `waiting_for_permission` (Claude asks to run a tool). The session-state segment decides how a session moves between them; the pane-reading segment classifies a pane's screen into them.

1. **Hook events (fast path).** Claude Code hooks (`SessionStart`, `SessionEnd`, `Notification`, `Stop`, `UserPromptSubmit`, `PreToolUse`/`PostToolUse` for `AskUserQuestion`) pipe their JSON to thin `botsignal` CLI subcommands, which forward to the daemon over HTTP. Hooks give instant, event-driven state changes and notifications, and a later pane reading can overrule the state they set.
2. **Pane reading (primary source of current state).** For a session running in tmux, a poller captures the last lines of its pane on a short interval and classifies what the user would see: the spinner means active, a permission dialog or question menu means waiting, neither means idle. The pane's status line also keeps the permission mode current, alongside what hooks report. See [`decisions/pane-output-drives-session-state.md`](decisions/pane-output-drives-session-state.md).
3. **Transcript reading.** Each session's transcript JSONL supplies the preview of recent messages (`last_lines`) shown in `/status` and `/events`, whichever source decides the session's state. It also supplies the state-change anchors, the window of entries since the last state change, and a rough last-active time at startup. For a session with no tmux pane, or whose pane cannot be captured, transcript inference also decides current state as the fallback, and that fallback is logged.
4. **Process/pane discovery (recovery).** On startup and via a reaper sweep, the daemon scans running Claude processes, tmux panes, and `~/.claude` session files to discover live sessions and remove dead ones. In-memory state is rebuilt from the machine's actual state, not persisted.

A session's git branch is read from git when the session is registered or discovered. After that, for a session running in tmux, the poller takes the branch from the Claude Code status line in the pane it already captures, so following a branch switch adds no polling. A session with no tmux pane, or whose status line shows no branch, keeps the branch it was registered with.

Notifications go through the macOS Notification Center. One is sent when a hook reports a session finishing or waiting, and when the pane shows a session newly `idle`, `waiting_for_user` or `waiting_for_permission`, unless Notification Center already shows one for that session in that state. Clicking one activates the terminal app and focuses the session's tmux pane. A notification nobody answers is taken down after four hours, and the daemon takes down the notifications it is still tracking when it exits.

## Target Users

- **The multi-session operator**: a developer driving several Claude Code agents in parallel who needs to know, without pane-cycling, which sessions are idle, finished, or waiting on input.
- **Fleet tooling authors**: scripts and dashboards (e.g. orchestrators built on top of the API) that need programmatic session status, transcript windows, and state-change streams for the local machine.

## Goals

- Every Claude Code session running on the machine appears in `GET /status` with an accurate state, whether or not it was started with hooks wired up.
- A session finishing or asking a question produces a desktop notification within seconds, and clicking it lands the user in that session's pane.
- Consumers can follow state in real time (Server-Sent Events) and retrieve the transcript window since the previous state change without parsing whole transcripts themselves.
- Zero external infrastructure: no database, no cloud service; a single binary and a config file.

## Non-Goals

- **Not a multi-machine or remote monitor.** The daemon serves the local machine over loopback; making it network-accessible is out of scope.
- **Not a Claude Code controller.** The daemon observes and navigates to sessions; it does not send input to them or manage their lifecycle.
- **Not a persistence layer.** Session history beyond what transcripts already hold is not stored; daemon restarts rebuild state from discovery.
- **Not a cross-platform tool.** macOS is the only supported platform. Discovery, state inference, and the API are OS-neutral and run anywhere with tmux, but notifications and click-to-focus are macOS-only; on any other target the daemon runs as a read-only dashboard and says so at startup.

## Tenets

- **Rebuild, don't persist.** When daemon state and machine reality can disagree, re-derive state from the machine (processes, pane output, transcripts) rather than trusting stored state. A restart that rediscovers everything beats a database that can go stale.
- **Hooks are the fast path, never the only path.** Any state a hook reports must also be inferable by polling; a user with unwired or partially wired hooks still gets correct (if slower) state.
- **Degrade loudly, never silently.** When a capability is unavailable — unsupported platform, missing prerequisite, absent permission — say so in words at the moment it is discovered, rather than running on with the feature quietly inert. A user who gets no notifications should never have to guess why.
- **Local-only by default, and enforce it.** Prefer designs that assume loopback (loopback default bind, plain HTTP, plaintext key on disk with 0600 enforcement) over designs that try to be safely remote.

## System Design

```mermaid
graph LR
    subgraph "Claude Code sessions"
        H[Hook events<br/>stdin JSON]
        T[Transcript JSONL<br/>~/.claude/projects]
        P[claude processes<br/>+ tmux panes]
    end

    subgraph "botsignal CLI"
        C[session-add / session-remove<br/>notify / state-active / navigate]
    end

    subgraph "botsignal daemon (axum)"
        A[Auth middleware<br/>Bearer token]
        R[Routes<br/>REST + /events]
        S[(In-memory State<br/>Arc&lt;Mutex&gt; sessions +<br/>broadcast StateEvent)]
        SP[State poller<br/>pane, transcript fallback]
        RP[Reaper]
        PD[Process discovery]
    end

    subgraph Platform
        N[macOS Notification Center]
        TM[tmux focus]
    end

    H --> C -->|HTTP + API key| A --> R --> S
    T --> SP --> S
    P --> SP
    P --> PD --> S
    P --> RP --> S
    R --> N
    N -->|click| TM
    Client[API / event-stream clients] -->|Bearer| A
```

The design tree (`docs/intent/`) is flat: fourteen leaf segments under this HLD, each owning its EARS specs. Segment → source mapping:

| Segment (prefix) | Owns | Primary source |
|---|---|---|
| `daemon` (DAEMON) | `botsignal start` startup sequence, bind/port, shutdown | `main.rs`, `daemon.rs` |
| `cli` (CLI) | subcommand surface, stdin hook parsing, payload normalization, client config | `main.rs`, `lib.rs` |
| `auth` (AUTH) | API key lifecycle, Bearer middleware, 0600 gate | `settings.rs`, `lib.rs` |
| `settings` (CFG) | settings.toml schema, config-path resolution, precedence resolvers | `settings.rs` |
| `session-registry` (REG) | Session model + serde, add/remove/status/pin/navigate, `last_updated`, context enrichment | `models.rs`, `routes.rs` |
| `session-state` (SESS) | state values, transitions, choosing pane or transcript per session, pane ownership, fallback transcript inference rules, poller, state-change anchors | `routes.rs`, `state_poller.rs`, `process_discovery.rs` |
| `pane-reading` (PANE) | tmux pane capture, classifying the screen into a state, permission mode and git branch from the status bar | `pane.rs`, `tmux.rs` |
| `activity-window` (MSGS) | messages-since-state-change endpoint | `routes.rs` |
| `transcripts` (TRANS) | JSONL reading utilities (message preview, last-uuid, inference tail read) | `process_discovery.rs` |
| `discovery` (DISC) | process/session-file discovery, matching, dedup, terminal detection | `process_discovery.rs`, `tmux.rs` |
| `reaper` (REAP) | liveness sweeps, grace period | `reaper.rs` |
| `notifications` (NOTIF) | /notify contract, notifying on pane-detected changes, dedup policy, sound resolution, suppression policy | `routes.rs`, `notify.rs` |
| `platform` (PLAT) | Platform trait, macOS and Noop implementations, click-to-focus, tmux utilities | `platform/`, `tmux.rs`, `icon.rs` |
| `event-stream` (STREAM) | broadcast events, /events endpoint, snapshot, streaming, lag recovery | `event_stream.rs`, `models.rs` |

Configuration lives in a `settings.toml` (port, terminal, sound, branch pattern, `api_key`) with per-setting precedence chains and a 0600 permission gate that blocks startup; the file's location is resolved at runtime (`BOTSIGNAL_CONFIG` > `~/.config/botsignal/settings.toml`) — see the settings segment for the exact rules.

## Key Design Decisions

| Decision | Alternatives | Rationale |
|---|---|---|
| In-memory state, rebuilt by discovery on startup | SQLite or file persistence | Sessions are ephemeral OS processes; persisted rows outlive reality and lie. Discovery from tmux/processes/session-files makes restarts self-healing with no migration burden. |
| Hooks call a thin CLI that POSTs to the daemon | Hooks curl the API directly; daemon watches hooks itself | The CLI centralizes stdin parsing, pane-ID capture, and API-key handling, so hook config stays one short command per event and payload-format changes live in one binary. |
| Pane output is the primary source of current state; transcript inference is the fallback for sessions without a readable pane | Transcript inference as primary; pane output only; trust hooks exclusively | See [`decisions/pane-output-drives-session-state.md`](decisions/pane-output-drives-session-state.md). The pane shows Claude Code's user-facing spinner and dialogs, which change rarely and visibly. The transcript's internal shape changes often and silently breaks inference. Hooks can be unwired or missed, so polling has to converge state regardless. |
| Changes the pane detects notify too, unless Notification Center already shows that notification | Only hooks notify | A session whose hooks missed an event, or are not wired up, still produces a notification. Asking the platform which notifications are still on screen avoids a second notification for an event a hook already announced, without keeping a separate record of what was sent. |
| Bearer key in `settings.toml`, 0600 enforced, generated by `keygen` | No auth (loopback-only trust); OS keychain | Loopback alone doesn't protect against other local users/processes; a plaintext key with enforced owner-only perms is the simplest guard that works headless. |
| Live updates are Server-Sent Events, behind the same Bearer check as every other endpoint; browser clients read them with `fetch` | WebSocket with the key in the URL, on loopback binds only; clients polling `GET /status` | See [`docs/intent/event-stream/decisions/live-updates-over-server-sent-events.md`](intent/event-stream/decisions/live-updates-over-server-sent-events.md). Updates only flow from daemon to client, so a two-way socket adds nothing. Browsers cannot set headers on a `WebSocket` or an `EventSource`, which would put the key in the URL; `fetch` can, so the key stays in a header and the stream needs no admission rules of its own. |
| A native notification backend behind one `platform` interface | Calling a cross-platform notification crate directly | Click-to-focus (activate terminal, focus pane) needs AppKit and the Accessibility API, beyond what portable crates offer; the trait also keeps a side-effect-free `NoopPlatform` available to integration tests and to unsupported targets. |
| macOS is the only supported platform; other targets get the API and a startup warning | Ship a second native backend; refuse to build off macOS | See [`docs/intent/platform/decisions/macos-only-platform-support.md`](intent/platform/decisions/macos-only-platform-support.md). A notification backend nobody can exercise against a real desktop is asserted, not verified; refusing to build would take the OS-neutral majority of the system down with it. |

## Success Metrics

- Fleet operators stop pane-cycling: session attention is driven by notifications and `/status`, not manual checking.
- **Falsification signals:** `GET /status` shows a session as `active` that has been idle (or dead) for minutes, or a state that differs from what its pane shows; a `Stop` event produces no notification; a notification click lands in the wrong pane; the daemon requires manual cleanup after a restart.

## References

- `docs/intent/` — the design tree: one folder per segment, each holding `<segment>-design.md` and `<segment>-specs.md`. Endpoint schemas live in the owning segment's design doc (registry, notifications, activity-window, event-stream).
- `AGENTS.md` — LID workflow directives and the navigation table.
- `README.md` — installation, quick start, hook wiring, configuration.
