---
parent: high-level-design
prefix: TRANS
---

# Transcripts

## Context and Current State

Claude Code writes one append-only JSONL transcript per session under `~/.claude/projects/<encoded-path>/<session-id>.jsonl`. Every mechanism in the daemon that knows anything a hook did not tell it learns it from those files: state inference for sessions without a readable tmux pane, the state-change anchors, and the small preview of recent messages (`last_lines`) that a UI can show for a session. This segment owns the mechanical side of that reading — opening the file, walking lines, parsing JSON, deciding what to do with lines that do not parse, how much of the file to touch, and which entries make up the preview. It does not own what the content means for a session's state.

All three readers live in `src/process_discovery.rs` and share one shape: open the file, read from its end, parse each line as JSON, silently skip anything that fails, and answer from the newest entries that qualify. A garbage transcript yields the reader's documented empty answer. A missing or unreadable one does too, except in the anchor read, which tells its caller that the read did not complete. No reader hands its caller an I/O error to deal with. That is deliberate: transcripts are written by another process that is appending to them concurrently, so a partially written final line is normal, not exceptional.

Two of the readers are exported as segment utilities; the third, `infer_session_state`, is a state-inference function whose rules belong to session-state but whose file-reading strategy — the 128 KB tail seek — is specified here.

## The transcript readers

| Function | Extracts | Scan | Empty / missing | Malformed lines |
|---|---|---|---|---|
| `read_last_lines(&Path)` | The last 5 messages, in file order | Backward from the end, in 128 KB blocks, until it has 5 messages | No messages, or an empty file → `Some(vec![])`; unopenable, or a read that fails before any message is found → `None` | Skipped |
| `read_last_message_uuid(&str)` | `uuid` of the newest uuid-bearing entry | Backward from the end, in 128 KB blocks, until it finds a uuid | No uuid-bearing entry, or an empty file → no uuid; missing, unopenable, or a failed read → not completed | Skipped |
| `infer_session_state(&str)` | A state verdict | Last 128 KB, lines scanned in reverse, first verdict wins | Any I/O failure → `"active"` | Skipped |

### What counts as a message

`last_lines` exists so a UI can show a short preview of a session. Most of what Claude Code writes to a transcript is no use for that: bookkeeping entries, tool calls and tool output outnumber the things a person or the agent said, and make up most of the bytes. The preview therefore holds only messages. An entry is a **message** when all of these hold:

- its `type` is `user` or `assistant`;
- it is not marked `isMeta: true`, which Claude Code sets on notes it injects itself;
- its `message.content` is a string that is not blank, or an array with at least one `text` block whose text is not blank. Text that is empty or only whitespace is blank.

A message is returned as the whole JSON entry, unchanged except for one repair: bytes that are not valid UTF-8 are replaced with the replacement character (U+FFFD), so a damaged entry is shown with its damage visible rather than left out. An assistant entry that holds both text and a tool call is a message and keeps its tool call. An entry holding only thinking, tool calls, tool results or images is not a message. The summary Claude Code writes after compacting a conversation is a `user` entry with text, so it counts, and messages from before it can fill the remaining places.

Text Claude Code writes on the user's behalf counts too. Slash commands, their output, background-task notices and interrupt markers are stored as `user` entries whose text Claude Code made up itself (`<command-name>/clear</command-name>`), and the preview returns them like any other message. State inference skips some of the same entries (`SESS-016`), because they say nothing about whether the agent is working; the preview asks only whether an entry has text.

Messages are counted per entry: when Claude Code splits one reply across several entries, each one with text counts. The definition applies only to the preview. The anchor's uuid comes from any entry with a string `uuid` at its top level, whatever its type. The repair applies only to the preview too: the anchor read skips a line with invalid UTF-8, because the activity window skips such lines and could not find an anchor that named one.

### Return values

**`Some(vec![])` vs `None` is a real distinction.** A transcript that exists but is empty is a session that has started and not yet said anything; a transcript that cannot be opened is a path that is wrong, deleted, or permission-denied. A transcript that opens but cannot be read, such as a path that names a directory, belongs with the second kind: nothing is known about what was said. `read_last_lines` reports the two differently so `/status` consumers can tell "nothing to show yet" from "this session's transcript is not there".

**The anchor read has three outcomes.** `read_last_message_uuid` returns a uuid, no uuid, or not completed:

