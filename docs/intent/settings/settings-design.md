---
parent: high-level-design
prefix: CFG
---

# Settings

## Context and Current State

botsignal has exactly one piece of persistent state: `settings.toml`. Per the HLD's "zero external infrastructure" goal, everything else is rebuilt from the machine on each start, so this file carries the whole of what the user gets to decide — which port and address the daemon binds, which terminal app a notification click should activate, which sound a notification plays, how a git branch is recognised in a Claude Code status line, and the API key the CLI and the daemon share.

This segment owns three things: **where** that file lives, **what** it may contain, and **how** a configured value competes with an environment variable, a caller-supplied argument, and a built-in default. It does not own what any of those values are used *for*.

Implementation lives in `src/settings.rs`, with one outlier: port resolution sits in `src/lib.rs::get_port` alongside `DEFAULT_PORT`, because the port is read by the daemon builder rather than by a settings resolver.

Two properties shape everything below. First, **loading never fails** — a missing file, an unreadable file, and a syntactically broken file all produce `Settings::default()`, the last two after a stderr warning. That is the rule for `load_settings` and every resolver built on it. It does not extend to the API key, which has no default: a command that needs the stored key stops when the file can't be used, the daemon included (`auth` § Key lifecycle). Second, **there is no in-memory settings cache**: every resolver call re-reads and re-parses the file from disk, so a config edit takes effect on the next call with no restart, at the cost of a disk read per notification. A value the daemon resolves once, at startup, still needs a restart: the port, the bind address, the daemon's own terminal app and `branch_pattern`.

## Config file location

`config_path()` returns a path; it does not guarantee anything exists there. Resolution order:

| Order | Path | Condition |
|---|---|---|
| 1 | `$BOTSIGNAL_CONFIG` | the variable is set and non-empty |
| 2 | `~/.config/botsignal/settings.toml` | a home directory can be determined |
| 3 | `./botsignal/settings.toml` | no home directory can be determined |

The home directory is `$HOME` when that is set and non-empty, and otherwise the account's home directory.

