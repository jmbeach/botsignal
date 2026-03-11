## Context

Claudewatch is a Rust/Axum daemon that monitors Claude Code sessions and exposes a REST API on `127.0.0.1:3456`. Currently it has no authentication—security relies entirely on localhost-only binding. The user wants to expose the daemon on the network (bind `0.0.0.0`) to access it from other devices, which requires authentication to prevent unauthorized access.

The settings system uses `~/.config/claudewatch/settings.toml` (TOML) with environment variable overrides. The CLI subcommands (`session-add`, `session-remove`, `notify`) communicate with the daemon via HTTP POST.

## Goals / Non-Goals

**Goals:**
- Protect all HTTP endpoints with a shared-secret bearer token
- Auto-generate and persist an API key on first run
- Allow the daemon to bind to a configurable address (not just localhost)
- Keep the CLI subcommands working seamlessly (auto-read key from config)
- Provide a way to regenerate the API key

**Non-Goals:**
- Multi-user authentication or role-based access control
- TLS/HTTPS (users can put a reverse proxy in front if needed)
- OAuth, JWT, or any external identity provider integration
- Rate limiting or IP allowlisting
- Web UI for key management

## Decisions

### 1. Authentication mechanism: Bearer token (shared secret)

**Choice**: A single randomly-generated API key stored in the config file, sent via `Authorization: Bearer <key>` header.

**Rationale**: This is the simplest scheme that solves the problem. The threat model is "other devices on the same network"—not internet-facing attackers. A shared secret is appropriate for a single-user daemon. No session management, no token expiry, no external dependencies.

**Alternatives considered**:
- *Basic auth (username/password)*: Unnecessary complexity for a single-user tool. Would require storing and hashing a password.
- *mTLS*: Appropriate for production services, overkill for a local dev tool.
- *IP allowlisting*: Fragile on dynamic networks (DHCP); doesn't protect against LAN attackers on the same subnet.

### 2. Key generation: `rand` crate, 32-byte hex string

**Choice**: Generate a 256-bit random value using the `rand` crate and encode as a 64-character hex string. Store in `settings.toml` under `api_key`.

**Rationale**: `rand` is the standard Rust crate for secure random generation (uses OS entropy via `getrandom`). 256 bits provides ample security. Hex encoding is simple and copy-paste friendly.

### 3. Key storage: In `settings.toml`

**Choice**: Store the API key as a field in the existing `settings.toml` config file.

**Rationale**: Reuses the existing config infrastructure. The CLI subcommands already know how to find this file via `config_path()`. No new file paths or formats needed.

### 4. Auth middleware: Axum layer

**Choice**: Implement authentication as an Axum middleware layer that runs before all route handlers. Returns `401 Unauthorized` with a JSON error body for missing/invalid tokens.

**Rationale**: Centralizes auth logic. All existing and future routes are protected automatically. Axum's `middleware::from_fn` pattern makes this straightforward.

### 5. Bind address: New `bind` config field + `CLAUDEWATCH_BIND` env var

**Choice**: Add a `bind` field to `Settings` (default `127.0.0.1`) and a `CLAUDEWATCH_BIND` environment variable override. The daemon uses this as the listen address.

**Rationale**: Follows the existing pattern for `port`/`CLAUDEWATCH_PORT`. Users who want network access set `bind = "0.0.0.0"` in config or export the env var.

### 6. Key regeneration: `claudewatch keygen` subcommand

**Choice**: Add a `keygen` CLI subcommand that generates a new key, writes it to the config file, and prints it to stdout.

**Rationale**: Simple, discoverable. Users can rotate the key if compromised. Also used for initial key generation if the config file doesn't have one yet.

### 7. Auto-generation on daemon start

**Choice**: If the daemon starts and no `api_key` is in the config, auto-generate one, write it to the config file, and print it to stderr with a message like "Generated new API key: <key>".

**Rationale**: Zero-friction first-run experience. The user doesn't need to manually run `keygen` before starting the daemon.

## Risks / Trade-offs

- **[Key in plaintext config file]** → The API key is stored in plaintext in `settings.toml`. Mitigation: File permissions should be `0600` (user-read-only). This is acceptable for a local dev tool; the key protects against casual network access, not determined local attackers.

- **[No TLS]** → The bearer token is sent in cleartext over HTTP. Mitigation: On a trusted LAN this is acceptable. Users needing TLS can use a reverse proxy (nginx, caddy). Documenting this is sufficient.

- **[Config file write on startup]** → Auto-generating a key modifies the config file, which could surprise users or conflict with version-controlled dotfiles. Mitigation: Only write if `api_key` is missing. Print a clear message when auto-generating.

- **[Breaking change for external API consumers]** → Any scripts or tools hitting the API directly will break. Mitigation: Document the change. The built-in CLI handles auth automatically.
