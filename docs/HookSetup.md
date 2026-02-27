# Wiring Up Claude Code Hooks to claudewatch

## Overview

Claude Code supports **hooks** -- lifecycle callbacks that fire at specific points during a session. claudewatch relies on these hooks to track active Claude sessions on your machine. By configuring hooks in your Claude Code settings, every session automatically registers and deregisters itself with the claudewatch daemon.

Claude Code supports two hook events relevant to claudewatch:

| Hook Event      | When It Fires                                      |
|-----------------|----------------------------------------------------|
| `SessionStart`  | When a new Claude Code session begins               |
| `SessionEnd`    | When a Claude Code session ends                     |

## Prerequisites

The claudewatch daemon must be running before any hooks fire. Start it with:

```bash
claudewatch start
```

By default, the daemon listens on `127.0.0.1:3456`. You can override the port by setting the `CLAUDEWATCH_PORT` environment variable.

## Hook Configuration

Add the following to your `~/.claude/settings.json` file:

```json
{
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
            "command": "claudewatch session-remove"
          }
        ]
      }
    ],
  }
}
```

## How It Works

### stdin Payloads

Claude Code automatically pipes a JSON payload to stdin when executing a hook command. You do not need to pass the payload as an argument -- the claudewatch subcommands (`session-add`, `session-remove`) read it from stdin.

A typical `SessionStart` payload looks like:

```json
{
  "session_id": "abc123",
  "transcript_path": "/Users/you/.claude/projects/.../00893aaf-19fa-41d2-8238-13269b9b3ca0.jsonl",
  "cwd": "/Users/you/code/my-project",
  "permission_mode": "default"
}
```

### The $TMUX_PANE Variable

The `$TMUX_PANE` environment variable is set automatically by tmux in every pane (e.g. `%42`). When the hook command runs, the shell expands `$TMUX_PANE` before invoking claudewatch, so the daemon can associate the session with its tmux pane.

- If you are running Claude Code inside tmux, `$TMUX_PANE` resolves to the pane ID and claudewatch records it alongside the session.
- If you are **not** using tmux, `$TMUX_PANE` is unset and expands to an empty string. The `tmux_pane` argument is optional, so claudewatch still works -- it simply will not have a pane association for that session.

### What Each Hook Does

- **SessionStart** -- `claudewatch session-add $TMUX_PANE` reads the hook JSON from stdin, extracts the `session_id`, `transcript_path`, `cwd`, and `permission_mode`, then POSTs a request to the daemon's `/session-add` endpoint.
- **SessionEnd** -- `claudewatch session-remove` reads the hook JSON from stdin, extracts the `session_id`, and POSTs to `/session-remove` to deregister the session.

## Verifying the Setup

After configuring hooks and starting the daemon, open a new Claude Code session and then query the status endpoint:

```bash
curl http://127.0.0.1:3456/status
```

You should see your active session listed in the response:

```json
{
  "claudes": [
    {
      "session_id": "abc123",
      "transcript_path": "/Users/you/.claude/projects/.../session.jsonl",
      "cwd": "/Users/you/code/my-project",
      "permission_mode": "default",
      "tmux_pane": "%42"
    }
  ]
}
```
