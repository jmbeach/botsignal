use botsignal::process_discovery::detect_terminal_from_env;
use std::sync::Mutex;

// Global mutex to serialize tests that manipulate environment variables.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

// Helper: list of terminal-specific env vars that could interfere with detection.
// Each test clears these before setting its own values, then restores them afterward.
const TERMINAL_ENV_VARS: &[&str] = &[
    "TERM_PROGRAM",
    "GHOSTTY_RESOURCES_DIR",
    "ALACRITTY_LOG",
    "ALACRITTY_SOCKET",
    "KITTY_PID",
    "KITTY_WINDOW_ID",
    "WEZTERM_EXECUTABLE",
    "WEZTERM_PANE",
];

fn save_env_vars() -> Vec<(&'static str, Option<String>)> {
    TERMINAL_ENV_VARS
        .iter()
        .map(|&name| (name, std::env::var(name).ok()))
        .collect()
}

fn clear_terminal_env_vars() {
    for &name in TERMINAL_ENV_VARS {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        unsafe {
            std::env::remove_var(name);
        }
    }
}

fn restore_env_vars(saved: Vec<(&'static str, Option<String>)>) {
    for (name, value) in saved {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        match value {
            Some(v) => unsafe {
                std::env::set_var(name, v);
            },
            None => unsafe {
                std::env::remove_var(name);
            },
        }
    }
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("iTerm2") when
//           TERM_PROGRAM=iTerm.app
// ---------------------------------------------------------------------------

// @spec DISC-022
#[test]
fn detect_terminal_from_env_iterm() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = save_env_vars();
    clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe {
        std::env::set_var("TERM_PROGRAM", "iTerm.app");
    }

    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("iTerm2".to_string()),
        "TERM_PROGRAM=iTerm.app should yield Some(\"iTerm2\")"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("Terminal") when
//           TERM_PROGRAM=Apple_Terminal
// ---------------------------------------------------------------------------

// @spec DISC-022
#[test]
fn detect_terminal_from_env_apple_terminal() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = save_env_vars();
    clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe {
        std::env::set_var("TERM_PROGRAM", "Apple_Terminal");
    }

    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("Terminal".to_string()),
        "TERM_PROGRAM=Apple_Terminal should yield Some(\"Terminal\")"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("Warp") when
//           TERM_PROGRAM=WarpTerminal
// ---------------------------------------------------------------------------

// @spec DISC-022
#[test]
fn detect_terminal_from_env_warp() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = save_env_vars();
    clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe {
        std::env::set_var("TERM_PROGRAM", "WarpTerminal");
    }

    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("Warp".to_string()),
        "TERM_PROGRAM=WarpTerminal should yield Some(\"Warp\")"
    );

    restore_env_vars(saved);
}
