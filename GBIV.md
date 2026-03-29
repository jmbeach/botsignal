- [blue] Package as plugin to simplify installation
- [indigo] Have new polling loop check for discrepancies between actual state and cached state and update internal state based on reality as well as sending websocket notification if change occurred.
- Rename project to botsignal
- Branding - Add logo to README and show it in icon for notifications
- Configurable sound for notifications
- Bug: Notifications are getting suppressed even from different desktops and when different applications are selected/focused
- Bug: Notification click doesn't work on linux
- Bug: Sessions are getting reaped on linux even though they're alive. Find a cross-platform fix for getting process info consistently
- Bug: Sometimes clicking a notification from the same pane does nothing
- Add roadmap


---

- Disable notifications from teammates by default
- [chore] Make it clear that you don't have to use tmux to use botsignal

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
