// Tests for scripts/checks.py, which runs the checks behind `cargo make lint`,
// `watch-lint`, `watch-tests` and `watch`, and writes their signal files.
//
// Each test runs the script in a temporary directory with a stub `cargo` first
// on PATH, so the real checks never run.

#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const ALL_PASS: &str = r#"<testcase name="a"/><testcase name="b"/>"#;

const TWO_FAIL: &str = r#"
<testcase name="ok"/>
<testcase name="first_bad"><failure type="test failure with exit code 101">thread 'first_bad' (12) panicked at tests/foo.rs:10:5:
assertion failed: boom
  left: 1
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace</failure></testcase>
<testcase name="second_bad"><failure type="test timeout"/></testcase>"#;

struct Sandbox(tempfile::TempDir);

impl Sandbox {
    /// A directory whose `cargo` runs the given shell commands.
    fn new(cargo: &str) -> Self {
        let sandbox = Sandbox(tempfile::tempdir().unwrap());
        let bin = sandbox.0.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let stub = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stubs/cargo");
        symlink(stub, bin.join("cargo")).unwrap();
        sandbox.set_cargo(cargo);
        sandbox
    }

    fn set_cargo(&self, body: &str) {
        // A new file, so a shell still running the old commands keeps reading those.
        let _ = fs::remove_file(self.0.path().join("bin/cargo.sh"));
        self.write("bin/cargo.sh", &format!("{body}\n"));
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.path().join(name)).unwrap_or_default()
    }

    fn command(&self, script: &str, args: &[&str]) -> Command {
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts");
        let path = std::env::var("PATH").unwrap();
        let mut command = Command::new(scripts.join(script));
        command
            .args(args)
            .current_dir(self.0.path())
            .env(
                "PATH",
                format!("{}:{path}", self.0.path().join("bin").display()),
            )
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Run a check to the end. Returns whether it exited with success, and its signal file.
    fn check(&self, name: &str) -> (bool, String) {
        let status = self.command("checks.py", &[name]).status().unwrap();
        (status.success(), self.read(&format!("{name}.signal")))
    }

    /// Wait until `file` contains `text`, which the running `child` should write.
    /// There is no deadline, since a busy machine can take any time to get there:
    /// nextest stops a test that hangs.
    fn wait_for(&self, child: &mut Child, file: &str, text: &str) -> String {
        loop {
            let exited = child.try_wait().unwrap();
            let content = self.read(file);
            if content.contains(text) {
                return content;
            }
            assert!(exited.is_none(), "exited without {text:?} in {content:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Shell commands that block until the test deletes the file `hold`, or the sandbox
/// is deleted because the test failed.
const HOLD: &str = "while [ -e hold ]; do sleep 0.1; done";

/// Shell commands that act like nextest: write a JUnit report, then exit.
fn nextest(cases: &str, exit: i32) -> String {
    format!(
        "mkdir -p target/nextest/watch\n\
         cat > target/nextest/watch/junit.xml <<'EOF'\n\
         <testsuites><testsuite>{cases}</testsuite></testsuites>\nEOF\n\
         echo 'PASS everything in detail' >&2\nexit {exit}"
    )
}

/// A shell command that prints a diagnostic the way cargo does with JSON messages.
fn diagnostic(level: &str, code: &str, line: u32, text: &str) -> String {
    let message = serde_json::json!({
        "reason": "compiler-message",
        "message": {
            "level": level,
            "message": text,
            "rendered": format!("rendered: {text}\n"),
            "code": { "code": code },
            "spans": [{
                "is_primary": true,
                "file_name": "src/a.rs",
                "line_start": line,
                "column_start": 1,
            }],
        },
    });
    format!("cat <<'EOF'\n{message}\nEOF")
}

const BUILD_FAILED: &str = r#"echo '{"reason":"build-finished","success":false}'"#;

fn assert_has(signal: &str, parts: &[&str]) {
    for part in parts {
        assert!(signal.contains(part), "no {part:?} in:\n{signal}");
    }
}

#[test]
fn passing_tests_give_only_the_verdict_and_source() {
    let sandbox = Sandbox::new(&nextest(ALL_PASS, 0));
    let (ok, signal) = sandbox.check("tests");
    assert!(ok);
    assert!(signal.starts_with("All tests passed (2). Finished "));
    assert_eq!(signal.lines().count(), 2, "{signal}");
    assert_has(&sandbox.read("watch-tests.log"), &["PASS everything"]);
}

#[test]
fn failing_tests_show_the_first_failure_and_name_the_rest() {
    let (ok, signal) = Sandbox::new(&nextest(TWO_FAIL, 100)).check("tests");
    assert!(!ok);
    assert!(signal.starts_with("2 tests failed (1 timed out), 1 passed. Finished "));
    assert_has(
        &signal,
        &[
            "First test failure: first_bad at tests/foo.rs:10: assertion failed: boom left: 1\n",
            "Also failing: second_bad\n",
            "Next: read tests/foo.rs:10, then rerun with `cargo nextest run first_bad`",
        ],
    );
}

#[test]
fn only_timeouts_are_not_called_failures() {
    let hung = r#"<testcase name="hung"><failure type="test timeout"/></testcase>"#;
    let (ok, signal) = Sandbox::new(&nextest(hung, 100)).check("tests");
    assert!(!ok);
    assert!(
        signal.starts_with("1 test timed out, 0 passed."),
        "{signal}"
    );
}

#[test]
fn compile_errors_are_not_test_failures() {
    let error = diagnostic("error", "E0425", 7, "cannot find value `y`");
    let sandbox = Sandbox::new(&format!("{error}\n{BUILD_FAILED}\nexit 101"));
    let (ok, signal) = sandbox.check("tests");
    assert!(!ok);
    assert!(signal.starts_with("Did not compile: 1 error. Finished "));
    assert_has(
        &signal,
        &["First error: src/a.rs:7: E0425: cannot find value `y`\n"],
    );
    assert_has(&sandbox.read("watch-tests.log"), &["rendered: cannot find"]);
}

#[test]
fn a_broken_runner_is_not_a_test_failure() {
    let sandbox = Sandbox::new("echo 'error: no such command: `nextest`' >&2; exit 101");
    let (ok, signal) = sandbox.check("tests");
    assert!(!ok);
    assert!(signal.starts_with("The test runner did not run properly (exit code 101)."));
    assert_has(&signal, &["First error: error: no such command"]);

    // Killed before it could say what went wrong.
    let sandbox = Sandbox::new("echo 'Compiling foo' >&2; echo 'Compiling bar' >&2; kill -9 $$");
    let (ok, signal) = sandbox.check("tests");
    assert!(!ok);
    assert_has(
        &signal,
        &["did not run properly", "Last output: Compiling bar\n"],
    );
}

#[test]
fn a_closed_stdout_changes_neither_the_result_nor_the_log() {
    // Far more output than a pipe holds, so a reader that gave up would block it.
    let noise =
        "i=0; while [ $i -lt 5000 ]; do echo \"a line of test output $i\"; i=$((i+1)); done";
    let sandbox = Sandbox::new(&format!("{noise}\n{}", nextest(ALL_PASS, 0)));
    let mut command = sandbox.command("checks.py", &["tests"]);
    let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take());
    assert!(child.wait().unwrap().success());
    assert_has(&sandbox.read("tests.signal"), &["All tests passed (2)."]);
    assert_has(
        &sandbox.read("watch-tests.log"),
        &["output 4999\n", "exit code: 0\n"],
    );
}

#[test]
fn a_run_that_cannot_start_replaces_the_last_result() {
    let sandbox = Sandbox::new(&nextest(ALL_PASS, 0));
    sandbox.check("tests");
    let log = sandbox.0.path().join("watch-tests.log");
    fs::remove_file(&log).unwrap();
    fs::create_dir(&log).unwrap();
    let (ok, signal) = sandbox.check("tests");
    assert!(!ok);
    assert_has(
        &signal,
        &["This is not a pass.", "Error: IsADirectoryError"],
    );
}

#[test]
fn a_second_run_waits_for_the_first() {
    let sandbox = Sandbox::new(&format!("echo first; {HOLD}\n{}", nextest(TWO_FAIL, 100)));
    sandbox.write("hold", "");
    let mut first = sandbox.command("checks.py", &["tests"]).spawn().unwrap();
    sandbox.wait_for(&mut first, "watch-tests.log", "first\n");
    // The second run's cargo keeps what the first one left behind. The first run
    // records how long it took once it has its result.
    sandbox.set_cargo(&format!(
        "cp watch-tests.log seen.log; cp target/checks/tests.json seen.json\n{}",
        nextest(ALL_PASS, 0)
    ));
    let mut command = sandbox.command("checks.py", &["tests"]);
    let mut second = command.stdout(Stdio::piped()).spawn().unwrap();
    let mut stdout = BufReader::new(second.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert!(line.starts_with("Waiting for another run"), "{line}");

    // Only now that the second run is waiting may the first one finish.
    fs::remove_file(sandbox.0.path().join("hold")).unwrap();
    stdout.read_to_string(&mut line).unwrap();
    assert!(second.wait().unwrap().success());
    assert!(!first.wait().unwrap().success());
    // The second run's cargo started after the first run's result, with a clean log.
    assert_ne!(sandbox.read("seen.json"), "");
    assert!(!sandbox.read("seen.log").contains("first"));
    assert_has(&sandbox.read("tests.signal"), &["All tests passed (2)."]);
}

#[test]
fn a_report_that_cannot_be_summarized_is_never_a_pass() {
    // No report, an unreadable one, an empty one, and one that contradicts the exit code.
    for cargo in [
        "exit 0".to_string(),
        nextest("<oops", 0),
        nextest("", 0),
        nextest(TWO_FAIL, 0),
        nextest(ALL_PASS, 100),
    ] {
        let (ok, signal) = Sandbox::new(&cargo).check("tests");
        assert!(!ok, "{cargo}");
        assert_has(&signal, &["scripts/checks.py failed. This is not a pass."]);
    }
}

#[test]
fn a_running_check_replaces_the_last_result_and_becomes_overdue() {
    let sandbox = Sandbox::new(&nextest(TWO_FAIL, 100));
    sandbox.check("tests");
    sandbox.set_cargo(HOLD);
    sandbox.write("hold", "");
    // The last run took an hour, so this one can't be overdue yet however slow the
    // machine is. Then it took a second, so this one becomes overdue.
    for (history, expected) in [
        ("[3600.0]", ", expected done about "),
        ("[1.0]", ", overdue: expected done about "),
    ] {
        sandbox.write("target/checks/tests.json", history);
        let mut child = sandbox.command("checks.py", &["tests"]).spawn().unwrap();
        let signal = sandbox.wait_for(&mut child, "tests.signal", expected);
        assert!(
            signal.starts_with("Tests are running. Started "),
            "{signal}"
        );
        assert!(!signal.contains("fail"), "{signal}");

        let pid = child.id().to_string();
        Command::new("kill").arg(pid).status().unwrap();
        assert!(!child.wait().unwrap().success());
        assert_has(
            &sandbox.read("tests.signal"),
            &["Tests interrupted at ", "No result."],
        );
    }
}

#[test]
fn the_expected_finish_is_unknown_without_history() {
    let sandbox = Sandbox::new(&format!("cp tests.signal seen\n{}", nextest(ALL_PASS, 0)));
    sandbox.check("tests");
    assert_has(&sandbox.read("seen"), &["expected finish unknown"]);
    sandbox.check("tests");
    // The first run was so short that this one may already be overdue.
    assert_has(&sandbox.read("seen"), &["expected done about "]);
}

#[test]
fn the_source_line_shows_when_a_result_is_stale() {
    let sandbox = Sandbox::new(&nextest(ALL_PASS, 0));
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(sandbox.0.path())
        .status();
    assert!(git.unwrap().success());
    let source = || {
        let mut command = sandbox.command("checks.py", &["source", "tests"]);
        let output = command.stdout(Stdio::piped()).output().unwrap();
        format!("Source: {}", String::from_utf8(output.stdout).unwrap())
    };

    sandbox.write("src/a.rs", "one");
    let (_, signal) = sandbox.check("tests");
    assert!(signal.ends_with(&source()), "{signal}");
    sandbox.write("README.md", "not covered by the tests");
    assert!(signal.ends_with(&source()), "{signal}");
    sandbox.write("src/a.rs", "two");
    assert!(!signal.ends_with(&source()), "{signal}");

    sandbox.set_cargo(&format!("echo three > src/a.rs\n{}", nextest(ALL_PASS, 0)));
    let (_, signal) = sandbox.check("tests");
    assert_has(&signal, &["The source changed during this run"]);
}

#[test]
fn changing_the_rust_version_makes_every_result_stale() {
    let sandbox = Sandbox::new("true");
    let git = Command::new("git")
        .args(["init", "-q"])
        .current_dir(sandbox.0.path())
        .status();
    assert!(git.unwrap().success());
    let source = |check: &str| {
        let mut command = sandbox.command("checks.py", &["source", check]);
        let output = command.stdout(Stdio::piped()).output().unwrap();
        assert!(output.status.success());
        output.stdout
    };
    for (file, checks) in [
        ("rust-toolchain.toml", &["tests", "lint", "build"][..]),
        // A test compares its Rust version with rust-toolchain.toml.
        (".github/workflows/ci.yml", &["tests"][..]),
    ] {
        let before: Vec<_> = checks.iter().map(|check| source(check)).collect();
        sandbox.write(file, "1.2.3");
        for (check, before) in checks.iter().zip(before) {
            assert_ne!(source(check), before, "{check} ignores {file}");
        }
    }
}

#[test]
fn an_unknown_source_is_never_shown_as_current() {
    // The sandbox isn't a git repository.
    let sandbox = Sandbox::new(&nextest(ALL_PASS, 0));
    let (_, signal) = sandbox.check("tests");
    assert_has(&signal, &["Source: unknown, so this may be stale. fatal: "]);
    let mut command = sandbox.command("checks.py", &["source", "tests"]);
    let output = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_has(
        &String::from_utf8(output.stderr).unwrap(),
        &["any signal may be stale", "fatal: "],
    );
}

#[test]
fn lint_runs_both_checks_and_reports_each() {
    // lint.sh is what CI and `cargo make lint` run.
    let clippy = [
        diagnostic("error", "clippy::needless_return", 1, "unneeded return"),
        diagnostic("error", "clippy::needless_return", 1, "unneeded return"),
        diagnostic("error", "clippy::needless_return", 2, "unneeded return"),
        diagnostic("error", "unused_variables", 3, "unused variable"),
    ]
    .join("\n");
    let fmt = "echo \"Diff in $PWD/src/b.rs:4:\"";
    for (fmt_exit, clippy_exit, headline) in [
        (0, 0, "Lint passed. Finished "),
        (1, 0, "Lint failed: 1 file not formatted. "),
        (0, 101, "Lint failed: 3 clippy problems. "),
        (
            1,
            101,
            "Lint failed: 3 clippy problems, 1 file not formatted. ",
        ),
    ] {
        let fmt = if fmt_exit == 0 { "" } else { fmt };
        let clippy = if clippy_exit == 0 { "" } else { &clippy };
        let sandbox = Sandbox::new(&format!(
            "if [ $1 = fmt ]; then :\n{fmt}\nexit {fmt_exit}; fi\n{clippy}\nexit {clippy_exit}"
        ));
        let status = sandbox.command("lint.sh", &[]).status().unwrap();
        let signal = sandbox.read("lint.signal");
        assert_eq!(status.success(), fmt_exit + clippy_exit == 0, "{signal}");
        assert!(signal.starts_with(headline), "{signal}");
        if fmt_exit != 0 {
            assert_has(&signal, &["Needs `cargo fmt --all`: src/b.rs\n"]);
        }
        if clippy_exit != 0 {
            assert_has(
                &signal,
                &[
                    "First problem: src/a.rs:1: clippy::needless_return: unneeded return\n",
                    "By lint: clippy::needless_return x2, unused_variables x1\n",
                ],
            );
        }
        let log = sandbox.read("lint.log");
        let commands: Vec<&str> = log.lines().filter(|l| l.starts_with("$ ")).collect();
        assert_eq!(
            commands,
            [
                "$ cargo fmt --all -- --check",
                "$ cargo clippy --all-targets --message-format=json -- -D warnings",
            ]
        );
    }
}

#[test]
fn lint_separates_compile_errors_and_broken_tools_from_lint_problems() {
    let error = diagnostic("error", "E0425", 7, "cannot find value `y`");
    let (ok, signal) =
        Sandbox::new(&format!("[ $1 = fmt ] && exit 0\n{error}\nexit 101")).check("lint");
    assert!(!ok);
    assert!(signal.starts_with("Did not compile: 1 error."), "{signal}");

    for tool in ["fmt", "clippy"] {
        let (ok, signal) = Sandbox::new(&format!("[ $1 != {tool} ]")).check("lint");
        assert!(!ok);
        let headline = format!("cargo {tool} did not run properly (exit code 1).");
        assert!(signal.starts_with(&headline), "{signal}");
    }
}

#[test]
fn build_passes_with_warnings() {
    let warning = diagnostic("warning", "unused_variables", 3, "unused variable");
    let (ok, signal) = Sandbox::new(&warning).check("build");
    assert!(ok);
    assert!(signal.starts_with("Build passed with 1 warning."));
    assert_has(&signal, &["src/a.rs:3: unused_variables: unused variable"]);
}

#[test]
fn the_daemon_is_started_and_its_output_logged() {
    let sandbox = Sandbox::new("echo \"$@\"; echo oops >&2");
    sandbox.command("checks.py", &["daemon"]).status().unwrap();
    assert_eq!(
        sandbox.read("daemon.log"),
        "run --color never start\noops\n"
    );
}

#[test]
fn stopping_the_daemon_logs_its_shutdown() {
    let sandbox =
        Sandbox::new("trap 'echo bye; exit 0' TERM; echo up; while :; do sleep 0.1; done");
    let mut child = sandbox.command("checks.py", &["daemon"]).spawn().unwrap();
    sandbox.wait_for(&mut child, "daemon.log", "up\n");
    let pid = child.id().to_string();
    Command::new("kill").arg(pid).status().unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(sandbox.read("daemon.log"), "up\nbye\n");
}

#[test]
fn the_daemon_log_is_limited_in_size() {
    let sandbox = Sandbox::new("for i in 1 2 3 4 5 6 7 8 9; do echo \"line $i\"; done");
    let mut daemon = sandbox.command("checks.py", &["daemon"]);
    daemon.env("DAEMON_LOG_BYTES", "21").status().unwrap();
    assert_eq!(sandbox.read("daemon.log.1"), "line 4\nline 5\nline 6\n");
    assert_eq!(sandbox.read("daemon.log"), "line 7\nline 8\nline 9\n");
}
