use std::collections::HashMap;
use std::process::Command;

/// Validate that a tmux pane ID matches the expected `%<digits>` pattern.
/// Returns an error if the format is invalid.
pub fn validate_pane_id(pane_id: &str) -> Result<(), std::io::Error> {
    if pane_id.starts_with('%')
        && pane_id.len() > 1
        && pane_id[1..].chars().all(|c| c.is_ascii_digit())
    {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "invalid tmux pane ID '{}': expected format %<digits>",
                pane_id
            ),
        ))
    }
}

/// Validate that an app name is safe to pass to `open -a`.
/// Rejects empty names and names starting with `-` (which could be interpreted as flags).
pub fn validate_app_name(app_name: &str) -> Result<(), std::io::Error> {
    if app_name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "app name cannot be empty",
        ));
    }
    if app_name.starts_with('-') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("app name '{}' must not start with '-'", app_name),
        ));
    }
    Ok(())
}

/// Resolved tmux context for a pane (session name and optional window name).
#[derive(Debug, Clone)]
pub struct TmuxContext {
    pub session_name: String,
    pub window_name: String,
}

/// Resolve the tmux session name and window name for a given pane ID.
/// Returns `None` if tmux is unavailable, the command fails, or the pane ID is invalid.
pub fn resolve_tmux_context(pane_id: &str) -> Option<TmuxContext> {
    if validate_pane_id(pane_id).is_err() {
        return None;
    }
    let output = Command::new("tmux")
        .args([
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{session_name} #{window_name}",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    let (session_name, window_name) = trimmed.split_once(' ')?;

    if session_name.is_empty() {
        return None;
    }

    Some(TmuxContext {
        session_name: session_name.to_string(),
        window_name: window_name.to_string(),
    })
}

/// Build a map from pane shell PID to pane ID for all tmux panes.
/// A Claude process whose parent PID matches a pane's shell PID is running in that pane.
/// Returns an empty map if tmux is not available.
pub fn build_pane_pid_map() -> HashMap<u32, String> {
    let output = match Command::new("tmux")
        .args(["list-panes", "-a", "-F", "#{pane_id} #{pane_pid}"])
        .output()
    {
        Ok(o) => o,
        Err(_) => return HashMap::new(),
    };

    if !output.status.success() {
        return HashMap::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let (pane_id, pid_str) = line.split_once(' ')?;
            let pid: u32 = pid_str.parse().ok()?;
            Some((pid, pane_id.to_string()))
        })
        .collect()
}

/// Trait for running shell commands, mockable in tests.
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error>;
    fn run_with_output(&self, program: &str, args: &[&str]) -> Result<std::process::Output, std::io::Error>;
}

/// Trait for native macOS app activation, mockable in tests.
pub trait NativeAppActivator: Send + Sync {
    /// Find a running app by name and return its PID, or None if not running.
    fn find_app(&self, app_name: &str) -> Option<i32>;
    /// Raise the frontmost window of an app by PID using Accessibility APIs (no click).
    fn raise_window(&self, pid: i32);
    /// Simulate a click on the window title bar to restore first-responder status.
    fn click_titlebar(&self, pid: i32);
    /// Return the number of windows for the app with the given PID.
    fn window_count(&self, pid: i32) -> usize;
    /// Return the PID of the currently frontmost (active) application, or None.
    fn frontmost_pid(&self) -> Option<i32>;
}

/// Real implementation that calls macOS native APIs.
pub struct RealNativeAppActivator;

impl NativeAppActivator for RealNativeAppActivator {
    fn find_app(&self, app_name: &str) -> Option<i32> {
        find_app_pid(app_name)
    }
    fn raise_window(&self, pid: i32) {
        ax_raise_window(pid);
    }
    fn click_titlebar(&self, pid: i32) {
        ax_click_titlebar(pid);
    }
    fn window_count(&self, pid: i32) -> usize {
        ax_window_count(pid)
    }
    fn frontmost_pid(&self) -> Option<i32> {
        frontmost_pid()
    }
}

/// No-op activator that never finds any app (for tests).
pub struct NoopNativeAppActivator;

