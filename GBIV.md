- [red] Delete an older notification if a second notification comes in for the same session
- [orange] Need to detect non-tmux terminal type intelligently.
Currently when user is running in a non-tmux terminal, we have no way to detect which terminal they are using. Examples: Ghostty, Alacritty, iTerm2, Terminal, etc.
Need a cross-platform-compatible way to do this via the claude code hooks.
- [yellow] Permission mode is always null. Should be able to parse it out of the transcript file
- [green] Need a way to cleanup stale sessions. If user force quits a terminal for example, we don't get the session remove call
- [blue] Authentication. Want to be able to expose the port to the network, but don't want everyone on the network to be able to access.
- [indigo] Add current state field for each session to the '/status' endpoint
Use hooks to update internal state tracking


- Detect startup state of existing sessions
  At startup should detect from json lines:
  Idle — Last entry is a completed assistant message with stop_reason: "end_turn"
  Working — Recent user message or assistant message still streaming/executing tools
  WaitingForInput - Last entry is a PreToolUse hook or AskUserQuestion tool use 


- Should setup a strategy pattern for determining notification protocol. Want to support users on linux at least
  Focusing windows would also need its own strategy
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
