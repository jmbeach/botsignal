---
node: high-level-design
---

# Decision: tmux pane output is the primary source of a session's current state

## Context

botsignal reports each session's current state as one of `active`, `idle`, `waiting_for_user` or `waiting_for_permission`. Three sources can tell it something about that state:

- **Hooks.** Claude Code runs configured hook commands at defined events (`UserPromptSubmit`, `Stop`, `Notification`, `PreToolUse`/`PostToolUse`). They are immediate, but only when they are wired up and actually fire, and they say nothing about a session that was already running when the daemon started.
- **The transcript.** Claude Code appends every turn to a JSONL file under `~/.claude/projects`. State can be inferred from the last meaningful entry: an assistant entry with `end_turn` means idle, a `tool_use` entry means waiting, a user entry means active, and so on.
- **The tmux pane.** For a session running in tmux, the pane holds what the user sees: a spinner while Claude works, a permission dialog or question menu while it waits, and neither when it is idle.

The transcript is an internal record whose shape Claude Code changes without notice, and inferring *current* state from it keeps breaking as it does. Compaction summaries are written as `user` entries, so a finished session reads as active. Skill slash commands are recorded like local commands, which inference skips, so a working session reads as idle. Large attachments push the last real entry out of the tail that is read. Each break is invisible until a user notices a wrong state, and each fix adds another special case to a growing list of entry shapes.

The pane is the surface Claude Code is designed to show people. Its spinner and dialogs change far less often than the transcript's internals, and when they do change, the change is visible to anyone who looks at the screen. A pane classifier that reads only the latest few lines of output, and decides from a handful of visible markers, has been run reliably for a long time in a comparable tool.

Not every session has a pane. Claude Code can run in a terminal outside tmux, and a session's pane can disappear or fail to capture. Getting this decision wrong in one direction leaves state broken for every tmux session whenever Claude Code reshapes its transcript. Getting it wrong in the other drops non-tmux sessions out of the state picture entirely.

## Decision Elements

**Gate (inherited): state must be inferable by polling.** The *hooks are the fast path, never the only path* tenet requires every state a hook reports to be reachable without hooks. An option that relies on hooks alone is eliminated.

**Robustness to Claude Code changes: major.** How often an option's state reading breaks when Claude Code changes, and how visible the break is. The transcript's internal shape has changed repeatedly in ways that silently broke state.

**Coverage of every session: major.** HLD goal 1 asks for an accurate state for every session on the machine, including sessions outside tmux and sessions whose pane cannot be read.

**Degrading visibly: moderate.** This comes from the *degrade loudly, never silently* tenet. When the preferred source is unavailable for a session, the user should be able to tell that state came from somewhere weaker.

**Latency of state changes: moderate.** How quickly a change shows up in `/status`, on the event stream and in notifications. Hooks set the bar; polling adds up to one interval.

**Polling cost with many sessions: minor.** Each source costs something per session on every poll interval. A transcript read can skip unchanged files by modification time. A pane capture is one `tmux capture-pane` call per pane per interval, with no cheap "unchanged" check.

## Options in the Domain

### A. Transcript inference is primary (hooks plus transcript polling)

Hooks set state immediately. A poller tails each session's transcript every few seconds, infers state from its last meaningful entry, and corrects whatever hooks set or missed. tmux is used only for discovery and click-to-focus.

- **Polling gate: passes.** The transcript poller covers every state.
- **Robustness: weak fit.** Correctness depends on an undocumented record format. Each new entry shape (compaction summaries, skill commands, oversized attachments) has broken state until a new rule was added. The break is silent: the transcript still parses, it just means something different.
- **Coverage: strong fit.** Every session has a transcript, tmux or not.
- **Degrading visibly: partial fit.** There is no weaker source to fall back to, so there is nothing to announce. Misreadings are not detected at all.
- **Latency: partial fit.** Hooks are immediate; corrections wait for the next poll.
- **Polling cost: strong fit.** Unchanged files are skipped by modification time.
- **Summary:** full coverage, bought with a state reading that breaks silently when Claude Code changes.

### B. Pane output is primary, transcript inference is the fallback

