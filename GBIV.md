- Design a program called 'claudewatch'. 'claudewatch' is a cli daemon written in rust that serves as a one-stop shop for the state of all the claudes running on your computer.
The binary will receive the hook input from stdin:
{
  "session_id": "abc123",
  ...
}
and we will instruct users to wire up their hook like this:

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
    ]
  }
}
```

That way the program will receive the $TMUX_PANE id if defined. ex: %123

'claudewatch start' serves an http server that has a rest API.

Claudes call 'claudewatch session-start' on the SessionStart hook which will post to the /session-add endpoint.
/session-add adds a claude session to its internal state (tracked by session_id).
/status returns the list of active claude sessions running
{
  "claudes": [
    ...
  ]
}

- At startup, claudewatch scans all of the tmux panes for claude instances:
To detect a claude pane, check the cmd of the tmux pane and add it if the command name = claude
- On Notification hook, claudes will post to the /notify endpoint to notify the user of a status update
{
  "session_id": "abc123",
  "transcript_path": "/Users/.../.claude/projects/.../00893aaf-19fa-41d2-8238-13269b9b3ca0.jsonl",
  "cwd": "/Users/...",
  "permission_mode": "default",
  "hook_event_name": "Notification",
  "message": "Claude needs your permission to use Bash",
  "title": "Permission needed",
  "notification_type": "permission_prompt"
}
Notification types: permission_prompt, idle_prompt, auth_success, elicitation_dialog
- /session-remove removes a claude session from the internal state
Claudes call this on SessionEnd
