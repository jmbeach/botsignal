// Tests for scripts/lint.sh, the script behind `cargo make lint`.
//
// Each test puts a stub `cargo` first on PATH, so the real checks never run.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Run lint.sh with a stub cargo whose `fmt` and `clippy` subcommands exit with
/// the given codes. Returns the script's own exit code and the log it wrote.
fn run_lint(fmt: i32, clippy: i32) -> (i32, String) {
    let dir = tempfile::tempdir().unwrap();
    let stub = dir.path().join("cargo");
    fs::write(
        &stub,
        format!(
            "#!/bin/sh\necho \"stub stderr for $1\" >&2\n\
             case \"$1\" in fmt) exit {fmt};; clippy) exit {clippy};; *) exit 99;; esac\n"
        ),
    )
    .unwrap();
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();

    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap()
    );
    let output = Command::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/lint.sh"))
        .current_dir(dir.path())
        .env("PATH", path)
        .output()
        .unwrap();
    let log = fs::read_to_string(dir.path().join("lint.log")).unwrap();
    (output.status.code().unwrap(), log)
}

#[test]
fn verdict_and_exit_code_reflect_each_checks_own_exit_code() {
    for (fmt, clippy, verdict, exit) in [
        (0, 0, "PASS", 0),
        (1, 0, "FAIL", 1),
        (0, 101, "FAIL", 1),
        (1, 101, "FAIL", 1),
    ] {
        let (code, log) = run_lint(fmt, clippy);
        let last = log.lines().last().unwrap();
        let expected = format!("lint: {verdict} fmt={fmt} clippy={clippy} finished ");
        assert!(
            last.starts_with(&expected),
            "expected {expected:?}, got {last:?}"
        );
        assert_eq!(code, exit, "script exit code for fmt={fmt} clippy={clippy}");
    }
}

#[test]
fn runs_the_exact_ci_commands_and_logs_their_output() {
    // fmt fails here, so this also checks that clippy still runs after it.
    let (_, log) = run_lint(1, 0);
    let commands: Vec<&str> = log.lines().filter(|l| l.starts_with("$ ")).collect();
    assert_eq!(
        commands,
        [
            "$ cargo fmt --all -- --check",
            "$ cargo clippy --all-targets -- -D warnings",
        ]
    );
    assert!(log.contains("stub stderr for fmt"));
    assert!(log.contains("stub stderr for clippy"));
}
