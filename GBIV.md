- [red] Serve a websocket for use with frontends
- Detect startup state of existing sessions
  At startup should detect from json lines:
  Idle — Last entry is a completed assistant message with stop_reason: "end_turn"
  Running — Recent user message or assistant message still streaming/executing tools
  WaitingForInput - Last entry is a PreToolUse hook or AskUserQuestion tool use 


- Should setup a strategy pattern for determining notification protocol. Want to support users on linux at least
  Focusing windows would also need its own strategy
- Switch to cargo-nextest
- Configurable sound for notifications
- Disable notifications from teammates by default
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
