use rand::Rng;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, value};

/// The config file path for this process: `resolve_config_path` applied to the
/// `BOTSIGNAL_CONFIG` environment variable and the user's home directory.
pub fn config_path() -> PathBuf {
    let env_override = std::env::var("BOTSIGNAL_CONFIG").ok();
    resolve_config_path(env_override.as_deref(), dirs::home_dir().as_deref())
}

/// Determine the config file path with precedence:
/// 1. `env_override`, when non-empty
/// 2. `.config/botsignal/settings.toml` under `home`
/// 3. `./botsignal/settings.toml`, when there is no home directory
///
/// The path is returned whether or not a file exists there.
// @spec CFG-001, CFG-003, CFG-004
pub fn resolve_config_path(env_override: Option<&str>, home: Option<&Path>) -> PathBuf {
    if let Some(path) = env_override.filter(|p| !p.is_empty()) {
        return PathBuf::from(path);
    }

    home.map_or_else(|| PathBuf::from("."), |home| home.join(".config"))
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
    /// Regular expression that finds the git branch in a Claude Code status line
    #[serde(default)]
    pub branch_pattern: Option<String>,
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
            branch_pattern: None,
        }
    }
}

/// Check that the config file is not readable by group or others (Unix only).
/// Returns `Ok(())` if permissions are acceptable, or `Err` with a message if too permissive.
// @spec AUTH-010
#[cfg(unix)]
pub fn check_config_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let metadata =
        std::fs::metadata(path).map_err(|e| format!("cannot stat {}: {}", path.display(), e))?;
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

/// The settings file at `path` as both its values and an editable document,
/// empty when there is no file. Any other file that can't be used is an error,
/// so that a key is never written over settings the user could still repair.
// @spec AUTH-024, AUTH-025
fn read_for_key(path: &Path) -> Result<(Settings, DocumentMut), String> {
    let unusable = |problem: &str, error: &dyn std::fmt::Display| {
        format!(
            "settings file {} could not be {problem}, so it was left unchanged. \
             Fix it and try again: {error}",
            path.display()
        )
    };
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(unusable("read", &e)),
    };
    let settings = toml::from_str(&content).map_err(|e| unusable("parsed", &e))?;
    let document = content.parse().map_err(|e| unusable("parsed", &e))?;
    Ok((settings, document))
}

/// Set `api_key` in `document`, keeping everything else, and write it to `path`
/// atomically with owner-only permissions, creating the parent directory when
/// absent.
// @spec AUTH-007, AUTH-021, AUTH-023
fn write_api_key(path: &Path, mut document: DocumentMut, key: &str) -> Result<(), String> {
    document["api_key"] = value(key);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create the directory for {}: {e}; it is unchanged by this attempt",
                path.display()
            )
        })?;
    }
    write_secure(path, document.to_string().as_bytes()).map_err(|e| e.to_string())
}

/// Resolve `path` to the real file it names, following every symlink `path` itself names —
/// including one whose target does not exist yet — so a writer replaces a symlinked dotfile at
/// its real target instead of overwriting the symlink with a plain file. Ancestor directories
/// are resolved too where possible (e.g. a symlinked parent), without requiring the final
/// component to exist. Bounded to a handful of hops so a symlink loop cannot hang the lookup;
/// past that bound, or wherever nothing more can be resolved, the path found so far is used.
fn resolve_symlinks(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..8 {
        let meta = match std::fs::symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(_) => break,
        };
        if !meta.file_type().is_symlink() {
            break;
        }
        let Ok(target) = std::fs::read_link(&current) else {
            break;
        };
        current = if target.is_absolute() {
            target
        } else {
            current
                .parent()
                .map(|parent| parent.join(&target))
                .unwrap_or(target)
        };
    }

    match (current.parent(), current.file_name()) {
        (Some(parent), Some(name)) => std::fs::canonicalize(parent)
            .map(|real_parent| real_parent.join(name))
            .unwrap_or(current),
        _ => current,
    }
}

