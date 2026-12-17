use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::sync::mpsc;

use crate::platform::Platform;
use crate::tmux::{CommandRunner, focus_tmux_pane, is_pane_focused};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// A notification that was recorded by `LinuxPlatform::new_recording()`.
/// Used in tests to inspect what send_notification would have sent.
#[derive(Debug, Clone)]
pub struct SentNotification {
    pub summary: String,
    pub body: String,
    pub app_name: String,
}

// ---------------------------------------------------------------------------
// Internal types
// ---------------------------------------------------------------------------

struct ActionEvent {
    pane_id: Option<String>,
    terminal_app: String,
}

// ---------------------------------------------------------------------------
// WM_CLASS mapping
// ---------------------------------------------------------------------------

/// Map a terminal app name to its X11 WM_CLASS string.
// @spec PLAT-LINUX-013
pub fn wm_class_for(app_name: &str) -> &str {
    match app_name {
        "Ghostty" => "ghostty",
        "Alacritty" => "Alacritty",
        "kitty" => "kitty",
        "WezTerm" => "org.wezfurlong.wezterm",
        "iTerm2" => "iTerm2",
        other => other,
    }
}

// ---------------------------------------------------------------------------
// Recording command runner wrapper
//
// Wraps an inner CommandRunner and mirrors all calls to a shared log so that
// LinuxPlatform can expose `recorded_commands()` to tests.
// ---------------------------------------------------------------------------

struct RecordingCommandRunner {
    inner: Box<dyn CommandRunner>,
    log: Arc<Mutex<Vec<(String, Vec<String>)>>>,
}

impl CommandRunner for RecordingCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        self.log.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        self.inner.run(program, args)
    }

    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        self.log.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        self.inner.run_with_output(program, args)
    }
}

// ---------------------------------------------------------------------------
// LinuxPlatform
// ---------------------------------------------------------------------------

/// The mode that determines what send_notification does.
enum NotificationMode {
    /// Real mode: dispatch via notify-rust D-Bus notifications.
    Real {
        pending_ids: Mutex<HashMap<String, u32>>,
        action_tx: mpsc::SyncSender<ActionEvent>,
        action_rx: Mutex<mpsc::Receiver<ActionEvent>>,
    },
    /// Recording mode: capture notifications for test inspection without D-Bus.
    Recording {
        sent: Mutex<Vec<SentNotification>>,
    },
}

pub struct LinuxPlatform {
    command_runner: Arc<dyn CommandRunner>,
    command_log: Arc<Mutex<Vec<(String, Vec<String>)>>>,
    mode: NotificationMode,
    prerequisite_warnings: Mutex<Vec<String>>,
}

impl LinuxPlatform {
    // -----------------------------------------------------------------------
    // Constructors
    // -----------------------------------------------------------------------

    /// Production constructor — uses real notify-rust D-Bus notifications.
    pub fn new(command_runner: impl CommandRunner + 'static) -> Self {
        let (tx, rx) = mpsc::sync_channel(256);
        let log = Arc::new(Mutex::new(Vec::new()));
        let wrapped = RecordingCommandRunner {
            inner: Box::new(command_runner),
            log: log.clone(),
        };
        Self {
            command_runner: Arc::new(wrapped),
            command_log: log,
            mode: NotificationMode::Real {
                pending_ids: Mutex::new(HashMap::new()),
                action_tx: tx,
                action_rx: Mutex::new(rx),
            },
            prerequisite_warnings: Mutex::new(Vec::new()),
        }
    }

    /// Test constructor that accepts a `Box<dyn CommandRunner>` and records all
    /// commands so they can be inspected via `recorded_commands()`.
    pub fn with_command_runner(command_runner: Box<dyn CommandRunner>) -> Self {
        let (tx, rx) = mpsc::sync_channel(256);
        let log = Arc::new(Mutex::new(Vec::new()));
        let wrapped = RecordingCommandRunner {
            inner: command_runner,
            log: log.clone(),
        };
        Self {
            command_runner: Arc::new(wrapped),
            command_log: log,
            mode: NotificationMode::Real {
                pending_ids: Mutex::new(HashMap::new()),
                action_tx: tx,
                action_rx: Mutex::new(rx),
            },
            prerequisite_warnings: Mutex::new(Vec::new()),
        }
    }

