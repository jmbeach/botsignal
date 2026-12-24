//! Tests verifying that scan_tmux_panes has been removed as part of
//! fix-tmux-pane-detection. These tests use source-level checks because
//! the change is a code removal, not a behavior addition.

/// Verify that scan_tmux_panes() is no longer defined in src/tmux.rs.
/// This test FAILS before the removal (the function still exists).
// @spec DISC-011
#[test]
fn scan_tmux_panes_not_in_tmux_rs() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tmux.rs"),
    )
    .expect("should read src/tmux.rs");

    assert!(
        !src.contains("fn scan_tmux_panes"),
        "scan_tmux_panes() should be removed from src/tmux.rs"
    );
}

/// Verify that scan_tmux_panes is no longer called in src/main.rs startup.
/// This test FAILS before the removal (the call still exists).
// @spec DISC-011
#[test]
fn scan_tmux_panes_not_called_in_main() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main.rs"),
    )
    .expect("should read src/main.rs");

    assert!(
        !src.contains("scan_tmux_panes"),
        "scan_tmux_panes() should not be called in src/main.rs"
    );
}

/// Verify that the old scan_tmux_panes-specific tests have been removed
/// from daemon_tests.rs.
// @spec DISC-011
#[test]
fn old_scan_tmux_panes_tests_removed() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/daemon_tests.rs"),
    )
    .expect("should read tests/daemon_tests.rs");

    let old_tests = [
        "tmux_pane_parsing_detects_claude_sessions",
        "tmux_not_available_returns_empty_vec",
        "no_claude_panes_returns_empty_list",
    ];

    for test_name in &old_tests {
        assert!(
            !src.contains(test_name),
            "old test '{}' should be removed from daemon_tests.rs",
            test_name
        );
    }
}
