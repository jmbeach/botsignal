---
parent: high-level-design
prefix: PANE
---

# Pane Reading

## Context and Design Philosophy

This segment reads what a Claude Code session shows in its tmux pane and turns it into three answers: which state the session is in, which permission mode its status bar shows, and which git branch its status line shows. It is the primary source of current state for every session with a tmux pane (see [`docs/decisions/pane-output-drives-session-state.md`](../../decisions/pane-output-drives-session-state.md)).

The segment is deliberately narrow. It captures a pane and classifies the text. It does not decide when to read, what to do when a reading disagrees with a hook, or when to fall back to the transcript; the session-state segment owns all of that. Keeping classification a pure function over captured text means it is tested directly against real captures of Claude Code, and when Claude Code changes its screen, the fix is a marker update plus a new capture.

Classification looks only at the latest output, decides from one reading, and keys on short fixed phrases and shapes Claude Code draws for the user: footers of its dialogs, the `esc to interrupt` hint in its status bar, and its spinner line. It never interprets the conversation text itself.

## Capturing a pane

A reading captures the pane's visible screen with `tmux capture-pane -p -J -t <pane>`: visible screen only (no scrollback), with wrapped lines joined. The command runs through the platform segment's `CommandRunner` seam so tests substitute captured text for tmux.

The captured text is normalized before classification:

1. Trailing whitespace is trimmed from every line.
2. Empty lines at the bottom are dropped. A fresh or short session leaves the lower part of the screen blank.
3. The **window** is the last 40 remaining lines.

A capture that fails (tmux missing, the pane gone, its output unreadable, a non-zero exit) or does not finish within 1 second yields an **unreadable** reading, not a state. A capture that runs past the second is killed. The timeout keeps a hung tmux server from stalling every session's polling. A pane id that is not `%<digits>` (`platform`, PLAT-TMUX-001) is unreadable without running tmux, since `-t` also accepts session and window targets and a malformed id could read some other pane. An unreadable reading carries its reason (invalid pane id, capture failed, exited non-zero, timed out) so session-state can name it when it logs a switch to the fallback. Session-state decides what an unreadable reading means.

## Screen landmarks

Classification names five parts of the window:

- **Rule line:** a horizontal rule, a line that is only `─` (U+2500) characters once surrounding whitespace is removed. After the session is named with `/rename`, Claude Code labels the input box's top border with the name (`──── my-session ─`); a line of three or more `─`, a space, a label with no `─`, a space and more `─` is a rule line too. Blank lines are not rule lines.
- **Footer:** the window's last line.
- **Bottom region:** every line below the last rule line. With no dialog open it is the status bar: the permission-mode line (`⏵⏵ auto mode on (shift+tab to cycle)`) and, while Claude works, `esc to interrupt`. With a dialog open, Claude Code draws the dialog there instead, below a single rule line, and the input box and status bar are gone.
- **Input box:** Claude Code draws its prompt between two rule lines, and the prompt line starts with `❯`, or with `!` in shell mode. The input box is the region between the last two rule lines when the first line inside starts with one of those; otherwise the window has none. Checking the prompt character matters when Claude Code is restarted in the same pane: the old session's input box stays on screen, and a dialog the new session opens draws only one rule line, so the last two rule lines would otherwise enclose old output rather than a prompt.
- **Latest block:** the last paragraph (run of lines that are neither blank nor rule lines) above the input box's upper rule; above the only rule line when there is one; anywhere in the window when there is none. While Claude works, its first line is the spinner line.

Every match is case-sensitive: the markers are Claude Code's own fixed strings.

## Classification

Rules are checked in this order; the first that matches decides.

