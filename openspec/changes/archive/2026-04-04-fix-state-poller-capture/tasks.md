## 1. Fix State Inference

- [x] 1.1 In `process_discovery.rs` `infer_session_state`, add array-format content extraction in the user-message branch (after the existing command-skip check, before `return "active"`) to extract text from `content: [{"type": "text", "text": "..."}]` entries
- [x] 1.2 Add an exact-match check: if extracted text equals `[Request interrupted by user]`, return `"idle"`

## 2. Tests

- [x] 2.1 Add test in `infer_session_state_tests.rs`: transcript ending with array-format `[Request interrupted by user]` user entry infers as `idle`
- [x] 2.2 Add test: transcript ending with string-format `[Request interrupted by user]` user entry infers as `idle`
- [x] 2.3 Add test: transcript with interrupt entry followed by non-meaningful entries (e.g., `file-history-snapshot`) still infers as `idle`
