### Requirement: Environment variable detection
The system SHALL detect the terminal emulator by checking terminal-specific environment variables before falling back to process-tree walking. The following environment variables SHALL be checked:

- `GHOSTTY_RESOURCES_DIR` → Ghostty
- `ALACRITTY_LOG` or `ALACRITTY_SOCKET` → Alacritty
- `KITTY_PID` or `KITTY_WINDOW_ID` → kitty
- `WEZTERM_EXECUTABLE` or `WEZTERM_PANE` → WezTerm
- `TERM_PROGRAM=iTerm.app` → iTerm2
- `TERM_PROGRAM=WarpTerminal` → Warp
- `TERM_PROGRAM=Hyper` → Hyper
- `TERM_PROGRAM=Apple_Terminal` → Terminal
- `TERM_PROGRAM=ghostty` → Ghostty
- `TERM_PROGRAM=Alacritty` → Alacritty

Terminal-specific variables (e.g., `GHOSTTY_RESOURCES_DIR`) SHALL take precedence over the generic `TERM_PROGRAM` variable.

#### Scenario: Ghostty detected via GHOSTTY_RESOURCES_DIR
- **WHEN** the environment variable `GHOSTTY_RESOURCES_DIR` is set
- **THEN** `detect_terminal_app()` SHALL return `Some("Ghostty")`

#### Scenario: Alacritty detected via ALACRITTY_LOG
- **WHEN** the environment variable `ALACRITTY_LOG` is set
- **THEN** `detect_terminal_app()` SHALL return `Some("Alacritty")`

#### Scenario: kitty detected via KITTY_PID
- **WHEN** the environment variable `KITTY_PID` is set
- **THEN** `detect_terminal_app()` SHALL return `Some("kitty")`

#### Scenario: WezTerm detected via WEZTERM_EXECUTABLE
- **WHEN** the environment variable `WEZTERM_EXECUTABLE` is set
- **THEN** `detect_terminal_app()` SHALL return `Some("WezTerm")`

#### Scenario: iTerm2 detected via TERM_PROGRAM
- **WHEN** the environment variable `TERM_PROGRAM` is set to `iTerm.app`
- **THEN** `detect_terminal_app()` SHALL return `Some("iTerm2")`

#### Scenario: Terminal.app detected via TERM_PROGRAM
- **WHEN** the environment variable `TERM_PROGRAM` is set to `Apple_Terminal`
- **THEN** `detect_terminal_app()` SHALL return `Some("Terminal")`

#### Scenario: Fallback to process tree
- **WHEN** no terminal-specific environment variables are set and `TERM_PROGRAM` is not set or unrecognized
- **THEN** the system SHALL fall back to the existing process-tree walking detection

#### Scenario: No detection possible
- **WHEN** neither environment variables nor process-tree walking identify a terminal
- **THEN** `detect_terminal_app()` SHALL return `None`

### Requirement: Detection precedence order
The system SHALL resolve the terminal app name using the following precedence (highest to lowest):

1. Auto-detection via environment variable sniffing
2. Auto-detection via process-tree walking
3. `CLAUDEWATCH_TERMINAL` environment variable (fallback)
4. Config file `terminal` setting (fallback)
5. Default: `"Terminal"`

The config file and `CLAUDEWATCH_TERMINAL` serve as fallbacks for when auto-detection cannot determine the terminal — most importantly for tmux sessions where the hosting terminal emulator is not discoverable from the process tree or environment.

#### Scenario: Auto-detection succeeds
- **WHEN** the process is running inside Ghostty (with `GHOSTTY_RESOURCES_DIR` set) and config file has `terminal = "kitty"`
- **THEN** the resolved terminal app SHALL be `"Ghostty"` (auto-detection wins over fallback)

#### Scenario: Auto-detection fails, CLAUDEWATCH_TERMINAL fallback
- **WHEN** auto-detection returns None (e.g., inside tmux) and `CLAUDEWATCH_TERMINAL` is set to `"Ghostty"`
- **THEN** the resolved terminal app SHALL be `"Ghostty"`

#### Scenario: Auto-detection fails, config file fallback
- **WHEN** auto-detection returns None and `CLAUDEWATCH_TERMINAL` is not set and config file has `terminal = "Ghostty"`
- **THEN** the resolved terminal app SHALL be `"Ghostty"`

#### Scenario: tmux session uses config fallback
- **WHEN** a session is in tmux, auto-detection returns None for the hosting terminal, and config has `terminal = "Ghostty"`
- **THEN** the resolved terminal app for activation purposes SHALL be `"Ghostty"`

#### Scenario: Default when nothing works
- **WHEN** auto-detection returns None, no `CLAUDEWATCH_TERMINAL` is set, and config file has default terminal
- **THEN** the resolved terminal app SHALL be `"Terminal"`

### Requirement: Unified session discovery at startup
The daemon SHALL use `discover_sessions()` as the sole mechanism for detecting Claude sessions at startup. The system SHALL NOT use tmux `pane_current_command` string matching for session detection.

#### Scenario: Claude session detected in tmux pane at startup
- **WHEN** the daemon starts up
- **AND** a Claude process is running inside a tmux pane
- **THEN** `discover_sessions()` SHALL detect the session by matching the Claude process's parent PID to the pane's shell PID via `build_pane_pid_map()`
- **AND** the session SHALL include the correct `tmux_pane`, `tmux_session_name`, and `tmux_window_name`

#### Scenario: Claude CLI reports version string as process name
- **WHEN** the daemon starts up
- **AND** a Claude CLI process is running but reports its version string (e.g. `"2.1.76"`) as the tmux `pane_current_command`
- **THEN** the session SHALL still be detected because `discover_sessions()` uses OS-level process inspection rather than tmux command name matching

#### Scenario: No Claude sessions running
- **WHEN** the daemon starts up
- **AND** no Claude processes are running in any tmux panes
- **THEN** `discover_sessions()` SHALL return an empty list for tmux-based sessions
