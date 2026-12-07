//! Fixed-capacity text sinks.
//!
//! Every buffer here has an explicit capacity. Writes that do not fit fail
//! with [`core::fmt::Error`] (or return `false` from [`MatchLog::append`]); no
//! write silently truncates in the middle of a value.
//!
//! [`EventBatch`] owns its bytes but receives them through a temporary
//! [`EventSink`]. Call [`EventBatch::commit_len`] after the sink is dropped to
//! publish the length. This split is what lets the game trait take a plain
//! `&mut EventSink<'_>` without exposing the batch's private fields.

use core::fmt;
use umpire_core::Fnv1a64;

/// A UTF-8/ASCII writer over a borrowed slice.
#[derive(Debug)]
pub struct EventSink<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> EventSink<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    /// Written bytes as text. Writes are expected to be ASCII; invalid UTF-8
    /// (which this crate never produces) reads as empty rather than panicking.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// Remaining capacity in bytes.
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.len
    }
}

impl fmt::Write for EventSink<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let bytes = text.as_bytes();
        let end = self.len.checked_add(bytes.len()).ok_or(fmt::Error)?;
        if end > self.buf.len() {
            return Err(fmt::Error);
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        Ok(())
    }
}

/// An owned event batch with capacity `N`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventBatch<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> EventBatch<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    /// Borrow the whole buffer as a fresh sink. The batch length is updated
    /// with [`EventBatch::commit_len`] once the sink is dropped.
    pub fn sink(&mut self) -> EventSink<'_> {
        self.len = 0;
        EventSink::new(&mut self.buf)
    }

    /// Publish the number of bytes written by the last [`EventBatch::sink`].
    pub fn commit_len(&mut self, len: usize) {
        self.len = len.min(N);
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl<const N: usize> Default for EventBatch<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// A private, append-only, newline-separated match log.
///
/// `hash` folds every appended line plus `'\n'`. `seq` is the number of lines
/// appended. Capacity is in bytes; a line that does not fit is refused whole.
#[derive(Clone, Copy, Debug)]
pub struct MatchLog<const N: usize> {
    buf: [u8; N],
    len: usize,
    seq: u32,
    hash: u64,
}

impl<const N: usize> MatchLog<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
            seq: 0,
            hash: Fnv1a64::OFFSET_BASIS,
        }
    }

    /// Append one line. Returns `false` (and changes nothing) if it does not
    /// fit.
    pub fn append(&mut self, line: &str) -> bool {
        let bytes = line.as_bytes();
        // A log line is exactly one line; embedded newlines would make the
        // transcript ambiguous and break restore.
        if bytes.iter().any(|&b| b == b'\n' || b == b'\r') {
            return false;
        }
        let required = match bytes.len().checked_add(1) {
            Some(n) => n,
            None => return false,
        };
        if self.len + required > N {
            return false;
        }
        let end = self.len + bytes.len();
        self.buf[self.len..end].copy_from_slice(bytes);
        self.buf[end] = b'\n';
        self.len = end + 1;
        self.hash = fold(self.hash, bytes);
        self.hash = fold(self.hash, b"\n");
        self.seq = self.seq.saturating_add(1);
        true
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub const fn seq(&self) -> u32 {
        self.seq
    }

    /// FNV-1a 64 over every line plus `'\n'`.
    pub const fn hash(&self) -> u64 {
        self.hash
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.seq = 0;
        self.hash = Fnv1a64::OFFSET_BASIS;
    }
}

impl<const N: usize> Default for MatchLog<N> {
    fn default() -> Self {
        Self::new()
    }
}

fn fold(state: u64, bytes: &[u8]) -> u64 {
    let mut hash = state;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(Fnv1a64::PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write as _;

    #[test]
    fn sink_reports_overflow_without_partial_write() {
        let mut buf = [0u8; 4];
        let mut sink = EventSink::new(&mut buf);
        assert!(write!(sink, "abc").is_ok());
        assert_eq!(sink.as_str(), "abc");
        assert_eq!(sink.len(), 3);
        assert!(write!(sink, "de").is_err());
        assert_eq!(sink.as_str(), "abc");
        assert_eq!(sink.remaining(), 1);
        sink.clear();
        assert_eq!(sink.len(), 0);
    }

    #[test]
    fn batch_commits_sink_length() {
        let mut batch = EventBatch::<32>::new();
        let n = {
            let mut sink = batch.sink();
            write!(sink, "ROUND 1 R S WIN LOSS").unwrap();
            sink.len()
        };
        batch.commit_len(n);
        assert_eq!(batch.as_str(), "ROUND 1 R S WIN LOSS");
        assert_eq!(batch.len(), 20);
        batch.clear();
        assert!(batch.is_empty());
    }

    #[test]
    fn log_folds_lines_and_tracks_seq() {
        let mut log = MatchLog::<64>::new();
        assert!(log.append("ACK 0 SUBMITTED 1"));
        assert!(log.append("ROUND 1 R S WIN LOSS"));
        assert_eq!(log.seq(), 2);
        assert_eq!(
            log.hash(),
            umpire_core::hash::fnv1a64(b"ACK 0 SUBMITTED 1\nROUND 1 R S WIN LOSS\n")
        );
        assert_eq!(log.as_str(), "ACK 0 SUBMITTED 1\nROUND 1 R S WIN LOSS\n");

        let before = log.hash();
        assert!(!log.append("x\ny"));
        assert_eq!(log.hash(), before);
        assert_eq!(log.seq(), 2);

        log.clear();
        assert_eq!(log.len(), 0);
        assert_eq!(log.seq(), 0);
        assert_eq!(log.hash(), Fnv1a64::OFFSET_BASIS);
    }

    #[test]
    fn log_refuses_a_line_that_does_not_fit() {
        let mut log = MatchLog::<8>::new();
        assert!(log.append("abc"));
        assert!(log.append("def"));
        assert!(!log.append("ghij"));
        assert_eq!(log.seq(), 2);
        assert_eq!(log.as_str(), "abc\ndef\n");
    }
}