    /// Test constructor for notification content tests. Uses a recording sink
    /// instead of D-Bus so tests can inspect what was sent without a display.
    // @spec PLAT-LINUX-021
    pub fn new_recording() -> Self {
        let log = Arc::new(Mutex::new(Vec::new()));
        let wrapped = RecordingCommandRunner {
            inner: Box::new(crate::tmux::NoopCommandRunner),
            log: log.clone(),
        };
        Self {
            command_runner: Arc::new(wrapped),
            command_log: log,
            mode: NotificationMode::Recording {
                sent: Mutex::new(Vec::new()),
            },
            prerequisite_warnings: Mutex::new(Vec::new()),
        }
    }

    // -----------------------------------------------------------------------
    // Test-seam methods
    // -----------------------------------------------------------------------

    /// Return and clear all commands recorded since construction (or last drain).
    pub fn recorded_commands(&self) -> Vec<(String, Vec<String>)> {
        let mut log = self.command_log.lock().unwrap();
        std::mem::take(&mut *log)
    }

    /// Return and clear all prerequisite warnings recorded by `check_prerequisites`.
    pub fn drain_prerequisite_warnings(&self) -> Vec<String> {
        let mut w = self.prerequisite_warnings.lock().unwrap();
        std::mem::take(&mut *w)
    }

    /// Return and clear all notifications recorded in recording mode.
    pub fn drain_sent_notifications(&self) -> Vec<SentNotification> {
        match &self.mode {
            NotificationMode::Recording { sent } => {
                let mut guard = sent.lock().unwrap();
                std::mem::take(&mut *guard)
            }
            NotificationMode::Real { .. } => Vec::new(),
        }
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    /// Activate a terminal window via xdotool using its WM_CLASS.
    /// Returns the window ID that was activated, or an error.
    // @spec PLAT-LINUX-011, PLAT-LINUX-012
    fn activate_window(&self, app_name: &str) -> Result<String, std::io::Error> {
        let wm_class = wm_class_for(app_name);
        let output = self
            .command_runner
            .run_with_output("xdotool", &["search", "--class", wm_class])?;

        if !output.status.success() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("xdotool search --class {} failed", wm_class),
            ));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let window_id = stdout.lines().next().unwrap_or("").trim().to_string();

