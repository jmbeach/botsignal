## MODIFIED Requirements

### Requirement: Event emission on state mutation
The system SHALL emit a `StateEvent` on the broadcast channel after every state mutation, including mutations caused by reconciliation correcting stale cached values.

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

#### Scenario: Reconciliation correction emits event
- **WHEN** the polling loop detects and corrects a discrepancy between cached and actual session state
- **THEN** a `SessionUpdated` event SHALL be sent on the broadcast channel containing the full corrected session snapshot