impl NativeAppActivator for NoopNativeAppActivator {
    fn find_app(&self, _app_name: &str) -> Option<i32> {
        None
    }
    fn raise_window(&self, _pid: i32) {}
    fn click_titlebar(&self, _pid: i32) {}
    fn window_count(&self, _pid: i32) -> usize {
        0
    }
    fn frontmost_pid(&self) -> Option<i32> {
        None
    }
}

/// Mock activator that pretends the app is found with a given PID (for tests).
pub struct MockNativeAppActivator {
    pub pid: i32,
}

impl NativeAppActivator for MockNativeAppActivator {
    fn find_app(&self, _app_name: &str) -> Option<i32> {
        Some(self.pid)
    }
    fn raise_window(&self, _pid: i32) {}
    fn click_titlebar(&self, _pid: i32) {}
    fn window_count(&self, _pid: i32) -> usize {
        1
    }
    fn frontmost_pid(&self) -> Option<i32> {
        Some(self.pid)
    }
}

/// Real command runner that executes via std::process::Command.
pub struct RealCommandRunner;

impl CommandRunner for RealCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        let status = Command::new(program).args(args).status()?;
        if !status.success() {
            return Err(std::io::Error::other(
                format!("{} {:?} failed", program, args),
            ));
        }
        Ok(())
    }

    fn run_with_output(&self, program: &str, args: &[&str]) -> Result<std::process::Output, std::io::Error> {
        Command::new(program).args(args).output()
    }
}

/// No-op command runner that does nothing (for tests).
pub struct NoopCommandRunner;

