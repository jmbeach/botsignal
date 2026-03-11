## 1. Tests

- [x] 1.1 Add test for `state-active` CLI subcommand: reads hook JSON from stdin, POSTs to `/state-update` with `{ session_id, state: "active" }`
- [x] 1.2 Add test that `state-active` is idempotent (setting active on already-active session returns 200)

## 2. Implementation

- [x] 2.1 Add `StateActive` variant to the CLI subcommand enum in `main.rs`
- [x] 2.2 Implement the `state-active` handler: read `HookPayload` from stdin, extract `session_id`, POST `StateUpdateRequest { session_id, state: "active" }` to `/state-update`
- [x] 2.3 Update hook setup documentation to include `UserPromptSubmit` hook configuration

## 3. Verification

- [x] 3.1 Run all tests and confirm they pass
- [x] 3.2 Manually verify the hook flow: `echo '{"session_id":"test"}' | claudewatch state-active`
