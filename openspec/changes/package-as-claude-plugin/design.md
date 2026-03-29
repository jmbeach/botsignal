## Context

claudewatch requires 7 hook entries in `~/.claude/settings.json` to function. Currently users must manually copy-paste a large JSON block from the docs. Claude Code now supports a plugin system where a directory containing `.claude-plugin/plugin.json` and `hooks/hooks.json` can be loaded via `claude --plugin-dir` or installed from a marketplace. This is purely declarative — no code changes to the Rust source are needed.

## Goals / Non-Goals

**Goals:**
- Package claudewatch as a Claude Code plugin with a proper manifest and hooks file
- Enable installation via `claude --plugin-dir ./claudewatch` (local) or marketplace
- Maintain the same hook behavior as the current manual configuration

**Non-Goals:**
- Adding a `claudewatch setup` CLI subcommand (not needed with the plugin system)
- Modifying `~/.claude/settings.json` programmatically
- Adding skills, agents, or MCP servers to the plugin (hooks only for now)
- Publishing to a marketplace (separate effort after packaging)

## Decisions

### 1. Plugin directory lives at the repo root

**Choice**: Place `.claude-plugin/` and `hooks/` at the repo root so the repo itself is the plugin directory.

**Why**: Users can point `--plugin-dir` directly at their clone/checkout. No nested directory to navigate to. This is the standard plugin layout per Claude Code docs.

**Alternative considered**: A separate `plugin/` subdirectory. Rejected — adds an extra path segment for no benefit and diverges from the standard layout.

### 2. Hooks reference `claudewatch` binary by name (not absolute path)

**Choice**: Hook commands use `claudewatch session-add $TMUX_PANE` etc., relying on `claudewatch` being in `$PATH`.

**Why**: Same approach as the current manual setup. Users already need the binary installed. Absolute paths would break portability across machines.

### 3. No Rust code changes needed

**Choice**: This change is purely additive JSON files. The existing CLI subcommands (`session-add`, `session-remove`, `notify`, `state-active`) are unchanged.

**Why**: The plugin hooks system invokes the same shell commands that the manual `settings.json` hooks did. The binary doesn't need to know it's being invoked by a plugin vs. manual config.

## Risks / Trade-offs

- **[Risk] `claudewatch` not in PATH** → Hooks will fail silently if binary isn't installed. Mitigation: Document that `cargo install --path .` (or equivalent) is still required before using the plugin.
- **[Risk] Plugin format changes** → Claude Code plugin system is relatively new. Mitigation: The format is simple JSON; easy to update if the schema evolves.
