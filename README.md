<p align="center">
  <img src="assets/logo.svg" alt="botsignal logo" width="128" />
</p>

# botsignal

A CLI daemon that monitors and aggregates Claude Code sessions running on your machine. If you run multiple Claude instances across tmux panes, `botsignal` gives you a single REST API to query session status and manage sessions.

## Requirements

macOS is the only supported platform. There are no additional dependencies; botsignal uses macOS Notification Center and the accessibility APIs.

On other operating systems the daemon still tracks sessions and serves the API, but desktop notifications and click-to-focus are unavailable, and it says so at startup.

## Installation

Build and install from source:

```sh
cargo install --path .
```

## Quick Start

### 1. Start the daemon

```sh
botsignal start
```

The daemon listens on `127.0.0.1:3456` by default. On startup it discovers any already-running Claude Code processes and matches each one to its transcript and tmux pane, so pre-existing sessions show up without needing hooks to have fired.

### 2. Register a session

Pipe Claude Code hook JSON from stdin and optionally pass the tmux pane ID:

```sh
echo '{"session_id":"abc","transcript_path":"/tmp/t.json","cwd":"/home/user","permission_mode":"default"}' \
  | botsignal session-add '%42'
```

### 3. Send a notification

```sh
echo '{"session_id":"abc","message":"Task complete","title":"Claude Code"}' \
  | botsignal notify '%42'
```

The `notify` command also handles Stop hook events automatically. When Claude Code pipes a Stop payload (with `hook_event_name: "Stop"`), it sends a "Claude finished" notification using the `last_assistant_message` as the body.

### 4. Remove a session

```sh
echo '{"session_id":"abc"}' | botsignal session-remove
```

### 5. Query active sessions

The API needs your key, which `botsignal start` generated if you had none. Copy `api_key` from `~/.config/botsignal/settings.toml`:

```sh
curl -H "Authorization: Bearer <your-api-key>" http://127.0.0.1:3456/status
```

## Wiring Up Claude Code Hooks

