use rand::Rng;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Find the config file path with the following precedence:
/// 1. `BOTSIGNAL_CONFIG` environment variable (useful for testing)
/// 2. XDG-style `~/.config/botsignal/settings.toml`
/// 3. Platform-specific `dirs::config_dir()` location (e.g. `~/Library/Application Support/` on macOS)
// @spec CFG-001, CFG-002, CFG-003
pub fn config_path() -> PathBuf {
    // Check BOTSIGNAL_CONFIG environment variable first (useful for testing)
    if let Ok(val) = std::env::var("BOTSIGNAL_CONFIG") {
        if !val.is_empty() {
            return PathBuf::from(val);
        }
    }

    // Check ~/.config/botsignal/settings.toml first (XDG-style, cross-platform convention)
    if let Some(home) = dirs::home_dir() {
        let xdg_path = home
            .join(".config")
            .join("botsignal")
            .join("settings.toml");
        if xdg_path.exists() {
            return xdg_path;
        }
    }

    // Fall back to platform-specific config dir (~/Library/Application Support/ on macOS)
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("botsignal")
        .join("settings.toml")
}

/// Application settings loaded from the config file.
// @spec CFG-005, CFG-006, CFG-007
#[derive(Debug, Clone, Deserialize)]
pub struct Settings {
    /// The terminal application name (e.g. "Ghostty", "iTerm2", "Terminal").
    #[serde(default = "default_terminal")]
    pub terminal: String,
    /// The port the daemon listens on.
    #[serde(default)]
    pub port: Option<u16>,
    /// The API key for authentication.
    #[serde(default)]
    pub api_key: Option<String>,
    /// The bind address for the daemon.
    #[serde(default)]
    pub bind: Option<String>,
    /// Optional notification sound name, or "none" for silence
    #[serde(default)]
    pub sound: Option<String>,
    /// Per-notification-type sound overrides
    #[serde(default)]
    pub sound_overrides: Option<HashMap<String, String>>,
}

fn default_terminal() -> String {
    "Terminal".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            terminal: default_terminal(),
            port: None,
            api_key: None,
            bind: None,
            sound: None,
            sound_overrides: None,
        }
    }
}

/// Check that the config file is not readable by group or others (Unix only).
/// Returns `Ok(())` if permissions are acceptable, or `Err` with a message if too permissive.
// @spec AUTH-010
#[cfg(unix)]
pub fn check_config_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("cannot stat {}: {}", path.display(), e))?;
    let mode = metadata.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        Err(format!(
            "settings file {:?} has mode {:o}, but must not be readable by group or others.\n\
             Run: chmod 600 {:?}",
            path, mode, path
        ))
    } else {
        Ok(())
    }
}

/// No-op on non-Unix platforms.
// @spec AUTH-011
#[cfg(not(unix))]
pub fn check_config_permissions(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Load settings from a TOML config file at the given path.
/// Returns default settings if the file does not exist.
/// Returns default settings (with a warning) if the file is malformed.
// @spec CFG-008, CFG-009, CFG-010, CFG-011
pub fn load_settings(path: &Path) -> Settings {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Settings::default();
        }
        Err(e) => {
            eprintln!("Warning: could not read config file {:?}: {}", path, e);
            return Settings::default();
        }
    };

    match toml::from_str::<Settings>(&content) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!(
                "Warning: malformed config file {:?}: {}. Using defaults.",
                path, e
            );
            Settings::default()
        }
    }
}

/// Generate a random API key: 32 random bytes encoded as a 64-character lowercase hex string.
// @spec AUTH-001, AUTH-002
pub fn generate_api_key() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// Ensure an API key exists in the config file at the given path.
/// If one is already present, return it. Otherwise generate a new one,
/// write it to the config file, and return it.
// @spec AUTH-003, AUTH-004, AUTH-005
pub fn ensure_api_key(path: &Path) -> String {
    let settings = load_settings(path);
    if let Some(key) = settings.api_key {
        return key;
    }

    let key = generate_api_key();

    // Read existing content or start fresh
    let mut content = std::fs::read_to_string(path).unwrap_or_default();
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(&format!("api_key = \"{}\"\n", key));

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, content).expect("failed to write config file");

    key
}

/// Always generate a new API key and write it to the config file, replacing any existing key.
/// Used for key rotation via the `keygen` subcommand.
// @spec AUTH-006
pub fn regenerate_api_key(path: &Path) -> String {
    let key = generate_api_key();

    // Read existing content or start fresh
    let mut content = std::fs::read_to_string(path).unwrap_or_default();

    // Replace existing api_key line if present, otherwise append
    if content.contains("api_key") {
        let mut new_lines: Vec<String> = Vec::new();
        for line in content.lines() {
            if line.trim_start().starts_with("api_key") {
                new_lines.push(format!("api_key = \"{}\"", key));
            } else {
                new_lines.push(line.to_string());
            }
        }
        content = new_lines.join("\n");
        if !content.ends_with('\n') {
            content.push('\n');
        }
    } else {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&format!("api_key = \"{}\"\n", key));
    }

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, content).expect("failed to write config file");

    key
}

/// Determine the bind address with precedence:
/// 1. Explicit `env_override` (if provided)
/// 2. `BOTSIGNAL_BIND` environment variable
/// 3. `bind` key in the config file at `config_path`
/// 4. Default: `"127.0.0.1"`
// @spec CFG-012, CFG-013
pub fn get_bind_address(config_path: &Path, env_override: Option<&str>) -> String {
    if let Some(val) = env_override
        && !val.is_empty()
    {
        return val.to_string();
    }

    if let Ok(val) = std::env::var("BOTSIGNAL_BIND")
        && !val.is_empty()
    {
        return val;
    }

    let settings = load_settings(config_path);
    settings.bind.unwrap_or_else(|| "127.0.0.1".to_string())
}

/// Determine the terminal app name with precedence:
/// 1. `auto_detected` parameter (if provided) — most accurate signal
/// 2. `BOTSIGNAL_TERMINAL` environment variable
/// 3. `terminal` key in the config file at `config_path`
/// 4. Default: `"Terminal"`
// @spec CFG-014, CFG-015, CFG-016
pub fn get_terminal_app(config_path: &Path, auto_detected: Option<&str>) -> String {
    if let Some(val) = auto_detected
        && !val.is_empty()
    {
        return val.to_string();
    }

    if let Ok(val) = std::env::var("BOTSIGNAL_TERMINAL")
        && !val.is_empty()
    {
        return val;
    }

    let settings = load_settings(config_path);
    settings.terminal
}

/// Determine the notification sound with precedence:
/// 1. Per-type override in `sound_overrides` table (if notification_type matches a key)
/// 2. `BOTSIGNAL_SOUND` environment variable
/// 3. `sound` key in the config file at `config_path`
/// 4. None (no sound specified — platform decides)
// @spec CFG-017, CFG-018, CFG-019, CFG-020, CFG-021
pub fn get_sound_for_type(config_path: &Path, notification_type: Option<&str>) -> Option<String> {
    let settings = load_settings(config_path);

    // 1. Check per-type override first
    if let Some(ntype) = notification_type {
        if let Some(ref overrides) = settings.sound_overrides {
            if let Some(sound) = overrides.get(ntype) {
                return Some(sound.clone());
            }
        }
    }

    // 2. Check BOTSIGNAL_SOUND environment variable
    if let Ok(val) = std::env::var("BOTSIGNAL_SOUND") {
        if !val.is_empty() {
            return Some(val);
        }
    }

    // 3. Fall back to config file default
    settings.sound
}
