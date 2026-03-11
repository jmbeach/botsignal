## 1. Dependencies and Config

- [ ] 1.1 Add `rand` crate to `Cargo.toml` for secure random key generation
- [ ] 1.2 Add `api_key` and `bind` fields to the `Settings` struct in `settings.rs`
- [ ] 1.3 Implement `generate_api_key()` function that produces a 64-char hex string from 32 random bytes
- [ ] 1.4 Implement `ensure_api_key()` that reads config, generates a key if missing, writes it back, and returns the key
- [ ] 1.5 Add `get_bind_address()` function following the same precedence pattern as port (`CLAUDEWATCH_BIND` env > config > default `127.0.0.1`)

## 2. Auth Middleware

- [ ] 2.1 Create auth middleware function that extracts `Authorization: Bearer <key>` header and validates against the stored API key
- [ ] 2.2 Return 401 JSON responses for missing header, malformed header, and invalid key cases
- [ ] 2.3 Add the auth middleware as an Axum layer to the router in `lib.rs`
- [ ] 2.4 Thread the API key into `AppState` so the middleware can access it

## 3. Daemon Bind Address

- [ ] 3.1 Update `build_addr()` in `lib.rs` to use the configurable bind address instead of hardcoded `127.0.0.1`
- [ ] 3.2 Call `ensure_api_key()` during daemon startup in `main.rs` and print the key to stderr on first generation

## 4. CLI Auth Integration

- [ ] 4.1 Update CLI subcommands (`session-add`, `session-remove`, `notify`) to read API key from config via `load_settings()`
- [ ] 4.2 Attach `Authorization: Bearer <key>` header to all outgoing HTTP requests from CLI
- [ ] 4.3 Exit with error if no API key found in config (with helpful message)
- [ ] 4.4 Update CLI to use configurable bind address when constructing the daemon URL

## 5. Keygen Subcommand

- [ ] 5.1 Add `keygen` variant to the CLI `Commands` enum in `main.rs`
- [ ] 5.2 Implement the keygen handler: generate key, write to config, print to stdout

## 6. Config File Writing

- [ ] 6.1 Implement a function to write/update `settings.toml` preserving existing fields (read, deserialize, update `api_key`, serialize, write)
- [ ] 6.2 Ensure config directory is created if it doesn't exist
- [ ] 6.3 Set file permissions to 0600 on the config file after writing

## 7. Tests

- [ ] 7.1 Unit test for `generate_api_key()` format and uniqueness
- [ ] 7.2 Unit test for auth middleware: valid token, missing header, invalid token, malformed header
- [ ] 7.3 Integration test: daemon rejects unauthenticated requests
- [ ] 7.4 Integration test: daemon accepts authenticated requests