For a session with a tmux pane, a poller captures the last lines of the pane on a short fixed interval and classifies them. The spinner means `active`. A permission dialog means `waiting_for_permission`. A question menu means `waiting_for_user`. None of those means `idle`. Hooks still set state immediately as a shortcut, and the next pane reading overrules them, except for a short window right after a hook-set change while the pane redraws. A session with no pane, or whose pane cannot be captured, falls back to transcript inference, and the fallback is logged. Transcripts keep every other role: last-active time at startup, `last_lines`, state-change anchors and the window of entries since the last state change.

- **Polling gate: passes.** Pane polling, with transcript polling as the fallback, covers every state.
- **Robustness: strong fit.** The markers are the user-facing spinner and dialogs, which change rarely. When they do change, the mismatch is visible on screen, and the fix is a marker update.
- **Coverage: strong fit.** tmux sessions get pane state, and every other session keeps transcript state.
- **Degrading visibly: strong fit.** Falling back from pane to transcript is a distinct, logged event.
- **Latency: strong fit.** Hooks stay immediate, and pane polling on an interval of a second or two catches what they miss faster than the transcript poller's five seconds.
- **Polling cost: partial fit.** One capture per tmux session per interval. That is cheap at a fleet of tens of panes, but it cannot be skipped when nothing changed.
- **Summary:** robust state for tmux sessions, at the cost of maintaining two inference paths.

### C. Pane output only

As B, but transcript inference is removed. A session with no readable pane has no inferred state beyond what hooks report.

- **Polling gate: passes for tmux sessions only.** A non-tmux session relies on hooks alone, which the inherited gate rules out for those sessions.
- **Robustness: strong fit.** The same as B, with one inference path to maintain.
- **Coverage: weak fit.** Non-tmux sessions and sessions with unreadable panes lose polled state.
- **Degrading visibly: partial fit.** The gap can be announced, but there is nothing to fall back to.
- **Latency: strong fit.** The same as B.
- **Polling cost: strong fit.** Only pane captures.
- **Summary:** the simplest robust path, at the price of every session tmux can't see.

## Selection

**B: pane output is primary, transcript inference is the fallback.**

Robustness and coverage are the two major criteria, and B is the only option strong on both. A keeps coverage but leaves every tmux session's state exposed to the next silent transcript change. C fixes robustness by giving up the sessions outside tmux, which the inherited polling gate does not allow. B pays a minor polling cost and the upkeep of two inference paths. The transcript path does not grow in scope: it serves only sessions the pane cannot.

The decision turns on *hooks are the fast path, never the only path*: hooks stay a shortcut that a later pane reading can overrule, and every state stays reachable by polling. It also turns on *degrade loudly, never silently*: when a session falls back to transcript inference, botsignal says so.

What committing obligates:

- **Pane classification reads only the latest output.** It looks at the last lines of the pane, not the whole scrollback and not a region above an input box, because some prompts draw no input box. The markers it matches come from Claude Code's own output, observed in captured panes and in the strings its binary ships. It does not smooth flicker, so a single reading decides the state.
- **Pane-detected changes notify.** A change into `idle` or a waiting state that the pane detects sends a desktop notification. If Notification Center already shows a notification for that session in that state, none is sent, so a pane reading that follows a hook does not announce the hook's event a second time. Hook notifications always replace whatever the session shows, because they carry the richer message; when a pane reading beats its hook, the hook's notification replaces the pane's.
- **Permission mode comes from both the hook and the pane.** A hook that reports a mode sets it, and every pane reading that shows a mode sets it too, so a mode changed with shift+tab shows up without waiting for the next hook. Sessions found by discovery at startup, which no hook has described yet, read it from the pane. Transcript parsing of permission mode goes away.
- **Startup state comes from the pane.** A tmux session found by discovery takes its first state from a pane reading. The transcript still supplies its rough last-active time (the file's modification time) and its first state-change anchor.
- **The transcript fallback is kept as it is.** Its known misreadings (compaction summaries, skill commands, oversized attachments, sessions stuck reading active) are accepted for the sessions that use it, rather than fixed, because those sessions are the minority and every fix extends the list of entry shapes this decision moves away from.
- **Discovery is unchanged.** Running `claude` processes are still matched to session IDs through transcript and session files.
