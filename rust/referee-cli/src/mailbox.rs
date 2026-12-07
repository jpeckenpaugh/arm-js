//! Shared-folder (maildir-style) transport for the two-client referee.
//!
//! Sockets are not always available — a guest talking through `/v9fs`, two
//! terminals on a restricted host, or a test harness that would rather inspect
//! files than bind a port. This module runs the *same* [`game_core`] authority
//! over a host directory:
//!
//! ```text
//! DIR/
//!   A/in    client A appends command lines
//!   A/out   server appends EVENT/VIEW/BYE lines for A
//!   B/in
//!   B/out
//! ```
//!
//! The referee creates (and truncates) the four files on startup, then joins
//! both seats automatically with the names `mailbox-A` / `mailbox-B`. The
//! first line written to each `out` file is the TCP-compatible banner
//! `WELCOME <seat> <contract-fp-hex>`.
//!
//! ## Line and append semantics
//!
//! One writer per file: the player appends to `in`, the server appends to
//! `out`. Every line is written with a single `write_all` of the line plus
//! `\n`. The server only consumes complete lines and buffers partial trailing
//! bytes until the newline arrives, so a half-written `SUBMIT MOVE` is not
//! processed early.
//!
//! Append atomicity is delegated to the host filesystem. On a local disk a
//! single small `write_all` to an `O_APPEND` file is effectively atomic, but
//! **9P does not guarantee atomic append for concurrent writers**. Keep one
//! writer per file (as the protocol requires) and never let two processes
//! append to the same `in`/`out` file.
//!
//! ## Lifetime
//!
//! The server keeps serving after the match is over so either client can still
//! ask `VIEW`; it stops when both seats send `QUIT` (or both input streams are
//! closed). The optional transcript is appended once when the match ends, and
//! again on exit if it was never written. Start the referee before the players:
//! startup truncates the mailbox.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use game_core::{RefereeKind, RefereePhase};

use crate::{handle_line, Handled};

/// How often the referee scans both input files.
pub const POLL_INTERVAL: Duration = Duration::from_millis(25);

const SEAT_NAMES: [&str; 2] = ["A", "B"];

/// Resolved paths for both seats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailboxPaths {
    pub seat: [SeatPaths; 2],
}

/// One seat's directory and the two protocol files inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatPaths {
    pub dir: PathBuf,
    pub input: PathBuf,
    pub output: PathBuf,
}

impl MailboxPaths {
    /// Create `DIR/A/{in,out}` and `DIR/B/{in,out}`, truncating any stale
    /// protocol data from a previous run.
    pub fn create(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let a = Self::create_seat(root, 0)?;
        let b = Self::create_seat(root, 1)?;
        Ok(Self { seat: [a, b] })
    }

    fn create_seat(root: &Path, index: usize) -> io::Result<SeatPaths> {
        let dir = root.join(SEAT_NAMES[index]);
        fs::create_dir_all(&dir)?;
        let input = dir.join("in");
        let output = dir.join("out");
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&input)?;
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&output)?;
        Ok(SeatPaths {
            dir,
            input,
            output,
        })
    }
}

/// Incremental reader over one append-only input file.
struct InputTail {
    path: PathBuf,
    offset: u64,
    buffer: Vec<u8>,
}

impl InputTail {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            buffer: Vec::new(),
        }
    }

    /// Return every complete line appended since the last poll. A trailing
    /// partial line stays buffered until its newline arrives.
    fn poll(&mut self) -> io::Result<Vec<String>> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let len = file.metadata()?.len();
        if len < self.offset {
            // The file was truncated or replaced; resynchronise from the top.
            self.offset = 0;
            self.buffer.clear();
        }
        if len == self.offset {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut chunk = Vec::new();
        file.read_to_end(&mut chunk)?;
        self.offset += chunk.len() as u64;
        self.buffer.extend_from_slice(&chunk);

        let mut lines = Vec::new();
        while let Some(position) = self.buffer.iter().position(|&byte| byte == b'\n') {
            let raw: Vec<u8> = self.buffer.drain(..=position).collect();
            let text = String::from_utf8_lossy(&raw);
            lines.push(text.trim_end_matches(['\r', '\n']).to_string());
        }
        Ok(lines)
    }
}

