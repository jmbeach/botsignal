//! Measures the memory a transcript read holds. The counter covers the whole
//! process, so this file has a single test.

use botsignal::process_discovery::{read_last_lines, read_last_message_uuid};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every call is passed to `System` unchanged; only counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), SeqCst) + layout.size();
        PEAK.fetch_max(held, SeqCst);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), SeqCst);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The most memory held at once by `read`, beyond what was held before it.
fn peak_during(read: impl FnOnce()) -> usize {
    let before = HELD.load(SeqCst);
    PEAK.store(before, SeqCst);
    read();
    PEAK.load(SeqCst) - before
}

// @spec TRANS-014
#[test]
fn reading_a_long_transcript_does_not_hold_it_in_memory() {
    const FILE: usize = 16 * 1024 * 1024;
    const LIMIT: usize = 1024 * 1024;

    // No message and no uuid, so both readers go through the whole file.
    let entry = format!("{{\"type\":\"system\",\"pad\":\"{}\"}}\n", "x".repeat(1000));
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(entry.repeat(FILE / entry.len()).as_bytes())
        .unwrap();
    let path = file.path().to_str().unwrap();

    let preview = peak_during(|| assert_eq!(read_last_lines(file.path()), Some(vec![])));
    let uuid = peak_during(|| assert_eq!(read_last_message_uuid(path), Ok(None)));

    assert!(preview < LIMIT, "the preview read held {preview} bytes");
    assert!(uuid < LIMIT, "the uuid read held {uuid} bytes");
}
