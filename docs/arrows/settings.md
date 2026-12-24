# Arrow: settings

The `settings.toml` schema, config-path resolution, and the per-setting precedence resolvers for bind, terminal, sound, and port.

## Status

**MAPPED** - 2026-08-02. The LLD and its EARS specs were drafted from a line-by-line reading of `settings.rs` and its call sites. No open gaps. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `settings` (CFG) row of the segment table; the zero-external-infrastructure goal and the config-path summary.

### LLD
- `docs/intent/settings/settings-design.md`

### EARS
- `docs/intent/settings/settings-specs.md` (23 specs)

### Tests
- `tests/settings_tests.rs` — schema, loading, and config-path resolution
- `tests/config_path_tests.rs` — where the real binary creates the settings file
- `tests/terminal_precedence_tests.rs` — the terminal resolver chain
- `tests/sound_settings_tests.rs`, `tests/sound_resolution_tests.rs` — `sound` / `[sound_overrides]` schema and `get_sound_for_type`
- `tests/auth_settings_tests.rs` — shared with the auth segment; exercises the file writers

### Code
- `src/settings.rs`
- `src/lib.rs` (`get_port`, `DEFAULT_PORT`)
- Call sites in `src/main.rs`, `src/models.rs`, `src/routes.rs`
- `README.md` — Configuration section

## Architecture

**Purpose:** Hold every user-tunable value in one optional TOML file, with a documented precedence chain per setting, so the daemon needs no external configuration infrastructure.

**Key Components:**
1. `config_path()` — `BOTSIGNAL_CONFIG` → `~/.config/botsignal/settings.toml` → `./botsignal/settings.toml` when there is no home directory.
2. `Settings` — all keys optional (`terminal`, `port`, `api_key`, `bind`, `sound`, `sound_overrides`), unknown keys ignored.
3. `load_settings` — warn-and-default on both unreadable and malformed files, re-read on every resolution.
4. Precedence resolvers — `get_bind_address`, `get_terminal_app`, `get_sound_for_type`; port alone is resolved inline in `lib.rs::get_port`.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Config file location | CFG-001, CFG-003, CFG-004 | 3 | 0 | 0 |
| Settings schema | CFG-005 to CFG-007 | 3 | 0 | 0 |
| Loading | CFG-008 to CFG-011 | 4 | 0 | 0 |
| Bind address resolution | CFG-012 to CFG-013 | 2 | 0 | 0 |
| Terminal app resolution | CFG-014 to CFG-016 | 3 | 0 | 0 |
| Notification sound resolution | CFG-017 to CFG-021 | 5 | 0 | 0 |
| Port resolution | CFG-022 to CFG-024 | 3 | 0 | 0 |

**Summary:** 23 of 23 specs implemented; none deferred.

## Key Findings

1. **`Settings` has no `Serialize`** — every writer (auth's `ensure_api_key` and `regenerate_api_key`) performs string surgery on raw file text instead of serializing the struct, which is why appending `api_key` to a file ending in `[sound_overrides]` lands the key inside that table and breaks the next parse. It surfaces here as "config silently reverted to defaults"; the write bug itself belongs to `auth.md`.
2. **No caching** — `load_settings` re-reads and re-parses on every resolver call, so `get_sound_for_type` costs a disk read and a TOML parse per notification. `CFG-011` records this as intentional (live edits without a restart), so the fix is a cache with invalidation, not simply a cache.
3. **A malformed file is indistinguishable from an empty one** — the whole-file parse fallback yields defaults, so a daemon whose API key just vanished behaves exactly like a first-run daemon apart from one stderr line (`CFG-010`).
4. **File-set and unset `terminal` cannot be told apart** — `#[serde(default = "default_terminal")]` means a file containing `terminal = "Terminal"` and an empty file produce the same `Settings`, so no resolver can act on "the user chose this explicitly."
5. **Port is the odd resolver out** — its precedence is implemented inline at the point of use (`lib.rs::get_port`), so it is absent from `settings.rs` and from the resolver test files, and it alone has the invalid-env-suppresses-file behaviour (`CFG-023`).
6. **The sound chain is inverted relative to the others** — for bind and terminal, environment beats file; for sound, a per-type file entry beats the environment (`CFG-021`).
7. **The last-resort config path is relative** — when no home directory can be determined, the path becomes `./botsignal/settings.toml`, making config resolution depend on the daemon's working directory.
8. **The hand-written `Default` impl duplicates the serde defaults**, giving two sources of truth for the same values.

## Work Required

### Must Fix
None.

### Should Fix
1. Derive `Serialize` on `Settings` and give the segment a real writer, so auth can stop doing string surgery.
2. Add a resolver function for port in `settings.rs`, so all four settings resolve through the same shape and the same test files.
3. Make the last-resort config path absolute rather than working-directory-relative.

### Nice to Have
4. Cache the parsed settings with an mtime check, preserving `CFG-011`'s live-edit behaviour without a parse per notification.
5. Derive `Default` from the serde defaults instead of hand-writing it.
6. Distinguish "config file was malformed" from "no config file" more loudly than a single stderr line.
