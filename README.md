# claudewatch

A CLI daemon that monitors and aggregates Claude Code sessions running on your machine. If you run multiple Claude instances across tmux panes, `claudewatch` gives you a single REST API to query session status and manage sessions.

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
claudewatch start
```

The daemon listens on `127.0.0.1:3456` by default. On startup it scans tmux panes to auto-detect any already-running Claude sessions.

### 2. Register a session

Pipe Claude Code hook JSON from stdin and optionally pass the tmux pane ID:

```sh
echo '{"session_id":"abc","transcript_path":"/tmp/t.json","cwd":"/home/user","permission_mode":"default"}' \
  | claudewatch session-add '%42'
```

### 3. Remove a session

```sh
echo '{"session_id":"abc"}' | claudewatch session-remove
```

### 4. Send a notification

```sh
echo '{"session_id":"abc","message":"Task complete","title":"Claude Code"}' \
  | claudewatch notify '%42'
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
          "command": "claudewatch session-add $TMUX_PANE"
        }
      ]
    }
  ],
  "SessionEnd": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "claudewatch session-remove $TMUX_PANE"
        }
      ]
    }
  ],
  "Notification": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "claudewatch notify $TMUX_PANE"
        }
      ]
    }
  ],
  "Stop": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "claudewatch notify $TMUX_PANE"
        }
      ]
    }
  ],
  "UserPromptSubmit": [
    {
      "hooks": [
        {
          "type": "command",
          "command": "claudewatch state-active $TMUX_PANE"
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
          "command": "claudewatch notify $TMUX_PANE"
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
          "command": "claudewatch state-active $TMUX_PANE"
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

See [docs/Endpoints.md](docs/Endpoints.md) for full request/response schemas and examples.

## Configuration

| Variable               | Default     | Description                                      |
|------------------------|-------------|--------------------------------------------------|
| `CLAUDEWATCH_PORT`     | `3456`      | Port the daemon listens on                           |
| `CLAUDEWATCH_TERMINAL` | `Terminal`  | Terminal app to activate when clicking a notification (only needed inside tmux; outside tmux the terminal is auto-detected) |

Both settings can also be configured in `~/.config/claudewatch/settings.toml`:

```toml
terminal = "Ghostty"
port = 9000
```

Precedence: environment variable > config file > default.

When you click a claudewatch notification, it will:
1. Activate your terminal app (bring it to the foreground)
2. Focus the tmux pane where the Claude session is running (if applicable)

This works with any terminal app — Ghostty, iTerm2, Alacritty, Kitty, WezTerm, Terminal.app, etc.

Examples:

```sh
CLAUDEWATCH_PORT=9000 claudewatch start
CLAUDEWATCH_TERMINAL=Ghostty claudewatch start
```

## Authentication

All API endpoints require a Bearer token. Before starting the daemon for the first time, generate an API key:

```sh
claudewatch keygen
```

This writes an `api_key` field to `~/.config/claudewatch/settings.toml` and prints the key to stdout. If you run `claudewatch start` without an existing key, one is generated automatically.

The CLI subcommands (`session-add`, `session-remove`, `notify`, `state-active`) read the key from the config file and include it in requests to the daemon automatically. To query the API directly, pass the key as a Bearer token:

```sh
curl -H "Authorization: Bearer <your-api-key>" http://127.0.0.1:3456/status
```

You can also supply the key via the `CLAUDEWATCH_API_KEY` environment variable, which takes precedence over the config file.

### File permissions

Because the API key is stored in plaintext, `settings.toml` must have owner-only permissions (`0600`). The daemon will refuse to start if the file is readable by group or others:

```
Error: settings file "~/.config/claudewatch/settings.toml" has mode 644,
but must not be readable by group or others.
Run: chmod 600 "~/.config/claudewatch/settings.toml"
```

To fix this:

```sh
chmod 600 ~/.config/claudewatch/settings.toml
```

### Key rotation

To rotate your API key, run `claudewatch keygen` again. This replaces the existing key in the config file. Remember to restart the daemon afterward.

## Architecture

- **Framework:** axum (async, tokio-based)
- **State:** In-memory `Arc<Mutex<HashMap>>` -- no database required
- **Recovery:** On startup the daemon scans `tmux list-panes` to re-detect active Claude sessions
- **CLI-to-daemon communication:** `session-add` and `session-remove` subcommands use reqwest to POST to the running daemon
