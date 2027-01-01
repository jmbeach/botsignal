# Arrow: auth

API key lifecycle, the Bearer-token middleware guarding the REST routes, and the 0600 permission gate on the settings file.

## Status

**MAPPED** - 2027-01-01. The LLD and 24 EARS specs cover the key writers, the startup gate, the middleware, and client key resolution. No open gaps. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `auth` (AUTH) row of the segment table; the "local-only by default, and enforce it" tenet and the Bearer-key design decision.

### LLD
- `docs/intent/auth/auth-design.md`

### EARS
- `docs/intent/auth/auth-specs.md` (24 specs)

### Tests
- `tests/auth_tests.rs` — key generation shape and uniqueness
- `tests/auth_middleware_tests.rs` — the four middleware outcomes
- `tests/auth_settings_tests.rs` — both key writers (persistence, TOML-safe edits, 0600 on write), the permission check, and the atomic write (symlink handling including a dangling target, rename-vs-in-place, staging and rename failures leaving the original untouched, and an unreadable existing file aborting rather than being silently discarded)
- `tests/auth_daemon_tests.rs` — authenticated requests to a served router
- `tests/cli_tests.rs` — client key resolution, the Bearer header the CLI sends, and the daemon using a stored key (`AUTH-009`, `AUTH-019`, `AUTH-020`)
- `tests/config_path_tests.rs` — the settings file the real binary creates (`AUTH-005`, `AUTH-007`)
- `tests/navigate_tests.rs` — `/navigate` without a token (`AUTH-012`, `AUTH-014`)

### Code
- `src/settings.rs` (`ensure_api_key`, `regenerate_api_key`, `check_config_permissions`)
- `src/lib.rs` (`auth_middleware`, `build_router`, `build_authenticated_router`)
- `src/main.rs` (`load_client_config`, `start`)
- `README.md` — Authentication section

## Architecture

**Purpose:** Keep other local users and processes off the daemon's API without depending on network isolation alone — a plaintext key with enforced owner-only permissions, which is the simplest guard that works headless.

**Key Components:**
1. Key generation — 256 bits of cryptographically random material as 64 lowercase hex characters.
2. `ensure_api_key` / `regenerate_api_key` — read-or-create and rotate, both setting `api_key` on the parsed TOML document and writing it back atomically (stage-then-rename) as 0600.
3. `check_config_permissions` — Unix-only gate that exits the daemon when the file is readable by group or others.
4. `auth_middleware` — Bearer header extraction and constant-time comparison, with three distinct 401 bodies.
5. Client-side resolution — `BOTSIGNAL_API_KEY` when non-empty, otherwise the config file.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Key generation | AUTH-001 to AUTH-002 | 2 | 0 | 0 |
| Key persistence and lifecycle | AUTH-003 to AUTH-007, AUTH-021 to AUTH-024 | 9 | 0 | 0 |
| Daemon startup | AUTH-008 to AUTH-011 | 4 | 0 | 0 |
| Bearer-token middleware | AUTH-012 to AUTH-018 | 7 | 0 | 0 |
| Client key resolution | AUTH-019 to AUTH-020 | 2 | 0 | 0 |

**Summary:** 24 of 24 specs implemented; no open gaps; none deferred.

## Key Findings

1. **The permission gate covers only the daemon** — `check_config_permissions` is called only in `start`, and only after `ensure_api_key` has already run. Hook subcommands read and create the key with no permission check at all.
2. **Write failures panic a hook subcommand** — both writers `.expect()` on write failure, where every other failure path in the CLI is a clean `exit(1)`.
3. **Rotation breaks hooks until the daemon restarts** — `keygen` replaces the key while a running daemon holds the old one in memory. Newly spawned hook processes read the new key and get 401, which each one reports to stderr with exit 1 (CLI-028).
4. **Writing a key into a malformed settings file drops its other settings** — the write starts from an empty document after a warning on stderr. This is the documented fallback, and tests cover it for both writers.
5. **`ensure_api_key` reads the file twice**, leaving a TOCTOU window between the two reads.
6. **`build_router` is `pub` and unauthenticated** with nothing marking it test-only, so production code could build an unguarded app by mistake.
7. **A few clauses have no test.** Generating, persisting, and printing a key at startup (`AUTH-008`), not reprinting an existing one (`AUTH-009`), the permission gate's error and exit status in `start` (`AUTH-010`, whose check is tested only as a function), the warning a rejected request logs (`AUTH-017`), and treating an empty `BOTSIGNAL_API_KEY` as unset (`AUTH-019`). The rest of `AUTH-009` and `AUTH-019` is tested.
8. **No `fsync` of the settings directory after the atomic rename** — accepted per the LLD's Decisions table. A power loss in the instant after a successful write can still bring back the old file on some filesystems.
9. **A staging file orphaned by a hard crash between staging and rename is never swept up.** It is named `.{settings file name}.tmp-<pid>-<random>` next to the settings file and holds a copy of whatever was being written, API key included.

## Work Required

### Must Fix
None.

### Should Fix
1. Replace the `.expect()` write panics with the `exit(1)` used elsewhere in the CLI.
2. Decide whether the permission gate also runs on the hook subcommand path, not only in `start` (an open question in the LLD).
3. Test the clauses listed in finding 7.

### Nice to Have
4. Mark `build_router` test-only, or make the unauthenticated builder private.
5. Print the startup-generated key on the same stream as `keygen`'s (stdout), or document why they differ.
