# Arrow: auth

API key lifecycle, the Bearer-token middleware guarding the REST routes, and the 0600 permission gate on the settings file.

## Status

**MAPPED** - 2026-08-02. The LLD and 20 EARS specs were drafted from a line-by-line reading of the key writers and the middleware. Two open gaps, both security properties: 0600 on write (AUTH-007) and constant-time comparison (AUTH-018). Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `auth` (AUTH) row of the segment table; the "local-only by default, and enforce it" tenet and the Bearer-key design decision.

### LLD
- `docs/intent/auth/auth-design.md`

### EARS
- `docs/intent/auth/auth-specs.md` (20 specs)

### Tests
- `tests/auth_tests.rs` — key generation shape and uniqueness
- `tests/auth_middleware_tests.rs` — the four middleware outcomes
- `tests/auth_settings_tests.rs` — `ensure_api_key` persistence paths
- `tests/auth_daemon_tests.rs` — startup key generation and the permission gate

### Code
- `src/settings.rs` (`ensure_api_key`, `regenerate_api_key`, `check_config_permissions`)
- `src/lib.rs` (`auth_middleware`, `build_router`, `build_authenticated_router`)
- `src/main.rs` (`load_client_config`, `start`)
- `README.md` — Authentication section

## Architecture

**Purpose:** Keep other local users and processes off the daemon's API without depending on network isolation alone — a plaintext key with enforced owner-only permissions, which is the simplest guard that works headless on both platforms.

**Key Components:**
1. Key generation — 256 bits of cryptographically random material as 64 lowercase hex characters.
2. `ensure_api_key` / `regenerate_api_key` — read-or-create and rotate, both writing `settings.toml` by line-based string surgery.
3. `check_config_permissions` — Unix-only gate that exits the daemon when the file is readable by group or others.
4. `auth_middleware` — Bearer header extraction and comparison, with three distinct 401 bodies.
5. Client-side resolution — `BOTSIGNAL_API_KEY` when non-empty, otherwise the config file.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Key generation | AUTH-001 to AUTH-002 | 2 | 0 | 0 |
| Key persistence and lifecycle | AUTH-003 to AUTH-007 | 4 | 0 | 1 |
| Daemon startup | AUTH-008 to AUTH-011 | 4 | 0 | 0 |
| Bearer-token middleware | AUTH-012 to AUTH-018 | 6 | 0 | 1 |
| Client key resolution | AUTH-019 to AUTH-020 | 2 | 0 | 0 |

**Summary:** 18 of 20 specs implemented; 2 open gaps; none deferred.

## Key Findings

1. **The writer can produce a file the checker rejects** — both writers use `std::fs::write` with the process umask, so the settings file the daemon creates may be group-readable, and the permission gate then refuses to start against it (`AUTH-007`). No test asserts that `ensure_api_key` creates the file 0600.
2. **Token comparison is a plain string compare, not constant-time** (`lib.rs`, `AUTH-018`).
3. **The config write path is line-based string surgery, not serialization**, with three consequences: `ensure_api_key` blindly appends, so on a file ending in a TOML table (for example `[sound_overrides]`) the new `api_key` line lands *inside* that table and the next parse loses it; `regenerate_api_key` decides rewrite-vs-append with a bare `content.contains("api_key")`, which a comment satisfies; and its per-line match is `starts_with("api_key")`, so an `api_key_backup` line would be clobbered.
4. **The permission gate covers only the daemon** — `check_config_permissions` is called only in `start`, and only after `ensure_api_key` has already written the key. Hook subcommands read and create the key with no permission check at all.
5. **Write failures panic a hook subcommand** — both writers `.expect()` on write failure, where every other failure path in the CLI is a clean `exit(1)`.
6. **Rotation is silently disruptive** — `keygen` replaces the key while a running daemon holds the old one in memory. Newly spawned hook processes read the new key and get 401, and hook clients do not inspect response status, so those failures are invisible (see `cli.md`, CLI-028).
7. **`regenerate_api_key` has no test coverage of any kind**, and `ensure_api_key` reads the file twice, leaving a TOCTOU window between the two reads.
8. **`build_router` is `pub` and unauthenticated** with nothing marking it test-only, so production code could build an unguarded app by mistake.
9. **`tests/auth_settings_tests.rs` uses fixed temp filenames** with no PID component and skips cleanup on panic, so concurrent or previously-failed runs can interfere.

## Work Required

### Must Fix
1. AUTH-007 — set 0600 explicitly when creating or rewriting the settings file, and test it. This is the property that makes the creator satisfy the checker.
2. AUTH-018 — constant-time comparison in the Bearer middleware (and in the `/ws` token check, which has the same issue; see `websocket.md`).

### Should Fix
3. Give `Settings` a `Serialize` impl and replace both writers' string surgery with a serialize-and-write round trip; this also fixes the `[sound_overrides]` corruption recorded in `settings.md`.
4. Run the permission gate on the hook subcommand path, not only in `start`.
5. Replace the `.expect()` write panics with the `exit(1)` used elsewhere in the CLI.
6. Cover `regenerate_api_key`, which has no tests.

### Nice to Have
7. Mark `build_router` test-only, or make the unauthenticated builder private.
8. Give `auth_settings_tests.rs` unique temp paths and panic-safe cleanup.
9. Print the startup-generated key on the same stream as `keygen`'s (stdout), or document why they differ.
