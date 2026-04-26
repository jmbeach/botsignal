use botsignal::process_discovery::read_last_message_uuid;
use std::io::Write;
use tempfile::NamedTempFile;

// ---------------------------------------------------------------------------
// Test 1: read_last_message_uuid returns None for empty transcript
// @spec SESS-001
// ---------------------------------------------------------------------------
#[test]
fn read_last_message_uuid_returns_none_for_empty_file() {
    // @spec SESS-001
    let file = NamedTempFile::new().unwrap();
    let result = read_last_message_uuid(file.path());
    assert!(
        result.is_none(),
        "should return None for an empty transcript file"
    );
}

// ---------------------------------------------------------------------------
// Test 2: read_last_message_uuid returns uuid from single-line transcript
// @spec SESS-001
// ---------------------------------------------------------------------------
#[test]
fn read_last_message_uuid_returns_uuid_for_single_line() {
    // @spec SESS-001
    let mut file = NamedTempFile::new().unwrap();
    let uuid = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    writeln!(
        file,
        r#"{{"type":"user","uuid":"{uuid}","message":{{"content":"hello"}}}}"#,
        uuid = uuid
    )
    .unwrap();
    file.flush().unwrap();

    let result = read_last_message_uuid(file.path());
    assert_eq!(
        result.as_deref(),
        Some(uuid),
        "should return the uuid from the single entry"
    );
}

// ---------------------------------------------------------------------------
// Test 3: read_last_message_uuid skips trailing uuid-less entries and returns
// the last uuid-bearing entry.
// @spec SESS-001
// Realistic JSONL: types user/assistant/system/attachment carry uuid;
// permission-mode and file-history-snapshot do NOT.
// ---------------------------------------------------------------------------
#[test]
fn read_last_message_uuid_skips_trailing_uuid_less_entries() {
    // @spec SESS-001
    let mut file = NamedTempFile::new().unwrap();

    let first_uuid = "11111111-0000-0000-0000-000000000000";
    let last_uuid = "22222222-0000-0000-0000-000000000000";

    // user entry (has uuid)
    writeln!(
        file,
        r#"{{"type":"user","uuid":"{uuid}","message":{{"content":"hello"}}}}"#,
        uuid = first_uuid
    )
    .unwrap();

    // assistant entry (has uuid) — this should be the anchor
    writeln!(
        file,
        r#"{{"type":"assistant","uuid":"{uuid}","message":{{"stop_reason":"end_turn","content":[]}}}}"#,
        uuid = last_uuid
    )
    .unwrap();

    // permission-mode entry — does NOT have uuid, should be skipped when walking back
    writeln!(
        file,
        r#"{{"type":"permission-mode","mode":"default"}}"#
    )
    .unwrap();

    // file-history-snapshot entry — does NOT have uuid, should also be skipped
    writeln!(
        file,
        r#"{{"type":"file-history-snapshot","files":[]}}"#
    )
    .unwrap();

    file.flush().unwrap();

    let result = read_last_message_uuid(file.path());
    assert_eq!(
        result.as_deref(),
        Some(last_uuid),
        "should skip trailing uuid-less entries and return the last uuid-bearing entry"
    );
}

// ---------------------------------------------------------------------------
// Test 4: read_last_message_uuid handles malformed JSONL gracefully
// @spec SESS-001
// ---------------------------------------------------------------------------
#[test]
fn read_last_message_uuid_handles_malformed_jsonl() {
    // @spec SESS-001
    let mut file = NamedTempFile::new().unwrap();

    let good_uuid = "33333333-0000-0000-0000-000000000000";

    // valid entry with uuid
    writeln!(
        file,
        r#"{{"type":"user","uuid":"{uuid}","message":{{"content":"hi"}}}}"#,
        uuid = good_uuid
    )
    .unwrap();

    // malformed JSON — should be skipped, not panic
    writeln!(file, "{{{{this is not valid json at all").unwrap();

    // another malformed line
    writeln!(file, "not json").unwrap();

    file.flush().unwrap();

    // Must not panic; the last well-formed uuid-bearing entry should be returned
    let result = read_last_message_uuid(file.path());
    assert_eq!(
        result.as_deref(),
        Some(good_uuid),
        "should skip malformed lines and return the last well-formed uuid"
    );
}
