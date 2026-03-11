## Why

Claudewatch currently binds to `127.0.0.1`, making it accessible only from the local machine. To monitor Claude sessions from other devices on the network (e.g., a phone, tablet, or another workstation), the daemon needs to bind to `0.0.0.0`—but doing so without authentication would expose session data to anyone on the network.

## What Changes

- Add a shared-secret (API key) authentication mechanism to protect all HTTP endpoints
- On first run (or via CLI command), generate a random API key and store it in the config file (`~/.config/claudewatch/settings.toml`)
- Require all HTTP requests to include the API key via `Authorization: Bearer <key>` header
- The CLI subcommands (`session-add`, `session-remove`, `notify`) automatically read the key from config and include it in requests to the daemon
- Add a `--bind` / `CLAUDEWATCH_BIND` option to control the listen address (default remains `127.0.0.1`)
- Add a CLI command to regenerate the API key

## Capabilities

### New Capabilities
- `api-auth`: Shared-secret bearer token authentication for all HTTP endpoints, including key generation, storage, and validation middleware

### Modified Capabilities
- `daemon`: Add `--bind` address configuration and auth middleware to the HTTP server
- `cli`: CLI subcommands must read the API key from config and attach it to outgoing requests

## Impact

- **Code**: New Axum middleware layer for auth; changes to `settings.rs` for key storage; changes to `main.rs` and `lib.rs` for bind address and CLI key management
- **APIs**: All endpoints become authenticated; clients must send `Authorization: Bearer <key>` header
- **Dependencies**: May need `rand` or similar crate for secure key generation (check if already available via existing deps)
- **Config**: New `api_key` and optional `bind` fields in `settings.toml`
- **Breaking**: **BREAKING** — Existing unauthenticated clients will fail once auth is enabled. Migration is automatic for the built-in CLI (reads key from config), but any external consumers of the API will need to supply the key.
