use botsignal::settings::generate_api_key;

// ---------------------------------------------------------------------------
// Test that generate_api_key() returns exactly 64 lowercase hex chars
// ---------------------------------------------------------------------------

// @spec AUTH-001
#[test]
fn generate_api_key_returns_64_hex_chars() {
    let key = generate_api_key();
    assert_eq!(
        key.len(),
        64,
        "API key should be exactly 64 characters long"
    );
    assert!(
        key.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "API key should contain only lowercase hex characters (0-9, a-f), got: {key}"
    );
}

// ---------------------------------------------------------------------------
// Test that two calls to generate_api_key() return different values
// ---------------------------------------------------------------------------

// @spec AUTH-002
#[test]
fn generate_api_key_returns_unique_values() {
    let key1 = generate_api_key();
    let key2 = generate_api_key();
    assert_ne!(
        key1, key2,
        "Two calls to generate_api_key() should return different values"
    );
}