impl CommandRunner for NoopCommandRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn run_with_output(&self, _program: &str, _args: &[&str]) -> Result<std::process::Output, std::io::Error> {
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

/// Focus a specific tmux pane by switching to its session, selecting its window, then the pane.
/// Runs `tmux switch-client -t <pane_id>`, `tmux select-window -t <pane_id>`,
/// and `tmux select-pane -t <pane_id>`.
/// Returns an error if the pane ID format is invalid.
pub fn focus_tmux_pane(pane_id: &str, runner: &dyn CommandRunner) -> Result<(), std::io::Error> {
    validate_pane_id(pane_id)?;
    // switch-client changes the current client to the session containing the target pane
    runner.run("tmux", &["switch-client", "-t", pane_id])?;
    runner.run("tmux", &["select-window", "-t", pane_id])?;
    runner.run("tmux", &["select-pane", "-t", pane_id])?;
    Ok(())
}

/// Activate (bring to foreground) a terminal application by name.
/// Uses native macOS APIs (NSRunningApplication + AXUIElement) for instant
/// keyboard focus. Falls back to `open -a` if the app isn't found via native API.
/// Returns an error if the app name is invalid.
pub fn activate_terminal(
    app_name: &str,
    runner: &dyn CommandRunner,
    activator: &dyn NativeAppActivator,
    frontmost_pid: Option<i32>,
) -> Result<(), std::io::Error> {
    validate_app_name(app_name)?;
    if let Some(pid) = activator.find_app(app_name) {
        let was_active = frontmost_pid == Some(pid);

        let t1 = std::time::Instant::now();
        activator.raise_window(pid);
        tracing::debug!("ax_raise_window took {:?}", t1.elapsed());

        // open -a handles desktop/Space switching
        if let Err(e) = runner.run("open", &["-a", app_name]) {
            tracing::debug!("open -a {app_name} failed: {e}");
        }

        // Only click title bar if terminal was already active on this Space.
        // The click restores first-responder which AX APIs don't handle when
        // the app is already frontmost. When switching Spaces, open -a
        // activates the app fresh and the click is unnecessary (and would
        // land on the wrong window before the Space transition completes).
        if was_active {
            tracing::debug!("App was already active, clicking title bar for first-responder");
            activator.click_titlebar(pid);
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

/// Check if this process has Accessibility permissions, prompting the user if not.
/// Should be called once at startup.
pub fn check_accessibility_permissions() {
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
/// Returns None if accessibility is not trusted, the app element can't be
/// created, or no window is found. The returned refs are +1 retained and
/// released automatically when AXAppWindow is dropped.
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

/// Use the Accessibility API to raise the frontmost window of an app,
/// giving it keyboard focus. Sets kAXFrontmostAttribute on the app and
/// kAXMainAttribute on the window to ensure keyboard focus is restored
/// even when the app is already the frontmost application.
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
        let raise_err =
            AXUIElementPerformAction(aw.window_ref as _, action.as_concrete_TypeRef());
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

/// Check whether a tmux pane is fully focused: session attached, window active, pane active.
/// Returns false on any error (fail-open).
pub fn is_pane_focused(pane_id: &str, runner: &dyn CommandRunner) -> bool {
    if validate_pane_id(pane_id).is_err() {
        return false;
    }
    let output = match runner.run_with_output(
        "tmux",
        &[
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{session_attached} #{window_active} #{pane_active}",
        ],
    ) {
        Ok(o) => o,
        Err(_) => return false,
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = stdout.split_whitespace().collect();
    parts.len() == 3 && parts[0] == "1" && parts[1] == "1" && parts[2] == "1"
}

/// Determine whether a desktop notification should be suppressed because the user
/// is already looking at the relevant pane/window.
///
/// For tmux sessions (`tmux_pane` is `Some`): suppress when the pane is fully focused
/// AND the terminal app is the frontmost application.
///
/// For non-tmux sessions (`tmux_pane` is `None`): suppress when the terminal app is
/// frontmost AND has exactly one window.
pub fn should_suppress_notification(
    tmux_pane: Option<&str>,
    terminal_app: &str,
    runner: &dyn CommandRunner,
    activator: &dyn NativeAppActivator,
    frontmost_pid: Option<i32>,
) -> bool {
    // Check if the terminal app is frontmost
    let terminal_pid = match activator.find_app(terminal_app) {
        Some(pid) => pid,
        None => return false,
    };
    let is_frontmost = frontmost_pid == Some(terminal_pid);
    if !is_frontmost {
        return false;
    }

    match tmux_pane {
        Some(pane_id) => {
            // Tmux session: pane must be fully focused AND terminal frontmost
            is_pane_focused(pane_id, runner)
        }
        None => {
            // Non-tmux session: terminal must be frontmost with exactly one window
            activator.window_count(terminal_pid) == 1
        }
    }
}

/// Query the number of windows for an app by PID using the Accessibility API.
/// Returns 0 on failure.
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
        let err = AXUIElementCopyAttributeValue(
            app_ref,
            attr.as_concrete_TypeRef(),
            &mut windows_ref,
        );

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

/// Return the PID of the currently frontmost (active) application, or None.
pub fn frontmost_pid() -> Option<i32> {
    let workspace = unsafe { objc2_app_kit::NSWorkspace::sharedWorkspace() };
    let app = unsafe { workspace.frontmostApplication() }?;
    Some(unsafe { app.processIdentifier() })
}

/// Find the frontmost window of an app by PID and click its title bar.
fn ax_click_titlebar(pid: i32) {
    if let Some(aw) = ax_get_app_and_window(pid) {
        click_window_titlebar(aw.window_ref as _);
    }
}

/// Synthesize a mouse click on the title bar of a window to restore keyboard focus.
/// Saves and restores the mouse cursor position so the user's cursor isn't displaced.
/// Gets the window position via AXUIElement, then posts CGEvent mouse down/up
/// at the title bar area (avoids interacting with terminal content).
fn click_window_titlebar(window_ref: accessibility_sys::AXUIElementRef) {
    use accessibility_sys::{
        kAXCloseButtonAttribute, kAXPositionAttribute, kAXSizeAttribute, kAXValueTypeCGPoint,
        kAXValueTypeCGSize, AXUIElementCopyAttributeValue, AXValueGetValue,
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
    /// Returns the screen-space Y coordinate of the title bar center, or None if unavailable.
    unsafe fn title_bar_center_y(
        window_ref: accessibility_sys::AXUIElementRef,
    ) -> Option<f64> {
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
        tracing::debug!(
            "Saved mouse position: ({}, {})",
            saved_pos.x,
            saved_pos.y
        );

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
        let pos_err = AXUIElementCopyAttributeValue(
            window_ref,
            pos_attr.as_concrete_TypeRef(),
            &mut pos_ref,
        );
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
        let click_y = title_bar_center_y(window_ref)
            .unwrap_or(position.y + FALLBACK_TITLE_BAR_CENTER_Y);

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