        if window_id.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no window found with WM_CLASS '{}'", wm_class),
            ));
        }

        self.command_runner
            .run("xdotool", &["windowactivate", &window_id])?;

        Ok(window_id)
    }

    /// Check whether the terminal app is the currently active window.
    /// Uses `xdotool getactivewindow` then `xdotool getwindowclassname <id>`.
    // @spec PLAT-LINUX-014
    fn is_terminal_frontmost(&self, terminal_app: &str) -> bool {
        let expected_class = wm_class_for(terminal_app);

        let win_output = match self
            .command_runner
            .run_with_output("xdotool", &["getactivewindow"])
        {
            Ok(o) => o,
            Err(_) => return false,
        };

        if !win_output.status.success() {
            return false;
        }

        let window_id = String::from_utf8_lossy(&win_output.stdout)
            .trim()
            .to_string();
        if window_id.is_empty() {
            return false;
        }

        let class_output = match self
            .command_runner
            .run_with_output("xdotool", &["getwindowclassname", &window_id])
        {
            Ok(o) => o,
            Err(_) => return false,
        };

        if !class_output.status.success() {
            return false;
        }

        let actual_class = String::from_utf8_lossy(&class_output.stdout)
            .trim()
            .to_string();

        actual_class == expected_class
    }

    /// Count the number of windows for a terminal app via `xdotool search --class`.
    // @spec PLAT-LINUX-015
    fn window_count(&self, terminal_app: &str) -> usize {
        let wm_class = wm_class_for(terminal_app);
        let output = match self
            .command_runner
            .run_with_output("xdotool", &["search", "--class", wm_class])
        {
            Ok(o) => o,
            Err(_) => return 0,
        };

        if !output.status.success() {
            return 0;
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout.lines().filter(|l| !l.trim().is_empty()).count()
    }

    /// Send a real notification via notify-rust. Only called when in Real mode.
    // @spec PLAT-LINUX-001, PLAT-LINUX-002, PLAT-LINUX-003, PLAT-LINUX-004, PLAT-LINUX-005, PLAT-LINUX-006, PLAT-LINUX-007
    fn send_real_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        sound: Option<&str>,
        pending_ids: &Mutex<HashMap<String, u32>>,
        action_tx: &mpsc::SyncSender<ActionEvent>,
    ) {
        use notify_rust::Notification;

        // Look up prior notification ID for this session to replace it.
        let prior_id: Option<u32> = {
            let ids = pending_ids.lock().unwrap_or_else(|e| {
                eprintln!("[botsignal] Recovered poisoned mutex in send_notification (pending_ids)");
                e.into_inner()
            });
            ids.get(session_id).copied()
        };

        let body = match subtitle {
            Some(sub) => format!("{}\n{}", sub, message),
            None => message.to_string(),
        };

        eprintln!(
            "[botsignal] Sending Linux notification: title={:?}, pane={:?}, terminal={:?}, session={:?}",
            title, pane_id, terminal_app, session_id
        );

        let mut notification = Notification::new();
        notification
            .summary(title)
            .body(&body)
            .appname("botsignal")
            .action("focus", "Focus");
        if let Some(icon_path) = crate::icon::ensure_icon_on_disk() {
            notification.icon(icon_path.to_str().unwrap_or_default());
        }
        if let Some(s) = sound {
            if s == "none" {
                notification.hint(notify_rust::Hint::SuppressSound(true));
            } else if s.starts_with('/') {
                notification.hint(notify_rust::Hint::SoundFile(s.to_string()));
            } else if s == "default" {
                notification.hint(notify_rust::Hint::SoundName("message-new-instant".to_string()));
            } else {
                notification.hint(notify_rust::Hint::SoundName(s.to_string()));
            }
        }

        // Replace the prior notification for this session if one exists.
        if let Some(id) = prior_id {
            notification.id(id);
        }

        match notification.show() {
            Ok(handle) => {
                let id = handle.id();
                eprintln!("[botsignal] Linux notification sent, D-Bus ID={}", id);

                // Store the notification ID (new or replaced).
                {
                    let mut ids = pending_ids.lock().unwrap_or_else(|e| {
                        eprintln!("[botsignal] Recovered poisoned mutex storing notification ID");
                        e.into_inner()
                    });
                    ids.insert(session_id.to_string(), id);
                }

                // Spawn a thread to wait for action (click) and forward to channel.
                let tx = action_tx.clone();
                let pane_id_owned = pane_id.map(|s| s.to_string());
                let terminal_app_owned = terminal_app.to_string();

                std::thread::spawn(move || {
                    handle.wait_for_action(|action| {
                        if action == "focus" {
                            let _ = tx.try_send(ActionEvent {
                                pane_id: pane_id_owned.clone(),
                                terminal_app: terminal_app_owned.clone(),
                            });
                        }
                    });
                });
            }
            Err(e) => {
                eprintln!("[botsignal] Failed to send Linux notification: {:?}", e);
            }
        }
    }
}

