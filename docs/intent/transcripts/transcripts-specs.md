---
parent: high-level-design
prefix: TRANS
---

# Transcripts — EARS Specs

## Transcript tail read (`last_lines`)

- [x] **TRANS-001**: When reading the transcript tail for a session's `last_lines`, the system shall return the last 5 valid JSON entries of the transcript JSONL file in file order.
- [x] **TRANS-002**: When the transcript tail read encounters a file holding fewer than 5 valid JSON entries, the system shall return all of them.
- [x] **TRANS-003**: When the transcript tail read encounters lines that are not valid JSON, the system shall skip them and count only valid entries toward the 5-entry limit.
- [x] **TRANS-004**: When the transcript tail read is given an existing but empty file, the system shall return an empty entry list rather than a missing-file result.
- [x] **TRANS-005**: If the transcript tail read cannot open the file (missing path, unreadable), then the system shall return a missing-file result, distinct from the empty-file result.

## Newest transcript uuid (state-change anchors)

- [x] **TRANS-006**: When reading the newest transcript uuid for a session's state-change anchor, the system shall return the `uuid` of the last entry in the transcript that carries a `uuid` field.
- [x] **TRANS-007**: If the transcript uuid read cannot open the file or the file contains no entry carrying a `uuid` field, then the system shall return no uuid without erroring.
- [x] **TRANS-008**: When the transcript uuid read encounters lines that are not valid JSON, the system shall skip them and continue scanning the remaining lines.

## Permission mode

- [x] **TRANS-009**: When parsing permission mode from a transcript, the system shall return the `permissionMode` value of the last entry of type `user` that carries one, ignoring `permissionMode` fields on entries of any other type.
- [x] **TRANS-010**: If the permission-mode parse cannot open the file or the file contains no `user`-type entry carrying `permissionMode`, then the system shall return no permission mode without erroring.
- [x] **TRANS-011**: When the permission-mode parse encounters lines that are not valid JSON, the system shall skip them and continue scanning the remaining lines.

## Read efficiency

- [x] **TRANS-012**: When inferring session state from a transcript, the system shall read at most the last 128 KB of the file regardless of file size, and shall scan that window's lines in reverse so that a line truncated by the seek is skipped as malformed.
- [ ] **TRANS-013**: When reading the newest transcript uuid for a state-change anchor, the system shall read a bounded tail of the transcript rather than scanning the entire file.
- [x] **TRANS-014**: While reading any transcript, the system shall stream the file line by line and retain at most a bounded number of parsed entries, never buffering the whole file as parsed JSON.
