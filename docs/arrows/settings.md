# Arrow: settings

The `settings.toml` schema, config-path resolution, and the per-setting precedence resolvers for bind, terminal, sound, and port.

## Status

**MAPPED** - 2026-08-02. The LLD and 24 EARS specs were drafted from a line-by-line reading of `settings.rs` and its call sites. One open gap (CFG-004), which is a documented-versus-actual config path divergence rather than a missing feature. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `settings` (CFG) row of the segment table; the zero-external-infrastructure goal and the config-path summary.

### LLD
- `docs/intent/settings/settings-design.md`

### EARS
- `docs/intent/settings/settings-specs.md` (24 specs)

### Tests
- `tests/settings_tests.rs` — schema, loading, and config-path resolution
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
1. `config_path()` — `BOTSIGNAL_CONFIG` → an *existing* `~/.config/botsignal/settings.toml` → `<platform config dir>/botsignal/settings.toml` → `./botsignal/settings.toml`.
2. `Settings` — all keys optional (`terminal`, `port`, `api_key`, `bind`, `sound`, `sound_overrides`), unknown keys ignored.
3. `load_settings` — warn-and-default on both unreadable and malformed files, re-read on every resolution.
4. Precedence resolvers — `get_bind_address`, `get_terminal_app`, `get_sound_for_type`; port alone is resolved inline in `lib.rs::get_port`.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Config file location | CFG-001 to CFG-004 | 3 | 0 | 1 |
| Settings schema | CFG-005 to CFG-007 | 3 | 0 | 0 |
| Loading | CFG-008 to CFG-011 | 4 | 0 | 0 |
| Bind address resolution | CFG-012 to CFG-013 | 2 | 0 | 0 |
| Terminal app resolution | CFG-014 to CFG-016 | 3 | 0 | 0 |
| Notification sound resolution | CFG-017 to CFG-021 | 5 | 0 | 0 |
| Port resolution | CFG-022 to CFG-024 | 3 | 0 | 0 |

**Summary:** 23 of 24 specs implemented; 1 open gap; none deferred.

## Key Findings

1. **A fresh install writes its config where the docs say it isn't** — README, the HLD, and the auth LLD all name `~/.config/botsignal/settings.toml`, but that path is used only if a file already exists there. On a fresh machine the effective path is `dirs::config_dir()/botsignal/settings.toml`, so users following the docs `chmod 600` a file the daemon is not reading (`CFG-004`).
2. **The XDG path is checked, never created** — its existence is a precondition for using it, so the documented location becomes the real location only if something outside botsignal put a file there first.
3. **`Settings` has no `Serialize`** — every writer (auth's `ensure_api_key` and `regenerate_api_key`) performs string surgery on raw file text instead of serializing the struct, which is why appending `api_key` to a file ending in `[sound_overrides]` lands the key inside that table and breaks the next parse. It surfaces here as "config silently reverted to defaults"; the write bug itself belongs to `auth.md`.
4. **No caching** — `load_settings` re-reads and re-parses on every resolver call, so `get_sound_for_type` costs a disk read and a TOML parse per notification. `CFG-011` records this as intentional (live edits without a restart), so the fix is a cache with invalidation, not simply a cache.
5. **A malformed file is indistinguishable from an empty one** — the whole-file parse fallback yields defaults, so a daemon whose API key just vanished behaves exactly like a first-run daemon apart from one stderr line (`CFG-010`).
6. **File-set and unset `terminal` cannot be told apart** — `#[serde(default = "default_terminal")]` means a file containing `terminal = "Terminal"` and an empty file produce the same `Settings`, so no resolver can act on "the user chose this explicitly."
7. **Port is the odd resolver out** — its precedence is implemented inline at the point of use (`lib.rs::get_port`), so it is absent from `settings.rs` and from the resolver test files, and it alone has the invalid-env-suppresses-file behaviour (`CFG-023`).
8. **The sound chain is inverted relative to the others** — for bind and terminal, environment beats file; for sound, a per-type file entry beats the environment (`CFG-021`).
9. **The last-resort config path is relative** — when `dirs::config_dir()` returns `None`, the path becomes `./botsignal/settings.toml`, making config resolution depend on the daemon's working directory.
10. **The hand-written `Default` impl duplicates the serde defaults**, giving two sources of truth for the same values.

## Work Required

### Must Fix
1. CFG-004 — either resolve a fresh install to `~/.config/botsignal/settings.toml` as documented, or correct README, the HLD, and the auth LLD to name the platform config dir. Today a user who follows the documentation secures the wrong file.

### Should Fix
2. Derive `Serialize` on `Settings` and give the segment a real writer, so auth can stop doing string surgery.
3. Add a resolver function for port in `settings.rs`, so all four settings resolve through the same shape and the same test files.
4. Make the last-resort config path absolute rather than working-directory-relative.

### Nice to Have
5. Cache the parsed settings with an mtime check, preserving `CFG-011`'s live-edit behaviour without a parse per notification.
6. Derive `Default` from the serde defaults instead of hand-writing it.
7. Distinguish "config file was malformed" from "no config file" more loudly than a single stderr line.
