## 1. Plugin Manifest

- [x] 1.1 Create `.claude-plugin/plugin.json` with name, description, version, and author fields

## 2. Hooks Configuration

- [x] 2.1 Create `hooks/hooks.json` with all 7 hook events (SessionStart, SessionEnd, Notification, Stop, UserPromptSubmit, PreToolUse, PostToolUse) using the same commands from `docs/HookSetup.md`

## 3. Documentation

- [x] 3.1 Update `README.md` to add plugin installation instructions (`claude --plugin-dir`)
- [x] 3.2 Update `docs/HookSetup.md` to mention the plugin as the primary installation method, keeping manual instructions as a fallback