/// Build the path of the temporary file `write_secure` stages its write in: the same
/// directory as `real_path`, so the later rename stays on one filesystem and is atomic, with a
/// random component so concurrent writers and repeated failed attempts cannot collide on one
/// staging name.
fn staging_path(real_path: &Path) -> PathBuf {
    let dir = real_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let name = real_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.toml");
    let mut suffix = [0u8; 4];
    rand::thread_rng().fill(&mut suffix);
    let suffix = suffix
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    dir.join(format!(".{name}.tmp-{}-{suffix}", std::process::id()))
}

/// Create `tmp_path` exclusively (failing if anything — file, symlink, or directory — is
/// already there) with owner-read/write only (0600) permissions, and write `contents` to it,
/// flushed to disk before returning.
#[cfg(unix)]
fn write_staging_file(tmp_path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(tmp_path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Create `tmp_path` exclusively (failing if anything is already there) and write `contents`
/// to it, flushed to disk before returning. Non-Unix targets have no POSIX permission model to
/// enforce on the result.
#[cfg(not(unix))]
fn write_staging_file(tmp_path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(tmp_path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Explain why `write_secure` could not finish `during` its attempt on `path`: `path` is left
/// exactly as it was, because the failure happened while staging the new content or while
/// renaming the stage file over it, never while touching `path` directly. Also attempts to
/// remove `tmp_path`; if that removal itself fails for a reason other than the file already
/// being gone, the leftover path is folded into the message too, since it may hold a copy of
/// whatever secret was being written.
fn write_secure_error(
    path: &Path,
    tmp_path: &Path,
    during: &str,
    cause: std::io::Error,
) -> std::io::Error {
    let leftover = match std::fs::remove_file(tmp_path) {
        Ok(()) => String::new(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => format!(
            "; a leftover temporary file may remain at {}: {e}",
            tmp_path.display()
        ),
    };
    std::io::Error::new(
        cause.kind(),
        format!(
            "failed to {during} for {}: {cause}; it is unchanged by this attempt{leftover}",
            path.display()
        ),
    )
}

/// Write `contents` to `path` atomically: the new content is staged in a temporary file in the
/// same directory as `path`'s real target (resolving symlinks first) with owner-read/write
/// only (0600) permissions, and that temporary file is renamed over the target. A crash or a
/// full disk during the write leaves either the old content or the new content intact — never
/// an empty or partial file. On failure the temporary file is removed and the returned error
/// names `path` and states that it is unchanged by the attempt.
// @spec AUTH-022, AUTH-023
fn write_secure(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let real_path = resolve_symlinks(path);
    let tmp_path = staging_path(&real_path);

    if let Err(e) = write_staging_file(&tmp_path, contents) {
        return Err(write_secure_error(
            path,
            &tmp_path,
            "stage the settings write",
            e,
        ));
    }

    if let Err(e) = std::fs::rename(&tmp_path, &real_path) {
        return Err(write_secure_error(
            path,
            &tmp_path,
            "replace the settings file",
            e,
        ));
    }

    Ok(())
}

/// Return the API key in the settings file at `path`, generating and storing one
/// when it has none. Fails, leaving the file alone, when it can't be used.
// @spec AUTH-003, AUTH-004, AUTH-005
pub fn ensure_api_key(path: &Path) -> Result<String, String> {
    let (settings, document) = read_for_key(path)?;
    if let Some(key) = settings.api_key {
        return Ok(key);
    }
    let key = generate_api_key();
    write_api_key(path, document, &key)?;
    Ok(key)
}

/// Generate a new API key and store it in the settings file at `path`, replacing
/// any existing key. Used for key rotation via the `keygen` subcommand. Fails,
/// leaving the file alone, when it can't be used.
// @spec AUTH-006
pub fn regenerate_api_key(path: &Path) -> Result<String, String> {
    let (_, document) = read_for_key(path)?;
    let key = generate_api_key();
    write_api_key(path, document, &key)?;
    Ok(key)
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
    if let Some(ntype) = notification_type
        && let Some(ref overrides) = settings.sound_overrides
        && let Some(sound) = overrides.get(ntype)
    {
        return Some(sound.clone());
    }

    // 2. Check BOTSIGNAL_SOUND environment variable
    if let Ok(val) = std::env::var("BOTSIGNAL_SOUND")
        && !val.is_empty()
    {
        return Some(val);
    }

    // 3. Fall back to config file default
    settings.sound
}
