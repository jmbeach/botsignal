---
parent: high-level-design
prefix: TRANS
---

# Transcripts

## Context and Current State

Claude Code writes one append-only JSONL transcript per session under `~/.claude/projects/<encoded-path>/<session-id>.jsonl`. Every mechanism in the daemon that knows anything a hook did not tell it learns it from those files: state inference, the state-change anchors, permission mode, and the small preview of recent entries carried in `GET /status`. This segment owns the mechanical side of that reading — opening the file, walking lines, parsing JSON, deciding what to do with lines that do not parse, and how much of the file to touch. It does not own what the extracted content *means*.

All four readers live in `src/process_discovery.rs` and share one shape: open the file, stream it through a `BufReader`, `serde_json::from_str` each line, silently skip anything that fails, and return the last thing found. None of them error — a missing, unreadable, or garbage transcript yields the reader's documented empty answer, never a failure that propagates to a caller. That is deliberate: transcripts are written by another process that is appending to them concurrently, so a partially written final line is normal, not exceptional.

Three of the readers are exported as segment utilities; the fourth, `infer_session_state`, is a state-inference function whose rules belong to session-state but whose file-reading strategy — the 128 KB tail seek — is specified here.

## The transcript readers

| Function | Extracts | Scan | Empty / missing | Malformed lines |
|---|---|---|---|---|
| `read_last_lines(&Path)` | Last 5 valid JSON entries, in file order | Whole file, streamed through a 5-slot ring buffer | Empty file → `Some(vec![])`; unopenable → `None` | Skipped; only valid lines count toward the 5 |
| `read_last_message_uuid(&str)` | `uuid` of the newest uuid-bearing entry | Whole file, forward, remembering the most recent hit | Unopenable or no uuid-bearing entry → `None` | Skipped |
| `parse_permission_mode(&str)` | `permissionMode` of the newest `type == "user"` entry carrying one | Whole file, forward, remembering the most recent hit | Unopenable or no such entry → `None` | Skipped |
| `infer_session_state(&str)` | A state verdict | Last 128 KB, lines scanned in reverse, first verdict wins | Any I/O failure → `"active"` | Skipped |

Two details in that table carry weight beyond their size.

**`Some(vec![])` vs `None` is a real distinction.** A transcript that exists but is empty is a session that has started and not yet written anything; a transcript that cannot be opened is a path that is wrong, deleted, or permission-denied. `read_last_lines` reports those differently so `/status` consumers can tell "nothing to show yet" from "this session's transcript is not there". The other two readers collapse both cases to `None` because neither has an "empty but fine" answer to give.

**Newest-wins, not first-wins.** `read_last_message_uuid` and `parse_permission_mode` both keep scanning after a hit. A transcript's permission mode changes mid-session when the user toggles plan mode or accept-edits, and the anchor caller wants the tail entry; in both cases the last occurrence in the file is the answer, so neither can stop early.

## Reading from the end

Transcripts grow to many megabytes over a long session, and the daemon re-reads them on a 5-second cadence. The intended posture is therefore to read from the end: touch only as much of the tail as the question requires, and never hold the whole file in memory.

That posture is fully realized in exactly one place. `infer_session_state` stats the file, seeks to `len - 128 KB` (or to the start for smaller files), reads from there, and scans the resulting lines in reverse. Reverse scanning is what makes the blind seek safe: the seek almost certainly lands mid-line, but that partial first line is the *last* thing the reverse scan would reach, and it fails to parse anyway. The scan returns from the first line that yields a verdict, so the common case reads a handful of lines out of a 128 KB buffer.

The other three readers stream the whole file. Memory stays bounded — `BufReader` yields one line at a time and only the ring buffer or a single `String` is retained, so the "do not load the entire file into memory" half of the requirement holds everywhere — but the I/O is proportional to file size. For `parse_permission_mode` that is a semantic necessity rather than an oversight: a session may set its permission mode in its first user entry and never mention it again, so a bounded tail could legitimately miss the answer and report `None` for a session that has one. For `read_last_message_uuid` there is no such excuse — uuids appear on essentially every entry, so a tail window would find one immediately — and it sits on the hot path, running on every real state transition and every discovery pass. That gap is recorded below and specced as `TRANS-013`.

## Consumers

| Reader | Called from | For |
|---|---|---|
| `read_last_lines` | `routes.rs` (`populate_last_lines`) | The `last_lines` preview on every session in `GET /status` and on session-bearing `/ws` frames |
| `read_last_message_uuid` | `routes.rs` (`session_add`, `notify`, `state_update`), `state_poller.rs`, discovery | Setting `last_state_change_message_uuid` on registration, discovery, and every transition |
| `parse_permission_mode` | `routes.rs` (`session_add`), discovery | Filling `permission_mode` when the hook payload omits it |
| `infer_session_state` | `routes.rs` (`session_add`), `state_poller.rs`, discovery | The session's `current_state` |

Every one of these is called with the mutex released; no transcript read happens inside the session lock.

## Segment boundaries