| Outcome | When | In code |
|---|---|---|
| a uuid | the newest uuid-bearing entry was found | `Ok(Some(uuid))` |
| no uuid | the whole file was read and no entry has one, including an empty file | `Ok(None)` |
| not completed | the file is missing or cannot be opened, its length cannot be read, or a read failed or came up short before a uuid was found | `Err(ReadNotCompleted)` |

Session-state needs the last two kept apart: "no uuid" is a fact about the transcript and replaces an anchor, while "not completed" is not, and leaves the anchor alone. `ReadNotCompleted` carries no detail, because the reader has already reported any failure worth reporting (see Reporting a failed read). Lines skipped as malformed do not make a read incomplete.

**Newest wins.** The anchor caller wants the tail entry, so `read_last_message_uuid` returns the first uuid it meets reading backward.

## Reading from the end

Transcripts grow to many megabytes over a long session, and the daemon re-reads them on hot paths: `read_last_message_uuid` on every real state transition and every discovered session, `read_last_lines` for every session on every `GET /status` and every session sent on the event stream, and inference on the poll cadence. Every reader therefore starts at the end of the file and touches only as much of it as the question needs. They differ in what they do when the first 128 KB does not hold the answer.

**Inference reads one fixed window.** `infer_session_state` seeks to `len - 128 KB` (or to the start for smaller files), reads from there, and scans the resulting lines in reverse. The seek almost certainly lands mid-line, but that partial first line is the last thing the reverse scan would reach, and it fails to parse anyway. When no line in the window yields a verdict, inference has a safe answer to fall back on (`active`).

**The preview and uuid readers widen until they have the answer.** They have no such fallback: a short preview or a missing anchor would be a wrong answer about entries the file does hold. Both read backward one 128 KB block at a time and stop at the block that completes the answer. The uuid is nearly always in the first block. Messages are more spread out, so the preview often needs several. A file that does not hold a full answer (fewer than 5 messages, or no uuid) is read back to its start.

The backward read follows these rules:

- **The end is fixed at open.** The file's length is taken once. Entries appended during the read are left for the next one.
- **Each block is read once.** Widening continues from where the last block began; it does not re-read the larger window.
- **Lines are split on newline bytes and parsed only when whole.** A line cut by a block boundary is held until the block that has its beginning is read, so neither an entry nor a multi-byte character is lost at a boundary. When a line begins exactly at a block's edge, the reader may read one more block to confirm that the line is whole; if that read fails, the line counts as incomplete. The cost of assembling a line grows in proportion to its length, however many blocks it spans.
- **The last line needs no trailing newline.** It is parsed like any other; if it is half-written it fails to parse and is skipped.
- **A failed read ends the scan.** If the file cannot be opened or its length cannot be read, the reader answers as for a file that cannot be opened. If a later read fails, or the file has been cut shorter, the reader drops that block, even if part of it arrived, and any incomplete line, and answers from the blocks it read before. A preview that has found no message is reported as a missing file rather than an empty list, and an anchor read that has found no uuid has not completed. This is the one case where an answer can fall short of what the file holds. The next preview read corrects itself; the anchor is not read again until the next transition, and session-state decides what the session keeps until then.

A reader never holds the whole transcript as parsed JSON: it keeps one block, the pieces of at most one incomplete line, and the entries it will return. There is no cap on bytes read, so a long file that holds no full answer costs a full read each time.

## Reporting a failed read

A transcript that exists but cannot be read is not routine. The path may name something other than a transcript, the daemon may lack permission or have run out of file descriptors, the disk may have failed, or the transcript code may have a gap. The person running the daemon should see it in the terminal, whether the failure comes when opening the file, when reading its length, or later. The preview read, the anchor read and the activity window's full-file read share one report:

- **One line per path.** Whichever read first fails on a path writes the line; later failures on that path, by any of the three, stay quiet for as long as the daemon runs.
- **It stands out from the log.** The line goes to stderr, where `RUST_LOG` cannot hide it, and starts with `Error:`, which request logging never does. It carries no colour, because under `cargo make watch` the daemon's output is piped.
- **It says what is affected.** The line names the path and the error, says that the session's message preview and activity window may be incomplete or empty, and tells the reader to check that the path is a readable transcript file. If it is, the line says, this is probably a gap in botsignal's transcript reading. It names both effects whichever read failed, because no second line follows for the other.

Skipped lines and files that do not exist are not reported. Both are routine: the last line of a live transcript is often half-written, and a new session's transcript may not have been written yet.

## Consumers

