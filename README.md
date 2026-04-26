<p align="center">
  <img src="assets/logo.svg" alt="botsignal logo" width="128" />
</p>

# botsignal

A CLI daemon that monitors and aggregates Claude Code sessions running on your machine. If you run multiple Claude instances across tmux panes, `botsignal` gives you a single REST API to query session status and manage sessions.

## Requirements

- **macOS:** No additional dependencies. Uses macOS Notification Center and accessibility APIs.
- **Linux:** Requires `xdotool` for terminal focusing and click-to-focus support.
  ```sh
  sudo apt install xdotool   # Debian/Ubuntu
  sudo pacman -S xdotool     # Arch
  sudo dnf install xdotool   # Fedora
  ```
  Note: xdotool requires an X11 session. Wayland is not currently supported.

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

The daemon listens on `127.0.0.1:3456` by default. On startup it scans tmux panes to auto-detect any already-running Claude sessions.

### 2. Register a session

Pipe Claude Code hook JSON from stdin and optionally pass the tmux pane ID:

```sh
echo '{"session_id":"abc","transcript_path":"/tmp/t.json","cwd":"/home/user","permission_mode":"default"}' \
  | botsignal session-add '%42'
```

### 3. Remove a session

```sh
echo '{"session_id":"abc"}' | botsignal session-remove
```

### 4. Send a notification

```sh
echo '{"session_id":"abc","message":"Task complete","title":"Claude Code"}' \
  | botsignal notify '%42'
```

The `notify` command also handles Stop hook events automatically. When Claude Code pipes a Stop payload (with `hook_event_name: "Stop"`), it sends a "Claude finished" notification using the `last_assistant_message` as the body.

### 5. Query active sessions

```sh
curl http://127.0.0.1:3456/status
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

## API Reference

| Method | Endpoint          | Description                              |
|--------|-------------------|------------------------------------------|
| POST   | `/session-add`    | Register a new Claude session            |
| POST   | `/session-remove` | Deregister a session by session ID       |
| POST   | `/notify`         | Send a notification (handles both Notification and Stop hooks)       |
| POST   | `/state-update`   | Set session state (`active`, `idle`, etc.) |
| GET    | `/status`         | Return all active sessions               |
| GET    | `/sessions/:session_id/messages-since-state-change` | Return all transcript entries appended after the session's last state change |

See [docs/Endpoints.md](docs/Endpoints.md) for full request/response schemas and examples.

### Session object: `last_state_change_message_uuid`

Every session returned by `GET /status` (and broadcast over the WebSocket) includes a `last_state_change_message_uuid` field. It records the `uuid` of the last transcript entry that was present at the moment the session's `current_state` last transitioned. The field is always present in the JSON; its value is `null` until the session has experienced a state transition with a non-empty transcript.

The anchor advances ONLY on real state transitions — idempotent calls to `/notify` or `/state-update` that report the current state without changing it leave the anchor unchanged.

### `GET /sessions/:session_id/messages-since-state-change`

Returns every transcript entry that was appended to the session's JSONL transcript AFTER the session's last state change.

Response shape:

```json
{
  "session_id": "abc",
  "anchor_uuid": "uuid-of-last-state-change-message-or-null",
  "anchor_found": true,
  "messages": [ /* raw JSONL entries (serde_json::Value), file order */ ]
}
```

Behavior:

- **404 Not Found** if `session_id` is unknown.
- If the transcript file is missing or unreadable: `200 OK` with `anchor_found: false` and `messages: []`.
- If `last_state_change_message_uuid` is `null` (no state change has been recorded yet): `200 OK` with `anchor_uuid: null`, `anchor_found: false`, and `messages` containing every entry in the transcript.
- If the anchor uuid is set but no longer present in the transcript (e.g. the file rotated): `200 OK` with `anchor_found: false` and `messages: []`.
- If the anchor is found: `200 OK` with `anchor_found: true` and `messages` containing every entry AFTER the anchor (exclusive), in file order. Sidechain entries (`isSidechain: true`) and uuid-less entries (e.g. `permission-mode`, `file-history-snapshot`) are included as raw JSON values.

This endpoint pairs naturally with the WebSocket: WebSocket consumers already receive every state-change event in real time and can call this endpoint on each transition to fetch the messages produced between transitions.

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

When you click a botsignal notification, it will:
1. Activate your terminal app (bring it to the foreground)
2. Focus the tmux pane where the Claude session is running (if applicable)

This works with any terminal app — Ghostty, iTerm2, Alacritty, Kitty, WezTerm, Terminal.app, etc.

Examples:

```sh
BOTSIGNAL_PORT=9000 botsignal start
BOTSIGNAL_TERMINAL=Ghostty botsignal start
```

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
