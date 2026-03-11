## ADDED Requirements

### Requirement: API key generation
The system SHALL generate a cryptographically secure 256-bit random API key encoded as a 64-character hexadecimal string.

#### Scenario: Key generation produces valid format
- **WHEN** the system generates a new API key
- **THEN** the key is exactly 64 hexadecimal characters (lowercase a-f, 0-9)

#### Scenario: Keys are unique
- **WHEN** the system generates two API keys
- **THEN** the keys are different

### Requirement: API key persistence
The system SHALL store the API key in the `api_key` field of `settings.toml`.

#### Scenario: Key written to config file
- **WHEN** a new API key is generated
- **THEN** the key is written to `~/.config/claudewatch/settings.toml` under the `api_key` field

#### Scenario: Config file does not exist
- **WHEN** a new API key is generated and the config file does not exist
- **THEN** the system creates the config directory and file with the `api_key` field

### Requirement: Bearer token authentication on all endpoints
The system SHALL require a valid `Authorization: Bearer <api_key>` header on every HTTP request.

#### Scenario: Valid bearer token
- **WHEN** a request includes `Authorization: Bearer <valid_key>` header
- **THEN** the request proceeds to the route handler normally

#### Scenario: Missing authorization header
- **WHEN** a request is made without an `Authorization` header
- **THEN** the system responds with HTTP 401 and a JSON body `{"error": "missing authorization header"}`

#### Scenario: Invalid bearer token
- **WHEN** a request includes `Authorization: Bearer <wrong_key>` header
- **THEN** the system responds with HTTP 401 and a JSON body `{"error": "invalid api key"}`

#### Scenario: Malformed authorization header
- **WHEN** a request includes an `Authorization` header that does not start with `Bearer `
- **THEN** the system responds with HTTP 401 and a JSON body `{"error": "invalid authorization format"}`

### Requirement: Auto-generate key on daemon startup
The system SHALL auto-generate an API key on daemon startup if no `api_key` is present in the config.

#### Scenario: First startup without existing key
- **WHEN** the daemon starts and `settings.toml` has no `api_key` field
- **THEN** the daemon generates a new API key, writes it to `settings.toml`, and prints it to stderr

#### Scenario: Startup with existing key
- **WHEN** the daemon starts and `settings.toml` already has an `api_key` field
- **THEN** the daemon uses the existing key and does not overwrite it

### Requirement: keygen subcommand
The system SHALL provide a `claudewatch keygen` subcommand that generates a new API key, writes it to the config file, and prints it to stdout.

#### Scenario: Generate new key
- **WHEN** user runs `claudewatch keygen`
- **THEN** a new API key is generated, written to `settings.toml`, and printed to stdout

#### Scenario: Overwrite existing key
- **WHEN** user runs `claudewatch keygen` and a key already exists in the config
- **THEN** the existing key is replaced with the new key
