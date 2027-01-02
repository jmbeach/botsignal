use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, watch};

use crate::platform::Platform;

/// A change to the registered sessions, announced to every event stream.
// @spec STREAM-002
#[derive(Clone, Debug)]
pub enum StateEvent {
    SessionAdded {
        session: Session,
    },
    /// A registered session changed: its state, permission mode or pin.
    SessionUpdated {
        session: Session,
    },
    SessionRemoved {
        session_id: String,
    },
}

/// Function type for resolving tmux context from a pane ID.
/// Abstracted so tests can inject a fake instead of calling real tmux commands.
pub type TmuxResolver = Arc<dyn Fn(&str) -> Option<crate::tmux::TmuxContext> + Send + Sync>;

/// Function type for taking a pane reading from a pane ID.
/// Abstracted so tests can hand out readings instead of running tmux.
pub type PaneReader = Arc<dyn Fn(&str) -> crate::pane::PaneReading + Send + Sync>;

/// Whether a process id names a running process: the seam session-state uses
/// to keep a live owner's pane (SESS-028).
pub type ProcessAlive = Arc<dyn Fn(u32) -> bool + Send + Sync>;

/// Signal 0 checks that a process exists without touching it; `EPERM` means
/// it exists but belongs to someone else.
pub fn process_is_running(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: kill with signal 0 sends nothing; it only reports whether the
    // process exists.
    let sent = unsafe { libc::kill(pid, 0) };
    sent == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Which source decided a session's state on its latest poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSource {
    Pane,
    Transcript,
}

impl StateSource {
    pub fn as_str(self) -> &'static str {
        match self {
            StateSource::Pane => "pane",
            StateSource::Transcript => "transcript",
        }
    }
}

/// Session-state's own bookkeeping. Lives on `State`, never on `Session`, so
/// none of it reaches `/status` or an event stream.
// @spec SESS-032
#[derive(Debug, Default)]
pub struct SessionTracking {
    /// Pane ID → the session that owns it (SESS-028).
    pub pane_owners: HashMap<String, String>,
    /// Session ID → when a `/notify` or `/state-update` for it was last
    /// handled successfully (SESS-025, SESS-049).
    pub last_hook_at: HashMap<String, std::time::Instant>,
    /// Session ID → the source its latest poll used (SESS-026).
    pub last_source: HashMap<String, StateSource>,
    /// Sessions already logged as having no tmux pane (SESS-027).
    pub logged_no_pane: HashSet<String>,
    /// (session, owner) pairs already logged as a pane conflict (SESS-029).
    pub logged_conflicts: HashSet<(String, String)>,
    /// Session ID → consecutive unreadable pane readings (SESS-024, SESS-036).
    pub unreadable_streak: HashMap<String, u32>,
    /// Sessions logged as showing an unrecognised screen since a reading last
    /// reported a state or the session last changed panes (SESS-037).
    pub logged_unrecognised: HashSet<String>,
    /// Sessions logged as showing no whole branch name since they last changed
    /// panes (SESS-054).
    pub logged_no_branch: HashSet<String>,
    /// Session ID → when a `/session-add`, `/notify` or `/state-update` for it
    /// was last accepted (SESS-038).
    pub last_write: HashMap<String, std::time::Instant>,
    /// (session, pane) pairs already logged as naming a pane no one owns
    /// (SESS-039).
    pub logged_unowned: HashSet<(String, String)>,
}

impl SessionTracking {
    /// Make `session_id` the owner of `pane`, replacing any earlier owner.
    pub fn claim_pane(&mut self, pane: &str, session_id: &str) {
        self.pane_owners
            .insert(pane.to_string(), session_id.to_string());
    }

    pub fn owner_of(&self, pane: &str) -> Option<&str> {
        self.pane_owners.get(pane).map(String::as_str)
    }

    /// Record a successfully handled hook-driven request for a session.
    pub fn record_hook(&mut self, session_id: &str) {
        self.last_hook_at
            .insert(session_id.to_string(), std::time::Instant::now());
        self.record_write(session_id);
    }

