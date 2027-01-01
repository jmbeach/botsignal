use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use alerter_rs::{AlerterError, AlerterResponse, NotificationHandle};

use crate::platform::Platform;
use crate::tmux::{
    CommandRunner, RealCommandRunner, focus_tmux_pane, is_pane_focused, validate_app_name,
};

/// A pending notification awaiting user interaction (click or dismiss).
struct InternalPendingNotification {
    session_id: String,
    pane_id: Option<String>,
    terminal_app: String,
    /// The session state this notification announces.
    state: String,
    handle: Option<NotificationHandle>,
    /// `try_wait()` errors in a row; reset by any successful poll.
    consecutive_errors: u32,
}

/// Maximum number of pending notifications. Oldest entries are dropped when exceeded.
const MAX_PENDING: usize = 100;

/// How long a notification nobody answers stays up: alerter then takes it
/// down, reports `@TIMEOUT` and exits, which bounds how long each waiting
/// `alerter` process lives and leaks.
const NOTIFICATION_TIMEOUT_SECS: u32 = 4 * 60 * 60;

/// How long one `alerter --remove` run may take before it is ended.
const REMOVE_LIMIT: Duration = Duration::from_secs(2);

/// How long all of `end_notifications` may take: waiting for the pending
/// queue, the removals and waiting for sends under way share this one bound.
const EXIT_DEADLINE: Duration = Duration::from_secs(2);

/// Run `alerter --remove <session_id>` to take a session's notification out
/// of Notification Center, ending the run if it is still going after `limit`.
/// alerter_rs's own `Alerter::remove` waits for the run however long it takes.
// @spec PLAT-MAC-041
fn remove_group(binary: &std::path::Path, session_id: &str, limit: Duration) -> Result<(), String> {
    let program = binary
        .to_str()
        .ok_or_else(|| format!("alerter path {} is not UTF-8", binary.display()))?;
    let output = RealCommandRunner
        .run_with_output_timeout(program, &["--remove", session_id], limit)
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "alerter --remove exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

/// Enforce the maximum pending notification limit, dropping the oldest entry if exceeded.
fn enforce_pending_limit(list: &mut VecDeque<InternalPendingNotification>, max: usize) {
    if list.len() >= max {
        eprintln!(
            "[botsignal] Pending notification limit ({}) reached, dropping oldest",
            max
        );
        list.pop_front();
    }
}

/// Remove all pending notifications for a given session_id from the list.
fn remove_pending_for_session(list: &mut VecDeque<InternalPendingNotification>, session_id: &str) {
    list.retain(|n| n.session_id != session_id);
}

/// Queue a sent notification, dropping the oldest entry when the queue is full.
fn record_sent(
    list: &mut VecDeque<InternalPendingNotification>,
    entry: InternalPendingNotification,
) {
    // A concurrent send for the same session may have dismissed and queued
    // since this send's own dismissal: keep one entry per session.
    remove_pending_for_session(list, &entry.session_id);
    enforce_pending_limit(list, MAX_PENDING);
    list.push_back(entry);
}

/// Dismiss a session's notification: drop its queue entries, which kills
/// their `alerter` children so none can post afterwards, then ask
/// Notification Center to remove its group (whether or not the queue knew of
/// one), taking down whatever had already posted. `remove` is handed the queue
/// as it stands when it runs.
fn dismiss_in(
    list: &mut VecDeque<InternalPendingNotification>,
    session_id: &str,
    remove: impl FnOnce(&str, &VecDeque<InternalPendingNotification>),
) {
    remove_pending_for_session(list, session_id);
    remove(session_id, list);
}

/// Close the queue at exit: mark it closed, take every entry out, which kills
/// their `alerter` children, then remove each of those sessions' notifications.
/// Returns a report line for each removal that failed.
// @spec PLAT-MAC-037
fn end_in(
    list: &mut VecDeque<InternalPendingNotification>,
    closed: &AtomicBool,
    mut remove: impl FnMut(&str, &VecDeque<InternalPendingNotification>) -> Result<(), String>,
) -> Vec<String> {
    closed.store(true, Ordering::SeqCst);
    let mut ended: Vec<String> = Vec::new();
    // Each entry, and so its handle, is dropped as it is drained.
    for entry in list.drain(..) {
        if !ended.contains(&entry.session_id) {
            ended.push(entry.session_id.clone());
        }
    }
    ended
        .iter()
        .filter_map(|id| {
            remove(id, list).err().map(|e| {
                format!("[botsignal] Failed to remove notification for session {id} at exit: {e}")
            })
        })
        .collect()
}

/// Queue a sent notification, unless the queue was closed while it was being
/// sent: then end its `alerter` child and remove its notification instead.
/// Returns whether it was queued.
// @spec PLAT-MAC-004, PLAT-MAC-039
fn queue_unless_closed(
    list: &mut VecDeque<InternalPendingNotification>,
    closed: &AtomicBool,
    entry: InternalPendingNotification,
    remove: impl FnOnce(&str),
) -> bool {
    if !closed.load(Ordering::SeqCst) {
        record_sent(list, entry);
        return true;
    }
    let session_id = entry.session_id.clone();
    drop(entry);
    remove(&session_id);
    false
}

/// Counts sends under way, so `end_notifications` can wait for them.
#[derive(Default)]
struct SendsUnderWay {
    count: Mutex<usize>,
    idle: Condvar,
}

/// Held by a send from its first closed check until it returns.
struct SendUnderWay<'a>(&'a SendsUnderWay);

impl SendsUnderWay {
    /// Start a send, unless `closed` is set. The check and the count share a
    /// lock, so a send either sees the mark or is counted before any wait
    /// that follows the marking.
    fn begin<'a>(&'a self, closed: &AtomicBool) -> Option<SendUnderWay<'a>> {
        let mut count = self.count.lock().unwrap_or_else(|e| e.into_inner());
        if closed.load(Ordering::SeqCst) {
            return None;
        }
        *count += 1;
        Some(SendUnderWay(self))
    }

    /// Wait until no send is under way, for at most `limit`. Returns whether
    /// none is.
    // @spec PLAT-MAC-040
    fn wait_idle(&self, limit: Duration) -> bool {
        let count = self.count.lock().unwrap_or_else(|e| e.into_inner());
        let (count, _) = self
            .idle
            .wait_timeout_while(count, limit, |n| *n > 0)
            .unwrap_or_else(|e| e.into_inner());
        *count == 0
    }
}

impl Drop for SendUnderWay<'_> {
    fn drop(&mut self) {
        let mut count = self.0.count.lock().unwrap_or_else(|e| e.into_inner());
        *count -= 1;
        if *count == 0 {
            self.0.idle.notify_all();
        }
    }
}

/// Record a late dismissal's time for the session, keeping the latest.
fn record_late_dismissal(late: &mut HashMap<String, Instant>, session_id: &str, before: Instant) {
    late.entry(session_id.to_string())
        .and_modify(|t| *t = (*t).max(before))
        .or_insert(before);
}

/// Whether a send for the session, now queued, must take the session's
/// notification down: a late dismissal is later than the start of the
/// session's latest send, so it is later than every send's start and covers
/// whichever of them finishes. A send that began after the dismissal makes
/// this false and is spared.
fn should_retract(
    latest_send_began: Option<Instant>,
    latest_late_dismissal: Option<Instant>,
) -> bool {
    matches!(
        (latest_send_began, latest_late_dismissal),
        (Some(began), Some(dismissed)) if dismissed > began
    )
}

/// Whether a late dismissal observed at `before` may remove the session's
/// notification: only when no send for it began at or after that moment.
fn may_dismiss(last_send_began: Option<Instant>, before: Instant) -> bool {
    last_send_began.is_none_or(|began| began < before)
}

/// Whether a notification announcing `state` is still showing for the session:
/// the queue holds an entry for that session and state. Each entry's `alerter`
/// child exits once its notification is gone, and the poll loop then drops it.
fn has_pending_in(
    list: &VecDeque<InternalPendingNotification>,
    session_id: &str,
    state: &str,
) -> bool {
    list.iter()
        .any(|n| n.session_id == session_id && n.state == state)
}

/// Build the alerter invocation for one notification.
// @spec PLAT-MAC-036
fn build_alerter(
    title: &str,
    subtitle: Option<&str>,
    message: &str,
    session_id: &str,
    sound: Option<&str>,
) -> alerter_rs::Alerter {
    let mut alerter = alerter_rs::Alerter::new(message);
    alerter.title(title);
    alerter.group(session_id);
    alerter.timeout(NOTIFICATION_TIMEOUT_SECS);
    if let Some(sub) = subtitle {
        alerter.subtitle(sub);
    }
    if let Some(icon_path) = crate::icon::ensure_icon_on_disk() {
        alerter.app_icon(icon_path.to_str().unwrap_or_default());
    }
    if let Some(s) = sound
        && s != "none"
    {
        alerter.sound(s);
    }
    alerter
}

/// Consecutive `try_wait()` errors on one entry at which the error counts as terminal.
const MAX_POLL_ERRORS: u32 = 10;

/// What the poll loop does with a pending entry after one `try_wait()`.
#[derive(Debug, PartialEq)]
enum PollOutcome {
    /// No response yet; keep the entry.
    Pending,
    /// The notification finished; remove the entry, focusing only on a body click.
    Completed { should_focus: bool },
    /// Transient error; keep the entry. `report` is the line to log, if any.
    Retry { report: Option<String> },
    /// Terminal error; remove the entry without focusing.
    Discard { report: String },
}

/// Decide what one `try_wait()` result means for its entry, updating the entry's
/// count of consecutive errors.
///
/// `alerter_rs` reports every polling failure as the same error type, so persistence
/// is what separates a transient error from a terminal one.
// @spec PLAT-MAC-007, PLAT-MAC-011, PLAT-MAC-025, PLAT-MAC-026, PLAT-MAC-027
fn evaluate_poll(
    session_id: &str,
    result: Result<Option<AlerterResponse>, AlerterError>,
    consecutive_errors: &mut u32,
) -> PollOutcome {
    let error = match result {
        Ok(response) => {
            *consecutive_errors = 0;
            return match response {
                None => PollOutcome::Pending,
                Some(response) => PollOutcome::Completed {
                    should_focus: response.activation_type == "@CONTENTCLICKED",
                },
            };
        }
        Err(e) => e,
    };

    *consecutive_errors += 1;
    if *consecutive_errors >= MAX_POLL_ERRORS {
        return PollOutcome::Discard {
            report: format!(
                "[botsignal] Discarding notification for session {session_id} after {MAX_POLL_ERRORS} consecutive polling errors: {error}"
            ),
        };
    }
    PollOutcome::Retry {
        report: (*consecutive_errors == 1).then(|| {
            format!(
                "[botsignal] Error polling notification handle for session {session_id}, retrying: {error}"
            )
        }),
    }
}

