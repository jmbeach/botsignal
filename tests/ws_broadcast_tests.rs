use botsignal::models::{State, StateEvent};

// ---------------------------------------------------------------------------
// Test: StateEvent enum exists with the expected variants
// ---------------------------------------------------------------------------

/// Verify that StateEvent::SessionAdded variant exists and holds a Session.
// @spec WS-002
#[tokio::test]
async fn state_event_session_added_variant_exists() {
    let session = botsignal::models::Session {
        session_id: "test-1".into(),
        transcript_path: None,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("active".into()),
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
    };

    // This will fail to compile until StateEvent is defined with a SessionAdded variant
    let event = StateEvent::SessionAdded {
        session: session.clone(),
    };

    // Verify the variant can be matched
    match event {
        StateEvent::SessionAdded { session: s } => {
            assert_eq!(s.session_id, "test-1");
        }
        _ => panic!("Expected SessionAdded variant"),
    }
}

/// Verify that StateEvent::SessionRemoved variant exists and holds a session_id.
// @spec WS-002
#[tokio::test]
async fn state_event_session_removed_variant_exists() {
    // This will fail to compile until StateEvent is defined with a SessionRemoved variant
    let event = StateEvent::SessionRemoved {
        session_id: "test-2".into(),
    };

    match event {
        StateEvent::SessionRemoved { session_id } => {
            assert_eq!(session_id, "test-2");
        }
        _ => panic!("Expected SessionRemoved variant"),
    }
}

/// Verify that StateEvent::StateChanged variant exists and holds session_id + state.
// @spec WS-002
#[tokio::test]
async fn state_event_state_changed_variant_exists() {
    // This will fail to compile until StateEvent is defined with a StateChanged variant
    let event = StateEvent::StateChanged {
        session_id: "test-3".into(),
        state: "idle".into(),
    };

    match event {
        StateEvent::StateChanged { session_id, state } => {
            assert_eq!(session_id, "test-3");
            assert_eq!(state, "idle");
        }
        _ => panic!("Expected StateChanged variant"),
    }
}

// ---------------------------------------------------------------------------
// Test: State has a broadcast sender and we can subscribe/receive events
// ---------------------------------------------------------------------------

/// Verify that State has a broadcast channel and we can subscribe to it.
// @spec WS-001
#[tokio::test]
async fn state_has_broadcast_channel() {
    let state_inner = State::with_platform(botsignal::platform::NoopPlatform);

    // This will fail to compile until State has a broadcast_tx field
    // of type tokio::sync::broadcast::Sender<StateEvent>
    let mut rx = state_inner.broadcast_tx.subscribe();

    // Send an event through the broadcast channel
    let event = StateEvent::StateChanged {
        session_id: "broadcast-test".into(),
        state: "active".into(),
    };
    state_inner
        .broadcast_tx
        .send(event)
        .expect("broadcast send should succeed");

    // Receive the event from the subscriber
    let received = rx.recv().await.expect("should receive broadcast event");
    match received {
        StateEvent::StateChanged { session_id, state } => {
            assert_eq!(session_id, "broadcast-test");
            assert_eq!(state, "active");
        }
        _ => panic!("Expected StateChanged event"),
    }
}

/// Verify that multiple subscribers receive the same event.
// @spec WS-001
#[tokio::test]
async fn broadcast_delivers_to_multiple_subscribers() {
    let state_inner = State::with_platform(botsignal::platform::NoopPlatform);

    let mut rx1 = state_inner.broadcast_tx.subscribe();
    let mut rx2 = state_inner.broadcast_tx.subscribe();

    let event = StateEvent::SessionAdded {
        session: botsignal::models::Session {
            session_id: "multi-sub-test".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("active".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    };

    state_inner
        .broadcast_tx
        .send(event)
        .expect("broadcast send should succeed");

    // Both subscribers should receive the event
    let recv1 = rx1.recv().await.expect("subscriber 1 should receive event");
    let recv2 = rx2.recv().await.expect("subscriber 2 should receive event");

    match recv1 {
        StateEvent::SessionAdded { session } => {
            assert_eq!(session.session_id, "multi-sub-test");
        }
        _ => panic!("Subscriber 1: expected SessionAdded"),
    }

    match recv2 {
        StateEvent::SessionAdded { session } => {
            assert_eq!(session.session_id, "multi-sub-test");
        }
        _ => panic!("Subscriber 2: expected SessionAdded"),
    }
}
