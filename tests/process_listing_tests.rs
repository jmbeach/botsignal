//! Telling a failed process listing from one with no Claude in it.
//!
//! sysinfo reports no error. When it cannot read the process table it leaves its
//! process map empty, which is also the state of a `System` never refreshed.

use botsignal::process_discovery::{claude_processes_in, list_for_startup};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use sysinfo::{Pid, ProcessesToUpdate, System};

/// A listing holding only the given processes.
fn listing_of(pids: &[Pid]) -> System {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::Some(pids), true);
    assert_eq!(sys.processes().len(), pids.len());
    sys
}

fn current_process() -> Pid {
    sysinfo::get_current_pid().unwrap()
}

struct Buffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The debug log lines emitted while enumerating the listing.
fn log_of_enumerating(sys: &System) -> Vec<String> {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let writer = bytes.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || Buffer(writer.clone()))
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || claude_processes_in(sys));
    let bytes = bytes.lock().unwrap();
    String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::to_string)
        .collect()
}

// @spec DISC-030, DISC-031
#[test]
fn an_empty_listing_failed() {
    assert!(claude_processes_in(&System::new()).is_none());
}

// @spec DISC-030
#[test]
fn a_listing_without_the_current_process_failed() {
    // Runs until its stdin closes.
    let mut other = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let listing = listing_of(&[Pid::from_u32(other.id())]);
    drop(other.stdin.take());
    other.wait().unwrap();

    assert!(claude_processes_in(&listing).is_none());
}

// @spec DISC-030, DISC-031, REAP-015
#[test]
fn a_listing_with_no_claude_in_it_succeeded() {
    let listing = listing_of(&[current_process()]);
    let found = claude_processes_in(&listing).expect("reported as failed");
    assert!(found.is_empty(), "{found:?}");

    let log = log_of_enumerating(&listing);
    assert_eq!(log.len(), 1, "{log:#?}");
    assert!(log[0].contains("DEBUG"), "{log:#?}");
    assert!(log[0].contains("no claude processes found"), "{log:#?}");
}

// @spec DISC-032
#[test]
fn a_failed_listing_logs_one_debug_line_and_nothing_else() {
    let log = log_of_enumerating(&System::new());
    assert_eq!(log.len(), 1, "{log:#?}");
    assert!(log[0].contains("DEBUG"), "{log:#?}");
    assert!(
        log[0].contains("process table could not be read"),
        "{log:#?}"
    );
}

/// Startup's listing when the first `failures` attempts fail, and how many
/// attempts it made.
fn startup_listing_after(failures: usize) -> (bool, usize) {
    let mut attempts = 0;
    let listing = list_for_startup(|| {
        attempts += 1;
        (attempts > failures).then(Vec::new)
    });
    (listing.is_some(), attempts)
}

// @spec DISC-033
#[test]
fn startup_lists_again_until_a_listing_succeeds() {
    assert_eq!(startup_listing_after(0), (true, 1));
    assert_eq!(startup_listing_after(1), (true, 2));
    assert_eq!(startup_listing_after(2), (true, 3));
}

// @spec DISC-033
#[test]
fn startup_gives_up_after_three_failed_listings() {
    assert_eq!(startup_listing_after(usize::MAX), (false, 3));
}