/// Per-session times that late dismissals and sends compare under one lock.
#[derive(Default)]
struct SendTimes {
    /// When the latest send for each session began.
    began: HashMap<String, Instant>,
    /// The latest `before` given to `dismiss_notification_sent_before`,
    /// whether or not it dismissed.
    late_dismissed: HashMap<String, Instant>,
}

impl SendTimes {
    /// Record that a send for the session began at `at`.
    fn begin(&mut self, session_id: &str, at: Instant) {
        self.began.insert(session_id.to_string(), at);
    }

    /// A late dismissal observed at `before`: run `dismiss` unless a send for
    /// the session began at or after `before`. Record it either way: when it
    /// spares a newer send, an older one may still be setting up.
    // @spec PLAT-MAC-033, PLAT-MAC-034
    fn dismiss_late(&mut self, session_id: &str, before: Instant, dismiss: impl FnOnce()) {
        if may_dismiss(self.began.get(session_id).copied(), before) {
            dismiss();
        }
        record_late_dismissal(&mut self.late_dismissed, session_id, before);
    }

    /// Whether a late dismissal covers the session's send that began at
    /// `began`, so that the send must not spawn `alerter`. It compares with
    /// that send's own start, not the latest one's as `finish` does: skipping
    /// a send leaves any newer one alone.
    // @spec PLAT-MAC-043
    fn dismissed_since(&self, session_id: &str, began: Instant) -> bool {
        self.late_dismissed
            .get(session_id)
            .is_some_and(|dismissed| *dismissed > began)
    }

    /// A send for the session has queued its notification: run `dismiss` when
    /// a late dismissal covering every send begun so far has been recorded.
    /// Returns whether it ran.
    // @spec PLAT-MAC-035
    fn finish(&self, session_id: &str, dismiss: impl FnOnce()) -> bool {
        let retract = should_retract(
            self.began.get(session_id).copied(),
            self.late_dismissed.get(session_id).copied(),
        );
        if retract {
            dismiss();
        }
        retract
    }
}

pub struct MacPlatform {
    pending: Arc<Mutex<VecDeque<InternalPendingNotification>>>,
    /// Taken before `pending` whenever both are held.
    send_times: Mutex<SendTimes>,
    command_runner: Arc<dyn CommandRunner>,
    /// Set once by `end_notifications`; checked by sends before spawning
    /// `alerter` and under the pending lock before queueing.
    closed: AtomicBool,
    sends: SendsUnderWay,
    /// How long one `alerter --remove` run may take (`REMOVE_LIMIT`).
    remove_limit: Duration,
    /// How long `end_notifications` may take (`EXIT_DEADLINE`).
    exit_deadline: Duration,
    /// A stand-in `alerter` for tests; the bundled one otherwise.
    #[cfg(test)]
    alerter_binary: Option<std::path::PathBuf>,
}

impl MacPlatform {
    pub fn new(command_runner: impl CommandRunner + 'static) -> Self {
        Self {
            pending: Arc::new(Mutex::new(VecDeque::new())),
            send_times: Mutex::new(SendTimes::default()),
            command_runner: Arc::new(command_runner),
            closed: AtomicBool::new(false),
            sends: SendsUnderWay::default(),
            remove_limit: REMOVE_LIMIT,
            exit_deadline: EXIT_DEADLINE,
            #[cfg(test)]
            alerter_binary: None,
        }
    }

    /// A platform whose sends and removals run `binary` in place of `alerter`.
    #[cfg(test)]
    fn with_alerter_binary(binary: std::path::PathBuf) -> Self {
        Self {
            alerter_binary: Some(binary),
            ..Self::new(crate::tmux::NoopCommandRunner)
        }
    }

    /// The same platform with shorter limits, so tests need not wait seconds.
    #[cfg(test)]
    fn with_limits(self, remove_limit: Duration, exit_deadline: Duration) -> Self {
        Self {
            remove_limit,
            exit_deadline,
            ..self
        }
    }

    fn alerter_binary(&self) -> Result<std::path::PathBuf, String> {
        #[cfg(test)]
        if let Some(binary) = &self.alerter_binary {
            return Ok(binary.clone());
        }
        alerter_rs::binary::get_binary_path().map_err(|e| format!("no alerter binary: {e}"))
    }

    /// Remove a session's notification from Notification Center, giving the
    /// `alerter --remove` run at most `limit`, and reporting a failure.
    fn remove_from_notification_center(
        &self,
        session_id: &str,
        limit: Duration,
    ) -> Result<(), String> {
        remove_group(&self.alerter_binary()?, session_id, limit)
    }