Configure your Claude Code hooks (`SessionStart`, `SessionEnd`, `Notification`, `Stop`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`) to call the CLI subcommands. For example in your Claude Code hooks config:

```jsonc
"hooks": {
  "SessionStart": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "botsignal session-add $TMUX_PANE"
        }
      ]
    }
  ],
  "SessionEnd": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "botsignal session-remove $TMUX_PANE"
        }
      ]
    }
  ],
  "Notification": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "botsignal notify $TMUX_PANE"
        }
      ]
    }
  ],
  "Stop": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "botsignal notify $TMUX_PANE"
        }
      ]
    }
  ],
  "UserPromptSubmit": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "botsignal state-active $TMUX_PANE"
        }
      ]
    }
  ],
  "PreToolUse": [
    {
      "matcher": "AskUserQuestion",
      "hooks": [
        {
          "type": "command",
          "command": "botsignal notify $TMUX_PANE"
        }
      ]
    }
  ],
  "PostToolUse": [
    {
      "matcher": "AskUserQuestion",
      "hooks": [
        {
          "type": "command",
          "command": "botsignal state-active $TMUX_PANE"
        }
      ]
    }
  ]
}
```

Claude Code pipes hook JSON to stdin automatically.

If the daemon rejects a request, the hook command prints an error such as `Error: notify failed with status 404 Not Found` and exits 1. The two common statuses are:

- `401`: the hook's API key differs from the running daemon's, usually after `botsignal keygen`. Restart the daemon.
- `404` from `notify` or `state-active`: the daemon isn't tracking the session. The error repeats on each of these events until it is.

If the command can't reach the daemon, or gets no valid response from it, the error names the address it tried and the cause, such as `Error: could not connect to botsignal daemon at 127.0.0.1:3456: Connection refused (os error 61)`. "Connection refused" usually means the daemon isn't running. For more detail, set `RUST_LOG=botsignal=debug` when you run the command, and it also logs the full chain of underlying errors to stdout.

If the daemon accepts the request but doesn't answer within 5 seconds, the command prints an error such as `Error: notify timed out after 5 seconds waiting for the botsignal daemon` and exits 1. Claude Code cancels `SessionEnd` hooks after 1.5 seconds by default, so `session-remove` rarely gets to print this.

If timeouts keep happening, restart the daemon. Stop it with Ctrl-C or `kill` first. It gives the requests it is handling 5 seconds to finish, then exits anyway. A second Ctrl-C or `kill` has no effect. If it is still running after that, force it, then start it again:

```sh
pkill -KILL -f 'botsignal start'
```

If the timeouts come back after a restart, check that tmux itself responds, for example with `tmux list-panes -a`. The daemon runs tmux commands while handling some requests, so a hung tmux makes it hang too.

## API Reference

| Method | Endpoint          | Description                              |
|--------|-------------------|------------------------------------------|
| POST   | `/session-add`    | Register a new Claude session            |
| POST   | `/session-remove` | Deregister a session by session ID       |
| POST   | `/notify`         | Send a notification (handles both Notification and Stop hooks)       |
| POST   | `/state-update`   | Set session state (`active`, `idle`, etc.) |
| GET    | `/status`         | Return all active sessions               |
| GET    | `/events`         | Stream every change to the sessions as Server-Sent Events |
| GET    | `/sessions/:session_id/messages-since-state-change` | Return raw transcript JSONL entries from the previous state-change anchor through end-of-file |

See [docs/intent/](docs/intent/) for full request/response schemas: `session-registry` owns `/session-add`, `/session-remove`, `/status`; `notifications` owns `/notify`; `session-state` owns `/state-update`; `activity-window` owns `/sessions/:session_id/messages-since-state-change`; `event-stream` owns `/events`.

### Live updates

`GET /events` stays open and sends [Server-Sent Events](https://developer.mozilla.org/en-US/docs/Web/API/Server-sent_events): first a `snapshot` of every session, then `session_added`, `session_updated` or `session_removed` for each change. To watch it from a terminal, with `BOTSIGNAL_API_KEY` set to the `api_key` in `~/.config/botsignal/settings.toml`:

```sh
curl -N -H "Authorization: Bearer $BOTSIGNAL_API_KEY" http://127.0.0.1:3456/events
```

It takes the API key in the `Authorization` header, like every other endpoint. Browsers' built-in `EventSource` can't send that header, so web pages must read the stream with `fetch`. The page must be served from `http://localhost` or `http://127.0.0.1`, with a port in its address. When the stream ends, reconnect: a new `snapshot` replaces everything the client held.

### State-change anchors

Each session tracks two transcript-uuid anchors used to delimit the most recent activity window:

- `last_state_change_message_uuid` — the uuid of the newest uuid-bearing transcript entry at the session's most recent `current_state` change whose transcript read completed. Internal bookkeeping; on the next real transition this value is shifted down to `prev_state_change_message_uuid`.
- `prev_state_change_message_uuid` — the value `last_state_change_message_uuid` held *before* the most recent transition. This is the anchor the `messages-since-state-change` endpoint reads from.

