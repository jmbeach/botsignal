use std::fs;
use std::path::PathBuf;

const ICON_PNG: &[u8] = include_bytes!("../assets/logo.png");

/// Returns the path to the icon PNG on disk, writing it if necessary.
/// Uses the platform cache directory (~/Library/Caches/botsignal/ on macOS,
/// ~/.cache/botsignal/ on Linux).
// @spec PLAT-009
pub fn ensure_icon_on_disk() -> Option<PathBuf> {
    let cache_dir = dirs::cache_dir()?.join("botsignal");
    let icon_path = cache_dir.join("logo.png");

    if !icon_path.exists() {
        fs::create_dir_all(&cache_dir).ok()?;
        fs::write(&icon_path, ICON_PNG).ok()?;
    }

    Some(icon_path)
}
