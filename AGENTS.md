# Agent Instructions

This project's backlog is managed by `vat` (Versioned Addressable Tasks) — plain-markdown tasks in `backlog/`. Run `vat help` when you need to use it.

## Build, test, and lint results

You can run cargo yourself, including `cargo make lint` for the fmt and clippy checks. The user may also have these watchers running. Each keeps a small signal file in the worktree root that says only how things stand now. Read the signal first, and open the full log only when you need more than it says:

| Task | Signal | Full log | Runs |
|---|---|---|---|
| `cargo make watch-tests` | `tests.signal` | `watch-tests.log` | `cargo nextest run`, without stopping at the first failure; a test still running after 2 minutes is stopped and reported as timed out |
| `cargo make watch-lint` (`cargo make lint` runs once) | `lint.signal` | `lint.log` | `cargo fmt --all -- --check` and `cargo clippy --all-targets -- -D warnings` |
| `cargo make watch` | `build.signal` | `watch.log` | a plain `cargo clippy`, then the daemon, whose debug output goes to `daemon.log` (older output in `daemon.log.1`) |

The first line of a signal is one of:

- **Running:** when the run started and when it should finish. If that time is long past, the run is stuck or its watcher was killed.
- **A result:** passed, failed, or did not compile, and when it finished. Failures include the first problem and what to do next.
- **No result:** the run was interrupted, or the tool or `scripts/checks.py` broke. This is never a pass.

The `Source:` line identifies the code the run covered. If it differs from what `./scripts/checks.py source tests` prints (or `lint`, or `build`), the signal is stale: the watcher isn't running or hasn't caught up, so run the check yourself. If either is unknown, git failed, so don't rely on the signal being current. A second run of the same check waits for the first to finish.

## LID
- Mode: Full
- Version: 1.3.0

## Linked-Intent Development (MANDATORY)

**Consult the `linked-intent-dev` skill for ALL code changes.** All changes flow through the arrow of intent in one direction:

```
HLD → LLDs → EARS → Tests → Code
```

- **New features and refactors**: full six-phase workflow (HLD check → LLD check/draft → EARS → intent-narrowing edge audit → tests-first → code).
- **Bug fixes**: walk the arrow like any other change — find where behavior diverged from intent and cascade from there. No short-circuit.
- **If unsure**: use the full workflow.

Stop after each phase for user review. **Docs carry current intent, written to be read cold** — write each doc as if authored fresh today, from current intent alone: no narration of how it changed, no meaning that needs the conversation that produced it, no rebuttals to questions only a past discussion raised. Rationale, considered alternatives, and constraints a fresh author would independently write stay; record rejected alternatives and why in the LLD's Decisions & Alternatives table, not as asides in body prose.

**Memory vs. intent.** Before saving durable project knowledge to agent or tool memory, test whether it is project *intent* — would a fresh agent, in any tool, next session, need it to build this system correctly? If yes, record it in the arrow (HLD / LLD / EARS / decision doc), which travels and cascades — not in private, per-tool memory, where intent escapes the arrow. Knowledge about the user or how they like to work stays in memory.

### Navigation

| What you need | Where to look |
|---|---|
| High-level design | `docs/high-level-design.md` |
| Design tree (sub-HLDs, LLDs, their specs) | `docs/intent/` — one folder per node |
| EARS specs | beside each design doc as `{node}-specs.md` in the node's folder under `docs/intent/` |
| Decision docs | `docs/decisions/` (project-level) and `docs/intent/<segment>/decisions/` |
| Arrow of intent overlay | `docs/arrows/index.yaml` and per-segment arrow docs in `docs/arrows/` |

### Terminology

- **HLD**: High-Level Design — single project-level doc at `docs/high-level-design.md`.
- **LLD**: Low-Level Design — detailed component design doc in `docs/intent/`. The design layer is a recursive tree: the root is the HLD, leaf LLDs own EARS, and a component deep enough to outgrow one doc becomes a sub-HLD (HLD-shaped, owns no EARS) with children beneath it. "HLD" and "LLD" are roles by position; depth-2 (one HLD over flat leaf LLDs) is the default.
- **EARS**: Easy Approach to Requirements Syntax — structured one-line requirements beside each design doc as `{node}-specs.md` in the node's folder under `docs/intent/`. IDs are path-concatenated — the root-to-leaf path of the owning segment plus a number — so a prefix grep gathers a subtree. Markers: `[x]` implemented, `[ ]` active gap, `[D]` deferred.
- **Arrow**: the unidirectional chain from vision to code (HLD → LLDs → EARS → Tests → Code). Strictly a DAG of intent.
- **Arrow segment**: the territory owned by one leaf LLD — the LLD itself plus the specs, tests, and code that cite its EARS IDs. The boundary is the leaf prefix. Within-segment cascade is free; across-segment cascade pauses.
- **Cascade**: propagating a change downstream through the arrow so adjacent levels stay coherent.

### Code annotations

Annotate code and tests with `@spec` comments citing EARS IDs:

```
// @spec AUTH-UI-001, AUTH-UI-002
```

Place the annotation at the *entry point of the behavior's implementation graph* — the topmost function or module owning the specified behavior, not every helper. When a behavior spans multiple subsystems (UI + API + database, for example), annotate at the entry point in each subsystem. Tests follow the same rule: annotate the test that directly exercises the spec, not every inner assertion.