| # | State | Matches when |
|---|---|---|
| 1 | `waiting_for_user` | **Question menu.** The footer contains both `enter to select` and `esc to cancel`. |
| 2 | `waiting_for_user` | **Plan approval.** The footer contains `esc to cancel` and the bottom region contains the line `Would you like to proceed?`. |
| 3 | `waiting_for_permission` | **Permission dialog.** The footer contains `esc to cancel` and the bottom region contains a question that begins `Do you want to` and ends with `?` (`Do you want to proceed?`, `Do you want to create tmp.txt?`). Claude Code wraps a long question itself, so the question is the `Do you want to` line joined with the lines below it up to the first ending in `?`, stopping at a blank line or the first option (`❯ 1. Yes`). |
| 4 | `active` | **Working.** Any of: the bottom region contains `esc to interrupt`; the latest block's first line is a **spinner line**; the latest block's first line is a **background-agent line**. |
| 5 | `idle` | **Ready for a prompt.** The window has an input box and the footer does not contain `esc to cancel`. |
| 6 | unrecognised | None of the above. |

- A **spinner line** begins (after indentation) with a spinner glyph, then one or more spaces, then text in which a word is immediately followed by the ellipsis character `…` (U+2026, not three periods). Examples: `· Fermenting… (10s · ↓ 656 tokens · thinking)`, `✽ Baking… (16s · ↓ 80 tokens)`, `✶ Compacting conversation… (1s)`. A finished turn's summary line (`✻ Brewed for 1m 47s · done 6:48 PM`) has the glyph but no ellipsis and does not match.
- The **spinner glyphs** are `·` `✢` `✳` `✶` `✻` `✽`. The glyph alone is not a marker: it also appears in finished-turn lines and in the startup banner.
- A **background-agent line** begins with a spinner glyph and contains `background agent` (`✻ Waiting for 1 background agent to finish`). The main session has ended its turn, but it resumes by itself when the agent finishes.

Waiting rules come first because a dialog hides the input box and status bar, so no active marker can show beside it. Dialog text is looked for only in the bottom region, where every dialog is drawn, so an earlier line of conversation (Claude asking "Do you want to continue?" in prose) or text typed in the input box can't make a screen read as waiting. A dialog whose footer has `esc to cancel` but matches none of rules 1–3 (a slash-command picker the user opened, for example) is not a waiting state and falls through to rules 4–6.

`idle` needs positive evidence, the input box Claude Code draws when it waits for a prompt. Anything else is **unrecognised**: a screen that is not Claude Code's (an external editor opened from a prompt), a dialog too tall for its rule line to be in the window, an `esc to cancel` picker, or a screen whose markers have changed. An unrecognised reading has no state; session-state keeps the session's previous state and logs it, so a misread screen never turns into a confident `idle`.

Nothing typed into the input box affects the result, unless it holds a line of `─` that is itself a rule line: the classifier finds the box by its border, and text that looks like a border can't be told from one.

## Permission mode from the status bar

When the window has a bottom region, the reading also reports the permission mode its mode line shows; if more than one phrase ever appears, the lowest line decides:

| Status bar shows | Permission mode |
|---|---|
| `manual mode on` | `default` |
| `accept edits on` | `acceptEdits` |
| `plan mode on` | `plan` |
| `auto mode on` | `auto` |
| `bypass permissions on` | `bypassPermissions` |

The values are the ones Claude Code's hooks report as `permission_mode`, so a pane-read mode and a hook-reported mode are interchangeable. With no recognized phrase (for example while a dialog is open) the reading reports no mode, and a reading with no mode never clears a mode the session already has.

## Git branch from the status line

Claude Code can run a user's own command and draw its output, the **status line**, at the top of the bottom region, above the mode line. Many people show their git branch there. The reading reports the branch it finds, using one regular expression, the **branch pattern**, whose first capture group is the branch name.

The default pattern is a branch symbol, then whitespace, then the name:

```
[\u{E0A0}\u{E725}\u{F418}\u{F126}⎇]\s+([^\s~^:?*\[\\]+)
```

The symbols are the ones status lines commonly use for a branch: the Powerline symbol U+E0A0, the Nerd Font symbols U+E725, U+F418 and U+F126, and `⎇` (U+2387). The name ends at whitespace or at a character git does not allow in a branch name, so a dirty marker (`main*`) is left out.

The user can replace the pattern with the `branch_pattern` setting (`settings` § Schema and loading), for example `git:\(([^)]+)\)` for a status line that shows `git:(main)`. The setting replaces the default pattern rather than adding to it. The daemon reads and compiles it once, at startup. A pattern that is not a valid regular expression, or has no capture group, gets a warning on stderr that names the setting and the problem, and the default is used. An empty string counts as unset.

