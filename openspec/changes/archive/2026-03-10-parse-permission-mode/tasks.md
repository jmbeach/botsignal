## 1. Implement transcript parsing

- [ ] 1.1 Add `parse_permission_mode(transcript_path: &str) -> Option<String>` function in `src/process_discovery.rs` that reads a JSONL file line by line, parses each line as `serde_json::Value`, and tracks the last `permissionMode` from `user`-type entries
- [ ] 1.2 Handle edge cases: missing file returns `None`, malformed JSON lines are skipped, no `user` entries returns `None`

## 2. Wire into process discovery

- [ ] 2.1 Call `parse_permission_mode` in `discover_sessions()` where `Session` objects are constructed (around line 228), passing the transcript path when available
- [ ] 2.2 Replace `permission_mode: None` with the parsed value

## 3. Tests

- [ ] 3.1 Add unit tests for `parse_permission_mode`: valid transcript with single permission mode, changing permission mode mid-session (returns last), no user entries, empty file, malformed lines
- [ ] 3.2 Add integration test verifying that `discover_sessions` populates `permission_mode` from transcript content
