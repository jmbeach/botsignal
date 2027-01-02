---
parent: high-level-design
prefix: AUTH
---

# Authentication — EARS Specs

## Key generation

- [x] **AUTH-001**: When the system generates an API key, it shall produce 256 bits of cryptographically random material encoded as exactly 64 lowercase hexadecimal characters.
- [x] **AUTH-002**: When the system generates two API keys, the generated values shall differ.

## Key persistence and lifecycle

- [x] **AUTH-003**: When `ensure_api_key` is called and the settings file already contains an `api_key` value, the system shall return that value and shall not write to the settings file.
- [x] **AUTH-004**: When `ensure_api_key` is called and the settings file, if there is one, can be used (AUTH-024, AUTH-025) and contains no `api_key` value, the system shall generate a new key, persist it as the `api_key` field of the settings file, and return it.
- [x] **AUTH-005**: When `ensure_api_key` is called and the settings file does not exist, the system shall create the parent directory and the settings file containing the new `api_key` field.
- [x] **AUTH-006**: When `regenerate_api_key` is called, unless AUTH-024 or AUTH-025 applies, the system shall generate a new key and persist it as the `api_key` field of the settings file, replacing any previously stored key.
- [x] **AUTH-007**: When the system creates or rewrites the settings file while persisting an API key, it shall set the file's permissions to owner-read/write only (0600) rather than inheriting the process umask.
- [x] **AUTH-021**: When `ensure_api_key` or `regenerate_api_key` writes the `api_key` field, the system shall parse the settings file's existing content as a TOML document and set the field within that parsed document, preserving every other key and table in the file, rather than performing textual line-based append or replace.
- [x] **AUTH-022**: When the system writes the settings file while persisting an API key, it shall resolve every symlink the target path itself names — including one whose target does not exist yet — stage the new content, under a randomized name, in a temporary file in the same directory as the resolved target, and replace the target with an atomic rename, rather than truncating and writing the target in place.
- [x] **AUTH-023**: If creating the settings file's directory, staging the temporary file or renaming it over the target fails while an API key is being persisted, then `ensure_api_key` or `regenerate_api_key` shall return an error naming the target path and stating that it is unchanged by the attempt, and shall remove any temporary file; if that removal itself fails for a reason other than the file already being gone, the error shall also name the temporary file's path.
- [x] **AUTH-024**: If reading the settings file fails for a reason other than the file not existing when `ensure_api_key` or `regenerate_api_key` is called, then the system shall return an error that names the file and the problem, and shall leave the file unchanged, rather than treating the unreadable content as empty and discarding whatever settings it held.
- [x] **AUTH-025**: If the settings file is not valid TOML, or holds a value of the wrong type for a key in the settings schema (CFG-005), when `ensure_api_key` or `regenerate_api_key` is called, then the system shall return an error that names the file and the problem, and shall leave the file unchanged.
- [x] **AUTH-026**: If `ensure_api_key` returns an error while the daemon starts or while a client subcommand resolves its API key, or `regenerate_api_key` returns one during `botsignal keygen`, then the system shall print that error to stderr with an `Error: ` prefix and exit with status 1, without serving, sending a request or printing a key.

## Daemon startup

- [x] **AUTH-008**: When the daemon starts and the settings file contains no `api_key`, the daemon shall generate a key, persist it, and print it to stderr.
- [x] **AUTH-009**: When the daemon starts and the settings file already contains an `api_key`, the daemon shall use that key and shall not overwrite or reprint it.
- [x] **AUTH-010**: On Unix, when the daemon starts and the settings file's mode grants any read, write, or execute permission to group or others, the daemon shall print an error naming the file, its mode, and the required `chmod 600` command, and shall exit with status 1 without serving.
- [x] **AUTH-011**: On non-Unix platforms, the settings-file permission check shall always succeed and shall not block daemon startup.

## Bearer-token middleware on REST endpoints

- [x] **AUTH-012**: The system shall require an `Authorization: Bearer <api_key>` header on every HTTP request to `/session-add`, `/session-remove`, `/notify`, `/state-update`, `/navigate`, `/pin`, `/status`, `/events`, and `/sessions/{session_id}/messages-since-state-change`.
- [x] **AUTH-013**: When a request to an authenticated HTTP endpoint carries an `Authorization: Bearer` header whose token equals the daemon's API key, the system shall pass the request to the route handler.
- [x] **AUTH-014**: If a request to an authenticated HTTP endpoint carries no `Authorization` header, then the system shall respond `401` with the JSON body `{"error": "missing authorization header"}`.
- [x] **AUTH-015**: If a request to an authenticated HTTP endpoint carries an `Authorization` header that does not begin with `Bearer ` or is not valid UTF-8, then the system shall respond `401` with the JSON body `{"error": "invalid authorization format"}`.
- [x] **AUTH-016**: If a request to an authenticated HTTP endpoint carries an `Authorization: Bearer` header whose token does not equal the daemon's API key, then the system shall respond `401` with the JSON body `{"error": "invalid api key"}`.
- [x] **AUTH-017**: When the Bearer middleware rejects a request, the system shall log a warning naming the request method, path, and rejection reason, and never the query string.
- [x] **AUTH-018**: When the Bearer middleware compares a presented token against the daemon's API key, it shall use a constant-time comparison.

## Client key resolution

- [x] **AUTH-019**: When a `botsignal` client subcommand resolves the API key, it shall use `BOTSIGNAL_API_KEY` when that variable is set and non-empty, and otherwise fall back to the key in the settings file, generating and persisting one when absent.
- [x] **AUTH-020**: When a `botsignal` client subcommand sends a request to the daemon, it shall include the resolved key as an `Authorization: Bearer <api_key>` header.
