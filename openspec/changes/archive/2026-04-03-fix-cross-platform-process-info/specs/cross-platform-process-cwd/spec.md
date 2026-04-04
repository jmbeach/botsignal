## ADDED Requirements

### Requirement: Platform trait provides CWD resolution method
The `Platform` trait SHALL include a `resolve_process_cwd(&self, pid: u32) -> Option<String>` method as the sole mechanism for resolving process CWDs. Process enumeration SHALL NOT use `sysinfo` for CWD resolution.

#### Scenario: Linux platform resolves CWD via /proc
- **WHEN** `resolve_process_cwd` is called on `LinuxPlatform` with a valid PID
- **THEN** the system SHALL attempt `readlink /proc/<pid>/cwd`
- **AND** return `Some(<path>)` on success or `None` on failure

#### Scenario: macOS platform resolves CWD via sysinfo
- **WHEN** `resolve_process_cwd` is called on `MacPlatform` with a valid PID
- **THEN** it SHALL use `sysinfo` internally to query the process CWD (the same mechanism previously used in `enumerate_claude_processes`)
- **AND** return `Some(<path>)` on success or `None` on failure

#### Scenario: Noop platform returns None
- **WHEN** `resolve_process_cwd` is called on `NoopPlatform`
- **THEN** it SHALL return `None`

### Requirement: Process enumeration preserves processes with unknown CWD
The system SHALL include claude processes in the enumerated process list even when their CWD cannot be determined. The `ProcessInfo.cwd` field SHALL be `Option<String>`, with `None` indicating the CWD could not be read.

#### Scenario: Platform resolves CWD successfully
- **WHEN** `platform.resolve_process_cwd(pid)` returns `Some(<path>)` for a claude process
- **THEN** the process SHALL be included in the result with `cwd` set to `Some(<path>)`

#### Scenario: Platform cannot resolve CWD
- **WHEN** `platform.resolve_process_cwd(pid)` returns `None` for a claude process
- **THEN** the process SHALL be included in the result with `cwd` set to `None`

### Requirement: CWD resolution failure logging
The system SHALL log a warning when a claude process's CWD cannot be resolved.

#### Scenario: CWD resolution fails
- **WHEN** a claude process is enumerated and `platform.resolve_process_cwd()` returns `None`
- **THEN** a warning-level log SHALL be emitted containing the process PID and indicating CWD resolution failed
