use claudewatch::process_discovery::read_last_lines;
use std::io::Write;
use tempfile::NamedTempFile;

// ---------------------------------------------------------------------------
// read_last_lines returns last 5 lines from file with >5 lines
// Ticket: cla-imiz
// ---------------------------------------------------------------------------

#[test]
fn read_last_lines_returns_last_5_from_10_line_file() {
    let mut file = NamedTempFile::new().unwrap();
    let mut expected = Vec::new();

    for i in 0..10 {
        let line = serde_json::json!({"index": i, "type": "entry"});
        writeln!(file, "{}", serde_json::to_string(&line).unwrap()).unwrap();
        if i >= 5 {
            expected.push(line);
        }
    }

    let result = read_last_lines(file.path());

    let lines = result.expect("should return Some for existing file");
    assert_eq!(lines.len(), 5, "should return exactly 5 lines");
    assert_eq!(lines, expected, "should return the last 5 lines in order");
}

// ---------------------------------------------------------------------------
// read_last_lines returns all lines from file with <5 lines
// Ticket: cla-z6sv
// ---------------------------------------------------------------------------

#[test]
fn read_last_lines_returns_all_from_3_line_file() {
    let mut file = NamedTempFile::new().unwrap();
    let mut expected = Vec::new();

    for i in 0..3 {
        let line = serde_json::json!({"index": i, "type": "entry"});
        writeln!(file, "{}", serde_json::to_string(&line).unwrap()).unwrap();
        expected.push(line);
    }

    let result = read_last_lines(file.path());

    let lines = result.expect("should return Some for existing file");
    assert_eq!(lines.len(), 3, "should return all 3 lines");
    assert_eq!(lines, expected, "should return all lines in order");
}

// ---------------------------------------------------------------------------
// read_last_lines returns None for missing file
// Ticket: cla-xq0z
// ---------------------------------------------------------------------------

#[test]
fn read_last_lines_returns_none_for_missing_file() {
    let path = std::path::Path::new("/nonexistent/path/transcript.jsonl");

    let result = read_last_lines(path);

    assert!(
        result.is_none(),
        "should return None when the file does not exist"
    );
}

// ---------------------------------------------------------------------------
// read_last_lines skips invalid JSON lines
// Ticket: cla-qo93
// ---------------------------------------------------------------------------

#[test]
fn read_last_lines_skips_invalid_json_lines() {
    let mut file = NamedTempFile::new().unwrap();

    // Write a mix of valid and invalid lines
    let valid1 = serde_json::json!({"index": 0, "type": "entry"});
    writeln!(file, "{}", serde_json::to_string(&valid1).unwrap()).unwrap();
    writeln!(file, "not valid json").unwrap();
    let valid2 = serde_json::json!({"index": 1, "type": "entry"});
    writeln!(file, "{}", serde_json::to_string(&valid2).unwrap()).unwrap();
    writeln!(file, "{{{{broken json").unwrap();
    let valid3 = serde_json::json!({"index": 2, "type": "entry"});
    writeln!(file, "{}", serde_json::to_string(&valid3).unwrap()).unwrap();

    let result = read_last_lines(file.path());

    let lines = result.expect("should return Some for existing file");
    assert_eq!(lines.len(), 3, "should return only valid JSON lines");
    assert_eq!(
        lines,
        vec![valid1, valid2, valid3],
        "should contain only the valid JSON values"
    );
}

// ---------------------------------------------------------------------------
// read_last_lines returns empty vec for empty file
// Ticket: cla-d5zd
// ---------------------------------------------------------------------------

#[test]
fn read_last_lines_returns_empty_vec_for_empty_file() {
    let file = NamedTempFile::new().unwrap();

    let result = read_last_lines(file.path());

    let lines = result.expect("should return Some for existing (empty) file");
    assert!(
        lines.is_empty(),
        "should return an empty vec for an empty file"
    );
}
