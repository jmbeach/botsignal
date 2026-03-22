## 1. Model Changes

- [ ] 1.1 Add `pinned: bool` field with `#[serde(default)]` to `Session` struct in `src/models.rs`
- [ ] 1.2 Add `PinRequest` struct with `session_id: String` and `pinned: bool` fields to `src/models.rs`

## 2. Route Implementation

- [ ] 2.1 Add `pin` handler in `src/routes.rs` that sets `pinned` on the session and broadcasts a `StateChanged` event (returns 404 if session not found)
- [ ] 2.2 Register `POST /pin` route in `src/lib.rs`

## 3. Tests

- [ ] 3.1 Add test: new session defaults to `pinned: false`
- [ ] 3.2 Add test: `POST /pin` with `pinned: true` sets session as pinned and returns 200
- [ ] 3.3 Add test: `POST /pin` with `pinned: false` unpins session and returns 200
- [ ] 3.4 Add test: `POST /pin` for unknown session returns 404
- [ ] 3.5 Add test: pinned field is included in `GET /status` response
