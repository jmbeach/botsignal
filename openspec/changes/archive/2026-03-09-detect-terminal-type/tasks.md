## 1. Environment Variable Detection

- [ ] 1.1 Add `detect_terminal_from_env()` function in `src/process_discovery.rs` that checks terminal-specific env vars (`GHOSTTY_RESOURCES_DIR`, `ALACRITTY_LOG`, `ALACRITTY_SOCKET`, `KITTY_PID`, `KITTY_WINDOW_ID`, `WEZTERM_EXECUTABLE`, `WEZTERM_PANE`) and `TERM_PROGRAM` values, returning `Option<String>` with the canonical app name
- [ ] 1.2 Refactor `detect_terminal_app()` to call `detect_terminal_from_env()` first, falling back to the existing process-tree walking logic
- [ ] 1.3 Add unit tests for `detect_terminal_from_env()` covering each terminal's env var detection, `TERM_PROGRAM` fallback values, and the no-match case

## 2. Settings Precedence Integration

- [ ] 2.1 Modify `get_terminal_app()` in `src/settings.rs` to try auto-detection first (via `detect_terminal_app()`), then fall back to `CLAUDEWATCH_TERMINAL` env var, then config file `terminal` setting, then default `"Terminal"`. Remove the `env_override` parameter (no longer needed as overrides — config/env are fallbacks now)
- [ ] 2.2 Update all callers of `get_terminal_app()` to pass the auto-detected value

## 3. CLI and Discovery Integration

- [ ] 3.1 Update `Commands::SessionAdd` in `src/main.rs` to use the new `get_terminal_app()` with auto-detection for non-tmux sessions instead of calling `detect_terminal_app()` directly
- [ ] 3.2 Update `discover_sessions_with_processes()` in `src/process_discovery.rs` to call `detect_terminal_app()` for non-tmux discovered sessions instead of setting `terminal_app: None`

## 4. Testing

- [ ] 4.1 Add integration tests verifying the full precedence chain: env detection > process tree > CLAUDEWATCH_TERMINAL > config > default
- [ ] 4.2 Add tests for session-add with auto-detected terminal (non-tmux path)
- [ ] 4.3 Verify existing tmux session tests still pass (terminal_app remains "tmux" for tmux sessions)
