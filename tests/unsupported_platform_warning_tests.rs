// Tests for the startup warning on unsupported platforms, and for which platform
// each target selects.
//
// `unsupported_platform_warning` takes the OS name as an argument so that both
// outcomes are exercised on every host, including macOS.

use botsignal::platform::{DefaultPlatform, unsupported_platform_warning};

// @spec PLAT-010
#[test]
fn unsupported_os_warning_states_what_is_unavailable_and_what_is_supported() {
    for os in ["linux", "windows", "freebsd"] {
        let warning = unsupported_platform_warning(os)
            .unwrap_or_else(|| panic!("{os} is unsupported and must produce a warning"));

        for expected in [
            os,
            "desktop notifications",
            "click-to-focus",
            "unavailable",
            "macOS is the only supported platform",
        ] {
            assert!(
                warning.contains(expected),
                "warning for {os} must mention {expected:?}; got: {warning}"
            );
        }
    }
}

// @spec PLAT-005
#[test]
fn macos_produces_no_unsupported_platform_warning() {
    assert_eq!(unsupported_platform_warning("macos"), None);
}

// @spec PLAT-003
#[test]
fn default_platform_is_mac_platform_on_macos_and_noop_elsewhere() {
    let selected = std::any::type_name::<DefaultPlatform>();
    let expected = if cfg!(target_os = "macos") {
        "MacPlatform"
    } else {
        "NoopPlatform"
    };
    assert!(
        selected.ends_with(expected),
        "expected DefaultPlatform to be {expected}, got {selected}"
    );
}
