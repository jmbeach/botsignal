## Why

Installing claudewatch currently requires `cargo install --path .` and then manually copy-pasting a large JSON block into `~/.claude/settings.json`. This multi-step process is error-prone and discourages adoption. Claude Code now supports a native plugin system where hooks, skills, and agents live in a self-contained plugin directory. Users install plugins via `claude --plugin-dir` or through a marketplace — no manual settings.json editing required. Packaging claudewatch as a Claude Code plugin would reduce installation friction and keep hook configuration versioned alongside the code.

## What Changes

- Add `.claude-plugin/plugin.json` manifest to the repo root declaring claudewatch as a plugin
- Add `hooks/hooks.json` containing all 7 hook event definitions (SessionStart, SessionEnd, Notification, Stop, UserPromptSubmit, PreToolUse, PostToolUse) using the Claude Code plugin hooks format
- Update README and docs to show the plugin-based installation flow (`claude --plugin-dir` or marketplace install)

## Capabilities

### New Capabilities
- `plugin-packaging`: Claude Code plugin manifest and hooks configuration that allows claudewatch to be installed as a native Claude Code plugin without manually editing `settings.json`.

### Modified Capabilities

_(none — no existing spec-level requirements change; the binary CLI interface is unchanged)_

## Impact

- **New files**: `.claude-plugin/plugin.json`, `hooks/hooks.json` — both static JSON, no code changes to `src/`
- **Dependencies**: None — plugin packaging is purely declarative JSON files
- **User-facing**: Changes the recommended installation flow from manual JSON editing to `claude --plugin-dir ./path/to/claudewatch` or marketplace install
- **Backwards compatibility**: Existing manual hook configurations continue to work; the plugin is an alternative installation path
