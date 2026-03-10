- [red] Delete an older notification if a second notification comes in for the same session
- [orange] Need to detect non-tmux terminal type intelligently
- Permission mode is always null. Should be able to parse it out of the transcript file
- I didn't get a notification for this:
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

- Need a way to cleanup stale sessions. If user force quits a terminal for example, we don't get the session remove call
- Should setup a strategy pattern for determining notification protocol. Want to support users on linux at least
  Focusing windows would also need its own strategy
- Authentication. Want to be able to expose the port to the network, but don't want everyone on the network to be able to access.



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
