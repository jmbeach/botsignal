---
parent: high-level-design
prefix: TRANS
---

# Transcripts — EARS Specs

## Message preview (`last_lines`)

- [x] **TRANS-001**: When reading a transcript for a session's `last_lines`, the system shall return the last 5 messages (`TRANS-015`) of the transcript JSONL file in file order.
- [x] **TRANS-002**: When a transcript read for a session's `last_lines` reaches the start of the file having found fewer than 5 messages (`TRANS-015`), the system shall return all the messages it found.
- [x] **TRANS-003**: When a transcript read for a session's `last_lines` encounters a line that is not valid JSON once any invalid UTF-8 in it is repaired (`TRANS-021`), the system shall skip that line without counting it toward the 5-message limit.
- [x] **TRANS-004**: When a transcript read for a session's `last_lines` opens a file that holds no messages (`TRANS-015`), including an empty file, and reads it without failure, the system shall return an empty list rather than a missing-file result.
- [x] **TRANS-005**: If a transcript read for a session's `last_lines` cannot open the file (missing path, permission denied) or cannot read its length, then the system shall return a missing-file result, distinct from the empty list.
- [x] **TRANS-015**: When selecting entries for a session's `last_lines`, the system shall count a transcript entry as a message only if its `type` is `user` or `assistant`, its `isMeta` is not `true`, and its `message.content` is either a string that is not blank or an array holding at least one `text` block whose text is not blank, where text that is empty or only whitespace is blank and text in Claude Code's own markup (slash commands, their output, task notices) is text like any other.
- [x] **TRANS-016**: When returning a message in a session's `last_lines`, the system shall return the whole transcript entry as parsed, with no field removed, trimmed, or rewritten other than by the repair in `TRANS-021`.
- [x] **TRANS-021**: When a line of a transcript read for a session's `last_lines` holds bytes that are not valid UTF-8, the system shall replace them with the replacement character (U+FFFD) before parsing the line.

## Newest transcript uuid (state-change anchors)

- [x] **TRANS-006**: When reading the newest transcript uuid for a session's state-change anchor, the system shall return the top-level `uuid` of the last entry in the transcript whose `uuid` is a string, whatever the entry's `type`.
- [x] **TRANS-007**: If a transcript read for a session's state-change anchor reaches the start of the file without a failed read and finds no entry whose top-level `uuid` is a string, including when the file is empty, then the system shall return no uuid, distinct from the not-completed result (`TRANS-025`).
- [x] **TRANS-008**: When a transcript read for a session's state-change anchor encounters a line that is not valid UTF-8 or not valid JSON, the system shall skip that line and continue scanning.
- [x] **TRANS-025**: If a transcript read for a session's state-change anchor cannot open the file, including when the file does not exist, or cannot read its length, then the system shall return a not-completed result that carries no uuid and no error detail.

## Reading from the end

- [x] **TRANS-012**: When inferring session state from a transcript, the system shall read at most the last 128 KB of the file regardless of file size, and shall scan that window's lines in reverse so that a line truncated by the seek is skipped as malformed.
- [x] **TRANS-013**: When reading a transcript for a session's `last_lines` or state-change anchor, the system shall read backward in 128 KB blocks measured from the end of the file, each at most once, and shall read no further block once it has the 5 messages or the uuid it needs, except that it may read one more block to confirm that a line beginning exactly at a block's edge is whole.
- [x] **TRANS-014**: While reading a transcript for a session's `last_lines` or state-change anchor, the system shall hold at most one 128 KB block, the pieces of one incomplete line, and the entries it will return, never the whole transcript as parsed JSON.
- [x] **TRANS-017**: When a line of a transcript read for a session's `last_lines` or state-change anchor spans two or more 128 KB blocks, the system shall parse it only once its beginning has been read, as one complete line.
- [x] **TRANS-018**: When the final line of a transcript read for a session's `last_lines` or state-change anchor is valid JSON with no trailing newline, the system shall treat it as an entry like any other.
- [x] **TRANS-019**: If reading a block fails, or returns fewer bytes than the file's length (`TRANS-020`) promised, after a transcript was opened for a session's `last_lines` or state-change anchor, then the system shall stop, discard that block and any incomplete line, and return what it has found in the blocks read before it, or, when it has found nothing, a missing-file result (`TRANS-005`) for `last_lines` and the not-completed result (`TRANS-025`) for the anchor.
- [x] **TRANS-020**: When reading a transcript for a session's `last_lines` or state-change anchor, the system shall take the file's length once, on opening it, and leave anything appended after that for the next read.

## Reporting a failed read

- [x] **TRANS-022**: When a transcript read for a session's `last_lines`, state-change anchor, or activity window cannot open the file for any reason other than that it does not exist, or a read for `last_lines` or the anchor cannot read the file's length, or a read fails as described in `TRANS-019` (for `last_lines` or the anchor) or `MSGS-004` (for the activity window), and no such failure by any of these reads has been reported since the daemon started for that transcript path, compared exactly as the session record holds it, the system shall write one line (`TRANS-023`) to stderr, regardless of log-level configuration.
- [x] **TRANS-023**: When writing the line that reports a failed transcript read (`TRANS-022`), the system shall start it with `Error:` and include the transcript path, the error, that the session's message preview and activity window may be incomplete or empty, an instruction to check that the path is a readable transcript file, and that, if it is, the cause is probably a gap in botsignal's transcript reading, whichever read failed.
- [x] **TRANS-024**: If a transcript read for a session's `last_lines`, state-change anchor, or activity window finds that the file does not exist, or skips a line it cannot parse, then the system shall not report it on stderr.
