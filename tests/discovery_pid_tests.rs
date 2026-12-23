//! Which discovered sessions carry a pid. The assertions read the record's wire
//! form, which pins the registry's rule that an unknown pid is an emitted null
//! (REG-001).

use botsignal::process_discovery::{ProcessInfo, discover_sessions_with_processes};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Serializes the tests, which all point `HOME` at their own directory.
static HOME_LOCK: Mutex<()> = Mutex::new(());

/// A process in `cwd` that started `age_secs` ago.
fn process(pid: u32, cwd: &str, age_secs: u64) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: None,
        cwd: cwd.into(),
        start_time: SystemTime::now() - Duration::from_secs(age_secs),
    }
}

/// Runs discovery over transcripts given as (project path, session id, seconds
/// since last written) and returns each discovered session's `pid` as emitted;
/// `None` means the key is missing.
fn discovered_pids(
    transcripts: &[(&str, &str, u64)],
    processes: Vec<ProcessInfo>,
) -> BTreeMap<String, Option<Value>> {
    let home = tempfile::tempdir().unwrap();
    for (project, id, age_secs) in transcripts {
        let dir = home
            .path()
            .join(".claude/projects")
            .join(project.replace('/', "-"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("sessions-index.json"),
            json!({"project_path": project}).to_string(),
        )
        .unwrap();
        let file = fs::File::create(dir.join(format!("{id}.jsonl"))).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(*age_secs))
            .unwrap();
    }

    let _guard = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original = std::env::var_os("HOME");
    unsafe { std::env::set_var("HOME", home.path()) };
    let sessions = discover_sessions_with_processes(processes, &HashMap::new());
    if let Some(original) = original {
        unsafe { std::env::set_var("HOME", original) };
    }

    sessions
        .into_iter()
        .map(|s| {
            let record = serde_json::to_value(&s).unwrap();
            (s.session_id, record.get("pid").cloned())
        })
        .collect()
}

fn expect(pairs: &[(&str, Value)]) -> BTreeMap<String, Option<Value>> {
    pairs
        .iter()
        .map(|(id, pid)| (id.to_string(), Some(pid.clone())))
        .collect()
}

// @spec DISC-028
#[test]
fn processes_with_their_own_transcripts_give_their_sessions_a_pid() {
    let pids = discovered_pids(
        &[("/work/alpha", "a", 10), ("/work/beta", "b", 10)],
        vec![
            process(100, "/work/alpha", 60),
            process(200, "/work/beta", 60),
        ],
    );
    assert_eq!(pids, expect(&[("a", json!(100)), ("b", json!(200))]));
}

// @spec DISC-028
#[test]
fn several_transcripts_for_one_process_are_not_ambiguous() {
    let pids = discovered_pids(
        &[("/work/alpha", "older", 30), ("/work/alpha", "newer", 10)],
        vec![process(100, "/work/alpha", 60)],
    );
    assert_eq!(pids, expect(&[("newer", json!(100))]));
}

/// The second process started after the only transcript was last written, so the
/// age filter (DISC-008) leaves it no candidate to share.
// @spec DISC-028
#[test]
fn a_process_whose_candidates_were_all_filtered_out_causes_no_ambiguity() {
    let pids = discovered_pids(
        &[("/work/alpha", "a", 60)],
        vec![
            process(100, "/work/alpha", 120),
            process(200, "/work/alpha", 10),
        ],
    );
    assert_eq!(pids, expect(&[("a", json!(100))]));
}

// @spec DISC-029
#[test]
fn processes_sharing_a_directory_leave_the_pid_null() {
    let pids = discovered_pids(
        &[("/work/alpha", "a", 10), ("/work/alpha", "b", 20)],
        vec![
            process(100, "/work/alpha", 60),
            process(200, "/work/alpha", 90),
        ],
    );
    assert_eq!(pids, expect(&[("a", Value::Null), ("b", Value::Null)]));
}

// @spec DISC-029
#[test]
fn a_shared_transcript_that_only_one_process_can_claim_still_leaves_the_pid_null() {
    let pids = discovered_pids(
        &[("/work/alpha", "a", 10)],
        vec![
            process(100, "/work/alpha", 60),
            process(200, "/work/alpha", 90),
        ],
    );
    assert_eq!(pids, expect(&[("a", Value::Null)]));
}

/// A process in a subdirectory also matches the parent project's transcripts
/// (DISC-006), so it shares them; an unrelated process is unaffected.
// @spec DISC-028, DISC-029
#[test]
fn a_partial_overlap_leaves_only_the_overlapping_processes_without_a_pid() {
    let pids = discovered_pids(
        &[
            ("/work/alpha", "parent", 20),
            ("/work/alpha/sub", "child", 10),
            ("/work/beta", "separate", 10),
        ],
        vec![
            process(100, "/work/alpha", 90),
            process(200, "/work/alpha/sub", 60),
            process(300, "/work/beta", 60),
        ],
    );
    assert_eq!(
        pids,
        expect(&[
            ("parent", Value::Null),
            ("child", Value::Null),
            ("separate", json!(300)),
        ])
    );
}