    /// Whether a hook-driven request has written the session's state since
    /// `at`.
    pub fn hook_handled_since(&self, session_id: &str, at: std::time::Instant) -> bool {
        self.last_hook_at
            .get(session_id)
            .is_some_and(|handled| *handled > at)
    }

    /// Record that a request wrote a session's record, so a poller update
    /// decided from an earlier snapshot is dropped (SESS-038).
    pub fn record_write(&mut self, session_id: &str) {
        self.last_write
            .insert(session_id.to_string(), std::time::Instant::now());
    }

    /// Give up every pane the session owns other than `pane`, the one its
    /// record now names. A pane given up has no owner until a session is
    /// registered with it.
    pub fn release_other_panes(&mut self, session_id: &str, pane: Option<&str>) {
        self.pane_owners
            .retain(|owned, owner| owner != session_id || Some(owned.as_str()) == pane);
    }

    /// Forget what the poller remembers of the pane a session has left: its
    /// run of unreadable readings, and that its unrecognised screen or missing
    /// branch was logged.
    pub fn forget_pane_readings(&mut self, session_id: &str) {
        self.unreadable_streak.remove(session_id);
        self.logged_unrecognised.remove(session_id);
        self.logged_no_branch.remove(session_id);
    }

    /// Drop everything kept for a removed session, including the panes it
    /// owned, which are left without an owner (SESS-030).
    pub fn forget_session(&mut self, session_id: &str) {
        self.pane_owners.retain(|_, owner| owner != session_id);
        self.last_hook_at.remove(session_id);
        self.last_source.remove(session_id);
        self.logged_no_pane.remove(session_id);
        self.logged_conflicts.retain(|(s, _)| s != session_id);
        self.forget_pane_readings(session_id);
        self.last_write.remove(session_id);
        self.logged_unowned.retain(|(s, _)| s != session_id);
    }
}

/// Which `/session-add` request registered a session.
#[derive(Debug, Clone, Copy)]
pub struct Arrival {
    /// The request's position among all registrations.
    pub number: u64,
    /// When the request arrived.
    pub at: std::time::Instant,
    /// Whether its `source` says that the session continues in the process of
    /// an earlier one, as after `/resume` or `/clear`.
    pub continues_session: bool,
}

/// Shared application state
pub type AppState = Arc<Mutex<State>>;

// @spec PLAT-004, STREAM-001
pub struct State {
    pub sessions: HashMap<String, Session>,
    pub stale_candidates: HashSet<String>,
    /// (pane, pid) of pinned sessions deleted by `/session-remove`, whose pin
    /// passes to the next session registered with both (REG-045). Never sent to
    /// clients.
    // @spec REG-047
    pub held_pins: HashSet<(String, u32)>,
    /// How many `/session-add` requests have arrived.
    pub registrations: u64,
    /// Session ID → which arrival registered it, so that a slow registration
    /// can tell a newer session from an older one (REG-042).
    pub arrivals: HashMap<String, Arrival>,
    pub terminal_app: String,
    pub platform: Arc<dyn Platform>,
    pub tmux_resolver: TmuxResolver,
    pub pane_reader: PaneReader,
    pub process_alive: ProcessAlive,
    pub tracking: SessionTracking,
    pub broadcast_tx: broadcast::Sender<StateEvent>,
    /// Whether event streams are to end. Set once, when the daemon stops.
    pub streams_ending: watch::Sender<bool>,
}

// @spec PLAT-006
impl Default for State {
    fn default() -> Self {
        let config_path = crate::settings::config_path();
        let terminal_app = crate::settings::get_terminal_app(&config_path, None);
        eprintln!(
            "[botsignal] Config: terminal_app={:?}, config_path={:?}",
            terminal_app,
            config_path.display()
        );

        let branch_pattern = crate::pane::BranchPattern::load(&config_path);

        let platform = crate::platform::DefaultPlatform::new(crate::tmux::RealCommandRunner);
        let platform = Arc::new(platform);

        // Spawn the poll loop thread
        let poll_platform = platform.clone();
        std::thread::spawn(move || {
            poll_platform.run_poll_loop();
        });

        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            held_pins: HashSet::new(),
            registrations: 0,
            arrivals: HashMap::new(),
            terminal_app,
            platform,
            tmux_resolver: Arc::new(crate::tmux::resolve_tmux_context),
            pane_reader: Arc::new(move |pane| {
                crate::pane::read_pane(pane, &crate::tmux::RealCommandRunner, &branch_pattern)
            }),
            process_alive: Arc::new(process_is_running),
            tracking: SessionTracking::default(),
            broadcast_tx,
            streams_ending: watch::Sender::new(false),
        }
    }
}

