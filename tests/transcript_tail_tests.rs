mod common;

use botsignal::process_discovery::{ReadNotCompleted, read_last_lines, read_last_message_uuid};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

fn message(i: usize) -> Value {
    json!({
        "type": if i.is_multiple_of(2) { "user" } else { "assistant" },
        "uuid": format!("uuid-{i}"),
        "message": {"content": format!("message {i}")},
    })
}

fn bookkeeping() -> Value {
    json!({"type": "system", "subtype": "turn_duration", "durationMs": 12})
}

/// Writes each line with a trailing newline.
fn transcript<L: AsRef<[u8]>>(lines: &[L]) -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    for line in lines {
        file.write_all(line.as_ref()).unwrap();
        file.write_all(b"\n").unwrap();
    }
    file
}

fn json_transcript(entries: &[Value]) -> NamedTempFile {
    let lines: Vec<String> = entries.iter().map(Value::to_string).collect();
    transcript(&lines)
}

fn preview(file: &NamedTempFile) -> Vec<Value> {
    read_last_lines(file.path()).expect("an existing file should give Some")
}

fn uuid(file: &NamedTempFile) -> Option<String> {
    read_last_message_uuid(file.path().to_str().unwrap()).expect("the read should complete")
}

// ---------------------------------------------------------------------------
// The preview: which entries, how many, in what order
// ---------------------------------------------------------------------------

// @spec TRANS-001
#[test]
fn preview_is_the_last_5_messages_in_file_order() {
    let mut entries = Vec::new();
    for i in 0..10 {
        entries.push(message(i));
        entries.push(bookkeeping());
    }

    let expected: Vec<Value> = (5..10).map(message).collect();
    assert_eq!(preview(&json_transcript(&entries)), expected);
}

// @spec TRANS-002
#[test]
fn preview_is_every_message_when_there_are_fewer_than_5() {
    let entries = [
        message(0),
        bookkeeping(),
        message(1),
        message(2),
        bookkeeping(),
    ];

    let expected: Vec<Value> = (0..3).map(message).collect();
    assert_eq!(preview(&json_transcript(&entries)), expected);
}

// @spec TRANS-003
#[test]
fn preview_skips_invalid_json_without_counting_it() {
    let mut lines = Vec::new();
    for i in 0..6 {
        lines.push(message(i).to_string());
        lines.push("not valid json".to_string());
        lines.push(String::new());
    }
    lines.push(r#"{"type":"user","message":{"content":"half wri"#.to_string());

    let expected: Vec<Value> = (1..6).map(message).collect();
    assert_eq!(preview(&transcript(&lines)), expected);
}

// @spec TRANS-004
#[test]
fn preview_of_an_empty_file_is_an_empty_list() {
    let file = NamedTempFile::new().unwrap();
    assert_eq!(read_last_lines(file.path()), Some(vec![]));
}

// @spec TRANS-004
#[test]
fn preview_of_a_file_without_messages_is_an_empty_list() {
    let file = json_transcript(&[bookkeeping(), bookkeeping()]);
    assert_eq!(read_last_lines(file.path()), Some(vec![]));
}

// @spec TRANS-005
#[test]
fn preview_of_a_missing_file_is_none() {
    let path = Path::new("/nonexistent/path/transcript.jsonl");
    assert_eq!(read_last_lines(path), None);
}

// @spec TRANS-015
#[test]
fn entries_with_nothing_said_are_not_messages() {
    let not_messages = [
        bookkeeping(),
        json!({"type": "summary", "message": {"content": "text of another type"}}),
        json!({"type": "user", "isMeta": true, "message": {"content": "injected note"}}),
        json!({"type": "user"}),
        json!({"type": "user", "message": {"content": null}}),
        json!({"type": "user", "message": {"content": []}}),
        json!({"type": "user", "message": {"content": ""}}),
        json!({"type": "user", "message": {"content": " \n\t "}}),
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": ""}]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "\n\n"}]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "thinking", "thinking": "hm"}]}}),
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Bash"}]}}),
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "content": "ok"}]}}),
        json!({"type": "user", "message": {"content": [{"type": "image", "source": {}}]}}),
    ];

    for entry in not_messages {
        let file = json_transcript(std::slice::from_ref(&entry));
        assert_eq!(
            preview(&file),
            Vec::<Value>::new(),
            "not a message: {entry}"
        );
    }
}