- **session-state** owns what transcript content means for state — the inference rules over entry types, `stop_reason`, `isMeta`, interrupt markers, and the `active` fallback (`SESS-012`–`SESS-017`) — and the anchor semantics that consume `read_last_message_uuid`. This segment owns only how much of the file that inference reads and how it survives partial lines.
- **activity-window** reads the full transcript itself for `/sessions/:id/messages-since-state-change`; that read is its own and is not one of these utilities.
- **session-registry** owns the `last_lines` field on `Session` and its presence in `GET /status`; this segment owns what a tail read returns and how it behaves on an empty or absent file.
- **discovery** owns process/session-file matching and the enrichment pass; it is a caller here, and the fact that these readers physically live in `src/process_discovery.rs` is a module-layout accident, not an ownership claim.
- **settings** owns permission-mode configuration if any; this segment only reads the value a transcript records.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Malformed-line policy | Skip silently, keep scanning | Fail the read; log each bad line | [inferred] The last line of a live transcript is routinely half-written; treating that as an error would make every reader fail intermittently on exactly the sessions that are most active. Logging would be per-line noise at poll cadence. |
| Failure signalling | Return the empty answer (`None` / `vec![]` / `"active"`), never `Result` | Propagate `io::Error` to callers | [inferred] Every caller's recovery from a bad transcript is identical — carry on without the value — so the error type would be ceremony at four call sites. |
| Empty vs unopenable in `read_last_lines` | Distinguish: `Some(vec![])` vs `None` | Collapse both to `None` | An empty transcript is an expected state for a just-started session; a missing one is a wrong path. `/status` consumers can render those differently. |
| Tail size for inference | 128 KB fixed | 16 KB; whole file; adaptive growth | [inferred] Large enough that a verdict-bearing entry is essentially always inside it even with long tool outputs, small enough to be one cheap read at 5-second cadence. |
| Tail-seek safety | Seek blind, scan lines in reverse | Scan backwards for a newline before parsing; index line offsets | [inferred] Reverse scanning makes the truncated head line harmless for free — it is reached last and skipped as malformed — so no boundary arithmetic is needed. |
| Uuid / permission-mode scan direction | Forward through the whole file, last hit wins | Reverse tail scan, first hit wins | [inferred] For permission mode this is necessary — the value can appear only in early entries. For the uuid scan it is the same loop reused, not a considered choice; see Technical Debt. |
| Reader placement | All four in `src/process_discovery.rs` | A dedicated `transcript.rs` module | [inferred] Discovery was the first consumer and the functions accreted there; nothing but history keeps them from a module of their own. |

## Open Questions & Future Decisions

1. **Should the tail window be configurable?** 128 KB is a hardcoded constant chosen for typical transcripts. A session with very large tool outputs could in principle push every verdict-bearing entry out of the window, and there is no evidence today of whether that happens.
2. **Should the readers share one scanning primitive?** Three of them are the same loop with a different predicate; a single "scan lines, apply predicate, bounded or unbounded" helper would make the tail-vs-full-file choice a parameter rather than a copy.
3. **Is `read_last_lines`' fixed limit of 5 the right contract?** It is a preview for `/status` and no caller asks for a different count, but the number is baked into the function rather than passed by the caller.

## Technical Debt & Inconsistencies

- `read_last_message_uuid` scans the entire transcript on every real state transition and on every discovered session, while inference next to it reads a 128 KB tail. It is the one full-file read on a hot path, and unlike `parse_permission_mode` it has no semantic reason to be one.
- The efficiency intent ("read from the end, do not load large transcripts entirely") is only implemented for inference. `parse_permission_mode`'s full scan is defensible on semantics; `read_last_message_uuid`'s is not, and is tracked as the open gap `TRANS-013`.
- `read_last_message_uuid` has no direct test anywhere — no coverage of a malformed tail, an empty file, a file with no trailing newline, or a file with no uuid-bearing entries. Its behavior is exercised only indirectly through the anchor tests.
- The doc comment on `infer_session_state` states a 16 KB tail; the code reads 128 KB.
- A truncated final line is skipped with no signal. That is correct for a transcript being appended to right now, but it is indistinguishable from a genuinely corrupt file — a transcript whose every line is garbage reads as "empty" to three readers and as `active` to the fourth.
- `read_last_lines`' skip-and-cap interaction is untested: no test pins whether the 5-entry limit counts valid entries or raw lines when malformed lines are interleaved near the end (the code counts valid entries).
- The large-file test for the tail read asserts only the returned verdict, not that the read was bounded, so a regression to a full-file read would pass it.
- These are transcript utilities living in the process-discovery module; the module name misdescribes half its contents.

## Behavioral Quirks

- **An unreadable transcript looks exactly like an empty one** to `read_last_message_uuid` and `parse_permission_mode` — both return `None`. Only `read_last_lines` separates the two cases.
- **`read_last_lines` returns entries in file order, oldest first**, despite the name suggesting a tail. Callers rendering a preview get chronological order without reversing.
- **A tail seek that splits a multi-byte character aborts the whole inference read.** The 128 KB seek lands at an arbitrary byte; if that byte is inside a UTF-8 sequence, reading the tail as a `String` fails and inference takes its `active` fallback rather than scanning the lines it could have read. Rare, transient (the next poll seeks to a different offset), and invisible.
- **Files smaller than 128 KB are read whole by inference** — no seek is issued at all when the computed start offset is 0, so the tail read and a full read coincide for young sessions.
- **`permissionMode` is only honoured on `user` entries.** The field appearing on any other entry type is ignored entirely, even if it is the newest occurrence in the file.

## References

- `transcripts-specs.md` — this segment's EARS specs (`TRANS-*`).
- `docs/intent/session-state/` — the inference rules and anchor semantics built on these readers (`SESS-*`).
- `docs/intent/activity-window/` — the endpoint that reads full transcripts on its own (`MSGS-*`).
- `docs/high-level-design.md` — the transcript-inference safety-net mechanism these utilities implement.
- `src/process_discovery.rs` (`read_last_lines`, `read_last_message_uuid`, `parse_permission_mode`, `infer_session_state`), `src/routes.rs`, `src/state_poller.rs`.
