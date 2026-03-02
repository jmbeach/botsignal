- [chore] Archive claudewatch-daemon
- [main] New '/notify' endpoint / 'notify' command

On Notification hook, claudes will be configured to run the claudewatch cli 'notify' command which will post to the /notify endpoint to notify the user of a status update

Claude Code Notification Hook stdin:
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
Notification types (notification_type): permission_prompt, idle_prompt, auth_success, elicitation_dialog

On '/notify', send a notification to the mac notification center.
We may have to make the daemon a bundled app for this to work.

Notifications should include the TMUX session name and TMUX window name if the Clawed code instance is inside of TMUX.

- Marry up session ID info to process start time info to get pre-existing instances at startup

A problem with the current design is it relies solely on hooks to stay up to date. If the user started the claude instance prior to starting the server, then existing claude instances won't be known by the server

  1. Discover Claude processes

  Use the sysinfo crate to find all running processes named "claude", extracting each process's PID, CWD, and start time.

  2. Enumerate session files

  It scans ~/.claude/projects/ for all JSONL session files and reads sessions-index.json in each project directory to get authoritative project paths.

  3. Match by working directory

  For each process, it tries two path-matching strategies:

  - Direct path match: Compare the process CWD against the project_path from sessions-index.json (exact match or prefix/subdirectory match)
  - Encoded path fallback: Encode the process CWD (replacing / and _ with -) and compare against the project directory name (e.g. /Users/john/projects/myapp → users-john-projects-myapp)

  4. Apply a temporal constraint

  A session only matches if it was modified after the process started (with a 5-second buffer). This prevents a new Claude instance from being paired with a stale session from the same directory.

  5. Deduplicate (one-to-one)

  Processes are sorted newest-first, and each session ID can only be claimed by one process (tracked via a HashSet). This ensures a strict one-to-one PID-to-session mapping.
- On click, go to terminal window / tmux pane


---
# GBIV.md

Add features above the `---` line. Each feature starts with `- ` and an optional `[color]` tag.

Example:

- [red] My urgent feature
  A note about this feature
- [green] A less urgent feature
- An untagged backlog item

Supported tags match ROYGBIV colors: red, orange, yellow, green, blue, indigo, violet.
Untagged items appear with a dim `backlog` label.
Everything below `---` is ignored by gbiv.