| Reader | Called from | For |
|---|---|---|
| `read_last_lines` | `routes.rs` (`populate_last_lines`) | The `last_lines` message preview on every session in `GET /status` and in `/events` events that carry a session |
| `read_last_message_uuid` | `routes.rs` (`session_add`, `notify`, `state_update`), `state_poller.rs`, discovery | Setting `last_state_change_message_uuid` on registration, discovery, and every transition |
| `infer_session_state` | `routes.rs` (`session_add`), `state_poller.rs`, discovery | The session's `current_state` when it has no readable tmux pane |

Every one of these is called with the mutex released; no transcript read happens inside the session lock.

## Segment boundaries

- **session-state** owns what transcript content means for state — the inference rules over entry types, `stop_reason`, `isMeta`, interrupt markers, and the `active` fallback (`SESS-012`–`SESS-017`) — and the anchor semantics that consume `read_last_message_uuid`. This segment owns only how much of the file that inference reads and how it survives partial lines.
- **activity-window** reads the full transcript itself for `/sessions/:id/messages-since-state-change`; that read, and what the endpoint returns when it fails, are its own. This segment owns the report such a failure makes.
- **session-registry** owns the `last_lines` field on `Session` and its presence in `GET /status`; this segment owns what the preview read returns and how it behaves on an empty or absent file.
- **discovery** owns process/session-file matching and the enrichment pass; it is a caller here, and the fact that these readers physically live in `src/process_discovery.rs` is a module-layout accident, not an ownership claim.

## Relies on