// @spec TRANS-015, TRANS-016
#[test]
fn entries_with_text_are_messages_and_are_returned_whole() {
    let messages = [
        json!({"type": "user", "message": {"content": "hello"}}),
        json!({"type": "user", "isMeta": false, "message": {"content": "hello"}}),
        // Claude Code's own markup is text like any other.
        json!({"type": "user", "message": {"content": "<command-name>/clear</command-name>"}}),
        json!({"type": "user", "message": {"content": "<local-command-stdout>ok</local-command-stdout>"}}),
        json!({"type": "user", "message": {"content": "<task-notification>done</task-notification>"}}),
        json!({"type": "user", "message": {"content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
        json!({"type": "user", "isCompactSummary": true, "message": {"content": "Summary"}}),
        json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": " "},
            {"type": "text", "text": "  Running it.\n"},
            {"type": "tool_use", "name": "Bash", "input": {"command": "ls"}},
        ], "usage": {"output_tokens": 3}}, "uuid": "u", "extra": [1, null]}),
    ];

    for entry in messages {
        let file = json_transcript(std::slice::from_ref(&entry));
        assert_eq!(preview(&file), vec![entry]);
    }
}

// @spec TRANS-021
#[test]
fn preview_repairs_invalid_utf8_and_shows_the_entry() {
    let file = transcript(&[
        b"{\"type\":\"user\",\"message\":{\"content\":\"bad \xff byte\"}}".to_vec(),
        message(1).to_string().into_bytes(),
    ]);

    let repaired = json!({"type": "user", "message": {"content": "bad \u{fffd} byte"}});
    assert_eq!(preview(&file), vec![repaired, message(1)]);
}

// @spec TRANS-003, TRANS-021
#[test]
fn preview_skips_a_line_that_is_still_not_json_after_the_repair() {
    let file = transcript(&[
        message(0).to_string().into_bytes(),
        b"\xff{\"type\":\"user\",\"message\":{\"content\":\"x\"}}".to_vec(),
    ]);
    assert_eq!(preview(&file), vec![message(0)]);
}

// ---------------------------------------------------------------------------
// The newest uuid
// ---------------------------------------------------------------------------

// @spec TRANS-006
#[test]
fn uuid_comes_from_the_last_entry_that_has_one_whatever_its_type() {
    let file = json_transcript(&[
        message(0),
        json!({"type": "system", "uuid": "from-bookkeeping"}),
        json!({"type": "system", "uuid": 7}),
        json!({"type": "system", "nested": {"uuid": "not-top-level"}}),
    ]);
    assert_eq!(uuid(&file).as_deref(), Some("from-bookkeeping"));
}

// @spec TRANS-007
#[test]
fn uuid_is_none_when_there_is_nothing_to_find() {
    assert_eq!(uuid(&NamedTempFile::new().unwrap()), None);
    assert_eq!(uuid(&json_transcript(&[bookkeeping()])), None);
    assert_eq!(uuid(&transcript(&["not valid json"])), None);
}

// @spec TRANS-025
#[test]
fn uuid_read_does_not_complete_when_the_file_cannot_be_opened() {
    // A path below a plain file cannot be opened, even by root.
    let plain = NamedTempFile::new().unwrap();
    let below = plain.path().join("transcript.jsonl");
    for path in ["/nonexistent/transcript.jsonl", below.to_str().unwrap()] {
        assert_eq!(read_last_message_uuid(path), Err(ReadNotCompleted));
    }
}

