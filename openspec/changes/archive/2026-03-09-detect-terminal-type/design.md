## Context

claudewatch needs to know which terminal emulator the user is running so it can activate/focus the correct app when a notification is clicked. Currently:

- **tmux sessions**: terminal_app is set to `"tmux"` — focus is handled via tmux commands
- **Non-tmux sessions**: `detect_terminal_app()` walks the process ancestor chain looking for known terminal names. This works when the hook process is a direct descendant of the terminal (e.g., `Ghostty → zsh → claude → claudewatch session-add`), but may fail depending on how Claude Code spawns hook processes.
- **Fallback**: `settings.toml` has a `terminal` field and `CLAUDEWATCH_TERMINAL` env var serves as fallback when auto-detection fails (critical for tmux sessions where the terminal can't be determined from process tree or env vars). If neither is set and detection fails, it defaults to `"Terminal"`.

The current process-tree approach is sound on macOS but is the only detection strategy. Adding environment-variable-based detection provides a more reliable primary signal, with process-tree walking as a secondary strategy.

## Goals / Non-Goals

**Goals:**
- Reliably detect common terminal emulators (Ghostty, Alacritty, iTerm2, kitty, WezTerm, Warp, Hyper, Terminal.app) when running outside tmux
- Use environment variables as the primary detection mechanism (fastest, most portable)
- Keep process-tree walking as a fallback
- Integrate auto-detection as the primary strategy, with config file and `CLAUDEWATCH_TERMINAL` as fallbacks
- Work on macOS; lay groundwork for Linux compatibility

**Non-Goals:**
- Linux/Windows terminal detection implementation (future work)
- Detecting terminal emulators that don't set identifiable environment variables and aren't in the process tree
- Changing tmux session handling
- Modifying the daemon-side terminal activation logic

## Decisions

### 1. Environment variable sniffing as primary detection

**Decision**: Check terminal-specific environment variables before walking the process tree.

**Rationale**: Many modern terminals set identifying env vars that are inherited by all child processes, making detection reliable regardless of process tree shape. This is faster than process enumeration and works cross-platform.

**Detection map** (checked in order):

| Environment Variable | Terminal |
|---------------------|----------|
| `GHOSTTY_RESOURCES_DIR` | Ghostty |
| `ALACRITTY_LOG` or `ALACRITTY_SOCKET` | Alacritty |
| `KITTY_PID` or `KITTY_WINDOW_ID` | kitty |
| `WEZTERM_EXECUTABLE` or `WEZTERM_PANE` | WezTerm |
| `TERM_PROGRAM=iTerm.app` | iTerm2 |
| `TERM_PROGRAM=WarpTerminal` | Warp |
| `TERM_PROGRAM=Hyper` | Hyper |
| `TERM_PROGRAM=Apple_Terminal` | Terminal |
| `TERM_PROGRAM=ghostty` | Ghostty (fallback) |
| `TERM_PROGRAM=Alacritty` | Alacritty (fallback) |

**Alternatives considered**:
- Platform-native APIs (e.g., NSWorkspace): More complex, macOS-only, and the current `activate_terminal` already handles the activation side
- Only using `TERM_PROGRAM`: Not all terminals set it reliably; terminal-specific vars are more definitive

### 2. Detection precedence order

**Decision**: The full resolution order for terminal app becomes:

1. Auto-detection via environment variable sniffing (new)
2. Auto-detection via process-tree walking (existing)
3. `CLAUDEWATCH_TERMINAL` environment variable (fallback)
4. Config file `terminal` setting (fallback)
5. Default: `"Terminal"`

**Rationale**: Auto-detection (steps 1-2) should be tried first since it gives the most accurate answer for the current context. The config file and `CLAUDEWATCH_TERMINAL` serve as fallbacks for situations where auto-detection can't work — most importantly tmux sessions, where the terminal emulator hosting tmux can't be determined from env vars or process ancestry. In that case, users set `terminal = "Ghostty"` in settings.toml (or `CLAUDEWATCH_TERMINAL=Ghostty`) so claudewatch knows which app to activate when focusing a tmux pane.

**Alternative considered**:
- Config/env as overrides (higher priority than auto-detect): Would cause auto-detection to never fire for users who have a config file, defeating the purpose. The config is meant as a fallback hint, not an override.

### 3. Refactor detect_terminal_app to combine strategies

**Decision**: Refactor `detect_terminal_app()` to try env-var detection first, then fall back to process-tree walking. Keep the function signature the same (`-> Option<String>`).

**Rationale**: Single function, two strategies. Callers don't need to change. The env-var check is cheap (just reading env vars), so there's no performance concern with always trying it first.

### 4. Integrate into get_terminal_app precedence

**Decision**: Modify `get_terminal_app()` in settings.rs to try `detect_terminal_app()` first, then fall back to `CLAUDEWATCH_TERMINAL` env var, then config file, then default.

**Rationale**: This centralizes the resolution logic and ensures all callers benefit from auto-detection. The config/env fallbacks remain essential for tmux users who need to specify which terminal app hosts their tmux session.

## Risks / Trade-offs

- **[Risk] Environment variables may not be inherited by hook processes** → Claude Code hooks should inherit the shell environment. If a hook is spawned in a way that strips env vars, process-tree walking still serves as fallback. Mitigation: document that env passthrough is expected.
- **[Risk] False positives from stale env vars** (e.g., user starts in Ghostty, SSH into a machine, env vars persist) → This is an edge case; explicit override via `CLAUDEWATCH_TERMINAL` handles it. The process-tree fallback would also not find Ghostty in this case.
- **[Risk] New terminals not in detection map** → The map is easy to extend. Process-tree walking + config override cover unknown terminals.
- **[Trade-off] Config file default vs auto-detection ordering** → Users who explicitly set `terminal` in config expect it to be used. We distinguish "default value" from "explicitly set" by checking if the config file exists and has a non-default terminal value.