    /// Take the pending lock, giving up at `deadline`.
    fn lock_pending_by(
        &self,
        deadline: Instant,
    ) -> Option<MutexGuard<'_, VecDeque<InternalPendingNotification>>> {
        loop {
            match self.pending.try_lock() {
                Ok(list) => return Some(list),
                Err(TryLockError::Poisoned(e)) => {
                    eprintln!("[botsignal] Recovered poisoned mutex in end_notifications");
                    return Some(e.into_inner());
                }
                Err(TryLockError::WouldBlock) => {}
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A send that was under way when a late dismissal covering it ran takes
    /// the session's notification down once it is queued.
    // @spec PLAT-MAC-035
    fn retract_if_dismissed_while_under_way(&self, session_id: &str) {
        // Held through the dismissal, so no newer send can begin between the
        // check and the removal.
        let times = self.send_times.lock().unwrap_or_else(|e| e.into_inner());
        times.finish(session_id, || {
            eprintln!(
                "[botsignal] Session {session_id} was dismissed while its notification was being sent; removing it"
            );
            self.dismiss_notification(session_id);
        });
    }
}

impl Platform for MacPlatform {
    // @spec PLAT-007, PLAT-MAC-024
    fn check_prerequisites(&self) {
        check_accessibility_permissions();
    }

    // @spec PLAT-MAC-001, PLAT-MAC-002, PLAT-MAC-003, PLAT-MAC-004, PLAT-MAC-005, NOTIF-012, NOTIF-013
    // @spec PLAT-MAC-038, PLAT-MAC-039, PLAT-MAC-043
    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        sound: Option<&str>,
        state: &str,
    ) {
        // Held until this send returns, so `end_notifications` can wait for it.
        let Some(_under_way) = self.sends.begin(&self.closed) else {
            return;
        };

        // Record when this send began, so a late dismissal observed before it
        // spares it (PLAT-MAC-033); then dismiss the session's current one.
        let began = {
            let mut times = self.send_times.lock().unwrap_or_else(|e| e.into_inner());
            // Read under the lock, so starts are recorded in order.
            let began = Instant::now();
            times.begin(session_id, began);
            began
        };
        self.dismiss_notification(session_id);

        #[allow(unused_mut)]
        let mut alerter = build_alerter(title, subtitle, message, session_id, sound);
        #[cfg(test)]
        if let Some(binary) = &self.alerter_binary {
            alerter.binary_path(binary);
        }

        // The lock is released before the spawn, so no dismissal waits on it;
        // one that lands during the spawn is caught once the send is queued
        // (PLAT-MAC-035).
        let dismissed = self
            .send_times
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismissed_since(session_id, began);
        if dismissed {
            eprintln!(
                "[botsignal] Session {session_id} was dismissed while its notification was being set up; not sending it"
            );
            return;
        }

        eprintln!(
            "[botsignal] Sending notification: title={:?}, pane={:?}, terminal={:?}, group={:?}",
            title, pane_id, terminal_app, session_id
        );

        match alerter.send_async() {
            Ok(handle) => {
                eprintln!("[botsignal] Notification sent, handle stored for click detection");
                let mut list = self.pending.lock().unwrap_or_else(|e| {
                    eprintln!(
                        "[botsignal] Recovered poisoned mutex in MacPlatform::send_notification"
                    );
                    e.into_inner()
                });
                let queued = queue_unless_closed(
                    &mut list,
                    &self.closed,
                    InternalPendingNotification {
                        session_id: session_id.to_string(),
                        pane_id: pane_id.map(|s| s.to_string()),
                        terminal_app: terminal_app.to_string(),
                        state: state.to_string(),
                        handle: Some(handle),
                        consecutive_errors: 0,
                    },
                    |id| {
                        eprintln!(
                            "[botsignal] Notifications ended while session {id}'s was being sent; removing it"
                        );
                        if let Err(e) = self.remove_from_notification_center(id, self.remove_limit)
                        {
                            eprintln!(
                                "[botsignal] Failed to remove notification for session {id}: {e}"
                            );
                        }
                    },
                );
                eprintln!("[botsignal] Pending notifications: {}", list.len());
                drop(list);
                if queued {
                    self.retract_if_dismissed_while_under_way(session_id);
                }
            }
            Err(e) => {
                eprintln!("[botsignal] Failed to send notification: {:?}", e);
            }
        }
    }

    // @spec PLAT-MAC-033, PLAT-MAC-034
    fn dismiss_notification_sent_before(&self, session_id: &str, before: Instant) {
        // Held through the dismissal, so no send for the session can begin
        // between the check and the removal, and no queued send can run its
        // own check (PLAT-MAC-035) in between either.
        self.send_times
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dismiss_late(session_id, before, || self.dismiss_notification(session_id));
    }

    // @spec PLAT-MAC-028
    fn dismiss_notification(&self, session_id: &str) {
        let mut list = self.pending.lock().unwrap_or_else(|e| {
            eprintln!("[botsignal] Recovered poisoned mutex in dismiss_notification");
            e.into_inner()
        });
        dismiss_in(&mut list, session_id, |id, _| {
            if let Err(e) = self.remove_from_notification_center(id, self.remove_limit) {
                eprintln!("[botsignal] Failed to remove notification for session {id}: {e}");
            }
        });
    }

    // @spec PLAT-MAC-037, PLAT-MAC-040, PLAT-MAC-042
    fn end_notifications(&self) {
        let deadline = Instant::now() + self.exit_deadline;
        let left = || deadline.saturating_duration_since(Instant::now());
        // Marked before the lock is taken, so a send stops spawning `alerter`
        // even if the lock never comes.
        self.closed.store(true, Ordering::SeqCst);
        match self.lock_pending_by(deadline) {
            Some(mut list) => {
                // Every child is killed as the queue is emptied, before any
                // removal runs, so a slow removal costs only removals.
                let failures = end_in(&mut list, &self.closed, |id, _| {
                    let limit = left().min(self.remove_limit);
                    if limit.is_zero() {
                        return Err(format!(
                            "skipped, the {:?} exit deadline had passed",
                            self.exit_deadline
                        ));
                    }
                    self.remove_from_notification_center(id, limit)
                });
                drop(list);
                for failure in failures {
                    eprintln!("{failure}");
                }
            }
            None => eprintln!(
                "[botsignal] The pending queue was still in use after {:?}; exiting without ending its alerter processes",
                self.exit_deadline
            ),
        }
        if !self.sends.wait_idle(left()) {
            eprintln!(
                "[botsignal] A notification send was still under way at the {:?} exit deadline; not waiting longer",
                self.exit_deadline
            );
        }
    }

    // @spec PLAT-MAC-029
    fn has_pending_notification(&self, session_id: &str, state: &str) -> bool {
        let list = self.pending.lock().unwrap_or_else(|e| {
            eprintln!("[botsignal] Recovered poisoned mutex in has_pending_notification");
            e.into_inner()
        });
        has_pending_in(&list, session_id, state)
    }

    // @spec PLAT-MAC-006, PLAT-MAC-007, PLAT-MAC-008, PLAT-MAC-009, PLAT-MAC-010, NOTIF-021
    fn run_poll_loop(&self) {
        let pending = self.pending.clone();
        let runner = self.command_runner.clone();

        // The poll loop runs in the calling thread (spawned externally).
        loop {
            // Snapshot frontmost app PID before checking notifications.
            // This must happen before try_wait() because clicking a
            // notification deactivates the terminal, making a later
            // check unreliable.
            let active_pid = frontmost_pid();

            // Phase 1: Collect completed notifications while holding the lock
            let completed: Vec<(Option<String>, String, bool)>;
            let had_pending;
            {
                let mut list = match pending.lock() {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("[botsignal] Recovered poisoned mutex in polling thread");
                        e.into_inner()
                    }
                };
                had_pending = !list.is_empty();
                let mut done_indices = Vec::new();
                let mut actions = Vec::new();

                for (i, entry) in list.iter_mut().enumerate() {
                    let is_done = if let Some(ref mut handle) = entry.handle {
                        let result = handle.try_wait();
                        if let Ok(Some(response)) = &result {
                            eprintln!(
                                "[botsignal] Notification response: activation_type={:?}",
                                response.activation_type
                            );
                        }
                        match evaluate_poll(
                            &entry.session_id,
                            result,
                            &mut entry.consecutive_errors,
                        ) {
                            PollOutcome::Pending => false,
                            PollOutcome::Completed { should_focus } => {
                                actions.push((
                                    entry.pane_id.clone(),
                                    entry.terminal_app.clone(),
                                    should_focus,
                                ));
                                true
                            }
                            PollOutcome::Retry { report } => {
                                if let Some(report) = report {
                                    eprintln!("{report}");
                                }
                                false
                            }
                            PollOutcome::Discard { report } => {
                                eprintln!("{report}");
                                true
                            }
                        }
                    } else {
                        false
                    };

                    if is_done {
                        done_indices.push(i);
                    }
                }

                // Remove completed entries in reverse so indices remain valid.
                for &i in done_indices.iter().rev() {
                    list.remove(i);
                }

                completed = actions;
            }
            // Lock is dropped here

            // Phase 2: Execute focus actions without holding the lock
            for (pane_id, terminal_app, should_focus) in &completed {
                if !should_focus {
                    continue;
                }

                // Skip focus actions if the user is already on the correct pane
                let terminal_pid = match find_app_pid(terminal_app) {
                    Some(pid) => pid,
                    None => continue,
                };
                let on_current_space = has_window_on_current_space(terminal_pid);
                let window_count = ax_window_count(terminal_pid);
                if should_suppress_notification_internal(
                    pane_id.as_deref(),
                    terminal_app,
                    &*runner,
                    active_pid,
                    terminal_pid,
                    on_current_space,
                    window_count,
                ) {
                    tracing::info!(
                        terminal = %terminal_app,
                        pane = ?pane_id,
                        "Click focus skipped — pane is already focused"
                    );
                    continue;
                }

                let click_start = std::time::Instant::now();
                tracing::debug!(
                    terminal = %terminal_app,
                    pane = ?pane_id,
                    "Click detected, activating"
                );
                if let Err(e) = activate_terminal(terminal_app, &*runner, active_pid) {
                    eprintln!(
                        "[botsignal] Failed to activate terminal '{}': {}",
                        terminal_app, e
                    );
                }
                tracing::debug!(
                    elapsed = ?click_start.elapsed(),
                    "activate_terminal completed"
                );
                if let Some(pane_id) = pane_id {
                    let t1 = std::time::Instant::now();
                    if let Err(e) = focus_tmux_pane(pane_id, &*runner) {
                        eprintln!("[botsignal] Failed to focus tmux pane '{}': {}", pane_id, e);
                    }
                    tracing::debug!(
                        elapsed = ?t1.elapsed(),
                        "focus_tmux_pane completed"
                    );
                }
                tracing::debug!(
                    elapsed = ?click_start.elapsed(),
                    "Total click-to-focus completed"
                );
            }

            // Adaptive sleep: shorter when actively polling, longer when idle
            let sleep_ms = if had_pending { 100 } else { 500 };
            std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
        }
    }

    // @spec PLAT-MAC-016
    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error> {
        let active_pid = frontmost_pid();
        activate_terminal(app_name, &*self.command_runner, active_pid)?;
        focus_tmux_pane(pane_id, &*self.command_runner)
    }

    // @spec PLAT-MAC-023, NOTIF-015, NOTIF-016, NOTIF-017
    fn should_suppress_notification(&self, tmux_pane: Option<&str>, terminal_app: &str) -> bool {
        let active_pid = frontmost_pid();
        let terminal_pid = match find_app_pid(terminal_app) {
            Some(pid) => pid,
            None => {
                tracing::debug!(terminal_app, "suppression check: terminal app not found");
                return false;
            }
        };
        let on_current_space = has_window_on_current_space(terminal_pid);
        let window_count = ax_window_count(terminal_pid);
        should_suppress_notification_internal(
            tmux_pane,
            terminal_app,
            &*self.command_runner,
            active_pid,
            terminal_pid,
            on_current_space,
            window_count,
        )
    }
}

// ---------------------------------------------------------------------------
// macOS-specific helper functions (extracted from tmux.rs and models.rs)
// ---------------------------------------------------------------------------

/// Activate (bring to foreground) a terminal application by name.
/// Uses native macOS APIs (NSRunningApplication + AXUIElement) for instant
/// keyboard focus. Falls back to `open -a` if the app isn't found via native API.
// @spec PLAT-MAC-012, PLAT-MAC-013, PLAT-MAC-014, PLAT-MAC-015
fn activate_terminal(
    app_name: &str,
    runner: &dyn CommandRunner,
    frontmost: Option<i32>,
) -> Result<(), std::io::Error> {
    validate_app_name(app_name)?;
    if let Some(pid) = find_app_pid(app_name) {
        let was_active = frontmost == Some(pid);

        let t1 = std::time::Instant::now();
        ax_raise_window(pid);
        tracing::debug!("ax_raise_window took {:?}", t1.elapsed());

        // open -a handles desktop/Space switching
        if let Err(e) = runner.run("open", &["-a", app_name]) {
            tracing::debug!("open -a {app_name} failed: {e}");
        }

        // Only click title bar if terminal was already active on this Space.
        if was_active {
            tracing::debug!("App was already active, clicking title bar for first-responder");
            ax_click_titlebar(pid);
        } else {
            tracing::debug!("App was not active (likely Space switch), skipping title bar click");
        }

        return Ok(());
    }
    // Fallback: app may not be running yet, use open -a to launch it
    runner.run("open", &["-a", app_name])
}

/// Find a running application by name and return its PID.
fn find_app_pid(app_name: &str) -> Option<i32> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSArray;

    let workspace = unsafe { NSWorkspace::sharedWorkspace() };
    let apps = unsafe { workspace.runningApplications() };
    let count = NSArray::count(&apps);

    for i in 0..count {
        let app = unsafe { apps.objectAtIndex(i) };
        let localized = unsafe { app.localizedName() };
        if let Some(name) = localized
            && name.to_string() == app_name
        {
            return Some(unsafe { app.processIdentifier() });
        }
    }

    None
}

/// Return the PID of the currently frontmost (active) application, or None.
fn frontmost_pid() -> Option<i32> {
    let workspace = unsafe { objc2_app_kit::NSWorkspace::sharedWorkspace() };
    let app = unsafe { workspace.frontmostApplication() }?;
    Some(unsafe { app.processIdentifier() })
}

/// Check if this process has Accessibility permissions, prompting the user if not.
// @spec PLAT-MAC-024
fn check_accessibility_permissions() {
    use accessibility_sys::{AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;

    unsafe {
        let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
        let value = CFBoolean::true_value();
        let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), value.as_CFType())]);
        let trusted = AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef());
        if trusted {
            tracing::debug!("Accessibility permissions: granted");
        } else {
            tracing::warn!(
                "Accessibility permissions: NOT granted — click-to-focus will not work until granted in System Settings > Privacy & Security > Accessibility"
            );
        }
    }
}