// The activity window skips a line with invalid UTF-8, so an anchor that named
// one could never be found.
// @spec TRANS-008
#[test]
fn uuid_skips_lines_that_are_not_valid_utf8_or_json() {
    let file = transcript(&[
        message(3).to_string().into_bytes(),
        b"{\"uuid\":\"bad-bytes\",\"text\":\"\xff\"}".to_vec(),
        b"not valid json".to_vec(),
        b"{\"uuid\":\"half-writ".to_vec(),
    ]);
    assert_eq!(uuid(&file).as_deref(), Some("uuid-3"));
}

// Pins which lines the activity window drops (`activity-window` § Window
// resolution): the anchor read must skip the same ones.
// @spec TRANS-008
#[test]
fn an_anchor_taken_past_a_damaged_line_is_found_by_the_activity_window() {
    let damaged = b"{\"uuid\":\"bad-bytes\",\"text\":\"\xff\"}".to_vec();
    let file = transcript(&[
        damaged.clone(),
        message(3).to_string().into_bytes(),
        damaged,
    ]);

    let window = common::activity_window(file.path(), uuid(&file).as_deref());
    assert!(window.anchor_found);
    assert!(window.messages.is_empty(), "{:?}", window.messages);
}

// ---------------------------------------------------------------------------
// Both readers
// ---------------------------------------------------------------------------

// @spec TRANS-018
#[test]
fn final_line_counts_without_a_trailing_newline() {
    let mut file = json_transcript(&[message(0)]);
    write!(file, "{}", message(1)).unwrap();

    assert_eq!(preview(&file), vec![message(0), message(1)]);
    assert_eq!(uuid(&file).as_deref(), Some("uuid-1"));
}

// A directory opens and has a length, but every read of it fails.
// @spec TRANS-019
#[cfg(unix)]
#[test]
fn reading_a_directory_gives_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_last_lines(dir.path()), None);
    assert_eq!(
        read_last_message_uuid(dir.path().to_str().unwrap()),
        Err(ReadNotCompleted)
    );
}

/// Set in the copy of this test that does the reads.
const READS_IN: &str = "BOTSIGNAL_TEST_READS_IN";

// The test runs a copy of itself, because it checks what the reads write to
// the process's stderr.
// @spec TRANS-022, TRANS-023, TRANS-024
#[cfg(unix)]
#[test]
fn a_failed_read_is_reported_once_per_path() {
    if let Some(root) = std::env::var_os(READS_IN) {
        let root = Path::new(&root);
        for name in ["first", "second", "absent", "damaged"] {
            let path = root.join(name);
            for _ in 0..2 {
                read_last_lines(&path);
                let _ = read_last_message_uuid(path.to_str().unwrap());
            }
        }
        read_last_lines(&root.join("plain/preview"));
        let _ = read_last_message_uuid(root.join("plain/anchor").to_str().unwrap());
        return;
    }

    let root = tempfile::tempdir().unwrap();
    for name in ["first", "second"] {
        std::fs::create_dir(root.path().join(name)).unwrap();
    }
    std::fs::write(root.path().join("damaged"), b"\xff\nnot json\n").unwrap();
    // A path below a plain file cannot be opened, even by root.
    std::fs::write(root.path().join("plain"), "").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_failed_read_is_reported_once_per_path"])
        .arg("--nocapture")
        .env(READS_IN, root.path())
        .env("RUST_LOG", "off")
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");

    for name in ["first", "second", "plain/preview", "plain/anchor"] {
        let path = root.path().join(name);
        let error = std::fs::read(&path).unwrap_err().to_string();
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| line.contains(path.to_str().unwrap()))
            .collect();
        assert_eq!(lines.len(), 1, "{stderr}");
        assert!(lines[0].starts_with("Error:"), "{stderr}");
        for part in [
            error.as_str(),
            "message preview and activity window may be incomplete or empty",
            "Check that this path is a readable transcript file; if it is, \
             this is probably a gap in botsignal's transcript reading",
        ] {
            assert!(lines[0].contains(part), "{part}: {stderr}");
        }
    }
    assert!(!stderr.contains("absent"), "{stderr}");
    assert!(!stderr.contains("damaged"), "{stderr}");
}
