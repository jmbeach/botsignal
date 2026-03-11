## MODIFIED Requirements

### Requirement: Daemon starts an HTTP server
The system SHALL start an HTTP server bound to a configurable address (default `127.0.0.1`) and configurable port (default `3456`) when the user runs `claudewatch start`. The server SHALL require bearer token authentication on all endpoints.

#### Scenario: Default startup
- **WHEN** user runs `claudewatch start` without specifying a port or bind address
- **THEN** the daemon starts listening on `127.0.0.1:3456` with authentication enabled

#### Scenario: Custom port via environment variable
- **WHEN** user runs `claudewatch start` with `CLAUDEWATCH_PORT=9999` set
- **THEN** the daemon starts listening on `127.0.0.1:9999`

#### Scenario: Port already in use
- **WHEN** the configured port is already bound by another process
- **THEN** the daemon exits with a non-zero exit code and prints an error message to stderr

#### Scenario: Custom bind address via config
- **WHEN** user sets `bind = "0.0.0.0"` in `settings.toml` and runs `claudewatch start`
- **THEN** the daemon starts listening on `0.0.0.0:3456`

#### Scenario: Custom bind address via environment variable
- **WHEN** user runs `claudewatch start` with `CLAUDEWATCH_BIND=0.0.0.0` set
- **THEN** the daemon starts listening on `0.0.0.0:3456`, overriding the config file value