/// Check whether the given app has at least one window visible on the current Space.
///
/// Uses `CGWindowListCopyWindowInfo` with `kCGWindowListOptionOnScreenOnly` to get
/// only windows visible on the current Space, then checks if any belong to the given PID.
///
/// Returns `true` if at least one window is on the current Space, `false` otherwise.
/// Fails open (returns `true`) if the API call fails.
// @spec PLAT-MAC-022
fn has_window_on_current_space(pid: i32) -> bool {
    use core_foundation::base::TCFType;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use std::ffi::c_void;

    type CFArrayRef = *const c_void;
    type CFDictionaryRef = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relativeToWindow: u32) -> CFArrayRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(theArray: CFArrayRef) -> isize;
        fn CFArrayGetValueAtIndex(theArray: CFArrayRef, idx: isize) -> *const c_void;
        fn CFDictionaryGetValue(theDict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    }

    // kCGWindowListOptionOnScreenOnly = (1 << 0)
    const ON_SCREEN_ONLY: u32 = 1;

    unsafe {
        let window_list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0);
        if window_list.is_null() {
            tracing::debug!("CGWindowListCopyWindowInfo returned null, failing open");
            return true;
        }

        let pid_key = CFString::from_static_string("kCGWindowOwnerPID");
        let count = CFArrayGetCount(window_list);

        for i in 0..count {
            let dict = CFArrayGetValueAtIndex(window_list, i);
            if dict.is_null() {
                continue;
            }
            let val = CFDictionaryGetValue(dict, pid_key.as_concrete_TypeRef() as *const _);
            if val.is_null() {
                continue;
            }
            let num = CFNumber::wrap_under_get_rule(val as *const _);
            if let Some(owner_pid) = num.to_i32()
                && owner_pid == pid
            {
                core_foundation::base::CFRelease(window_list as *mut _);
                return true;
            }
        }

        core_foundation::base::CFRelease(window_list as *mut _);
    }

    false
}

/// Determine whether a desktop notification should be suppressed because the user
/// is already looking at the relevant pane/window.
///
/// All system-dependent values are passed as parameters for testability:
/// - `frontmost`: PID of the currently frontmost app
/// - `terminal_pid`: PID of the terminal app
/// - `on_current_space`: whether the terminal has a window on the current Space
/// - `window_count`: number of terminal windows (for non-tmux suppression)
// @spec PLAT-MAC-017, PLAT-MAC-018, PLAT-MAC-019, PLAT-MAC-020
pub(crate) fn should_suppress_notification_internal(
    tmux_pane: Option<&str>,
    terminal_app: &str,
    runner: &dyn CommandRunner,
    frontmost: Option<i32>,
    terminal_pid: i32,
    on_current_space: bool,
    window_count: usize,
) -> bool {
    let is_frontmost = frontmost == Some(terminal_pid);
    tracing::debug!(
        ?frontmost,
        terminal_pid,
        terminal_app,
        is_frontmost,
        on_current_space,
        "suppression check: frontmost comparison"
    );
    if !is_frontmost {
        return false;
    }
    if !on_current_space {
        tracing::debug!("suppression check: terminal not on current Space, allowing notification");
        return false;
    }

    let result = match tmux_pane {
        Some(pane_id) => {
            let pane_focused = is_pane_focused(pane_id, runner);
            tracing::debug!(pane_id, pane_focused, "suppression check: tmux pane focus");
            pane_focused
        }
        None => {
            tracing::debug!(window_count, "suppression check: non-tmux window count");
            window_count == 1
        }
    };
    tracing::debug!(result, "suppression check: final decision (true=suppress)");
    result
}

/// Query the number of windows for an app by PID using the Accessibility API.
// @spec PLAT-MAC-021
fn ax_window_count(pid: i32) -> usize {
    use accessibility_sys::{
        AXIsProcessTrusted, AXUIElementCopyAttributeValue, AXUIElementCreateApplication,
        kAXWindowsAttribute,
    };
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::string::CFString;
    use std::ptr;

    unsafe {
        if !AXIsProcessTrusted() {
            return 0;
        }

        let app_ref = AXUIElementCreateApplication(pid);
        if app_ref.is_null() {
            return 0;
        }

        let attr = CFString::from_static_string(kAXWindowsAttribute);
        let mut windows_ref: core_foundation::base::CFTypeRef = ptr::null();
        let err =
            AXUIElementCopyAttributeValue(app_ref, attr.as_concrete_TypeRef(), &mut windows_ref);

        if err != 0 || windows_ref.is_null() {
            core_foundation::base::CFRelease(app_ref as _);
            return 0;
        }

        let windows: CFArray<CFType> = CFArray::wrap_under_create_rule(windows_ref as _);
        let count = windows.len() as usize;
        core_foundation::base::CFRelease(app_ref as _);
        count
    }
}

/// Returned by `ax_get_app_and_window` — caller must CFRelease both refs when done.
struct AXAppWindow {
    app_ref: accessibility_sys::AXUIElementRef,
    window_ref: core_foundation::base::CFTypeRef,
}

impl Drop for AXAppWindow {
    fn drop(&mut self) {
        unsafe {
            core_foundation::base::CFRelease(self.window_ref);
            core_foundation::base::CFRelease(self.app_ref as _);
        }
    }
}

/// Get the AXUIElement for an app and its frontmost window.
fn ax_get_app_and_window(pid: i32) -> Option<AXAppWindow> {
    use accessibility_sys::{
        AXIsProcessTrusted, AXUIElementCopyAttributeValue, AXUIElementCreateApplication,
        kAXFocusedWindowAttribute, kAXWindowsAttribute,
    };
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::string::CFString;
    use std::ptr;

    unsafe {
        if !AXIsProcessTrusted() {
            tracing::debug!("ax_get_app_and_window skipped: accessibility not trusted");
            return None;
        }

        let app_ref = AXUIElementCreateApplication(pid);
        if app_ref.is_null() {
            tracing::debug!("AXUIElementCreateApplication returned null for pid {pid}");
            return None;
        }

        // Try to get the focused window first
        let attr = CFString::from_static_string(kAXFocusedWindowAttribute);
        let mut window_ref: core_foundation::base::CFTypeRef = ptr::null();
        let err =
            AXUIElementCopyAttributeValue(app_ref, attr.as_concrete_TypeRef(), &mut window_ref);

        if err != 0 || window_ref.is_null() {
            tracing::debug!("AXFocusedWindow failed (err={err}), trying AXWindows fallback");
            // Fallback: get all windows and use the first one
            let attr = CFString::from_static_string(kAXWindowsAttribute);
            let mut windows_ref: core_foundation::base::CFTypeRef = ptr::null();
            let windows_err = AXUIElementCopyAttributeValue(
                app_ref,
                attr.as_concrete_TypeRef(),
                &mut windows_ref,
            );
            if windows_err != 0 || windows_ref.is_null() {
                tracing::debug!("AXWindows also failed (err={windows_err}), giving up");
                core_foundation::base::CFRelease(app_ref as _);
                return None;
            }
            let windows: CFArray<CFType> = CFArray::wrap_under_create_rule(windows_ref as _);
            if windows.is_empty() {
                tracing::debug!("AXWindows returned empty array");
                core_foundation::base::CFRelease(app_ref as _);
                return None;
            }
            window_ref = windows.get(0).unwrap().as_CFTypeRef();
            // Retain since we'll use it after the array is dropped
            core_foundation::base::CFRetain(window_ref);
        }

        Some(AXAppWindow {
            app_ref,
            window_ref,
        })
    }
}

/// Use the Accessibility API to raise the frontmost window of an app.
fn ax_raise_window(pid: i32) {
    use accessibility_sys::{
        AXUIElementPerformAction, AXUIElementSetAttributeValue, kAXFrontmostAttribute,
        kAXMainAttribute, kAXRaiseAction,
    };
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::CFString;

    let aw = match ax_get_app_and_window(pid) {
        Some(aw) => aw,
        None => return,
    };

    unsafe {
        // Force the application to be frontmost (keyboard focus)
        let frontmost_attr = CFString::from_static_string(kAXFrontmostAttribute);
        let frontmost_err = AXUIElementSetAttributeValue(
            aw.app_ref,
            frontmost_attr.as_concrete_TypeRef(),
            CFBoolean::true_value().as_CFTypeRef(),
        );
        if frontmost_err != 0 {
            tracing::debug!("AXSetFrontmost failed (err={frontmost_err})");
        } else {
            tracing::debug!("AXSetFrontmost succeeded");
        }

        // Perform kAXRaiseAction on the window (Z-order)
        let action = CFString::from_static_string(kAXRaiseAction);
        let raise_err = AXUIElementPerformAction(aw.window_ref as _, action.as_concrete_TypeRef());
        if raise_err != 0 {
            tracing::debug!("AXRaise failed (err={raise_err})");
        } else {
            tracing::debug!("AXRaise succeeded");
        }

        // Set the window as the main window (key window for keyboard input)
        let main_attr = CFString::from_static_string(kAXMainAttribute);
        let main_err = AXUIElementSetAttributeValue(
            aw.window_ref as _,
            main_attr.as_concrete_TypeRef(),
            CFBoolean::true_value().as_CFTypeRef(),
        );
        if main_err != 0 {
            tracing::debug!("AXSetMain failed (err={main_err})");
        } else {
            tracing::debug!("AXSetMain succeeded");
        }
    }
}

/// Find the frontmost window of an app by PID and click its title bar.
fn ax_click_titlebar(pid: i32) {
    if let Some(aw) = ax_get_app_and_window(pid) {
        click_window_titlebar(aw.window_ref as _);
    }
}

