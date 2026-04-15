- [red] [in-progress] Bug: state_poller.rs is either not capturing changes correctly.
- Bug: These types of sessions say active forever:

  {"parentUuid":"f373f655-d0b0-4c41-a41c-8cd4e2e31622","isSidechain":false,"promptId":"041940ab-4d88-4e9f-8ef1-5b49df020aa8","type":"user","message":
    {"role":"user","content":"Well if the design was wrong. I want to start

  over."},"uuid":"897016e3-c2e4-43c0-b671-45ebb3423849","timestamp":"2026-04-05T12:46:16.919Z","permissionMode":"default","userType":"external","entr

  ypoint":"cli","cwd":"/Users/jared/code/github/jmbeach/botsignal/orange/botsignal","sessionId":"c7162eb3-6cf3-4ccd-9a0d-b4e520f2696b","version":"2.1
    .87","gitBranch":"feat/fix-cross-platform-process-info","slug":"rustling-discovering-eagle"}
    This is the last log since 8:46, but we're saying active.
- [blue] Bug: Sometimes clicking a notification from the same pane does nothing, but I don't have enough info to troubleshoot properly. Need a better methodology for debugging.
- [indigo] [in-progress] Configurable sound for notifications
- Bug: Linux startup state_poller.rs doesn't seem to work
- Bug: Doing this on vm: Sessions are getting reaped on linux even though they're alive. Need more to collect more info to determine what's going on.
  [botsignal] Config: terminal_app="Terminal", config_path="/home/ubuntu/.config/botsignal/settings.toml"
  /usr/bin/xdotool
  botsignal listening on 127.0.0.1:3456
  2026-04-05T12:41:42.190870Z  INFO botsignal::routes: POST /state-update session_id=d16a0d04-b45f-439a-9285-f89528f25469 state=active
  2026-04-05T12:41:44.083282Z  INFO botsignal::routes: POST /notify session_id=d16a0d04-b45f-439a-9285-f89528f25469 notification_type=Some("stop")
  2026-04-05T12:41:44.083314Z  INFO botsignal::routes: rejected notify for unknown session session_id=d16a0d04-b45f-439a-9285-f89528f25469
  2026-04-05T12:42:12.054852Z  INFO botsignal::routes: POST /session-remove session_id=d16a0d04-b45f-439a-9285-f89528f25469
  2026-04-05T12:42:17.075755Z  INFO botsignal::routes: POST /session-add session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9
  2026-04-05T12:42:20.372972Z  INFO botsignal::routes: POST /state-update session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9 state=active
  2026-04-05T12:42:23.766189Z  INFO botsignal::routes: POST /notify session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9 notification_type=Some("stop")
  [botsignal] Sending Linux notification: title="Claude finished", pane=None, terminal="Terminal", session="2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9"
  [botsignal] Linux notification sent, D-Bus ID=4
  2026-04-05T12:42:25.735500Z  INFO botsignal::state_poller: State poller detected state change session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9 old_state=Some("idle") new_state=active
  2026-04-05T12:42:56.062192Z  INFO botsignal::routes: POST /state-update session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9 state=active
  2026-04-05T12:42:58.435477Z  INFO botsignal::routes: POST /notify session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9 notification_type=Some("stop")
  [botsignal] Sending Linux notification: title="Claude finished", pane=None, terminal="Terminal", session="2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9"
  [botsignal] Linux notification sent, D-Bus ID=5
  2026-04-05T12:43:05.749684Z  INFO botsignal::reaper: Reaped stale session session_id=2fffb004-a0ea-4ba9-a95e-6d7b3c6415e9

- After research is done on why linux sessions are getting reaped even when alive: Find a cross-platform fix for getting process info consistently
- Tests failing when ran on ubuntu
- Bug: Notification click doesn't work on linux


---

- Epic: Plugins
- BLOCKED by... stability?: Package as plugin to simplify installation
- BLOCKED by... stability?: Spruce up README / Add roadmap
  Note: Make it clear that you don't have to use tmux to use botsignal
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