/// Append-only single-writer output file.
///
/// Implements [`Write`] with line buffering so `writeln!` (which may issue
/// several `write` calls) still reaches the file as one `write_all` per line.
struct OutputTail {
    file: File,
    buffer: Vec<u8>,
}

impl OutputTail {
    fn create(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            file,
            buffer: Vec::new(),
        })
    }

    /// Write one complete line with a single `write_all`.
    fn line(&mut self, line: &str) -> io::Result<()> {
        let mut buffer = Vec::with_capacity(line.len() + 1);
        buffer.extend_from_slice(line.as_bytes());
        buffer.push(b'\n');
        self.file.write_all(&buffer)?;
        self.file.flush()
    }
}

impl Write for OutputTail {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        while let Some(position) = self.buffer.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=position).collect();
            self.file.write_all(&line)?;
            self.file.flush()?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Serve one match over a shared directory instead of a socket.
///
/// Seats are joined automatically, so the caller must pass a fresh
/// [`RefereeKind`] in `Lobby`. Blocks until both seats quit.
pub fn serve_mailbox(
    mut referee: RefereeKind,
    root: impl AsRef<Path>,
    transcript: Option<PathBuf>,
) -> io::Result<()> {
    let paths = MailboxPaths::create(root.as_ref())?;
    let fingerprint = referee.contract().fingerprint();

    let mut inputs = [
        InputTail::new(paths.seat[0].input.clone()),
        InputTail::new(paths.seat[1].input.clone()),
    ];
    let mut outputs = [
        OutputTail::create(&paths.seat[0].output)?,
        OutputTail::create(&paths.seat[1].output)?,
    ];
    let mut closed = [false; 2];

    for seat in 0..2usize {
        let name = format!("mailbox-{}", SEAT_NAMES[seat]);
        // A duplicate join would only happen if the caller pre-seated a seat;
        // that is a caller error, but transport should not panic on it.
        let _ = referee.join(seat as u8, fingerprint, &name);
        outputs[seat].line(&format!("WELCOME {seat} {fingerprint:016x}"))?;
    }

    let mut transcript_written = false;

    loop {
        let mut any_open = false;

        for seat in 0..2usize {
            if closed[seat] {
                continue;
            }
            any_open = true;

            let mut quit = false;
            for line in inputs[seat].poll()? {
                match handle_line(&mut referee, seat as u8, &line, &mut outputs[seat])? {
                    Handled::Quit => {
                        quit = true;
                        break;
                    }
                    Handled::Events(events) => {
                        for output in &mut outputs {
                            for event in events.as_str().lines() {
                                output.line(&format!("EVENT {event}"))?;
                            }
                        }
                    }
                    Handled::Continue => {}
                }
            }
            if quit {
                closed[seat] = true;
            }

            if referee.phase() == RefereePhase::Over && !transcript_written {
                if let Some(path) = transcript.as_deref() {
                    crate::append_transcript(path, referee.transcript())?;
                }
                transcript_written = true;
            }
        }

        if !any_open {
            break;
        }
        thread::sleep(POLL_INTERVAL);
    }

    if let Some(path) = transcript.as_deref() {
        if !transcript_written {
            crate::append_transcript(path, referee.transcript())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "referee-mailbox-unit-{}-{tag}",
            std::process::id()
        ))
    }

    #[test]
    fn create_makes_four_files_and_truncates() {
        let root = temp_root("create");
        let _ = fs::remove_dir_all(&root);
        let paths = MailboxPaths::create(&root).unwrap();
        for seat in &paths.seat {
            assert!(seat.input.exists());
            assert!(seat.output.exists());
        }
        fs::write(&paths.seat[0].input, b"stale\n").unwrap();
        let again = MailboxPaths::create(&root).unwrap();
        assert_eq!(fs::read(&again.seat[0].input).unwrap(), b"");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn input_tail_buffers_partial_lines() {
        let root = temp_root("partial");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let path = root.join("in");
        fs::write(&path, b"SUBMIT MOVE").unwrap();
        let mut tail = InputTail::new(path.clone());
        assert!(tail.poll().unwrap().is_empty());
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b" R\nVIEW\n").unwrap();
        let lines = tail.poll().unwrap();
        assert_eq!(lines, vec!["SUBMIT MOVE R".to_string(), "VIEW".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }
}