impl State {
    pub fn with_platform(platform: impl Platform + 'static) -> Self {
        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            held_pins: HashSet::new(),
            registrations: 0,
            arrivals: HashMap::new(),
            terminal_app: "Terminal".to_string(),
            platform: Arc::new(platform),
            tmux_resolver: Arc::new(|_| None),
            pane_reader: Arc::new(|_| {
                crate::pane::PaneReading::Unreadable(crate::pane::UnreadableReason::CaptureFailed)
            }),
            process_alive: Arc::new(|_| false),
            tracking: SessionTracking::default(),
            broadcast_tx,
            streams_ending: watch::Sender::new(false),
        }
    }

    /// Delete a session with everything held for it, announcing the removal
    /// and reporting it to notifications only when it was registered. Returns
    /// the deleted record. Every path that removes a session goes through here.
    // @spec REG-049
    pub fn remove_session(&mut self, session_id: &str) -> Option<Session> {
        self.stale_candidates.remove(session_id);
        self.tracking.forget_session(session_id);
        self.arrivals.remove(session_id);
        let removed = self.sessions.remove(session_id)?;
        let removed_at = std::time::Instant::now();
        self.broadcast(StateEvent::SessionRemoved {
            session_id: session_id.to_string(),
        });
        crate::notify::session_removed(&self.platform, session_id, removed_at);
        Some(removed)
    }

    /// Announce a change. Call it under the lock that made the change, so that
    /// clients hear of changes in order. Does nothing when no client is connected.
    // @spec STREAM-031
    pub fn broadcast(&self, event: StateEvent) {
        let _ = self.broadcast_tx.send(event);
    }
}

/// A tracked Claude session
// @spec REG-001, REG-002, REG-003, REG-004, SESS-002
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    /// The Claude process this session runs in, when known.
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
    #[serde(default)]
    pub terminal_app: Option<String>,
    #[serde(default)]
    pub current_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_lines: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub last_updated: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_session_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_window_name: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub last_state_change_message_uuid: Option<String>,
    #[serde(default)]
    pub prev_state_change_message_uuid: Option<String>,
}

/// Request body for POST /pin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinRequest {
    pub session_id: String,
    pub pinned: bool,
}

/// Hook payload received from Claude Code via stdin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookPayload {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    /// Why a `SessionStart` hook fired: `startup`, `resume`, `clear` or
    /// `compact`. Other hooks don't send it.
    #[serde(default)]
    pub source: Option<String>,
}

/// Request body for session-add (combines hook payload + tmux_pane)
// @spec REG-032, REG-035, REG-048
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionAddRequest {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
    #[serde(default)]
    pub terminal_app: Option<String>,
    /// The Claude process the session runs in; a non-null value outside `u32`
    /// fails deserialization, which axum answers with 422.
    #[serde(default)]
    pub pid: Option<u32>,
    /// Why the session started, as Claude Code's `SessionStart` hook reports
    /// it. Used only while registering; never stored on the session.
    #[serde(default)]
    pub source: Option<String>,
}

/// Request body for session-remove
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRemoveRequest {
    pub session_id: String,
}

/// Request body for POST /notify
// @spec NOTIF-001
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifyRequest {
    pub session_id: String,
    pub message: String,
    pub title: String,
    #[serde(default)]
    pub notification_type: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
}

/// Request body for POST /state-update
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateUpdateRequest {
    pub session_id: String,
    pub state: String,
}

/// Response body for GET /status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub claudes: Vec<Session>,
}
