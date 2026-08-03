use botsignal::process_discovery::detect_terminal_from_env;
use std::sync::Mutex;

// Global mutex to serialize tests that manipulate environment variables.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

/// Helper: clears all terminal-related env vars so tests start from a clean slate.
/// Returns a Vec of (key, Option<previous_value>) for restoration.
fn clear_terminal_env_vars() -> Vec<(&'static str, Option<String>)> {
    let keys = &[
        "GHOSTTY_RESOURCES_DIR",
        "ALACRITTY_LOG",
        "ALACRITTY_SOCKET",
        "KITTY_PID",
        "KITTY_WINDOW_ID",
        "WEZTERM_EXECUTABLE",
        "WEZTERM_PANE",
        "TERM_PROGRAM",
    ];
    keys.iter()
        .map(|&k| {
            let prev = std::env::var(k).ok();
            // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
            unsafe { std::env::remove_var(k) };
            (k, prev)
        })
        .collect()
}

/// Helper: restores previously saved env vars.
fn restore_env_vars(saved: Vec<(&str, Option<String>)>) {
    for (key, val) in saved {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        match val {
            Some(v) => unsafe { std::env::set_var(key, v) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("Ghostty") when
// GHOSTTY_RESOURCES_DIR is set
// ---------------------------------------------------------------------------

// @spec DISC-021
#[test]
fn detect_terminal_from_env_ghostty() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("GHOSTTY_RESOURCES_DIR", "/usr/share/ghostty") };
    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("Ghostty".to_string()),
        "should detect Ghostty when GHOSTTY_RESOURCES_DIR is set"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("Alacritty") when
// ALACRITTY_LOG is set
// ---------------------------------------------------------------------------

// @spec DISC-021
#[test]
fn detect_terminal_from_env_alacritty() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("ALACRITTY_LOG", "/tmp/alacritty.log") };
    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("Alacritty".to_string()),
        "should detect Alacritty when ALACRITTY_LOG is set"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("kitty") when
// KITTY_PID is set
// ---------------------------------------------------------------------------

// @spec DISC-021
#[test]
fn detect_terminal_from_env_kitty() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("KITTY_PID", "12345") };
    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("kitty".to_string()),
        "should detect kitty when KITTY_PID is set"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns Some("WezTerm") when
// WEZTERM_EXECUTABLE is set
// ---------------------------------------------------------------------------

// @spec DISC-021
#[test]
fn detect_terminal_from_env_wezterm() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = clear_terminal_env_vars();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("WEZTERM_EXECUTABLE", "/usr/bin/wezterm") };
    let result = detect_terminal_from_env();
    assert_eq!(
        result,
        Some("WezTerm".to_string()),
        "should detect WezTerm when WEZTERM_EXECUTABLE is set"
    );

    restore_env_vars(saved);
}

// ---------------------------------------------------------------------------
// detect_terminal_from_env returns None when no terminal env vars
// are set
// ---------------------------------------------------------------------------

// @spec DISC-023
#[test]
fn detect_terminal_from_env_none_when_no_vars() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let saved = clear_terminal_env_vars();

    let result = detect_terminal_from_env();
    assert_eq!(
        result, None,
        "should return None when no terminal env vars are set"
    );

    restore_env_vars(saved);
}
