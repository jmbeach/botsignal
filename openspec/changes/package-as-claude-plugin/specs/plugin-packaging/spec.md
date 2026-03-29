## ADDED Requirements

### Requirement: Plugin manifest exists
The repo SHALL contain a `.claude-plugin/plugin.json` file with valid plugin metadata including `name`, `description`, and `version` fields.

#### Scenario: Valid manifest
- **WHEN** Claude Code loads the plugin directory
- **THEN** it SHALL find `.claude-plugin/plugin.json` with `name` set to `"claudewatch"`, a non-empty `description`, and a semver `version`

### Requirement: Plugin hooks file declares all hook events
The repo SHALL contain a `hooks/hooks.json` file declaring hooks for all 7 Claude Code hook events used by claudewatch: `SessionStart`, `SessionEnd`, `Notification`, `Stop`, `UserPromptSubmit`, `PreToolUse`, and `PostToolUse`.

#### Scenario: All hooks present
- **WHEN** Claude Code loads the plugin's `hooks/hooks.json`
- **THEN** the `hooks` object SHALL contain entries for `SessionStart`, `SessionEnd`, `Notification`, `Stop`, `UserPromptSubmit`, `PreToolUse`, and `PostToolUse`

### Requirement: Hook commands match existing CLI interface
Each hook entry SHALL invoke the same `claudewatch` subcommand and arguments as documented in `docs/HookSetup.md`.

#### Scenario: SessionStart hook
- **WHEN** the `SessionStart` hook fires
- **THEN** it SHALL execute `claudewatch session-add $TMUX_PANE`

#### Scenario: SessionEnd hook
- **WHEN** the `SessionEnd` hook fires
- **THEN** it SHALL execute `claudewatch session-remove`

#### Scenario: Notification hook
- **WHEN** the `Notification` hook fires
- **THEN** it SHALL execute `claudewatch notify $TMUX_PANE`

#### Scenario: Stop hook
- **WHEN** the `Stop` hook fires
- **THEN** it SHALL execute `claudewatch notify $TMUX_PANE`

#### Scenario: UserPromptSubmit hook
- **WHEN** the `UserPromptSubmit` hook fires
- **THEN** it SHALL execute `claudewatch state-active $TMUX_PANE`

#### Scenario: PreToolUse AskUserQuestion hook
- **WHEN** the `PreToolUse` hook fires with matcher `AskUserQuestion`
- **THEN** it SHALL execute `claudewatch notify $TMUX_PANE`

#### Scenario: PostToolUse AskUserQuestion hook
- **WHEN** the `PostToolUse` hook fires with matcher `AskUserQuestion`
- **THEN** it SHALL execute `claudewatch state-active $TMUX_PANE`

### Requirement: Plugin is loadable via --plugin-dir
The repo root SHALL be a valid Claude Code plugin directory that can be loaded with `claude --plugin-dir <repo-path>`.

#### Scenario: Load plugin locally
- **WHEN** user runs `claude --plugin-dir /path/to/claudewatch`
- **THEN** Claude Code SHALL load the plugin and register all claudewatch hooks without any manual settings.json editing