impl Platform for LinuxPlatform {
    // @spec PLAT-LINUX-020, PLAT-LINUX-022
    fn check_prerequisites(&self) {
        match self.command_runner.run("which", &["xdotool"]) {
            Ok(_) => {
                tracing::debug!("xdotool found in PATH");
            }
            Err(_) => {
                let msg = "xdotool not found in PATH — terminal activation and window focusing will not work. Install xdotool to enable click-to-focus.".to_string();
                eprintln!("[botsignal] WARNING: {}", msg);
                tracing::warn!("{}", msg);
                self.prerequisite_warnings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(msg);
            }
        }
    }

    // @spec NOTIF-012, NOTIF-013
    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        sound: Option<&str>,
    ) {
        match &self.mode {
            NotificationMode::Recording { sent } => {
                let body = match subtitle {
                    Some(sub) => format!("{}\n{}", sub, message),
                    None => message.to_string(),
                };
                let notification = SentNotification {
                    summary: title.to_string(),
                    body,
                    app_name: "botsignal".to_string(),
                };
                sent.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(notification);
            }
            NotificationMode::Real {
                pending_ids,
                action_tx,
                ..
            } => {
                self.send_real_notification(
                    title,
                    subtitle,
                    message,
                    session_id,
                    pane_id,
                    terminal_app,
                    sound,
                    pending_ids,
                    action_tx,
                );
            }
        }
    }

    // @spec PLAT-LINUX-008, PLAT-LINUX-009, NOTIF-021
    fn run_poll_loop(&self) {
        match &self.mode {
            NotificationMode::Recording { .. } => {
                // Nothing to poll in recording mode.
            }
            NotificationMode::Real { action_rx, .. } => {
                loop {
                    let event_opt = {
                        let rx = action_rx.lock().unwrap_or_else(|e| e.into_inner());
                        match rx.try_recv() {
                            Ok(event) => Some(Some(event)),
                            Err(mpsc::TryRecvError::Empty) => Some(None),
                            Err(mpsc::TryRecvError::Disconnected) => None,
                        }
                    };

                    match event_opt {
                        None => break,
                        Some(None) => {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        Some(Some(event)) => {
                            // Check if already focused before activating.
                            if self.should_suppress_notification(
                                event.pane_id.as_deref(),
                                &event.terminal_app,
                            ) {
                                tracing::info!(
                                    terminal = %event.terminal_app,
                                    pane = ?event.pane_id,
                                    "Click focus skipped — pane is already focused"
                                );
                                continue;
                            }

                            // Activate the terminal window.
                            if let Err(e) = self.activate_window(&event.terminal_app) {
                                eprintln!(
                                    "[botsignal] Failed to activate terminal '{}': {}",
                                    event.terminal_app, e
                                );
                            }

                            // Focus the tmux pane if present.
                            if let Some(ref pane_id) = event.pane_id {
                                if let Err(e) =
                                    focus_tmux_pane(pane_id, &*self.command_runner)
                                {
                                    eprintln!(
                                        "[botsignal] Failed to focus tmux pane '{}': {}",
                                        pane_id, e
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // @spec PLAT-LINUX-016
    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error> {
        self.activate_window(app_name)?;
        focus_tmux_pane(pane_id, &*self.command_runner)
    }

    // @spec PLAT-LINUX-018, PLAT-LINUX-019, NOTIF-015, NOTIF-016, NOTIF-017
    fn should_suppress_notification(
        &self,
        tmux_pane: Option<&str>,
        terminal_app: &str,
    ) -> bool {
        match tmux_pane {
            Some(pane_id) => {
                // Check tmux pane focus first (fast, no xdotool needed if pane not focused).
                if !is_pane_focused(pane_id, &*self.command_runner) {
                    return false;
                }
                // Pane is focused — also check terminal is frontmost.
                self.is_terminal_frontmost(terminal_app)
            }
            None => {
                // Non-tmux: terminal must be frontmost and have exactly one window.
                if !self.is_terminal_frontmost(terminal_app) {
                    return false;
                }
                self.window_count(terminal_app) == 1
            }
        }
    }
}
