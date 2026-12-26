//! How the preview and uuid readers go through a transcript: which bytes they
//! read, and what they answer when a read fails.

use botsignal::process_discovery::{newest_messages, newest_uuid};
use serde_json::{Value, json};
use std::io::{self, Read, Seek, SeekFrom};

const BLOCK: usize = 128 * 1024;

fn message(i: usize) -> Value {
    json!({"type": "user", "uuid": format!("uuid-{i}"), "message": {"content": format!("message {i}")}})
}

fn line(entry: &Value) -> Vec<u8> {
    format!("{entry}\n").into_bytes()
}

/// A line of exactly `size` bytes, newline included, with no message or uuid.
fn filler(size: usize) -> Vec<u8> {
    let empty = line(&json!({"type": "system", "pad": ""})).len();
    let filled = line(&json!({"type": "system", "pad": "x".repeat(size - empty)}));
    assert_eq!(filled.len(), size);
    filled
}

/// What happens to a read that starts before a chosen offset.
#[derive(Clone, Copy)]
enum Fault {
    Error,
    EndOfFile,
}

/// An in-memory transcript that records which bytes were read.
struct Probe {
    data: Vec<u8>,
    pos: usize,
    lowest_read: usize,
    bytes_read: usize,
    fault: Option<(usize, Fault)>,
    failed: bool,
}

impl Probe {
    fn new(data: Vec<u8>) -> Self {
        Probe {
            pos: 0,
            lowest_read: data.len(),
            bytes_read: 0,
            fault: None,
            failed: false,
            data,
        }
    }

    /// Every read that starts before the last block fails.
    fn failing_after_first_block(data: Vec<u8>, fault: Fault) -> Self {
        let edge = data.len() - BLOCK;
        Probe {
            fault: Some((edge, fault)),
            ..Probe::new(data)
        }
    }

    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn preview(&mut self) -> Vec<Value> {
        let len = self.len();
        let (messages, outcome) = newest_messages(self, len);
        outcome.expect("no read should fail");
        messages.expect("a read that works should give a list")
    }

    fn uuid(&mut self) -> Option<String> {
        let len = self.len();
        newest_uuid(self, len).expect("no read should fail")
    }

    /// Checks that the read covered the last `blocks` blocks, each once.
    fn assert_read_last_blocks(&self, blocks: usize) {
        let from = self.data.len().saturating_sub(blocks * BLOCK);
        assert_eq!(self.lowest_read, from, "how far back the read went");
        assert_eq!(
            self.bytes_read,
            self.data.len() - from,
            "each byte should be read once"
        );
    }
}

impl Read for Probe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        assert!(!self.failed, "read again after a failed read");
        match self.fault {
            Some((edge, Fault::Error)) if self.pos < edge => {
                self.failed = true;
                return Err(io::Error::other("injected read failure"));
            }
            Some((edge, Fault::EndOfFile)) if self.pos < edge => return Ok(0),
            _ => {}
        }
        let rest = &self.data[self.pos.min(self.data.len())..];
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        if n > 0 {
            self.lowest_read = self.lowest_read.min(self.pos);
        }
        self.pos += n;
        self.bytes_read += n;
        Ok(n)
    }
}

impl Seek for Probe {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::End(n) => self.data.len() as i64 + n,
            SeekFrom::Current(n) => self.pos as i64 + n,
        };
        self.pos = usize::try_from(pos).map_err(io::Error::other)?;
        Ok(self.pos as u64)
    }
}

// ---------------------------------------------------------------------------
// How much is read
// ---------------------------------------------------------------------------

// @spec TRANS-013
#[test]
fn reads_one_block_when_it_holds_the_answer() {
    let mut data = filler(8 * BLOCK);
    for i in 0..6 {
        data.extend(line(&message(i)));
    }

    let mut probe = Probe::new(data.clone());
    assert_eq!(probe.preview(), (1..6).map(message).collect::<Vec<_>>());
    probe.assert_read_last_blocks(1);

    let mut probe = Probe::new(data);
    assert_eq!(probe.uuid().as_deref(), Some("uuid-5"));
    probe.assert_read_last_blocks(1);
}

// @spec TRANS-001, TRANS-006, TRANS-013
#[test]
fn widens_until_the_answer_is_complete_and_no_further() {
    // Each message is followed by three quarters of a block of filler, so the
    // newest is in the first block and the fifth newest is in the fourth.
    let mut data = filler(4 * BLOCK);
    for i in 0..7 {
        data.extend(line(&message(i)));
        data.extend(filler(BLOCK * 3 / 4));
    }
    let mut probe = Probe::new(data);
    assert_eq!(probe.preview(), (2..7).map(message).collect::<Vec<_>>());
    probe.assert_read_last_blocks(4);

    let mut data = filler(4 * BLOCK);
    data.extend(line(&message(0)));
    data.extend(filler(BLOCK * 5 / 2));
    let mut probe = Probe::new(data);
    assert_eq!(probe.uuid().as_deref(), Some("uuid-0"));
    probe.assert_read_last_blocks(3);
}

