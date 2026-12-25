//! `session-add` finding the Claude process it runs under, exercised with real
//! process trees. The stand-in for Claude is a copy of bash named `claude`.

use botsignal::models::{AppState, State};
use botsignal::process_discovery::enumerate_claude_processes;
use botsignal::reaper::run_sweep_shared;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

const REGISTER: &str = r#""$BOTSIGNAL" session-add %42 < "$PAYLOAD""#;

struct Fixture {
    dir: tempfile::TempDir,
    state: AppState,
    port: u16,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::copy("/bin/bash", &claude).unwrap();
        // macOS kills a copied system binary until it is signed again.
        #[cfg(target_os = "macos")]
        {
            let signed = Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(&claude)
                .output()
                .unwrap();
            assert!(signed.status.success(), "{signed:?}");
        }

        std::fs::write(
            dir.path().join("payload.json"),
            json!({"session_id": "sess-1", "cwd": "/not/the/process/directory"}).to_string(),
        )
        .unwrap();
        // Runs itself $1 more levels down under the shell $2, then registers.
        std::fs::write(
            dir.path().join("nest.sh"),
            format!(
                "if [ \"$1\" -eq 0 ]; then {REGISTER}; else \"$2\" \"$0\" $(($1 - 1)) \"$2\"; fi\nexit $?\n"
            ),
        )
        .unwrap();

        let state: AppState = Arc::new(Mutex::new(State::with_platform(
            botsignal::platform::NoopPlatform,
        )));
        let app = botsignal::build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { dir, state, port }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, program: PathBuf) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(self.dir.path())
            .env("HOME", self.dir.path())
            .env("BOTSIGNAL_CONFIG", self.path("settings.toml"))
            .env("BOTSIGNAL_API_KEY", "test-key")
            .env("BOTSIGNAL_BIND", "127.0.0.1")
            .env("BOTSIGNAL_PORT", self.port.to_string())
            .env("BOTSIGNAL", env!("CARGO_BIN_EXE_botsignal"))
            .env("CLAUDE", self.path("claude"))
            .env("PAYLOAD", self.path("payload.json"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }

    fn claude(&self) -> Command {
        self.command(self.path("claude"))
    }

    /// The registered session's `pid` as emitted.
    fn registered_pid(&self) -> Option<Value> {
        let state = self.state.lock().unwrap();
        let session = state.sessions.get("sess-1").expect("not registered");
        serde_json::to_value(session).unwrap().get("pid").cloned()
    }
}

/// Runs the command to completion and returns its pid with its output.
fn run(mut cmd: Command) -> (u32, Output) {
    let child = cmd.spawn().unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    (pid, output)
}

// @spec DISC-026, CLI-029
#[tokio::test(flavor = "multi_thread")]
async fn sends_the_pid_of_the_claude_process_above_an_intermediate_shell() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    cmd.arg(f.path("nest.sh")).args(["1", "/bin/bash"]);
    let (claude, _) = run(cmd);
    assert_eq!(f.registered_pid(), Some(json!(claude)));
}

// @spec DISC-026, CLI-029
#[tokio::test(flavor = "multi_thread")]
async fn a_claude_session_started_from_another_sessions_shell_is_its_own_session() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    // claude -> bash -> claude (prints its pid) -> session-add
    cmd.args([
        "-c",
        r#"/bin/bash -c '"$CLAUDE" -c "$INNER"; exit $?'; exit $?"#,
    ])
    .env("INNER", format!("echo $$; {REGISTER}; exit $?"));
    let (_, output) = run(cmd);
    let inner: u32 = String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(f.registered_pid(), Some(json!(inner)));
}

// @spec DISC-026
#[tokio::test(flavor = "multi_thread")]
async fn a_claude_process_exactly_20_ancestors_up_is_found() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    cmd.arg(f.path("nest.sh")).args(["19", "/bin/bash"]);
    let (claude, _) = run(cmd);
    assert_eq!(f.registered_pid(), Some(json!(claude)));
}

// @spec DISC-027, CLI-030
#[tokio::test(flavor = "multi_thread")]
async fn a_claude_process_21_ancestors_up_is_not_found() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    cmd.arg(f.path("nest.sh")).args(["20", "/bin/bash"]);
    run(cmd);
    assert_eq!(f.registered_pid(), Some(Value::Null));
}

// @spec DISC-026
#[tokio::test(flavor = "multi_thread")]
async fn a_run_of_nested_claude_processes_is_followed_past_20_ancestors() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    cmd.arg(f.path("nest.sh")).arg("24").arg(f.path("claude"));
    let (topmost, _) = run(cmd);
    assert_eq!(f.registered_pid(), Some(json!(topmost)));
}

