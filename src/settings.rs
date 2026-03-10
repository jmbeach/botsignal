use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Find the config file path, checking XDG-style `~/.config/claudewatch/settings.toml` first,
/// then falling back to the platform-specific `dirs::config_dir()` location.
pub fn config_path() -> PathBuf {
    // Check ~/.config/claudewatch/settings.toml first (XDG-style, cross-platform convention)
    if let Some(home) = dirs::home_dir() {
        let xdg_path = home
            .join(".config")
            .join("claudewatch")
            .join("settings.toml");
        if xdg_path.exists() {
            return xdg_path;
        }
    }

    // Fall back to platform-specific config dir (~/Library/Application Support/ on macOS)
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("claudewatch")
        .join("settings.toml")
}

/// Application settings loaded from the config file.
#[derive(Debug, Clone, Deserialize)]
pub struct Settings {
    /// The terminal application name (e.g. "Ghostty", "iTerm2", "Terminal").
    #[serde(default = "default_terminal")]
    pub terminal: String,
    /// The port the daemon listens on.
    #[serde(default)]
    pub port: Option<u16>,
}

fn default_terminal() -> String {
    "Terminal".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            terminal: default_terminal(),
            port: None,
        }
    }
}

/// Load settings from a TOML config file at the given path.
/// Returns default settings if the file does not exist.
/// Returns default settings (with a warning) if the file is malformed.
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

/// Determine the terminal app name with precedence:
/// 1. `auto_detected` parameter (if provided) — most accurate signal
/// 2. `CLAUDEWATCH_TERMINAL` environment variable
/// 3. `terminal` key in the config file at `config_path`
/// 4. Default: `"Terminal"`
pub fn get_terminal_app(config_path: &Path, auto_detected: Option<&str>) -> String {
    if let Some(val) = auto_detected
        && !val.is_empty()
    {
        return val.to_string();
    }

    if let Ok(val) = std::env::var("CLAUDEWATCH_TERMINAL")
        && !val.is_empty()
    {
        return val;
    }

    let settings = load_settings(config_path);
    settings.terminal
}
