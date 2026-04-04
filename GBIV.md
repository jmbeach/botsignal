- [orange] [in-progress] Bug: Sessions are getting reaped on linux even though they're alive. Find a cross-platform fix for getting process info consistently
- [yellow] Have new polling loop check for discrepancies between actual state and cached state and update internal state based on reality as well as sending websocket notification if change occurred.
- [blue] Bug: Sometimes clicking a notification from the same pane does nothing, but I don't have enough info to troubleshoot properly. Need a better methodology for debugging.
- [indigo] [in-progress] Configurable sound for notifications
- [violet] Update the StateChanged event to include last lines so that ws listeners and the like always get latest chat messages on state change
  Note: Make it clear that you don't have to use tmux to use botsignal



---

- BLOCKED by orange: Bug: Notification click doesn't work on linux
- BLOCKED by... stability?: Package as plugin to simplify installation
- BLOCKED by... stability?: Spruce up README / Add roadmap
- Support opencode (Design an epic)
- Disable notifications from teammates by default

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