- The anchor read skips a line with invalid UTF-8 because the activity window drops such lines (`activity-window` § Window resolution, MSGS-006). Pinned by `an_anchor_taken_past_a_damaged_line_is_found_by_the_activity_window` in `tests/transcript_tail_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Malformed-line policy | Skip silently, keep scanning | Fail the read; log each bad line | [inferred] The last line of a live transcript is routinely half-written; treating that as an error would make every reader fail intermittently on exactly the sessions that are most active. Logging would be per-line noise at poll cadence. |
| Failure signalling in the preview and inference reads | Return the empty answer (`None` / `vec![]` / `"active"`), never `Result` | Propagate `io::Error` to callers | [inferred] Every caller's recovery from a bad transcript is identical — carry on without the value — so the error type would be ceremony at every call site. |
| Failure signalling in the anchor read | Three outcomes: a uuid, no uuid, not completed, with no error detail | `None` for both of the last two; return the `io::Error` | A caller that holds an earlier anchor must keep it when the read did not complete and drop it when the file has no uuid, so one answer for both loses the anchor. The error itself is already on stderr, and no caller acts on which one it was. |
| Reporting a failed read | One stderr line per transcript path, with the error, shared by the preview, anchor and activity-window reads | A `tracing` warning on every failure; staying silent; a separate record for each reader | HLD tenet *degrade loudly, never silently*: a failed read is not routine, unlike a half-written line. `RUST_LOG` can hide a log line. The preview is read for every session on every `GET /status`, so reporting each failure would flood the output. Separate records would print several lines about one bad file. |
| Which failed opens to report | All except a file that does not exist | None; permission failures only | HLD tenet *degrade loudly, never silently* names absent permission. The activity window answers a failed open as it does a missing file, so without the line nothing tells them apart. A missing file is routine for a new session. |
| A read that fails before any message is found | Same result as a missing file | An empty list | An empty list says the session has not said anything yet, which a failed read cannot know. |
| Empty vs unopenable in `read_last_lines` | Distinguish: `Some(vec![])` vs `None` | Collapse both to `None` | An empty transcript is an expected state for a just-started session; a missing one is a wrong path. `/status` consumers can render those differently. |
| Tail size for inference | 128 KB fixed | 16 KB; whole file; adaptive growth | [inferred] Large enough that a verdict-bearing entry is essentially always inside it even with long tool outputs, small enough to be one cheap read at 2-second cadence. |
| Tail-seek safety | Seek blind, scan lines in reverse | Scan backwards for a newline before parsing; index line offsets | [inferred] Reverse scanning makes the truncated head line harmless for free — it is reached last and skipped as malformed — so no boundary arithmetic is needed. |
| Preview content | The last 5 messages | The last 5 entries of any kind; the last 50 entries; the last 5 `user`/`assistant` entries | The preview is for a UI to show what was last said. Across this project's own transcripts, the last 5 entries of any kind held something said about a quarter of the time. The last 50 did 85% of the time at about ten times the size, and the last 5 `user`/`assistant` entries 63%, because most are tool calls and results. Five messages always did, at a median of about 10 KB. The cost is that a UI cannot show tool activity from `last_lines`. |
| Claude Code's wrapper text in the preview | Counts as a message | Skip entries holding known tags, as inference does | Skipping would tie the preview to a list of Claude Code's tags, and new ones would slip through. Wrapper text is about 13% of messages in this project's transcripts, and 99% of previews still held an ordinary message. The cost is that a UI showing only the newest message sometimes shows raw tags. |
| Entry size in the preview | Send each message entry whole | Trim long text; strip images and tool calls | Consumers get Claude Code's own entry shape and need no second format. A long paste or an embedded image makes that preview large. |
| Invalid UTF-8 in a preview line | Replace the bad bytes with U+FFFD and show the entry | Skip the line like any other broken one | Showing the entry with visible damage is more transparent than silently leaving out something that was said. |
| Preview or uuid not in the first block | Keep reading backward until found or the file starts | Return what a fixed window holds; stop at a maximum size | Five messages often span more than 128 KB, so a fixed window would regularly return a short preview, and occasionally no anchor, for a file that holds the answer. |
| Reader placement | All three in `src/process_discovery.rs` | A dedicated `transcript.rs` module | [inferred] Discovery was the first consumer and the functions accreted there; nothing but history keeps them from a module of their own. |

## Open Questions & Future Decisions

1. **Should inference's window be configurable?** 128 KB is a hardcoded constant chosen for typical transcripts. A session with very large tool outputs could in principle push every verdict-bearing entry out of the window, and there is no evidence today of whether that happens.
2. **Should inference use the shared backward read?** The preview and uuid readers share it; inference has its own fixed-window read. Moving it over would need a limit of one block, and would remove the multi-byte quirk below.
3. **Is `read_last_lines`' fixed limit of 5 the right contract?** No caller asks for a different count, but the number is baked into the function rather than passed by the caller.
4. **Should subagent entries (`isSidechain: true`) count as messages?** They would today, because the definition does not look at the flag. None of this project's session transcripts holds one.

## Technical Debt & Inconsistencies

- A truncated final line is skipped with no signal. That is correct for a transcript being appended to right now, but it is indistinguishable from a genuinely corrupt file — a transcript whose every line is garbage reads as "empty" to two readers and as `active` to the third.
- The large-file test for inference's tail read asserts only the returned verdict, not that the read was bounded, so a regression to a full-file read would pass it.
- Inference does not report a failed read; it answers `active` as it does for a missing file.
- These are transcript utilities living in the process-discovery module; the module name misdescribes half its contents.

## Behavioral Quirks

- **An anchor taken while Claude Code is writing an entry names the entry before it.** The half-written line is skipped, and the anchor is not read again until the next transition, so the activity window can start one entry early.
- **A failed anchor read when a session is discovered or first registered leaves it without an anchor.** There is no earlier anchor to keep, so `last_state_change_message_uuid` starts null, and nothing reads it again until the next transition. That transition moves the null into `prev_state_change_message_uuid`, so the activity window returns the whole transcript with `anchor_found: false` until the transition after that.
- **`last_lines` holds messages, not lines**, despite its name, which is part of the wire format. They come in file order, oldest first, so a caller rendering a preview need not reverse them.
- **A session with no messages yet has an empty preview**, even when its transcript already holds bookkeeping entries.
- **A tail seek that splits a multi-byte character aborts the whole inference read.** The 128 KB seek lands at an arbitrary byte; if that byte is inside a UTF-8 sequence, reading the tail as a `String` fails and inference takes its `active` fallback rather than scanning the lines it could have read. Rare, transient (the next poll seeks to a different offset), and invisible.
- **Files smaller than 128 KB are read whole by inference** — no seek is issued at all when the computed start offset is 0, so the tail read and a full read coincide for young sessions.

## References

- `transcripts-specs.md` — this segment's EARS specs (`TRANS-*`).
- `docs/intent/session-state/` — the inference rules and anchor semantics built on these readers (`SESS-*`).
- `docs/intent/activity-window/` — the endpoint that reads full transcripts on its own (`MSGS-*`).
- `docs/high-level-design.md` — the transcript-inference safety-net mechanism these utilities implement.
- `src/process_discovery.rs` (`read_last_lines`, `read_last_message_uuid`, `infer_session_state`), `src/routes.rs`, `src/state_poller.rs`.
