- [red] Add support for pinning a session (just updates session state to indicate pinned true)
- [orange] Include branch name, tmux session name, and tmux window name (if applicable for each)
- Disable notifications from teammates by default
- Should setup a strategy pattern for determining notification protocol. Want to support users on linux at least
  Focusing windows would also need its own strategy
- Configurable sound for notifications
- I didn't get a notification for this. I think I need a PreToolUse for AskUserQuestion
 ☐ Lookup

For looking up the app to activate, should we match by app name against running processes (more flexible, no hardcoded bundle IDs) or maintain a name-to-bundle-ID map (more precise but
needs updating for new terminals)?

❯ 1. Match by app name (Recommended)
     Iterate NSRunningApplication.runningApplications and match localizedName. Works for any terminal without maintaining a map.
  2. Bundle ID map
     Map known names to bundle IDs (e.g. Ghostty -> com.mitchellh.ghostty). More precise but requires updating for new terminals.
  3. Type something.
─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
  4. Chat about this
  5. Skip interview and plan immediately
- scan_tmux_panes only matches cmd == "claude" but Claude CLI sometimes reports its version string (e.g. 2.1.76) as the process name, causing panes to not be detected at startup. Consider removing scan_tmux_panes entirely and relying on discover_sessions which uses actual process inspection via sysinfo + build_pane_pid_map.
- Package as plugin to simplify installation

---

- [chore] Make it clear that you don't have to use tmux to use claudewatch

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
