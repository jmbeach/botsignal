# Wiring Up Claude Code Hooks to claudewatch

## Plugin Installation (Recommended)

The easiest way to set up hooks is to use claudewatch as a Claude Code plugin:

```bash
claude --plugin-dir /path/to/claudewatch/plugin
```

This automatically registers all hooks below — no manual editing required. The rest of this document covers manual configuration for users who prefer not to use the plugin system.

## Overview

Claude Code supports **hooks** -- lifecycle callbacks that fire at specific points during a session. claudewatch relies on these hooks to track active Claude sessions on your machine. By configuring hooks in your Claude Code settings, every session automatically registers and deregisters itself with the claudewatch daemon.

Claude Code supports seven hook events relevant to claudewatch:

| Hook Event           | When It Fires                                      |
|----------------------|----------------------------------------------------|
| `SessionStart`       | When a new Claude Code session begins               |
| `SessionEnd`         | When a Claude Code session ends                     |
| `Notification`       | When Claude Code sends a notification (e.g. permission prompt, idle) |
| `Stop`               | When Claude finishes a response (task completion)   |
| `UserPromptSubmit`   | When the user submits a prompt, before Claude processes it |
| `PreToolUse`         | Before Claude uses a tool (filtered to `AskUserQuestion`) |
| `PostToolUse`        | After a tool completes (filtered to `AskUserQuestion`)    |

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
}
```

## How It Works

### stdin Payloads

Claude Code automatically pipes a JSON payload to stdin when executing a hook command. You do not need to pass the payload as an argument -- the claudewatch subcommands (`session-add`, `session-remove`) read it from stdin.

A typical `Notification` payload looks like:

```json
{
  "session_id": "abc123",
  "message": "Claude needs your permission to use Bash",
  "title": "Permission needed",
  "notification_type": "permission_prompt",
  "hook_event_name": "Notification",
  "transcript_path": "/Users/you/.claude/projects/.../00893aaf-19fa-41d2-8238-13269b9b3ca0.jsonl",
  "cwd": "/Users/you/code/my-project",
  "permission_mode": "default"
}
```

Valid `notification_type` values:

| Value                  | Description                                      |
|------------------------|--------------------------------------------------|
| `permission_prompt`    | Claude is waiting for permission to run a tool   |
| `idle_prompt`          | Claude is idle and waiting for input             |
| `auth_success`         | Authentication completed successfully            |
| `elicitation_dialog`   | Claude is presenting an elicitation dialog       |

A typical `Stop` payload looks like:

```json
{
  "session_id": "abc123",
  "transcript_path": "/Users/you/.claude/projects/.../00893aaf-19fa-41d2-8238-13269b9b3ca0.jsonl",
  "cwd": "/Users/you/code/my-project",
  "permission_mode": "default",
  "hook_event_name": "Stop",
  "stop_hook_active": true,
  "last_assistant_message": "I've completed the refactoring. Here's a summary..."
}
```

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
- **Notification** -- `claudewatch notify $TMUX_PANE` reads the hook JSON from stdin, extracts the `session_id`, `message`, `title`, and `notification_type`, then POSTs to the daemon's `/notify` endpoint to send a macOS notification.
- **Stop** -- `claudewatch notify $TMUX_PANE` also handles Stop events. When it detects `hook_event_name: "Stop"` in the payload, it constructs a "Claude finished" notification using the `last_assistant_message` as the body and POSTs to `/notify`.
- **UserPromptSubmit** -- `claudewatch state-active $TMUX_PANE` reads the hook JSON from stdin, extracts the `session_id`, and POSTs to `/state-update` to set the session state back to `active`. This completes the idle→active cycle so sessions show as running while Claude is processing.
- **PreToolUse (AskUserQuestion)** -- `claudewatch notify $TMUX_PANE` fires when Claude is about to ask the user a question via the `AskUserQuestion` tool. The `matcher` field ensures this hook only triggers for that specific tool, not every tool use. This sends a notification so you know Claude needs your input.
- **PostToolUse (AskUserQuestion)** -- `claudewatch state-active $TMUX_PANE` fires after the user answers Claude's question. This transitions the session state from `waiting_for_user` back to `active`, completing the question→answer cycle.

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