/// Synthesize a mouse click on the title bar of a window to restore keyboard focus.
fn click_window_titlebar(window_ref: accessibility_sys::AXUIElementRef) {
    use accessibility_sys::{
        AXUIElementCopyAttributeValue, AXValueGetValue, kAXCloseButtonAttribute,
        kAXPositionAttribute, kAXSizeAttribute, kAXValueTypeCGPoint, kAXValueTypeCGSize,
    };
    use core_foundation::base::TCFType;
    use core_foundation::string::CFString;
    use std::ffi::c_void;
    use std::ptr;

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateMouseEvent(
            source: *const c_void,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> core_foundation::base::CFTypeRef;
        fn CGEventPost(tap: u32, event: core_foundation::base::CFTypeRef);
        fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
        fn CGEventCreate(source: *const c_void) -> core_foundation::base::CFTypeRef;
        fn CGEventGetLocation(event: core_foundation::base::CFTypeRef) -> CGPoint;
    }

    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const FALLBACK_TITLE_BAR_CENTER_Y: f64 = 14.0;

    /// Query the close button's position and size to find the title bar's vertical center.
    unsafe fn title_bar_center_y(window_ref: accessibility_sys::AXUIElementRef) -> Option<f64> {
        unsafe {
            let close_attr = CFString::from_static_string(kAXCloseButtonAttribute);
            let mut close_ref: core_foundation::base::CFTypeRef = ptr::null();
            let close_err = AXUIElementCopyAttributeValue(
                window_ref,
                close_attr.as_concrete_TypeRef(),
                &mut close_ref,
            );
            if close_err != 0 || close_ref.is_null() {
                tracing::debug!("Failed to get close button element (err={close_err})");
                return None;
            }

            let btn_ref = close_ref as accessibility_sys::AXUIElementRef;

            // Get button position
            let pos_attr = CFString::from_static_string(kAXPositionAttribute);
            let mut pos_ref: core_foundation::base::CFTypeRef = ptr::null();
            let pos_err = AXUIElementCopyAttributeValue(
                btn_ref,
                pos_attr.as_concrete_TypeRef(),
                &mut pos_ref,
            );

            // Get button size
            let size_attr = CFString::from_static_string(kAXSizeAttribute);
            let mut size_ref: core_foundation::base::CFTypeRef = ptr::null();
            let size_err = AXUIElementCopyAttributeValue(
                btn_ref,
                size_attr.as_concrete_TypeRef(),
                &mut size_ref,
            );

            core_foundation::base::CFRelease(close_ref);

            if pos_err != 0 || pos_ref.is_null() || size_err != 0 || size_ref.is_null() {
                if !pos_ref.is_null() {
                    core_foundation::base::CFRelease(pos_ref);
                }
                if !size_ref.is_null() {
                    core_foundation::base::CFRelease(size_ref);
                }
                tracing::debug!(
                    "Failed to get close button geometry (pos_err={pos_err}, size_err={size_err})"
                );
                return None;
            }

            let mut btn_pos = CGPoint { x: 0.0, y: 0.0 };
            let mut btn_size = CGSize {
                width: 0.0,
                height: 0.0,
            };
            let pos_ok = AXValueGetValue(
                pos_ref as _,
                kAXValueTypeCGPoint,
                &mut btn_pos as *mut _ as *mut c_void,
            );
            let size_ok = AXValueGetValue(
                size_ref as _,
                kAXValueTypeCGSize,
                &mut btn_size as *mut _ as *mut c_void,
            );
            core_foundation::base::CFRelease(pos_ref);
            core_foundation::base::CFRelease(size_ref);

            if !pos_ok || !size_ok {
                tracing::debug!("AXValueGetValue failed for close button geometry");
                return None;
            }

            let center_y = btn_pos.y + btn_size.height / 2.0;
            tracing::debug!(
                "Close button at ({}, {}), size ({}, {}) → title bar center Y = {}",
                btn_pos.x,
                btn_pos.y,
                btn_size.width,
                btn_size.height,
                center_y
            );
            Some(center_y)
        }
    }

    unsafe {
        // Save current mouse position so we can restore it after the synthetic click
        let saved_pos = {
            let event = CGEventCreate(ptr::null());
            if event.is_null() {
                tracing::debug!("CGEventCreate returned null, cannot save mouse position");
                return;
            }
            let pos = CGEventGetLocation(event);
            core_foundation::base::CFRelease(event);
            pos
        };
        tracing::debug!("Saved mouse position: ({}, {})", saved_pos.x, saved_pos.y);

        // Get window size (needed for horizontal center)
        let size_attr = CFString::from_static_string(kAXSizeAttribute);
        let mut size_ref: core_foundation::base::CFTypeRef = ptr::null();
        let size_err = AXUIElementCopyAttributeValue(
            window_ref,
            size_attr.as_concrete_TypeRef(),
            &mut size_ref,
        );
        if size_err != 0 || size_ref.is_null() {
            tracing::debug!("Failed to get window size (err={size_err})");
            return;
        }

        let mut size = CGSize {
            width: 0.0,
            height: 0.0,
        };
        if !AXValueGetValue(
            size_ref as _,
            kAXValueTypeCGSize,
            &mut size as *mut _ as *mut c_void,
        ) {
            tracing::debug!("AXValueGetValue failed for size");
            core_foundation::base::CFRelease(size_ref);
            return;
        }
        core_foundation::base::CFRelease(size_ref);

        // Get window position
        let pos_attr = CFString::from_static_string(kAXPositionAttribute);
        let mut pos_ref: core_foundation::base::CFTypeRef = ptr::null();
        let pos_err =
            AXUIElementCopyAttributeValue(window_ref, pos_attr.as_concrete_TypeRef(), &mut pos_ref);
        if pos_err != 0 || pos_ref.is_null() {
            tracing::debug!("Failed to get window position (err={pos_err})");
            return;
        }

        let mut position = CGPoint { x: 0.0, y: 0.0 };
        if !AXValueGetValue(
            pos_ref as _,
            kAXValueTypeCGPoint,
            &mut position as *mut _ as *mut c_void,
        ) {
            tracing::debug!("AXValueGetValue failed for position");
            core_foundation::base::CFRelease(pos_ref);
            return;
        }
        core_foundation::base::CFRelease(pos_ref);

        // Determine the title bar click Y: use close button if available, else fallback
        let click_y =
            title_bar_center_y(window_ref).unwrap_or(position.y + FALLBACK_TITLE_BAR_CENTER_Y);

        let click_point = CGPoint {
            x: position.x + size.width / 2.0,
            y: click_y,
        };
        tracing::debug!(
            "Synthesizing click at ({}, {}) on title bar",
            click_point.x,
            click_point.y
        );

        let mouse_down = CGEventCreateMouseEvent(
            ptr::null(),
            K_CG_EVENT_LEFT_MOUSE_DOWN,
            click_point,
            K_CG_MOUSE_BUTTON_LEFT,
        );
        if !mouse_down.is_null() {
            CGEventPost(K_CG_HID_EVENT_TAP, mouse_down);
            core_foundation::base::CFRelease(mouse_down);
        }

        let mouse_up = CGEventCreateMouseEvent(
            ptr::null(),
            K_CG_EVENT_LEFT_MOUSE_UP,
            click_point,
            K_CG_MOUSE_BUTTON_LEFT,
        );
        if !mouse_up.is_null() {
            CGEventPost(K_CG_HID_EVENT_TAP, mouse_up);
            core_foundation::base::CFRelease(mouse_up);
        }

        // Restore the original mouse cursor position
        let warp_err = CGWarpMouseCursorPosition(saved_pos);
        if warp_err != 0 {
            tracing::debug!("CGWarpMouseCursorPosition failed (err={warp_err})");
        } else {
            tracing::debug!(
                "Restored mouse position to ({}, {})",
                saved_pos.x,
                saved_pos.y
            );
        }

        tracing::debug!("Title bar click posted");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        EXIT_DEADLINE, InternalPendingNotification, MAX_PENDING, MAX_POLL_ERRORS, MacPlatform,
        NOTIFICATION_TIMEOUT_SECS, PollOutcome, REMOVE_LIMIT, SendTimes, SendsUnderWay,
        build_alerter, dismiss_in, end_in, evaluate_poll, has_pending_in, may_dismiss,
        queue_unless_closed, record_late_dismissal, record_sent, remove_group, should_retract,
        should_suppress_notification_internal,
    };
    use crate::platform::Platform;
    use crate::tmux::CommandRunner;
    use alerter_rs::{AlerterError, AlerterResponse};
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct ScriptedCommandRunner {
        outputs: Mutex<Vec<Result<String, String>>>,
    }

    impl ScriptedCommandRunner {
        fn new(outputs: Vec<Result<String, String>>) -> Self {
            Self {
                outputs: Mutex::new(outputs),
            }
        }
    }

    impl CommandRunner for ScriptedCommandRunner {
        fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
            Ok(())
        }

        fn run_with_output(
            &self,
            _program: &str,
            _args: &[&str],
        ) -> Result<std::process::Output, std::io::Error> {
            let mut outputs = self.outputs.lock().unwrap();
            let next = outputs
                .drain(..1)
                .next()
                .unwrap_or_else(|| Ok(String::new()));
            match next {
                Ok(stdout) => Ok(std::process::Output {
                    status: std::process::ExitStatus::default(),
                    stdout: stdout.into_bytes(),
                    stderr: Vec::new(),
                }),
                Err(msg) => Err(std::io::Error::other(msg)),
            }
        }
    }

    #[test]
    fn suppress_not_when_terminal_on_different_space_tmux() {
        let runner = ScriptedCommandRunner::new(vec![Ok("1 1 1\n".to_string())]);

        let terminal_pid = 44446;
        let result = should_suppress_notification_internal(
            Some("%42"),
            "Ghostty",
            &runner,
            Some(terminal_pid),
            terminal_pid,
            false, // NOT on current space
            1,
        );

        assert!(
            !result,
            "should NOT suppress when terminal is on a different Space"
        );
    }

    #[test]
    fn suppress_not_when_terminal_on_different_space_non_tmux() {
        let runner = ScriptedCommandRunner::new(vec![]);

        let terminal_pid = 44446;
        let result = should_suppress_notification_internal(
            None,
            "Ghostty",
            &runner,
            Some(terminal_pid),
            terminal_pid,
            false, // NOT on current space
            1,
        );

        assert!(
            !result,
            "should NOT suppress non-tmux session on different Space"
        );
    }

    #[test]
    fn suppress_when_terminal_on_same_space_tmux() {
        let runner = ScriptedCommandRunner::new(vec![Ok("1 1 1\n".to_string())]);

        let terminal_pid = 44446;
        let result = should_suppress_notification_internal(
            Some("%42"),
            "Ghostty",
            &runner,
            Some(terminal_pid),
            terminal_pid,
            true, // ON current space
            1,
        );

        assert!(
            result,
            "should suppress when frontmost, on same Space, pane focused"
        );
    }

    #[test]
    fn suppress_when_terminal_on_same_space_non_tmux() {
        let runner = ScriptedCommandRunner::new(vec![]);

        let terminal_pid = 44446;
        let result = should_suppress_notification_internal(
            None,
            "Ghostty",
            &runner,
            Some(terminal_pid),
            terminal_pid,
            true, // ON current space
            1,
        );

        assert!(
            result,
            "should suppress non-tmux on same Space with single window"
        );
    }

    #[test]
    fn suppress_not_when_terminal_not_frontmost() {
        let runner = ScriptedCommandRunner::new(vec![]);

        let terminal_pid = 44446;
        let result = should_suppress_notification_internal(
            Some("%42"),
            "Ghostty",
            &runner,
            Some(99999), // different app is frontmost
            terminal_pid,
            true,
            1,
        );

        assert!(
            !result,
            "should NOT suppress when terminal is not frontmost"
        );
    }

    fn poll_error() -> Result<Option<AlerterResponse>, AlerterError> {
        Err(AlerterError::Runtime(
            "failed to check child status".to_string(),
        ))
    }

    fn poll_response(activation_type: &str) -> Result<Option<AlerterResponse>, AlerterError> {
        Ok(Some(AlerterResponse::from_plain_text(activation_type)))
    }

    // @spec PLAT-MAC-011
    #[test]
    fn poll_errors_below_the_limit_retain_the_entry() {
        assert_eq!(MAX_POLL_ERRORS, 10);
        let mut errors = 0;
        for n in 1..=9 {
            let outcome = evaluate_poll("s1", poll_error(), &mut errors);
            assert!(
                matches!(outcome, PollOutcome::Retry { .. }),
                "error {n} in a row should retain the entry, got {outcome:?}"
            );
        }
    }

    // @spec PLAT-MAC-011
    #[test]
    fn click_after_a_transient_poll_error_is_still_a_focus_request() {
        let mut errors = 0;
        let first = evaluate_poll("s1", poll_error(), &mut errors);
        assert!(matches!(first, PollOutcome::Retry { .. }), "got {first:?}");
        assert_eq!(
            evaluate_poll("s1", poll_response("@CONTENTCLICKED"), &mut errors),
            PollOutcome::Completed { should_focus: true }
        );
    }

    // @spec PLAT-MAC-025
    #[test]
    fn tenth_consecutive_poll_error_discards_the_entry() {
        let mut errors = 0;
        let outcomes: Vec<_> = (0..10)
            .map(|_| evaluate_poll("s1", poll_error(), &mut errors))
            .collect();
        let first_discard = outcomes
            .iter()
            .position(|o| matches!(o, PollOutcome::Discard { .. }));
        assert_eq!(first_discard, Some(9), "only the tenth error is terminal");
    }

    // @spec PLAT-MAC-026
    #[test]
    fn a_poll_without_an_error_resets_the_consecutive_error_count() {
        let mut errors = 0;
        for _ in 0..9 {
            evaluate_poll("s1", poll_error(), &mut errors);
        }
        assert_eq!(
            evaluate_poll("s1", Ok(None), &mut errors),
            PollOutcome::Pending
        );
        for n in 1..=9 {
            let outcome = evaluate_poll("s1", poll_error(), &mut errors);
            assert!(
                matches!(outcome, PollOutcome::Retry { .. }),
                "error {n} after a reset should retain the entry, got {outcome:?}"
            );
        }
    }

    // @spec PLAT-MAC-027
    #[test]
    fn only_the_first_and_the_terminal_poll_errors_are_reported() {
        let mut errors = 0;
        let reports: Vec<Option<String>> = (0..10)
            .map(|_| match evaluate_poll("s1", poll_error(), &mut errors) {
                PollOutcome::Retry { report } => report,
                PollOutcome::Discard { report } => Some(report),
                other => panic!("unexpected outcome {other:?}"),
            })
            .collect();

        let reported: Vec<usize> = (0..10).filter(|&i| reports[i].is_some()).collect();
        assert_eq!(reported, vec![0, 9]);
        for report in reports.iter().flatten() {
            assert!(report.contains("s1"), "names the session: {report}");
            assert!(
                report.contains("failed to check child status"),
                "carries the error: {report}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Pending queue: dismissal and the already-showing question
    // -----------------------------------------------------------------------

    fn entry(session_id: &str, state: &str) -> InternalPendingNotification {
        InternalPendingNotification {
            session_id: session_id.to_string(),
            pane_id: None,
            terminal_app: "Terminal".to_string(),
            state: state.to_string(),
            handle: None,
            consecutive_errors: 0,
        }
    }

    fn queue(entries: &[(&str, &str)]) -> VecDeque<InternalPendingNotification> {
        entries.iter().map(|(s, st)| entry(s, st)).collect()
    }

    fn sessions(list: &VecDeque<InternalPendingNotification>) -> Vec<(String, String)> {
        list.iter()
            .map(|e| (e.session_id.clone(), e.state.clone()))
            .collect()
    }

    // @spec PLAT-MAC-028
    #[test]
    fn dismissing_removes_the_session_from_notification_center_and_the_queue() {
        let mut list = queue(&[("a", "idle"), ("b", "idle")]);
        let mut removed = Vec::new();
        dismiss_in(&mut list, "a", |id, _| removed.push(id.to_string()));
        assert_eq!(removed, vec!["a".to_string()]);
        assert_eq!(sessions(&list), vec![("b".into(), "idle".into())]);
    }

    // @spec PLAT-MAC-028
    #[test]
    fn dismissing_ends_the_sessions_queued_entries_before_asking_notification_center() {
        let mut list = queue(&[("a", "idle"), ("b", "idle")]);
        let mut seen_at_removal = Vec::new();
        dismiss_in(&mut list, "a", |_, queued| {
            seen_at_removal = sessions(queued)
        });
        assert_eq!(seen_at_removal, vec![("b".into(), "idle".into())]);
    }

    // @spec PLAT-MAC-034
    #[test]
    fn a_late_dismissal_is_recorded_unless_a_later_one_already_is() {
        let t = std::time::Instant::now();
        let later = t + std::time::Duration::from_millis(5);
        let mut late = HashMap::new();
        record_late_dismissal(&mut late, "a", t);
        assert_eq!(late.get("a"), Some(&t), "first dismissal recorded");
        record_late_dismissal(&mut late, "a", later);
        assert_eq!(late.get("a"), Some(&later), "a later dismissal replaces it");
        record_late_dismissal(&mut late, "a", t);
        assert_eq!(late.get("a"), Some(&later), "an earlier one does not");
        assert_eq!(late.get("b"), None, "other sessions untouched");
    }

    // @spec PLAT-MAC-035
    #[test]
    fn a_queued_send_retracts_only_after_a_late_dismissal_later_than_the_latest_send() {
        let start = std::time::Instant::now();
        let before = start - std::time::Duration::from_millis(5);
        let after = start + std::time::Duration::from_millis(5);
        assert!(
            should_retract(Some(start), Some(after)),
            "dismissed after the latest send began"
        );
        assert!(
            !should_retract(Some(start), None),
            "no late dismissal recorded"
        );
        assert!(!should_retract(None, Some(after)), "no send recorded");
        assert!(
            !should_retract(Some(start), Some(start)),
            "dismissal at the latest send's start spares it"
        );
        assert!(
            !should_retract(Some(start), Some(before)),
            "a send began after the dismissal; it is spared"
        );
    }

    /// One session's sends and late dismissals, driven through `SendTimes` the
    /// way `MacPlatform` drives it, with a screen showing at most one
    /// notification for the session (Notification Center's group).
    struct SendRun {
        times: SendTimes,
        shown: Option<&'static str>,
        t0: std::time::Instant,
    }

    impl SendRun {
        fn new() -> Self {
            Self {
                times: SendTimes::default(),
                shown: None,
                t0: std::time::Instant::now(),
            }
        }

        fn at(&self, ms: u64) -> std::time::Instant {
            self.t0 + std::time::Duration::from_millis(ms)
        }

        fn begin(&mut self, ms: u64) {
            let at = self.at(ms);
            self.times.begin("s", at);
        }

        fn late_dismissal(&mut self, ms: u64) {
            let before = self.at(ms);
            let shown = &mut self.shown;
            self.times.dismiss_late("s", before, || *shown = None);
        }

        /// The send begun at `ms` reaches its spawn. Returns whether it goes on.
        fn may_spawn(&self, ms: u64) -> bool {
            !self.times.dismissed_since("s", self.at(ms))
        }

        /// The send posts its notification and is queued, then runs its check.
        fn finish(&mut self, name: &'static str) {
            self.shown = Some(name);
            let shown = &mut self.shown;
            self.times.finish("s", || *shown = None);
        }
    }

    // @spec PLAT-MAC-034, PLAT-MAC-043
    #[test]
    fn a_send_spawns_unless_a_late_dismissal_is_later_than_its_own_start() {
        let mut run = SendRun::new();
        run.begin(10);
        assert!(run.may_spawn(10), "no late dismissal recorded");
        run.late_dismissal(20);
        assert!(!run.may_spawn(10), "dismissed after it began");
        run.begin(20);
        assert!(run.may_spawn(20), "began at the dismissal's time");
        run.begin(30);
        assert!(run.may_spawn(30), "began after the dismissal");
        assert!(
            !run.may_spawn(10),
            "a newer send does not free the older one"
        );
    }

    // @spec PLAT-MAC-034, PLAT-MAC-043
    #[test]
    fn a_late_dismissal_that_spares_a_newer_send_still_stops_an_older_one() {
        let mut run = SendRun::new();
        run.begin(0);
        run.begin(20);
        run.late_dismissal(10);
        assert!(!run.may_spawn(0));
    }

    // @spec PLAT-MAC-033, PLAT-MAC-034, PLAT-MAC-035, PLAT-MAC-043
    #[test]
    fn a_newer_send_spared_by_a_late_dismissal_still_shows() {
        // 20 is the boundary: a send begun at the dismissal's time is spared.
        for before in [10, 20] {
            let mut run = SendRun::new();
            run.begin(0);
            run.begin(20);
            run.late_dismissal(before);
            assert!(run.may_spawn(20), "dismissed at {before}");
            run.finish("b");
            assert_eq!(run.shown, Some("b"), "dismissed at {before}");
        }
    }

    // @spec PLAT-MAC-034
    #[test]
    fn a_late_dismissal_that_spares_a_send_never_moves_the_recorded_time_back() {
        let mut run = SendRun::new();
        run.begin(0);
        run.late_dismissal(20);
        run.begin(30);
        run.late_dismissal(10);
        assert!(!run.may_spawn(15), "still covered by the dismissal at 20");
        assert!(run.may_spawn(30));
    }

    // @spec PLAT-MAC-034, PLAT-MAC-035
    #[test]
    fn a_send_under_way_at_a_late_dismissal_is_taken_down_once_queued() {
        let mut run = SendRun::new();
        run.begin(0);
        run.late_dismissal(10);
        run.finish("a");
        assert_eq!(run.shown, None);
    }

    // @spec PLAT-MAC-034, PLAT-MAC-035
    #[test]
    fn overlapping_sends_under_way_at_a_late_dismissal_leave_nothing_whichever_finishes_last() {
        for order in [["b", "a"], ["a", "b"]] {
            let mut run = SendRun::new();
            run.begin(0);
            run.begin(5);
            run.late_dismissal(10);
            run.finish(order[0]);
            run.finish(order[1]);
            assert_eq!(run.shown, None, "finished in order {order:?}");
        }
    }

    // @spec PLAT-MAC-034, PLAT-MAC-035
    #[test]
    fn an_older_send_is_taken_down_when_the_newer_one_never_queues() {
        let mut run = SendRun::new();
        run.begin(0);
        run.begin(5); // its alerter fails to start: it never finishes
        run.late_dismissal(10);
        run.finish("a");
        assert_eq!(run.shown, None);
    }

    // @spec PLAT-MAC-033, PLAT-MAC-035
    #[test]
    fn a_send_begun_after_a_late_dismissal_is_spared() {
        let mut run = SendRun::new();
        run.begin(0);
        run.late_dismissal(10);
        run.begin(20);
        run.finish("a");
        assert_eq!(run.shown, Some("a"), "the older send defers to the newer");
        run.finish("c");
        assert_eq!(run.shown, Some("c"));
    }

    // @spec PLAT-MAC-033
    #[test]
    fn a_late_dismissal_takes_down_a_send_already_queued() {
        let mut run = SendRun::new();
        run.begin(0);
        run.finish("a");
        assert_eq!(run.shown, Some("a"));
        run.late_dismissal(10);
        assert_eq!(run.shown, None);
    }

    // @spec PLAT-MAC-028
    #[test]
    fn dismissing_a_session_with_nothing_queued_still_asks_notification_center() {
        let mut list = queue(&[("b", "idle")]);
        let mut removed = Vec::new();
        dismiss_in(&mut list, "a", |id, _| removed.push(id.to_string()));
        assert_eq!(removed, vec!["a".to_string()]);
        assert_eq!(list.len(), 1);
    }

    // @spec PLAT-MAC-004
    #[test]
    fn a_sent_notification_is_queued_with_the_state_it_announces() {
        let mut list = VecDeque::new();
        record_sent(&mut list, entry("a", "waiting_for_permission"));
        assert_eq!(
            sessions(&list),
            vec![("a".into(), "waiting_for_permission".into())]
        );
    }

    // @spec PLAT-MAC-004, NOTIF-012
    #[test]
    fn a_second_send_for_a_session_replaces_its_queued_entry() {
        let mut list = VecDeque::new();
        record_sent(&mut list, entry("a", "idle"));
        record_sent(&mut list, entry("b", "idle"));
        record_sent(&mut list, entry("a", "waiting_for_user"));
        assert_eq!(
            sessions(&list),
            vec![
                ("b".into(), "idle".into()),
                ("a".into(), "waiting_for_user".into())
            ]
        );
    }

    // @spec PLAT-MAC-004
    #[test]
    fn a_full_queue_drops_its_oldest_entry_for_a_new_one() {
        let mut list: VecDeque<_> = (0..MAX_PENDING)
            .map(|i| entry(&format!("s{i}"), "idle"))
            .collect();
        record_sent(&mut list, entry("new", "idle"));
        assert_eq!(list.len(), MAX_PENDING);
        assert_eq!(list.front().unwrap().session_id, "s1");
        assert_eq!(list.back().unwrap().session_id, "new");
    }

    // @spec PLAT-MAC-033
    #[test]
    fn a_late_dismissal_spares_a_send_begun_at_or_after_its_time() {
        let t = std::time::Instant::now();
        let later = t + std::time::Duration::from_millis(5);
        assert!(may_dismiss(None, t), "no send recorded");
        assert!(may_dismiss(Some(t), later), "send began before");
        assert!(!may_dismiss(Some(t), t), "send began at the same moment");
        assert!(!may_dismiss(Some(later), t), "send began after");
    }

    // @spec PLAT-MAC-029
    #[test]
    fn no_queued_entry_for_the_session_and_state_answers_no() {
        let list = queue(&[("a", "idle"), ("b", "waiting_for_user")]);
        assert!(!has_pending_in(&list, "a", "waiting_for_user"));
        assert!(!has_pending_in(&list, "c", "idle"));
    }

    // @spec PLAT-MAC-029
    #[test]
    fn a_queued_entry_for_the_session_and_state_answers_yes() {
        let list = queue(&[("a", "idle"), ("b", "waiting_for_user")]);
        assert!(has_pending_in(&list, "a", "idle"));
        assert!(has_pending_in(&list, "b", "waiting_for_user"));
    }

    // ---- Notification timeout ----

    // @spec PLAT-MAC-036
    #[test]
    fn every_notification_is_sent_with_a_four_hour_timeout() {
        assert_eq!(NOTIFICATION_TIMEOUT_SECS, 4 * 60 * 60);
        for (subtitle, sound) in [(None, None), (Some("sub"), Some("Glass"))] {
            let args = build_alerter("title", subtitle, "message", "a", sound).build_args();
            let at = args
                .iter()
                .position(|a| a == "--timeout")
                .expect("--timeout passed");
            assert_eq!(args[at + 1], "14400");
        }
    }

    // ---- Ending notifications at exit ----

    /// A stand-in `alerter`. Every run appends its arguments to `calls`.
    /// A `--remove` run exits at once; any other records its pid and then
    /// waits, as a real one does for an answer.
    struct StubAlerter {
        dir: tempfile::TempDir,
    }

    impl StubAlerter {
        /// A stand-in whose `--remove` runs succeed at once.
        fn new() -> Self {
            Self::build("exit 0")
        }

        /// A stand-in whose `--remove` runs never finish; each writes its pid
        /// to `remove_pid` first.
        fn with_hanging_remove() -> Self {
            Self::build("{ echo $$ > '$DIR/remove_pid'; exec sleep 600; }")
        }

        /// A stand-in whose `--remove` runs wait for `open_gate`, then succeed.
        fn with_gated_remove() -> Self {
            Self::build("{ while [ ! -e '$DIR/gate' ]; do sleep 0.01; done; exit 0; }")
        }

        fn open_gate(&self) {
            std::fs::write(self.dir.path().join("gate"), "").unwrap();
        }

        fn build(on_remove: &str) -> Self {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let script = dir.path().join("alerter");
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\n[ \"$1\" = --warm-up ] && exit 0\n\
                     echo \"$*\" >> '{calls}'\n\
                     [ \"$1\" = --remove ] && {on_remove}\n\
                     echo $$ > '{pid}'\nexec sleep 600\n",
                    calls = dir.path().join("calls").display(),
                    pid = dir.path().join("pid").display(),
                    on_remove = on_remove.replace("$DIR", &dir.path().display().to_string()),
                ),
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            // A new script's first launch can take seconds under load; run it
            // once, untimed and unlogged, so timed runs in the tests do not.
            let warmed = std::process::Command::new(&script)
                .arg("--warm-up")
                .status()
                .unwrap();
            assert!(warmed.success());
            Self { dir }
        }

        fn binary(&self) -> std::path::PathBuf {
            self.dir.path().join("alerter")
        }

        /// The arguments of every run so far, one line each.
        fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.path().join("calls"))
                .map(|text| text.lines().map(str::to_string).collect())
                .unwrap_or_default()
        }

        /// The pid of the waiting run, once it has started.
        fn wait_for_pid(&self) -> i32 {
            loop {
                if let Ok(text) = std::fs::read_to_string(self.dir.path().join("pid"))
                    && let Ok(pid) = text.trim().parse::<i32>()
                {
                    return pid;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        /// The pid of a hanging `--remove` run, once it has started.
        fn remove_pid(&self) -> Option<i32> {
            std::fs::read_to_string(self.dir.path().join("remove_pid"))
                .ok()
                .and_then(|text| text.trim().parse().ok())
        }

        /// A queue entry whose handle owns a running stub process, and its pid.
        fn spawn_entry(&self, session_id: &str) -> (InternalPendingNotification, i32) {
            let _ = std::fs::remove_file(self.dir.path().join("pid"));
            let handle = alerter_rs::Alerter::new("message")
                .binary_path(self.binary())
                .send_async()
                .unwrap();
            let pid = self.wait_for_pid();
            let mut e = entry(session_id, "idle");
            e.handle = Some(handle);
            (e, pid)
        }
    }

    fn is_running(pid: i32) -> bool {
        // SAFETY: signal 0 sends nothing; it only checks the pid exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    // @spec PLAT-MAC-037
    #[test]
    fn ending_notifications_marks_closed_empties_the_queue_and_removes_each_session() {
        let mut list = queue(&[("a", "idle"), ("b", "waiting_for_user")]);
        let closed = AtomicBool::new(false);
        let mut removed = Vec::new();
        let failures = end_in(&mut list, &closed, |id, queued| {
            assert!(queued.is_empty(), "entries are gone before any removal");
            removed.push(id.to_string());
            Ok(())
        });
        assert!(failures.is_empty());
        assert!(closed.load(Ordering::SeqCst));
        assert!(list.is_empty());
        assert_eq!(removed, vec!["a".to_string(), "b".to_string()]);
    }

    // @spec PLAT-MAC-037
    #[test]
    fn ending_notifications_ends_each_pending_alerter_process() {
        let stub = StubAlerter::new();
        let (first, first_pid) = stub.spawn_entry("a");
        let (second, second_pid) = stub.spawn_entry("b");
        assert!(is_running(first_pid) && is_running(second_pid));
        let mut list = VecDeque::from([first, second]);
        end_in(&mut list, &AtomicBool::new(false), |_, _| Ok(()));
        assert!(!is_running(first_pid), "first alerter ended");
        assert!(!is_running(second_pid), "second alerter ended");
    }

    // @spec PLAT-MAC-037
    #[test]
    fn ending_notifications_again_removes_nothing() {
        let mut list = queue(&[("a", "idle")]);
        let closed = AtomicBool::new(false);
        end_in(&mut list, &closed, |_, _| Ok(()));
        let mut removed = Vec::new();
        end_in(&mut list, &closed, |id, _| {
            removed.push(id.to_string());
            Ok(())
        });
        assert!(removed.is_empty());
        assert!(closed.load(Ordering::SeqCst));
    }

    // @spec PLAT-MAC-037
    #[test]
    fn a_failed_removal_at_exit_is_reported_and_the_rest_still_run() {
        let mut list = queue(&[("a", "idle"), ("b", "idle")]);
        let mut removed = Vec::new();
        let failures = end_in(&mut list, &AtomicBool::new(false), |id, _| {
            removed.push(id.to_string());
            if id == "a" {
                Err("boom".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(removed, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(failures.len(), 1);
        assert!(
            failures[0].contains("session a") && failures[0].contains("boom"),
            "{failures:?}"
        );
    }

    // @spec PLAT-MAC-040
    #[test]
    fn no_send_begins_once_closed() {
        let sends = SendsUnderWay::default();
        let closed = AtomicBool::new(true);
        assert!(sends.begin(&closed).is_none());
        assert!(
            sends.wait_idle(std::time::Duration::ZERO),
            "nothing under way"
        );
    }

    // @spec PLAT-MAC-040
    #[test]
    fn waiting_returns_once_the_sends_under_way_finish() {
        let sends = SendsUnderWay::default();
        let closed = AtomicBool::new(false);
        let guard = sends.begin(&closed).expect("open");
        let started = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                drop(guard);
            });
            assert!(sends.wait_idle(std::time::Duration::from_secs(60)));
        });
        assert!(started.elapsed() >= std::time::Duration::from_millis(50));
    }

    // @spec PLAT-MAC-040
    #[test]
    fn waiting_gives_up_at_its_bound() {
        let sends = SendsUnderWay::default();
        let _guard = sends.begin(&AtomicBool::new(false)).expect("open");
        let started = std::time::Instant::now();
        assert!(!sends.wait_idle(std::time::Duration::from_millis(50)));
        assert!(started.elapsed() >= std::time::Duration::from_millis(50));
    }

    // @spec PLAT-MAC-004, PLAT-MAC-039
    #[test]
    fn a_send_queues_its_entry_while_open() {
        let mut list = queue(&[("b", "idle")]);
        let mut removed = Vec::new();
        let queued = queue_unless_closed(
            &mut list,
            &AtomicBool::new(false),
            entry("a", "idle"),
            |id| removed.push(id.to_string()),
        );
        assert!(queued);
        assert!(removed.is_empty());
        assert_eq!(
            sessions(&list),
            vec![("b".into(), "idle".into()), ("a".into(), "idle".into())]
        );
    }

    // @spec PLAT-MAC-039
    #[test]
    fn a_send_finishing_after_close_ends_its_alerter_and_removes_its_notification() {
        let stub = StubAlerter::new();
        let (e, pid) = stub.spawn_entry("a");
        let mut list = VecDeque::new();
        let mut removed = Vec::new();
        let queued = queue_unless_closed(&mut list, &AtomicBool::new(true), e, |id| {
            assert!(!is_running(pid), "alerter ended before the removal");
            removed.push(id.to_string());
        });
        assert!(!queued);
        assert!(list.is_empty());
        assert!(!is_running(pid));
        assert_eq!(removed, vec!["a".to_string()]);
    }

    // @spec PLAT-MAC-038
    #[test]
    fn a_send_after_ending_notifications_runs_no_alerter_and_leaves_nothing_pending() {
        let stub = StubAlerter::new();
        let platform = MacPlatform::with_alerter_binary(stub.binary());
        platform.end_notifications();
        platform.send_notification(
            "title", None, "message", "a", None, "Terminal", None, "idle",
        );
        // A send that went ahead would have run `--remove a` (its own
        // dismissal) to completion before spawning, so it would be logged.
        assert_eq!(stub.calls(), Vec::<String>::new(), "no alerter run at all");
        assert!(!platform.has_pending_notification("a", "idle"));
    }

    // @spec PLAT-MAC-037, PLAT-MAC-040
    #[test]
    fn ending_notifications_ends_a_real_pending_send_and_removes_its_notification() {
        let stub = StubAlerter::new();
        let platform = MacPlatform::with_alerter_binary(stub.binary());
        platform.send_notification(
            "title", None, "message", "a", None, "Terminal", None, "idle",
        );
        let pid = stub.wait_for_pid();
        assert!(platform.has_pending_notification("a", "idle"));
        assert!(is_running(pid));

        platform.end_notifications();

        assert!(!is_running(pid), "pending alerter ended");
        assert!(!platform.has_pending_notification("a", "idle"));
        let calls = stub.calls();
        assert_eq!(
            calls.iter().filter(|c| *c == "--remove a").count(),
            2,
            "the send's own dismissal, then the removal at exit: {calls:?}"
        );
        assert_eq!(calls.last().map(String::as_str), Some("--remove a"));
    }

    /// Run one send for session "a" on a platform whose removals wait, and run
    /// `meanwhile` while that send is in its own dismissal: begun, and not yet
    /// at its spawn. Returns the stand-in's runs once the send has returned.
    fn calls_of_a_send_interrupted_by(
        meanwhile: impl for<'s> FnOnce(&'s std::thread::Scope<'s, '_>, &'s MacPlatform),
    ) -> Vec<String> {
        let stub = StubAlerter::with_gated_remove();
        let platform = MacPlatform::with_alerter_binary(stub.binary())
            .with_limits(std::time::Duration::from_secs(30), EXIT_DEADLINE);
        std::thread::scope(|scope| {
            let platform = &platform;
            scope.spawn(move || {
                platform.send_notification(
                    "title", None, "message", "a", None, "Terminal", None, "idle",
                );
            });
            while stub.calls().is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            meanwhile(scope, platform);
            stub.open_gate();
        });
        assert!(!platform.has_pending_notification("a", "idle"));
        stub.calls()
    }

    // @spec PLAT-MAC-043
    #[test]
    fn a_late_dismissal_while_a_send_is_setting_up_stops_it_from_running_alerter() {
        let calls = calls_of_a_send_interrupted_by(|scope, platform| {
            let before = std::time::Instant::now();
            scope.spawn(move || platform.dismiss_notification_sent_before("a", before));
            // The dismissal holds this lock until it has run and been recorded,
            // so the send cannot reach its check first.
            while platform.send_times.try_lock().is_ok() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        assert_eq!(
            calls,
            vec!["--remove a".to_string(); 2],
            "the send's own dismissal and the late one, and no notification"
        );
    }

    // @spec PLAT-MAC-043
    #[test]
    fn a_dismissed_send_runs_no_alerter_even_when_a_newer_send_has_begun() {
        let calls = calls_of_a_send_interrupted_by(|_, platform| {
            let mut times = platform.send_times.lock().unwrap();
            times.dismiss_late("a", std::time::Instant::now(), || {});
            times.begin("a", std::time::Instant::now());
        });
        assert_eq!(calls, vec!["--remove a".to_string()]);
    }

    // @spec PLAT-MAC-041, PLAT-MAC-042
    #[test]
    fn the_removal_limit_and_exit_deadline_are_two_seconds() {
        assert_eq!(REMOVE_LIMIT, std::time::Duration::from_secs(2));
        assert_eq!(EXIT_DEADLINE, std::time::Duration::from_secs(2));
        let platform = MacPlatform::new(crate::tmux::NoopCommandRunner);
        assert_eq!(platform.remove_limit, REMOVE_LIMIT);
        assert_eq!(platform.exit_deadline, EXIT_DEADLINE);
    }

    // @spec PLAT-MAC-041
    #[test]
    fn a_removal_still_running_at_its_limit_is_ended_and_reported() {
        let stub = StubAlerter::with_hanging_remove();
        let started = std::time::Instant::now();
        let result = remove_group(&stub.binary(), "a", std::time::Duration::from_millis(500));
        let err = result.expect_err("a hung removal is reported");
        assert!(err.contains("timed out"), "{err}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let pid = stub.remove_pid().expect("the removal ran");
        assert!(!is_running(pid), "the hung removal was ended");
    }

    // @spec PLAT-MAC-041
    #[test]
    fn a_removal_that_succeeds_is_not_reported() {
        let stub = StubAlerter::new();
        assert_eq!(
            remove_group(&stub.binary(), "a", std::time::Duration::from_secs(5)),
            Ok(())
        );
        assert_eq!(stub.calls(), vec!["--remove a".to_string()]);
    }

    // @spec PLAT-MAC-028, PLAT-MAC-041
    #[test]
    fn a_dismissal_whose_removal_hangs_returns_at_the_limit() {
        let stub = StubAlerter::with_hanging_remove();
        let platform = MacPlatform::with_alerter_binary(stub.binary())
            .with_limits(std::time::Duration::from_millis(200), EXIT_DEADLINE);
        let (e, pid) = stub.spawn_entry("a");
        platform.pending.lock().unwrap().push_back(e);
        let started = std::time::Instant::now();
        platform.dismiss_notification("a");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        assert!(!is_running(pid), "the pending alerter was ended");
        let remove_pid = stub.remove_pid().expect("the removal ran");
        assert!(!is_running(remove_pid), "the hung removal was ended");
    }

    // @spec PLAT-MAC-037, PLAT-MAC-042
    #[test]
    fn ending_notifications_ends_every_alerter_then_removes_until_its_deadline() {
        let stub = StubAlerter::with_hanging_remove();
        let platform = MacPlatform::with_alerter_binary(stub.binary()).with_limits(
            std::time::Duration::from_secs(30),
            std::time::Duration::from_millis(300),
        );
        let (a, a_pid) = stub.spawn_entry("a");
        let (b, b_pid) = stub.spawn_entry("b");
        platform.pending.lock().unwrap().extend([a, b]);

        let started = std::time::Instant::now();
        platform.end_notifications();

        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "returned at the deadline, not the 30-second removal limit"
        );
        assert!(
            !is_running(a_pid) && !is_running(b_pid),
            "both alerters ended"
        );
        let removals: Vec<String> = stub
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("--remove"))
            .collect();
        assert_eq!(
            removals,
            vec!["--remove a".to_string()],
            "the first removal ran out the deadline; the second was skipped"
        );
        let remove_pid = stub.remove_pid().expect("the removal ran");
        assert!(!is_running(remove_pid), "the hung removal was ended");
    }

    // @spec PLAT-MAC-042
    #[test]
    fn ending_notifications_gives_up_on_a_held_queue_at_its_deadline() {
        let platform = MacPlatform::new(crate::tmux::NoopCommandRunner)
            .with_limits(REMOVE_LIMIT, std::time::Duration::from_millis(200));
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            let platform = &platform;
            scope.spawn(move || {
                let _list = platform.pending.lock().unwrap();
                held_tx.send(()).unwrap();
                let _ = done_rx.recv_timeout(std::time::Duration::from_secs(30));
            });
            held_rx.recv().unwrap();
            let started = std::time::Instant::now();
            platform.end_notifications();
            let elapsed = started.elapsed();
            done_tx.send(()).unwrap();
            assert!(
                elapsed >= std::time::Duration::from_millis(200),
                "{elapsed:?}"
            );
            assert!(elapsed < std::time::Duration::from_secs(5), "{elapsed:?}");
        });
        assert!(
            platform.closed.load(Ordering::SeqCst),
            "closed even without the lock"
        );
    }
}
