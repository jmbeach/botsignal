#![cfg(target_os = "linux")]
// Tests for the wm_class_for() function defined in LinuxPlatform.
//

use botsignal::platform::linux::wm_class_for;

// ---------------------------------------------------------------------------
// cla-bstt: Ghostty maps to "ghostty"
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_ghostty_returns_ghostty_lowercase() {
    assert_eq!(
        wm_class_for("Ghostty"),
        "ghostty",
        "Ghostty terminal should map to WM_CLASS 'ghostty' (lowercase)"
    );
}

// ---------------------------------------------------------------------------
// cla-bstt: Alacritty maps to "Alacritty"
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_alacritty_returns_alacritty_mixed_case() {
    assert_eq!(
        wm_class_for("Alacritty"),
        "Alacritty",
        "Alacritty terminal should map to WM_CLASS 'Alacritty' (mixed case)"
    );
}

// ---------------------------------------------------------------------------
// cla-bstt: kitty maps to "kitty"
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_kitty_returns_kitty_lowercase() {
    assert_eq!(
        wm_class_for("kitty"),
        "kitty",
        "kitty terminal should map to WM_CLASS 'kitty'"
    );
}

// ---------------------------------------------------------------------------
// cla-bstt: WezTerm maps to "org.wezfurlong.wezterm"
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_wezterm_returns_reverse_dns_class() {
    assert_eq!(
        wm_class_for("WezTerm"),
        "org.wezfurlong.wezterm",
        "WezTerm terminal should map to WM_CLASS 'org.wezfurlong.wezterm'"
    );
}

// ---------------------------------------------------------------------------
// cla-bstt: iTerm2 maps to "iTerm2"
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_iterm2_returns_iterm2() {
    assert_eq!(
        wm_class_for("iTerm2"),
        "iTerm2",
        "iTerm2 terminal should map to WM_CLASS 'iTerm2'"
    );
}

// ---------------------------------------------------------------------------
// cla-bstt: Unknown terminal falls back to the raw app name unchanged
// ---------------------------------------------------------------------------

// @spec PLAT-LINUX-013
#[test]
fn wm_class_for_unknown_terminal_falls_back_to_raw_app_name() {
    assert_eq!(
        wm_class_for("MyTerminal"),
        "MyTerminal",
        "An unknown terminal name should fall back to the raw app name as the WM_CLASS"
    );
}
