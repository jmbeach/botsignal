// Tests that the /notify route resolves sound from settings and passes it
// to platform.send_notification().

mod common;

use botsignal::models::{AppState, State};
use botsignal::platform::Platform;
use std::io::Write;
use std::sync::{Arc, Mutex};

// Serialize all env-var-dependent tests so they don't race when cargo runs
// tests in parallel within this integration-test binary. An async mutex because
// the guard is held across awaits.
static ENV_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// ---------------------------------------------------------------------------
// MockPlatform — records the sound of every send_notification call
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RecordedCall {
    sound: Option<String>,
}

struct MockPlatform {
    calls: Arc<Mutex<Vec<RecordedCall>>>,
}

impl MockPlatform {
    fn new() -> (Self, Arc<Mutex<Vec<RecordedCall>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            MockPlatform {
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Platform for MockPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        sound: Option<&str>,
        _state: &str,
    ) {
        let mut calls = self.calls.lock().unwrap();
        calls.push(RecordedCall {
            sound: sound.map(|s| s.to_string()),
        });
    }

    fn run_poll_loop(&self) {}

    fn dismiss_notification(&self, _session_id: &str) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Server helpers
// ---------------------------------------------------------------------------

async fn start_server(platform: MockPlatform) -> (String, Arc<Mutex<Vec<RecordedCall>>>) {
    let calls = platform.calls.clone();
    let mut state_inner = State::with_platform(platform);
    state_inner
        .sessions
        .insert("sess-sound-test".into(), common::session("sess-sound-test"));
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), calls)
}

// ---------------------------------------------------------------------------
// Test 1: When settings.toml has sound = "TestSound", /notify passes
//         sound = Some("TestSound") to platform.send_notification()
// ---------------------------------------------------------------------------

// @spec NOTIF-010, CFG-019
#[tokio::test]
async fn notify_route_passes_configured_sound_to_platform() {
    let _lock = ENV_MUTEX.lock().await;
    // Write a temp config file with sound = "TestSound"
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("settings.toml");
    {
        let mut file =
            std::fs::File::create(&config_path).expect("failed to create temp config file");
        file.write_all(b"sound = \"TestSound\"\n")
            .expect("failed to write config");
    }

    // Point the route at our temp config via environment variable
    // (The implementation must read BOTSIGNAL_CONFIG or the settings path)
    unsafe {
        std::env::set_var("BOTSIGNAL_CONFIG", config_path.to_str().unwrap());
    }

    let (platform, calls) = MockPlatform::new();
    let (base, _calls) = start_server(platform).await;
    let calls_clone = calls.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "sess-sound-test",
            "message": "Claude needs permission",
            "title": "Permission needed",
            "notification_type": "permission_prompt"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls_clone.lock().unwrap();
    assert_eq!(
        recorded.len(),
        1,
        "platform.send_notification() should have been called once"
    );

    let call = &recorded[0];
    assert_eq!(
        call.sound.as_deref(),
        Some("TestSound"),
        "/notify should resolve sound from settings and pass it to platform.send_notification()"
    );

    // Cleanup
    unsafe {
        std::env::remove_var("BOTSIGNAL_CONFIG");
    }
}

// ---------------------------------------------------------------------------
// Test 2: When settings.toml has no sound key, /notify passes sound = None
//         to platform.send_notification()
// ---------------------------------------------------------------------------

// @spec NOTIF-011, CFG-020
#[tokio::test]
async fn notify_route_passes_none_sound_when_not_configured() {
    let _lock = ENV_MUTEX.lock().await;
    // Write a temp config file with no sound key
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("settings.toml");
    {
        let mut file =
            std::fs::File::create(&config_path).expect("failed to create temp config file");
        file.write_all(b"terminal = \"Terminal\"\n")
            .expect("failed to write config");
    }

    unsafe {
        std::env::set_var("BOTSIGNAL_CONFIG", config_path.to_str().unwrap());
    }

    let (platform, calls) = MockPlatform::new();
    let (base, _calls) = start_server(platform).await;
    let calls_clone = calls.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "sess-sound-test",
            "message": "Task done",
            "title": "Done",
            "notification_type": "stop"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls_clone.lock().unwrap();
    assert_eq!(
        recorded.len(),
        1,
        "platform.send_notification() should have been called once"
    );

    let call = &recorded[0];
    assert_eq!(
        call.sound, None,
        "/notify should pass sound = None when no sound is configured in settings"
    );

    // Cleanup
    unsafe {
        std::env::remove_var("BOTSIGNAL_CONFIG");
    }
}

// ---------------------------------------------------------------------------
// Test 3: BOTSIGNAL_SOUND env var is used when no per-type override exists
// ---------------------------------------------------------------------------

// @spec NOTIF-010, CFG-018
#[tokio::test]
async fn notify_route_uses_botsignal_sound_env_var() {
    let _lock = ENV_MUTEX.lock().await;
    // Write a temp config file with no sound key
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("settings.toml");
    {
        let mut file =
            std::fs::File::create(&config_path).expect("failed to create temp config file");
        file.write_all(b"terminal = \"Terminal\"\n")
            .expect("failed to write config");
    }

    unsafe {
        std::env::set_var("BOTSIGNAL_CONFIG", config_path.to_str().unwrap());
    }
    unsafe {
        std::env::set_var("BOTSIGNAL_SOUND", "Glass");
    }

    let (platform, calls) = MockPlatform::new();
    let (base, _calls) = start_server(platform).await;
    let calls_clone = calls.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "sess-sound-test",
            "message": "Task done",
            "title": "Done",
            "notification_type": "stop"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls_clone.lock().unwrap();
    assert_eq!(
        recorded.len(),
        1,
        "platform.send_notification() should have been called once"
    );

    let call = &recorded[0];
    assert_eq!(
        call.sound.as_deref(),
        Some("Glass"),
        "/notify should use BOTSIGNAL_SOUND env var when no per-type override exists"
    );

    // Cleanup
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }
    unsafe {
        std::env::remove_var("BOTSIGNAL_CONFIG");
    }
}

// ---------------------------------------------------------------------------
// Test 4: sound_overrides per-type takes precedence over default sound
// ---------------------------------------------------------------------------

// @spec NOTIF-010, CFG-017
#[tokio::test]
async fn notify_route_uses_sound_override_for_notification_type() {
    let _lock = ENV_MUTEX.lock().await;
    // Write a temp config file with a default sound and a per-type override
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("settings.toml");
    {
        let mut file =
            std::fs::File::create(&config_path).expect("failed to create temp config file");
        file.write_all(
            b"sound = \"Ping\"\n\
              [sound_overrides]\n\
              stop = \"Hero\"\n",
        )
        .expect("failed to write config");
    }

    unsafe {
        std::env::set_var("BOTSIGNAL_CONFIG", config_path.to_str().unwrap());
    }

    let (platform, calls) = MockPlatform::new();
    let (base, _calls) = start_server(platform).await;
    let calls_clone = calls.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "sess-sound-test",
            "message": "Task done",
            "title": "Done",
            "notification_type": "stop"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls_clone.lock().unwrap();
    assert_eq!(
        recorded.len(),
        1,
        "platform.send_notification() should have been called once"
    );

    let call = &recorded[0];
    assert_eq!(
        call.sound.as_deref(),
        Some("Hero"),
        "sound_overrides[stop] = 'Hero' should take precedence over default sound 'Ping'"
    );

    // Cleanup
    unsafe {
        std::env::remove_var("BOTSIGNAL_CONFIG");
    }
}
