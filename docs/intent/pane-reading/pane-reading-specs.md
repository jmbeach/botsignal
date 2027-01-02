---
parent: high-level-design
prefix: PANE
---

# Pane Reading — EARS Specs

## Capture

- [x] **PANE-001**: When taking a pane reading, the system shall capture the tmux pane's visible screen, without scrollback and with wrapped lines joined (`tmux capture-pane -p -J -t <pane>`), running the command through the platform segment's subprocess seam with a timeout (PLAT-TMUX-006, PLAT-TMUX-009).
- [x] **PANE-002**: Before classifying a pane capture, the system shall trim trailing whitespace from every captured line, drop the empty lines at the bottom of the capture, and keep only the last 40 remaining lines as the pane's window.
- [x] **PANE-003**: If the pane id is not a valid tmux pane id (PLAT-TMUX-001), or a pane capture command fails to start, its output cannot be read, or it exits non-zero, then the pane reading shall be unreadable; for an invalid pane id the system shall not run the capture command.
- [x] **PANE-004**: If a pane capture has not finished within 1 second, then the system shall kill the capture process and the pane reading shall be unreadable.
- [x] **PANE-005**: An unreadable pane reading shall report no state, no permission mode and no git branch, and shall carry the reason it is unreadable: an invalid pane id, a capture that failed (it could not start or its output could not be read), one that exited non-zero, or one that timed out.

## Screen landmarks

- [x] **PANE-006**: When classifying a pane window, the system shall treat as a rule line any line that, once surrounding whitespace is removed, is either made only of `─` (U+2500) characters, or is three or more `─` characters, a space, a label containing no `─`, a space, and one or more `─` characters (the input box's top border after the session is named with `/rename`).
- [x] **PANE-007**: When classifying a pane window, the system shall treat as the bottom region every line below the window's last rule line (none when the window has no rule line), and as the input box the lines between the window's last two rule lines, provided the first of those lines, once leading whitespace is removed, begins with `❯` or `!`; otherwise the window has no input box.
- [x] **PANE-008**: When classifying a pane window, the system shall take as the latest block the last run of consecutive lines that are neither empty nor rule lines, found above the input box's upper rule line when the window has an input box (PANE-007), above the window's last rule line when it has rule lines but no input box, and anywhere in the window when it has no rule line.
- [x] **PANE-009**: Every text match in pane classification shall be case-sensitive.

## State classification

- [x] **PANE-010**: When the last line of a pane window contains both `enter to select` and `esc to cancel`, the pane reading shall report `waiting_for_user`.
- [x] **PANE-011**: When the last line of a pane window contains `esc to cancel`, PANE-010 does not apply, and the window's bottom region (PANE-007) holds a line that is exactly `Would you like to proceed?` once surrounding whitespace is removed, the pane reading shall report `waiting_for_user`.
- [x] **PANE-012**: When the last line of a pane window contains `esc to cancel`, neither PANE-010 nor PANE-011 applies, and the window's bottom region (PANE-007) holds a question that ends with `?`, the pane reading shall report `waiting_for_permission`; a question is a line that, once surrounding whitespace is removed, begins with `Do you want to`, joined with a space to each line directly below it up to and including the first that ends with `?`, stopping at an empty line or an option line (one that begins, after any `❯` and whitespace, with a digit followed by `.`).
- [x] **PANE-013**: When none of PANE-010 to PANE-012 applies and the pane window's bottom region (PANE-007) contains `esc to interrupt`, the pane reading shall report `active`.
- [x] **PANE-014**: When none of PANE-010 to PANE-012 applies and the first line of the pane window's latest block (PANE-008), once leading whitespace is removed, is a spinner glyph (`·`, `✢`, `✳`, `✶`, `✻` or `✽`) followed by one or more spaces and then text in which a letter is immediately followed by the ellipsis character `…` (U+2026), the pane reading shall report `active`.
- [x] **PANE-015**: When none of PANE-010 to PANE-012 applies and the first line of the pane window's latest block (PANE-008), once leading whitespace is removed, begins with a spinner glyph (`·`, `✢`, `✳`, `✶`, `✻` or `✽`) and contains `background agent`, the pane reading shall report `active`.
- [x] **PANE-016**: When none of PANE-010 to PANE-015 applies to a pane window, the window has an input box (PANE-007), and its last line does not contain `esc to cancel`, the pane reading shall report `idle`.
- [x] **PANE-018**: When none of PANE-010 to PANE-016 applies to a pane window, the pane reading shall report the screen as unrecognised, with no state, including when the window has no input box or its last line contains `esc to cancel`.
- [x] **PANE-017**: The pane reading shall report the same state for a pane window whatever text its input box (PANE-007) holds, provided that text contains no line that is itself a rule line (PANE-006).

## Permission mode

- [x] **PANE-020**: When a pane window's bottom region (PANE-007) contains `manual mode on`, `accept edits on`, `plan mode on`, `auto mode on` or `bypass permissions on`, the pane reading shall report the permission mode `default`, `acceptEdits`, `plan`, `auto` or `bypassPermissions` respectively, taken from the lowest line that contains one of those phrases.
- [x] **PANE-021**: If a pane window has no bottom region, or its bottom region contains none of the phrases in PANE-020, then the pane reading shall report no permission mode.

## Git branch

- [x] **PANE-022**: When a pane window has an input box (PANE-007), the system shall search the lines of the window's bottom region (PANE-007) from top to bottom, matching the branch pattern in use (PANE-025, PANE-026) against each line on its own, so that no match spans two lines, and the pane reading shall report as the session's git branch the text that the pattern's first capture group matched in the leftmost match on the first line that has one, unless PANE-023 or PANE-024 applies.
- [x] **PANE-023**: If the text captured by the first match of the branch pattern (PANE-022) contains the ellipsis character `…` (U+2026) or is directly followed by it in the line, then the pane reading shall report no git branch, without considering any later match.
- [x] **PANE-024**: If a pane window has no input box (PANE-007), its bottom region contains no match of the branch pattern in use, or the first capture group of the first match is empty or took no part in the match, then the pane reading shall report no git branch.
- [x] **PANE-025**: When the daemon starts and the `branch_pattern` setting is absent or an empty string, the system shall use, for every pane reading until the daemon stops, a default branch pattern that matches one branch symbol (U+E0A0, U+E725, U+F418, U+F126 or U+2387), one or more Unicode whitespace characters, and then, as its first capture group, one or more characters that are neither whitespace nor any of `~`, `^`, `:`, `?`, `*`, `[` and `\`.
- [x] **PANE-026**: When the daemon starts and the `branch_pattern` setting (CFG-005) holds a regular expression that the Rust `regex` crate accepts, with at least one capture group, the system shall use that expression, in place of the default (PANE-025), as the branch pattern for every pane reading until the daemon stops.
- [x] **PANE-027**: If the `branch_pattern` setting is a non-empty string that the Rust `regex` crate does not accept, or that has no capture group, when the daemon starts, then the system shall print a warning to stderr that names the setting and the problem, and shall use the default branch pattern (PANE-025).