The branch is looked for like this:

1. Only in a window with an input box. Without one, the bottom region is a dialog, whose text (a command waiting for approval, say) could hold anything; Claude Code hides the status line then anyway.
2. In the bottom region, line by line from the top. The first match decides, because the status line is drawn first and the rows below it, such as the list of running agents, hold text the user did not choose.
3. A name cut short is not reported. In a narrow pane Claude Code cuts the status line and ends it with `…` (U+2026). A match is rejected when the captured name contains `…`, or when `…` comes directly after it, as it can with a pattern whose group stops before the `…`. A later match is not tried.

With no match, an empty name or a rejected one, the reading reports no branch. That says nothing about the repository, so a reading with no branch never clears the one a session has. What the status line shows is reported as it stands, including whatever it shows for a detached HEAD.

## The reading

A reading is one of:

- **readable:** a state from the table above, or unrecognised with no state, plus a permission mode or none, and a branch or none;
- **unreadable:** the capture failed.

## Sample captures

Real captures of Claude Code screens are this segment's test fixtures, kept under `tests/fixtures/pane/` and named by the state they show (`active-thinking.txt`, `perm-bash.txt`, `ask-single.txt`, `mode-auto.txt`, …). Every fixture is classified in the tests against an expected state and mode listed in the test's table, and the tests check that the table names every file in the directory. A fixture is named by the state it shows, which is usually its expected verdict; `perm-plan.txt` is the exception, a plan-approval prompt that reads `waiting_for_user`. A Claude Code screen the rules misread is fixed by adding its capture as a fixture first.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| What is read | Visible screen, last 40 lines once blank lines at the bottom are dropped | Full scrollback; only the region above the input box | Scrollback holds markers from earlier turns. Some screens draw no input box at all (every dialog), so a region defined by the input box would miss them. 40 lines covers the tallest dialog captured with room to spare. |
| Rule order | Waiting before active before idle | Active first | A dialog replaces the status bar and input box, so the two can't show together. Checking dialogs first keeps a stale spinner line above a dialog from reading as active. |
| Active markers | `esc to interrupt` in the status bar, or a spinner line, or a background-agent line | Spinner glyph alone; `esc to interrupt` alone | The glyph alone also appears in finished-turn lines and the startup banner. Requiring a word followed by `…` separates the live spinner from the finished-turn line. Either marker alone survives a narrow pane truncating the other. |
| Background agent running | `active` | `idle` (the main turn has ended) | The session resumes by itself when the agent finishes; reading it idle would notify the user to come back to a session that is not done. |
| Plan approval | `waiting_for_user` | `waiting_for_permission` | It asks the user to decide how to proceed with a plan, not to approve one tool call. |
| Where dialog text is looked for | The bottom region only | The whole window | Every captured dialog sits below the window's last rule line. Searching the whole window would let a question Claude asked in prose, or text typed in the input box, read as a dialog. |
| Unrecognized `esc to cancel` dialog | Falls through to active, else unrecognised | Treat as `waiting_for_permission`; treat as `idle` | Pickers the user opens themselves also end in `esc to cancel`; reading them as waiting would notify the user about their own menu, and reading them as `idle` would be a guess. |
| Screen matching no rule | Unrecognised: no state, the session keeps its previous state | `idle` | A catch-all `idle` would silently misreport an external editor, a tall dialog, or every session at once if Claude Code changed its markers. Requiring the input box for `idle` turns those into a visible "unrecognised" instead. |
| Input text that looks like a rule line | Out of scope: it can move the landmarks | Anchor the input box by something typing cannot imitate | Claude Code draws nothing else that marks the box; a pasted line of `─` is rare, and the next reading after it is sent is correct again. |
| Source of a branch switch | The status line in the pane already captured | Run `git rev-parse` for each session on every poll; read it in a slower loop of its own; read it when a hook arrives | The capture is already taken every cycle, so this adds no subprocess. Polling git costs a process per session per cycle. Hooks miss a switch in a session that has none wired up. The cost is that the branch is only as current as the status line (see Known Limits). |
| Default branch pattern | A set of common branch symbols, whitespace, then a name | U+E0A0 alone; any word that looks like a branch; no default | Status lines differ in which symbol they use, and the captures this segment is tested on use U+E725. Text with no symbol in front of it can't be told apart from a directory or model name. |
| Bracket or separator touching the name | Kept as part of the name by the default pattern, so `(⎇ main)` reads as `main)`; such a status line needs `branch_pattern` | End the name at a bracket or `\|`; drop a closing bracket that has no opener in the name | Git allows `)`, `]` and `\|` in branch names, so ending or trimming there would misread a branch that has one. A simple default is easy to predict, and the setting covers status lines drawn this way. |
| Overriding the branch pattern | One regular expression that replaces the default | A list tried in order; a setting for the symbol only | Alternation inside one expression already covers several shapes, and a symbol alone can't describe `git:(main)`. |
| Invalid branch pattern | Warn at startup and use the default | Refuse to start; turn branch reading off | A wrong pattern affects only the branch, so it should not stop state monitoring. |
| Matching library | The `regex` crate | Hand-written matching | A user-supplied pattern needs a real expression language. `regex` matches in linear time, so no pattern can stall the poller. |
| Cut-short branch name | Rejected | Report the visible part; match it against the repository's branches | Part of a name is a wrong name, and it would replace a correct one. Completing it needs git. |
| Flicker | One reading decides | Require two matching readings | Claude Code's markers are stable while a state lasts; smoothing would add a poll interval of latency to every change for no observed benefit. |
| Capture timeout | 1 second, then kill the process and report unreadable | No timeout; abandon the process without killing it | A capture normally returns in milliseconds; one that hangs would otherwise stall the poller, and an abandoned process would pile up behind a hung tmux server at one per pane per tick. |
| Capture flags | `-p -J`, visible screen | `-e` (escape sequences); `-S -` (scrollback) | Markers are plain text; joining wrapped lines keeps a footer or spinner line whole in a narrow pane. |