On every real `current_state` transition (whether triggered by `/notify`, `/state-update`, or the state-poller's inference loop) the daemon sets `prev` to `last`, and `last` to the newest uuid in the transcript (`null` when it has none), atomically with the state write. If the transcript is missing or cannot be read, `last` keeps its value, so the next activity window may include some earlier messages. Idempotent same-state calls advance neither anchor, and neither does registering a session again (as Claude Code does after a compaction). Both fields are always present in `GET /status` (each MAY be `null`).

The `GET /sessions/:session_id/messages-since-state-change` endpoint reads from `prev_state_change_message_uuid` (exclusive) through end-of-file with **no upper cutoff** — every JSONL entry appearing after the `prev` anchor is returned, including the message that triggered the most recent state transition and any entries appended afterward (e.g. `system away_summary` lines). Clients filter by role/type as needed. If you also want a real-time feed of state changes, pair this endpoint with `GET /events`.

## Configuration

| Variable               | Default     | Description                                      |
|------------------------|-------------|--------------------------------------------------|
| `BOTSIGNAL_PORT`     | `3456`      | Port the daemon listens on                           |
| `BOTSIGNAL_TERMINAL` | `Terminal`  | Terminal app to activate when clicking a notification (only needed inside tmux; outside tmux the terminal is auto-detected) |

Both settings can also be configured in `~/.config/botsignal/settings.toml`:

```toml
terminal = "Ghostty"
port = 9000
```

Precedence: environment variable > config file > default.

If the file has a mistake that makes it unreadable, commands that need the API key in it (`start`, `keygen` and the hook commands) stop with an error and leave the file as it is.

When you click a botsignal notification, it will:
1. Activate your terminal app (bring it to the foreground)
2. Focus the tmux pane where the Claude session is running (if applicable)

This works with any terminal app — Ghostty, iTerm2, Alacritty, Kitty, WezTerm, Terminal.app, etc.

Examples:

```sh
BOTSIGNAL_PORT=9000 botsignal start
BOTSIGNAL_TERMINAL=Ghostty botsignal start
```

### Git branch

Each session's `branch` is read from git when the session registers. For a session in tmux, botsignal then keeps it current from your [Claude Code status line](https://code.claude.com/docs/en/statusline). By default it looks for a branch symbol (``, ``, ``, `` or `⎇`; U+E0A0, U+E725, U+F418, U+F126 and U+2387), then a space, then the branch name. If your status line shows the branch another way, set a [regular expression](https://docs.rs/regex/latest/regex/#syntax) whose first group is the name, and restart the daemon:

```toml
branch_pattern = 'git:\(([^)]+)\)'   # matches git:(main)
```

The default pattern reads up to the next space, so a bracket or separator touching the name becomes part of it: `(⎇ main)` gives `main)`, and `⎇ main|Opus` gives `main|Opus`. A status line like that needs its own pattern:

```toml
branch_pattern = '⎇ ([^\s)|]+)'   # matches (⎇ main) and ⎇ main|Opus
```

Use single quotes. In double quotes, TOML treats each backslash as an escape, and `\(` makes the whole file unreadable.

- Claude Code redraws the status line on events such as a new message, so a branch you switch by hand while Claude is idle shows up at the next one. To see it sooner, set `refreshInterval` in Claude Code's `statusLine` setting.
- When the status line shows no branch, or the pane is too narrow to show the whole name, the session keeps the last branch read.
- A session outside tmux keeps the branch it registered with.

## Authentication

All API endpoints require a Bearer token. Before starting the daemon for the first time, generate an API key:

```sh
botsignal keygen
```

This writes an `api_key` field to `~/.config/botsignal/settings.toml` and prints the key to stdout. If you run `botsignal start` without an existing key, one is generated automatically.

The CLI subcommands (`session-add`, `session-remove`, `notify`, `state-active`) read the key from the config file and include it in requests to the daemon automatically. To query the API directly, pass the key as a Bearer token:

```sh
curl -H "Authorization: Bearer <your-api-key>" http://127.0.0.1:3456/status
```

You can also supply the key via the `BOTSIGNAL_API_KEY` environment variable, which takes precedence over the config file.

### File permissions

Because the API key is stored in plaintext, `settings.toml` must have owner-only permissions (`0600`). The daemon will refuse to start if the file is readable by group or others:

```
Error: settings file "~/.config/botsignal/settings.toml" has mode 644,
but must not be readable by group or others.
Run: chmod 600 "~/.config/botsignal/settings.toml"
```

To fix this:

```sh
chmod 600 ~/.config/botsignal/settings.toml
```

### Key rotation

To rotate your API key, run `botsignal keygen` again. This replaces the existing key in the config file. Remember to restart the daemon afterward.

## Architecture

- **Framework:** axum (async, tokio-based)
- **State:** In-memory `Arc<Mutex<HashMap>>` -- no database required
- **Recovery:** On startup the daemon scans `tmux list-panes` to re-detect active Claude sessions
- **CLI-to-daemon communication:** `session-add` and `session-remove` subcommands use reqwest to POST to the running daemon
