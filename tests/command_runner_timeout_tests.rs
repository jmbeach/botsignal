//! `CommandRunner::run_with_output_timeout`: the bounded subprocess call the
//! pane capture uses, so a hung tmux server cannot stall or pile up behind
//! the poller.

use std::time::{Duration, Instant};

use botsignal::tmux::{CommandRunner, NoopCommandRunner, RealCommandRunner};

// @spec PLAT-TMUX-009
#[test]
fn a_command_that_finishes_in_time_returns_its_output() {
    let out = RealCommandRunner
        .run_with_output_timeout("printf", &["hello"], Duration::from_secs(5))
        .expect("printf should finish well inside the timeout");
    assert!(out.status.success());
    assert_eq!(out.stdout, b"hello");
}

// @spec PLAT-TMUX-009
#[test]
fn a_non_zero_exit_is_returned_as_output_not_an_error() {
    let out = RealCommandRunner
        .run_with_output_timeout("sh", &["-c", "exit 3"], Duration::from_secs(5))
        .expect("a non-zero exit is still output");
    assert_eq!(out.status.code(), Some(3));
}

// @spec PLAT-TMUX-009
#[test]
fn a_command_past_its_timeout_is_killed_and_reported_as_timed_out() {
    let marker = std::env::temp_dir().join(format!("bs-timeout-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let script = format!("sleep 2; touch {}", marker.display());

    let start = Instant::now();
    let err = RealCommandRunner
        .run_with_output_timeout("sh", &["-c", &script], Duration::from_millis(200))
        .expect_err("the command runs past its timeout");
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "returned after {:?}",
        start.elapsed()
    );

    // Killed, not abandoned: it never gets to touch the marker.
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!marker.exists(), "the timed-out process kept running");
}

// @spec PLAT-TMUX-009
#[test]
fn output_held_open_by_a_descendant_does_not_outlast_the_timeout() {
    // The shell exits at once, but its background `sleep` keeps stdout open.
    let start = Instant::now();
    let result = RealCommandRunner.run_with_output_timeout(
        "sh",
        &["-c", "sleep 3 & exit 0"],
        Duration::from_millis(200),
    );
    let took = start.elapsed();

    let err = result.expect_err("output was not collected in time");
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        took < Duration::from_millis(1500),
        "returned after {took:?}"
    );
}

// @spec PLAT-TMUX-009
#[test]
fn the_noop_runner_returns_an_empty_successful_output() {
    let out = NoopCommandRunner
        .run_with_output_timeout("tmux", &["capture-pane", "-p"], Duration::from_secs(1))
        .expect("noop never fails");
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
}
