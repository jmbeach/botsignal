---
parent: high-level-design
prefix: PANE
---

# Pane Reading — EARS Specs

## Capture

- [ ] **PANE-001**: When taking a pane reading, the system shall capture the tmux pane's visible screen, without scrollback and with wrapped lines joined (`tmux capture-pane -p -J -t <pane>`), running the command through the platform segment's subprocess seam (PLAT-TMUX-006).
- [ ] **PANE-002**: Before classifying a pane capture, the system shall trim trailing whitespace from every captured line, drop the empty lines at the bottom of the capture, and keep only the last 40 remaining lines as the pane's window.
- [ ] **PANE-003**: If a pane capture command fails to start or exits non-zero, then the pane reading shall be unreadable.
- [ ] **PANE-004**: If a pane capture has not finished within 1 second, then the system shall stop waiting for it and the pane reading shall be unreadable.
- [ ] **PANE-005**: An unreadable pane reading shall report neither a state nor a permission mode.

## Screen landmarks

- [ ] **PANE-006**: When classifying a pane window, the system shall treat as a rule line any line made only of `─` (U+2500) characters, as the status bar every line below the window's last rule line (none when the window has no rule line), and as the input box the lines between the window's last two rule lines.
- [ ] **PANE-007**: When classifying a pane window, the system shall take as the latest block the last run of consecutive non-empty lines above the window's second-to-last rule line, or the window's last run of consecutive non-empty lines when the window has fewer than two rule lines.

## State classification

- [ ] **PANE-010**: When the last line of a pane window contains both `enter to select` and `esc to cancel`, the pane reading shall report `waiting_for_user`.
- [ ] **PANE-011**: When the last line of a pane window contains `esc to cancel`, PANE-010 does not apply, and the window holds a line that is exactly `Would you like to proceed?` once surrounding whitespace is removed, the pane reading shall report `waiting_for_user`.
- [ ] **PANE-012**: When the last line of a pane window contains `esc to cancel`, neither PANE-010 nor PANE-011 applies, and the window holds a line that, once surrounding whitespace is removed, begins with `Do you want to` and ends with `?`, the pane reading shall report `waiting_for_permission`.
- [ ] **PANE-013**: When none of PANE-010 to PANE-012 applies and the pane window's status bar (PANE-006) contains `esc to interrupt`, the pane reading shall report `active`.
- [ ] **PANE-014**: When none of PANE-010 to PANE-012 applies and the first line of the pane window's latest block (PANE-007), once leading whitespace is removed, is a spinner glyph (`·`, `✢`, `✳`, `✶`, `✻` or `✽`) followed by a space and then text in which a letter is immediately followed by the ellipsis character `…` (U+2026), the pane reading shall report `active`.
- [ ] **PANE-015**: When none of PANE-010 to PANE-012 applies and the first line of the pane window's latest block (PANE-007), once leading whitespace is removed, begins with a spinner glyph (`·`, `✢`, `✳`, `✶`, `✻` or `✽`) and contains `background agent`, the pane reading shall report `active`.
- [ ] **PANE-016**: When none of PANE-010 to PANE-015 applies to a pane window, the pane reading shall report `idle`, including when the window's last line contains `esc to cancel`.
- [ ] **PANE-017**: The pane reading shall report the same state for a pane window whatever text its input box (PANE-006) holds.

## Permission mode

- [ ] **PANE-020**: When a pane window's status bar (PANE-006) contains `manual mode on`, `accept edits on`, `plan mode on`, `auto mode on` or `bypass permissions on`, the pane reading shall report the permission mode `default`, `acceptEdits`, `plan`, `auto` or `bypassPermissions` respectively.
- [ ] **PANE-021**: If a pane window has no status bar, or its status bar contains none of the phrases in PANE-020, then the pane reading shall report no permission mode.