## Open Questions & Future Decisions

### Deferred

1. **Other permission dialogs.** Only Bash and file-write permission dialogs are in the fixtures. WebFetch, MCP tool and network-access dialogs are expected to share the `Do you want to …?` / `esc to cancel` shape; each is added as a fixture when first seen.
2. **Copy mode.** Whether `capture-pane` returns the live screen or the scrolled-back view while the pane is in copy mode is unverified. A capture taken while scrolled up settles it; if it returns the scrolled view, readings during copy mode can misread.
3. **Very narrow panes.** A pane narrow enough to truncate the status bar and the spinner line both is unclassified territory; no capture exists yet.

## Known Limits

- **The branch is as current as the status line.** Claude Code redraws the status line on events: a new assistant message, a finished `/compact`, a change of permission mode. A branch switched by hand while Claude is idle shows up at the next one, unless the user sets `refreshInterval` in Claude Code's `statusLine` setting, which redraws it on a timer.
- **A status line with no branch, or in a pane too narrow to show it whole, reports none.**
- **The status line decides which directory's branch it shows.** One that reads Claude's current directory follows Claude into another worktree, and the reading can't tell.

## Relies on

- The branch pattern a user can set (`settings` § Schema and loading). Pinned by `a_configured_pattern_replaces_the_default` in `tests/pane_reading_tests.rs`.

- Captures run through the platform segment's subprocess seam and its timeout (`platform` § tmux utilities, PLAT-TMUX-006, PLAT-TMUX-009). Pinned by the fixture tests, which substitute a fake runner.

## References

- `docs/high-level-design.md` § Approach, *Session states* — the four states a reading reports.

- `pane-reading-specs.md` — this segment's EARS specs (`PANE-*`).
- `docs/decisions/pane-output-drives-session-state.md` — why the pane is the primary source.
- `docs/intent/session-state/` — when readings are taken and how they combine with hooks and transcripts.
- `src/pane.rs` (capture and classification), `src/tmux.rs` (`run_with_output_timeout`).
- `tests/pane_reading_tests.rs`, `tests/fixtures/pane/`.