No rule looks at the disk, so the path is the same before and after the file is created. On a fresh install the first writer (`keygen`, the daemon's first start, or a hook subcommand) creates the file, and its parent directory, at `~/.config/botsignal/settings.toml`: the path the README tells users to edit and `chmod`.

The path is the same on every OS. The platform's own config directory (`~/Library/Application Support` on macOS) and `XDG_CONFIG_HOME` play no part; `BOTSIGNAL_CONFIG` is the one way to put the file somewhere else.

`BOTSIGNAL_CONFIG` is also the seam tests use to point the process at a temp file.

## Schema and loading

`Settings` is deserialize-only. Every field has a serde default, so an empty file, a partial file, and no file at all are all equivalent:

| Key | Type | Default | Owned by |
|---|---|---|---|
| `terminal` | `String` | `"Terminal"` | this segment (resolution); **discovery** (detection) |
| `port` | `Option<u16>` | `None` → `3456` | **daemon** (applied at startup) |
| `api_key` | `Option<String>` | `None` | **auth** (lifecycle, permissions) |
| `bind` | `Option<String>` | `None` → `"127.0.0.1"` | **daemon** (applied at startup) |
| `sound` | `Option<String>` | `None` | **notifications** (value semantics) |
| `sound_overrides` | `Option<HashMap<String, String>>` | `None` | **notifications** (value semantics) |
| `branch_pattern` | `Option<String>` | `None` → pane-reading's default pattern | **pane-reading** (value semantics, validation) |

`branch_pattern` is an opaque string here: pane-reading decides what it means, validates it and supplies the default. It has no environment variable, since it describes a status line and not one run of the daemon.

`sound_overrides` keys are notification type names (`stop`, `permission_prompt`, …) and values take the same forms as `sound`. Neither is validated here — a sound value is an opaque string until the platform layer interprets it.

The struct does not set `deny_unknown_fields`, so unrecognized keys parse cleanly and are dropped. This makes forward- and backward-compatible edits safe (a key from a newer botsignal does not break an older one), at the cost of silently swallowing typos: `termnial = "Ghostty"` is accepted and ignored.

`load_settings` distinguishes exactly one error case from the others: `NotFound` returns defaults quietly, because a machine with no config file is the normal state. Any other read error, and any TOML parse error, prints a warning to stderr and returns defaults. Parse failure is **whole-file**: one malformed line discards every valid key in the file, including the API key.

## Precedence resolvers

Three resolvers layer the same four sources — a caller-supplied argument, an environment variable, the file, and a hardcoded default — and each takes `config_path` as a parameter rather than calling `config_path()` itself, which is what makes them testable without touching process-global environment state. In all three, an empty string is treated as absent, so `BOTSIGNAL_BIND=` behaves like an unset variable.

**`get_bind_address(config_path, env_override)`** — argument → `BOTSIGNAL_BIND` → `bind` key → `"127.0.0.1"`. Every call site currently passes `None` for the argument, so in practice the chain begins at the environment variable; the parameter exists as the injection seam for tests and for a future CLI flag.

**`get_terminal_app(config_path, auto_detected)`** — argument → `BOTSIGNAL_TERMINAL` → `terminal` key → `"Terminal"`. Here the argument is not a test seam but the primary input: it carries the result of the discovery segment's terminal auto-detection, and **auto-detection deliberately outranks the user's config file**. The reasoning is that detection only produces a value when it positively identified the hosting terminal from the environment or process tree, which is more accurate than a static config line; the config file and `BOTSIGNAL_TERMINAL` exist for the case detection *cannot* handle — a session inside tmux, where the hosting emulator is not discoverable.

The consequence is that the same setting resolves differently depending on which code path asks:

- `State::default` (`models.rs`) passes `None`, so the daemon's own `terminal_app` is the config value.
- The `session-add` CLI path (`main.rs`) passes `detect_terminal_app()` when not under tmux, so a detected terminal beats the config value — and when the process *is* under tmux, it bypasses the resolver entirely and records the literal `"tmux"`.

**`get_sound_for_type(config_path, notification_type)`** — `sound_overrides[type]` → `BOTSIGNAL_SOUND` → `sound` key → `None`. This chain is inverted relative to the other two: a **file** value (the per-type override) outranks the environment variable, and only the file's *general* `sound` sits below it. The intent is that `BOTSIGNAL_SOUND` is a blunt session-wide instrument ("everything should be Glass right now") while `[sound_overrides]` is a deliberate per-event decision the user wrote down, and a deliberate decision should not be erased by a blanket override. Returning `None` rather than a default sound name is meaningful: it tells the platform layer to pass no sound parameter at all and let the OS decide.

**Port** resolution lives in `lib.rs::get_port` and reads `BOTSIGNAL_PORT` → `port` key → `DEFAULT_PORT` (3456). It has no argument seam and no counterpart in `settings.rs`. It also handles one case the other resolvers cannot have: `BOTSIGNAL_PORT` may be set but unparseable, and when it is, `get_port` warns and returns `3456` **without consulting the file** — an invalid environment variable suppresses a valid configured port rather than falling through to it.

## Segment boundaries

- **auth** owns the `api_key` field's meaning, generation, rotation, and the 0600 permission gate. This segment owns only that `api_key` is a settings key and that `load_settings` will return it (or none, when the file is malformed).
- **discovery** owns terminal auto-detection itself — the environment sniffing and process-tree walking that produce the value passed to `get_terminal_app`. This segment owns only where that value sits in the precedence chain.
- **notifications** owns what a resolved sound value means and how it reaches the platform, including the `"none"` and sound-name forms. This segment owns which of the configured values wins.
- **pane-reading** owns the default for `branch_pattern`, what a pattern matches, and what happens when it is invalid. This segment owns only that it is a settings key.
- **daemon** owns applying the resolved bind address and port at startup, including bind failures.
- **cli** owns reading the daemon's address in client subcommands; it calls the same resolvers.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|---|---|---|---|
| Load failure handling | Infallible: defaults + stderr warning | Return `Result` to every caller | Each resolver has a sensible default, so its callers need no error path; the warning is on stderr. Only the API key has no default, and auth handles that case itself. |
| Config location | `~/.config/botsignal/settings.toml` on every OS | The platform config directory (`dirs::config_dir()`); `~/.config` only when a file already exists there, else the platform directory; honoring `XDG_CONFIG_HOME` | One fixed path is one the README can name and a user can `chmod` without first finding out which file the daemon reads. Choosing by existence makes the answer depend on what is on disk, and the platform directory differs per OS. `BOTSIGNAL_CONFIG` already covers anyone who wants the file elsewhere. |
| Settings files in the platform config directory | Ignored and left untouched, with no message | Move the file to `~/.config`; copy it there; warn at startup that it is ignored | Earlier versions created the file there on a fresh install, but the maintainer is the only user and has no file there, so any handling would be code and tests for a case nobody has. |
| `BOTSIGNAL_CONFIG` existence unchecked | Return the path as given | Fall through when the file is missing | The variable is also used to name a file that is about to be *written* (keygen, tests); requiring existence would make it useless for that. [inferred] |
| Unknown keys | Silently accepted | `deny_unknown_fields` | Version skew between a running daemon and a hand-edited config should not be fatal; the cost is unreported typos. [inferred] |
| Reload strategy | Re-read on every resolver call | Load once at startup into `AppState` | [inferred] Config edits apply without restarting the daemon, and the resolvers stay pure functions of `(path, argument, environment)`. |
| When `branch_pattern` is read | Once, at daemon startup | On every poll | The poller runs every 2 seconds. Reading the file each time would add a disk read and a TOML parse per cycle, and would print the malformed-file warning just as often. |
| Resolver takes `config_path` as a parameter | Explicit path argument | Each resolver calls `config_path()` | Makes precedence testable against a temp file without mutating process-global environment variables — the one env-dependency tests cannot safely parallelize. |
| Terminal precedence | Auto-detection above config file | Config file above detection; config as an opt-out flag | Written intent: detection only speaks when it is confident, and the config value exists for the case it cannot speak (tmux). A user who fixed their terminal in config and then runs outside tmux is overridden. |
| Sound precedence | Per-type file override above `BOTSIGNAL_SOUND` | Uniform env-above-file, matching bind/terminal | Written intent: the env var is a session-wide blunt override, per-type entries are specific user decisions, and specificity beats breadth even across the env/file line. |
| No sound configured | `None`, not a default sound name | Resolve to a platform default string | Lets the platform layer omit the sound parameter entirely, which is not the same as naming the platform default. |
| Invalid `BOTSIGNAL_PORT` | Warn and use 3456 | Fall through to the config file; exit non-zero | [inferred] Treats a malformed override as "the user meant to override, and got it wrong" — but the result is that a valid configured port is discarded. |

## Open Questions & Future Decisions

1. **Should there be a `[settings]` cache with mtime invalidation?** Per-notification disk reads are cheap in absolute terms and the reload-without-restart property is genuinely useful, so the current choice is defensible — but the cost scales with notification volume and nothing measures it.
2. **Should the config file be writable through a typed path?** `Settings` derives only `Deserialize`; adding `Serialize` would let writers round-trip the struct instead of editing the parsed TOML document, at the cost of discarding user comments and key ordering on every write.
3. **Should an explicitly-set `terminal` beat auto-detection?** Today it cannot, and the serde default makes the two indistinguishable anyway (see below). A tri-state (`Option<String>`) would allow "user said so, stop guessing" without changing the default behavior.

## Technical Debt & Inconsistencies

- **No caching.** `load_settings` re-reads and re-parses on every resolver call; `get_sound_for_type` runs on every notification, so each notification costs a disk read and a TOML parse.
- **`Settings` has no `Serialize`.** Writers that need to persist a field (auth's `ensure_api_key` / `regenerate_api_key`) edit the settings file's parsed TOML document (`toml_edit::DocumentMut`) directly rather than round-tripping the typed struct — see `AUTH-021`. A future writer for a field this segment owns (e.g. `bind`, `sound`) would need the same document-level approach, or `Serialize` on `Settings`, since the struct alone still cannot be written back without losing comments and key order.
- **The hand-written `Default` impl duplicates the serde defaults.** Two sources of truth for the same values; a field added to one and not the other diverges silently.
- **Whole-file parse fallback is indistinguishable from an empty config.** A malformed file yields defaults to every resolver, apart from one stderr line. Auth's key functions check the file themselves for this reason.
- **File-set and unset `terminal` cannot be told apart.** `#[serde(default = "default_terminal")]` means a file containing `terminal = "Terminal"` and a file containing nothing produce the same `Settings`, so no resolver can act on "the user chose this explicitly."
- **Port has no resolver function.** It is the only setting whose precedence is implemented inline at the point of use (`lib.rs::get_port`), so it is absent from `settings.rs` and from the resolver test files, and it alone has the invalid-env-suppresses-file behavior.
- **`config_path()`'s last-resort fallback is relative.** When no home directory can be determined, the path becomes `./botsignal/settings.toml`, making config resolution depend on the daemon's working directory.

## Behavioral Quirks

- **`BOTSIGNAL_CONFIG` is not validated.** It may point at a nonexistent file (loads defaults), a directory (read fails, warning, defaults), or an unwritable path (`keygen` exits 1 with an error — auth's territory).
- **Empty string means "unset" everywhere.** `BOTSIGNAL_BIND=`, `BOTSIGNAL_TERMINAL=`, `BOTSIGNAL_SOUND=`, and an empty resolver argument are all skipped rather than honored as empty values.
- **Auto-detection outranks the config file for `terminal`** — the only place in this segment where a runtime signal beats written user configuration.
- **The sound chain is inverted.** For bind and terminal, environment beats file. For sound, a per-type file entry beats the environment; only the general `sound` key sits below it.
- **The same setting resolves differently per call site.** `terminal_app` on the daemon comes from the config file (`State::default` passes `None`), while `terminal_app` recorded for a session comes from detection when available, or is the literal `"tmux"` when the session is in a tmux pane and the resolver is never called at all.
- **An unparseable `BOTSIGNAL_PORT` hides a valid configured port** rather than falling through to it.

## References

- `settings-specs.md` — this segment's EARS specs (`CFG-*`).
- `docs/intent/auth/` — `api_key` lifecycle, config writers, and the 0600 gate (`AUTH-*`).
- `docs/intent/discovery/` — terminal auto-detection (`DISC-*`).
- `docs/intent/notifications/` — sound value semantics and delivery (`NOTIF-*`).
- `docs/intent/daemon/` — applying bind and port at startup (`DAEMON-*`).
- `docs/high-level-design.md` — the zero-infrastructure goal this segment's single file serves.
- `src/settings.rs`; `src/lib.rs` (`get_port`, `DEFAULT_PORT`); call sites in `src/main.rs`, `src/models.rs`, `src/routes.rs`.
- `README.md` — Configuration section (user-facing precedence summary).
