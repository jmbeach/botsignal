## Why

When claudewatch runs outside of tmux, it needs to know which terminal emulator the user is in so it can activate/focus the correct app on notification click. Currently, `detect_terminal_app()` in `process_discovery.rs` walks the parent process chain looking for known terminal names, but this only works when the hook is invoked from within the terminal's process tree. Claude Code hooks pipe JSON via stdin to CLI subcommands — the hook process may not share the same parent chain as the terminal, making detection unreliable. A more robust, cross-platform detection strategy is needed.

## What Changes

- Enhance terminal detection to use multiple strategies: environment variables (e.g., `$TERM_PROGRAM`, `$GHOSTTY_RESOURCES_DIR`, `$ALACRITTY_LOG`), process tree walking (existing), and platform-native APIs as fallback
- Pass detected terminal type through hook payloads so the daemon receives it from the CLI at session-add time
- Keep the existing `settings.toml` `terminal` field and `CLAUDEWATCH_TERMINAL` env var as fallbacks for when auto-detection fails (e.g., tmux sessions where the terminal can't be detected from the process tree or env vars)

## Capabilities

### New Capabilities
- `terminal-detection`: Cross-platform terminal emulator detection using environment variable sniffing, process ancestry, and platform-native fallbacks

### Modified Capabilities
- `session-management`: Session-add flow needs to use auto-detected terminal app first, falling back to config/env settings when detection fails

## Impact

- `src/process_discovery.rs` — new/enhanced detection logic
- `src/main.rs` — pass detected terminal through session-add CLI path
- `src/settings.rs` — integrate auto-detection into terminal resolution precedence
- Hook setup docs may need updating to mention environment passthrough
- No breaking changes; existing `terminal` config and `CLAUDEWATCH_TERMINAL` env var continue to work as fallbacks