// @spec TRANS-002, TRANS-007, TRANS-013
#[test]
fn reads_back_to_the_start_once_when_there_is_no_full_answer() {
    let mut data = line(&message(0));
    data.extend(filler(BLOCK * 5 / 2));
    let mut probe = Probe::new(data);
    assert_eq!(probe.preview(), vec![message(0)]);
    probe.assert_read_last_blocks(3);

    let mut probe = Probe::new(filler(BLOCK * 5 / 2));
    assert_eq!(probe.uuid(), None);
    probe.assert_read_last_blocks(3);
}

// @spec TRANS-013
#[test]
fn a_line_beginning_at_a_block_edge_takes_at_most_one_more_block() {
    let messages: Vec<u8> = (0..5).flat_map(|i| line(&message(i))).collect();
    let mut data = filler(8 * BLOCK);
    let padding = BLOCK - messages.len();
    data.extend(messages);
    data.extend(filler(padding));

    let mut probe = Probe::new(data);
    assert_eq!(probe.preview(), (0..5).map(message).collect::<Vec<_>>());
    assert!(
        probe.bytes_read <= 2 * BLOCK,
        "read {} bytes",
        probe.bytes_read
    );
}

// ---------------------------------------------------------------------------
// Lines that cross a block edge
// ---------------------------------------------------------------------------

// @spec TRANS-017
#[test]
fn a_line_spanning_blocks_is_read_whole() {
    // Two-byte characters, at both alignments, so an edge falls inside one.
    for padding in [64, 65] {
        let long = json!({
            "type": "assistant",
            "uuid": "long",
            "message": {"content": "é".repeat(BLOCK * 3 / 2)},
        });
        let mut data = line(&message(0));
        data.extend(line(&long));
        data.extend(filler(padding));

        assert_eq!(
            Probe::new(data.clone()).preview(),
            vec![message(0), long],
            "padding {padding}"
        );
        assert_eq!(Probe::new(data).uuid().as_deref(), Some("long"));
    }
}

/// One broken line whose part inside the last block would, on its own, parse
/// as `message(9)`. `newer` follows it.
fn line_with_a_misleading_end(newer: &[u8]) -> Vec<u8> {
    let tail = line(&message(9));
    let mut data = line(&message(0));
    data.extend("x".repeat(BLOCK).into_bytes());
    let padding = BLOCK - tail.len() - newer.len();
    data.extend(tail);
    data.extend(filler(padding));
    data.extend(newer);
    data
}

// @spec TRANS-017
#[test]
fn the_end_of_a_cut_line_is_not_taken_for_an_entry() {
    let data = line_with_a_misleading_end(b"");
    assert_eq!(Probe::new(data.clone()).preview(), vec![message(0)]);
    assert_eq!(Probe::new(data).uuid().as_deref(), Some("uuid-0"));
}

// ---------------------------------------------------------------------------
// Reads that fail, and files that change during the read
// ---------------------------------------------------------------------------

// @spec TRANS-019
#[test]
fn a_failed_read_returns_the_messages_found_so_far() {
    let newer: Vec<u8> = [line(&message(1)), line(&message(2))].concat();
    for fault in [Fault::Error, Fault::EndOfFile] {
        let data = line_with_a_misleading_end(&newer);
        let mut probe = Probe::failing_after_first_block(data, fault);
        let len = probe.len();
        let (messages, outcome) = newest_messages(&mut probe, len);
        assert_eq!(messages, Some(vec![message(1), message(2)]));
        assert!(outcome.is_err(), "the failure should be passed on");
    }
}

// @spec TRANS-007, TRANS-019
#[test]
fn a_failed_read_with_nothing_found_gives_no_answer() {
    for fault in [Fault::Error, Fault::EndOfFile] {
        let data = line_with_a_misleading_end(b"");
        let mut probe = Probe::failing_after_first_block(data.clone(), fault);
        let len = probe.len();
        let (messages, outcome) = newest_messages(&mut probe, len);
        assert_eq!(messages, None);
        assert!(outcome.is_err(), "the failure should be passed on");

        let mut probe = Probe::failing_after_first_block(data, fault);
        assert!(newest_uuid(&mut probe, len).is_err());
    }
}

// @spec TRANS-020
#[test]
fn entries_appended_after_opening_are_left_for_the_next_read() {
    let mut data = line(&message(0));
    let len_at_open = data.len() as u64;
    data.extend(line(&message(1)));

    assert_eq!(
        newest_messages(&mut Probe::new(data.clone()), len_at_open).0,
        Some(vec![message(0)])
    );
    assert_eq!(
        newest_uuid(&mut Probe::new(data), len_at_open)
            .unwrap()
            .as_deref(),
        Some("uuid-0")
    );
}
