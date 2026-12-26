//! Delivering desktop notifications: the dispatch routine `POST /notify` and
//! pane-detected state changes share, and the dismissals that keep at most one
//! notification per session, for its current state.

use tracing::info;

use crate::models::{AppState, State, TmuxResolver};
use crate::platform::Platform;

fn lock_state(state: &AppState) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in notify");
        e.into_inner()
    })
}

/// One notification to deliver for a session.
pub struct Outgoing<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub message: &'a str,
    pub session_id: &'a str,
    pub tmux_pane: Option<&'a str>,
    pub terminal_app: &'a str,
    pub sound: Option<&'a str>,
    /// The session state the notification announces.
    pub state: &'a str,
}

/// Whether a notification already showing for the same state stops this one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IfShowing {
    /// Send regardless; the platform replaces what is showing (hooks).
    Replace,
    /// Leave a notification for the same state alone (pane-detected changes).
    Skip,
}

/// Decide suppression, then dismiss (suppressed) or send. With
/// `IfShowing::Skip`, a not-suppressed notification is sent only when none
/// for the same session and state is pending.
pub fn dispatch(platform: &dyn Platform, n: &Outgoing<'_>, if_showing: IfShowing) {
    if platform.should_suppress_notification(n.tmux_pane, n.terminal_app) {
        info!(session_id = %n.session_id, "notification suppressed — pane is focused");
        platform.dismiss_notification(n.session_id);
        return;
    }
    if if_showing == IfShowing::Skip && platform.has_pending_notification(n.session_id, n.state) {
        info!(session_id = %n.session_id, state = %n.state, "notification already showing");
        return;
    }
    platform.send_notification(
        n.title,
        n.subtitle,
        n.message,
        n.session_id,
        n.tmux_pane,
        n.terminal_app,
        n.sound,
        n.state,
    );
}

/// The terminal application a session's notifications activate: its own,
/// unless that is the informational `"tmux"`, else the daemon's default.
pub fn effective_terminal_app(s: &State, session_id: &str) -> String {
    s.sessions
        .get(session_id)
        .and_then(|session| session.terminal_app.as_ref())
        .filter(|app| *app != "tmux")
        .cloned()
        .unwrap_or_else(|| s.terminal_app.clone())
}

/// `"<session> [<window>]"` for a tmux pane, the session name alone for an
/// empty window name, and `None` when there is no pane or it cannot be
/// resolved. May spawn a subprocess: call without the state lock held.
pub fn subtitle_for(resolver: &TmuxResolver, tmux_pane: Option<&str>) -> Option<String> {
    let ctx = resolver(tmux_pane?)?;
    if ctx.window_name.is_empty() {
        Some(ctx.session_name)
    } else {
        Some(format!("{} [{}]", ctx.session_name, ctx.window_name))
    }
}

/// Title, body and the `notification_type` whose sound a pane-detected
/// notification uses, for each notifying state.
fn pane_content(new_state: &str) -> Option<(&'static str, &'static str, Option<&'static str>)> {
    match new_state {
        "idle" => Some((
            "Claude finished",
            "Waiting for your next prompt",
            Some("stop"),
        )),
        "waiting_for_permission" => Some((
            "Claude needs permission",
            "Waiting for you to approve a tool",
            Some("permission_prompt"),
        )),
        "waiting_for_user" => Some(("Claude has a question", "Waiting for your answer", None)),
        _ => None,
    }
}

/// Handle the state poller's report of a pane-detected change (SESS-040).
///
/// Call without the state lock held.
// @spec NOTIF-018, NOTIF-020, NOTIF-025, NOTIF-026, NOTIF-027, NOTIF-028, NOTIF-029, NOTIF-030, NOTIF-031, NOTIF-032, NOTIF-033
pub fn pane_change(
    state: &AppState,
    session_id: &str,
    new_state: &str,
    observed_at: std::time::Instant,
) {
    let (platform, terminal_app, tmux_pane, resolver) = {
        let s = lock_state(state);
        let Some(session) = s.sessions.get(session_id) else {
            return;
        };
        if session.current_state.as_deref() != Some(new_state) {
            return;
        }
        (
            s.platform.clone(),
            effective_terminal_app(&s, session_id),
            session.tmux_pane.clone(),
            s.tmux_resolver.clone(),
        )
    };

    if new_state == "active" {
        platform.dismiss_notification_sent_before(session_id, observed_at);
        return;
    }
    let Some((title, message, sound_type)) = pane_content(new_state) else {
        return;
    };

    let subtitle = subtitle_for(&resolver, tmux_pane.as_deref());
    let sound = crate::settings::get_sound_for_type(&crate::settings::config_path(), sound_type);
    dispatch(
        platform.as_ref(),
        &Outgoing {
            title,
            subtitle: subtitle.as_deref(),
            message,
            session_id,
            tmux_pane: tmux_pane.as_deref(),
            terminal_app: &terminal_app,
            sound: sound.as_deref(),
            state: new_state,
        },
        IfShowing::Skip,
    );
}

/// Handle session-state's report that `POST /state-update` moved a session
/// into `active` (SESS-042). Call without the state lock held.
// @spec NOTIF-034
pub fn became_active(state: &AppState, session_id: &str, written_at: std::time::Instant) {
    let platform = lock_state(state).platform.clone();
    platform.dismiss_notification_sent_before(session_id, written_at);
}

/// Handle the registry's report that it removed a session (REG-049): dismiss
/// the session's notification, sparing any sent since `removed_at`, on a new
/// thread so that the caller, which holds the state lock, does not wait on the
/// platform.
// @spec NOTIF-035, NOTIF-036
pub fn session_removed(
    platform: &std::sync::Arc<dyn Platform>,
    session_id: &str,
    removed_at: std::time::Instant,
) {
    let platform = platform.clone();
    let id = session_id.to_string();
    let spawned = std::thread::Builder::new()
        .name("dismiss-removed".into())
        .spawn(move || platform.dismiss_notification_sent_before(&id, removed_at));
    // stderr rather than `tracing`, so RUST_LOG cannot hide it.
    if let Some(line) = dismissal_spawn_report(session_id, &spawned) {
        eprintln!("{line}");
    }
}

/// The stderr line for a removal's dismissal thread that could not be
/// started, or `None` when it started. The removal goes through regardless and
/// the notification stays.
// @spec NOTIF-037
pub fn dismissal_spawn_report(
    session_id: &str,
    spawned: &std::io::Result<std::thread::JoinHandle<()>>,
) -> Option<String> {
    let e = spawned.as_ref().err()?;
    Some(format!(
        "[botsignal] Could not start a thread to dismiss the notification of removed session {session_id}: {e}"
    ))
}
