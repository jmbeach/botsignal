## ADDED Requirements

### Requirement: Broadcast channel in state
The system SHALL maintain a broadcast channel within the application state for distributing state change events to all subscribers.

#### Scenario: Broadcast sender available in state
- **WHEN** the application state is initialized
- **THEN** a `tokio::sync::broadcast::Sender<StateEvent>` SHALL be present in the `State` struct

### Requirement: Event emission on state mutation
The system SHALL emit a `StateEvent` on the broadcast channel after every state mutation.

#### Scenario: Session add emits event
- **WHEN** `POST /session-add` successfully adds a session
- **THEN** a `SessionAdded` event SHALL be sent on the broadcast channel containing the new session data

#### Scenario: Session remove emits event
- **WHEN** `POST /session-remove` successfully removes a session
- **THEN** a `SessionRemoved` event SHALL be sent on the broadcast channel containing the removed session ID

#### Scenario: State update emits event
- **WHEN** `POST /state-update` successfully updates a session's state
- **THEN** a `StateChanged` event SHALL be sent on the broadcast channel containing the session ID and new state

#### Scenario: Notify emits event
- **WHEN** `POST /notify` updates a session's state as a side effect
- **THEN** a `StateChanged` event SHALL be sent on the broadcast channel containing the session ID and new state

#### Scenario: Reaper removes session emits event
- **WHEN** the stale session reaper removes a session
- **THEN** a `SessionRemoved` event SHALL be sent on the broadcast channel containing the removed session ID

### Requirement: Event types
The broadcast channel SHALL support the following event types as a Rust enum.

#### Scenario: Event enum variants
- **WHEN** a state mutation occurs
- **THEN** the emitted event SHALL be one of: `SessionAdded { session: Session }`, `SessionRemoved { session_id: String }`, or `StateChanged { session_id: String, state: String }`