/// The registering shell outlives its parent, so nothing above it is Claude
/// even when the test suite itself runs inside a Claude session.
// @spec DISC-027, CLI-030
#[tokio::test(flavor = "multi_thread")]
async fn registers_quietly_with_a_null_pid_when_no_claude_is_above() {
    let f = Fixture::new().await;
    let mut cmd = f.command("/bin/bash".into());
    cmd.args(["-c", &format!("(sleep 0.5; {REGISTER}; echo exit=$?) &")]);
    let (_, output) = run(cmd);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "exit=0\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(f.registered_pid(), Some(Value::Null));
}

/// Pins discovery's process identity: the pid a hook reports for a nested pair
/// is the one enumeration keeps (DISC-003, DISC-026), so a sweep over the real
/// process table keeps the session exactly as long as that process runs.
// @spec REAP-018, REAP-019, CLI-029, DISC-001, DISC-003
#[tokio::test(flavor = "multi_thread")]
async fn a_hook_registered_session_lives_exactly_as_long_as_its_claude_process() {
    let f = Fixture::new().await;
    let mut cmd = f.claude();
    // claude -> claude (registers, prints its pid, waits for stdin to close)
    cmd.args(["-c", r#""$CLAUDE" -c "$INNER"; exit 0"#])
        .env("INNER", format!("{REGISTER}; echo $$; read _; exit 0"))
        .stdin(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let inner: u32 = line.trim().parse().unwrap();

    let running = enumerate_claude_processes().unwrap();
    let sweep_twice = |processes: &[_]| {
        run_sweep_shared(&f.state, processes);
        run_sweep_shared(&f.state, processes);
        f.state.lock().unwrap().sessions.contains_key("sess-1")
    };
    let kept = sweep_twice(&running);

    drop(child.stdin.take());
    child.wait().unwrap();
    let pids: Vec<u32> = running.iter().map(|p| p.pid).collect();
    assert!(
        pids.contains(&child.id()) && !pids.contains(&inner),
        "{pids:?}"
    );
    assert!(kept, "reaped while its process was running");
    assert!(
        !sweep_twice(&enumerate_claude_processes().unwrap()),
        "kept after its process exited"
    );
}

/// A shell command that registers `id` on pane %42 the way a `SessionStart`
/// hook does.
fn register(id: &str, source: &str) -> String {
    let payload = json!({ "session_id": id, "source": source }).to_string();
    format!(r#"echo '{payload}' | "$BOTSIGNAL" session-add %42"#)
}

impl Fixture {
    /// The registered session ids, sorted.
    fn listed(&self) -> Vec<String> {
        let state = self.state.lock().unwrap();
        let mut ids: Vec<String> = state.sessions.keys().cloned().collect();
        ids.sort();
        ids
    }
}

/// Pins discovery's process identity (DISC-026) against the real process table:
/// two session ids from one Claude process report one pid, and a Claude started
/// from that session's shell reports its own.
// @spec REG-037, REG-038, CLI-035
#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_session_replaces_the_one_its_process_ran_before() {
    let f = Fixture::new().await;
    f.state.lock().unwrap().process_alive = Arc::new(botsignal::models::process_is_running);
    let mut cmd = f.claude();
    // claude -> session-add twice, then claude -> bash -> claude -> session-add
    cmd.args([
        "-c",
        &format!(
            r#"{}; {}; /bin/bash -c '"$CLAUDE" -c "$INNER"; exit $?'; exit $?"#,
            register("startup", "startup"),
            register("resumed", "resume")
        ),
    ])
    .env(
        "INNER",
        format!("{}; exit $?", register("nested", "startup")),
    );
    run(cmd);
    assert_eq!(f.listed(), ["nested", "resumed"]);
}

/// The shell replaces itself with the nested Claude, so nothing separates the
/// two Claudes and both report the outer one's pid (DISC-026).
// @spec REG-037, REG-038, CLI-035
#[tokio::test(flavor = "multi_thread")]
async fn a_claude_started_directly_by_another_does_not_replace_it() {
    let f = Fixture::new().await;
    f.state.lock().unwrap().process_alive = Arc::new(botsignal::models::process_is_running);
    let mut cmd = f.claude();
    cmd.args([
        "-c",
        &format!(
            r#"{}; /bin/sh -c 'exec "$CLAUDE" -c "$INNER"'; exit $?"#,
            register("outer", "startup")
        ),
    ])
    .env(
        "INNER",
        format!("{}; exit $?", register("nested", "startup")),
    );
    run(cmd);

    assert_eq!(f.listed(), ["nested", "outer"]);
    let state = f.state.lock().unwrap();
    assert_eq!(
        state.sessions["nested"].pid, state.sessions["outer"].pid,
        "the case under test: a shared pid"
    );
}
