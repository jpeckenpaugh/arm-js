//! Shared-folder transport tests. No sockets are opened anywhere in this file.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use game_core::{Config, RefereeKind};
use referee_cli::serve_mailbox;

const TIMEOUT: Duration = Duration::from_secs(5);
const UMPIRE_MOVES: [(&str, &str); 5] =
    [("R", "S"), ("P", "R"), ("S", "P"), ("R", "R"), ("P", "S")];

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Temp directory that removes itself on drop.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "referee-mailbox-it-{}-{n}-{tag}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct Seats {
    a_in: PathBuf,
    a_out: PathBuf,
    b_in: PathBuf,
    b_out: PathBuf,
}

fn seats(root: &Path) -> Seats {
    Seats {
        a_in: root.join("A/in"),
        a_out: root.join("A/out"),
        b_in: root.join("B/in"),
        b_out: root.join("B/out"),
    }
}

fn start(game: &str, root: &Path, transcript: Option<PathBuf>) -> thread::JoinHandle<()> {
    let referee = RefereeKind::new(game, Config::new(7, 42)).unwrap();
    let root = root.to_path_buf();
    thread::spawn(move || serve_mailbox(referee, &root, transcript).unwrap())
}

/// Wait until both `out` files carry the referee's banner (both seats joined).
fn wait_ready(root: &Path) -> Seats {
    let seats = seats(root);
    wait_for(&seats.a_out, "WELCOME 0 ", TIMEOUT);
    wait_for(&seats.b_out, "WELCOME 1 ", TIMEOUT);
    seats
}

fn wait_for(path: &Path, needle: &str, timeout: Duration) -> String {
    let start = Instant::now();
    loop {
        let text = fs::read_to_string(path).unwrap_or_default();
        if text.contains(needle) {
            return text;
        }
        if start.elapsed() >= timeout {
            panic!(
                "timed out waiting for {needle:?} in {}:\n{text}",
                path.display()
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_count(path: &Path, needle: &str, count: usize, timeout: Duration) -> String {
    let start = Instant::now();
    loop {
        let text = fs::read_to_string(path).unwrap_or_default();
        if text.matches(needle).count() >= count {
            return text;
        }
        if start.elapsed() >= timeout {
            panic!(
                "timed out waiting for {count}x {needle:?} in {}:\n{text}",
                path.display()
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Append one complete line (single write) to a mailbox file.
fn append(path: &Path, line: &str) {
    append_raw(path, format!("{line}\n").as_bytes());
}

/// Append arbitrary bytes, for partial-line tests.
fn append_raw(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new().append(true).create(true).open(path).unwrap();
    file.write_all(bytes).unwrap();
    file.flush().unwrap();
}

fn quit_both(s: &Seats, handle: thread::JoinHandle<()>) {
    append(&s.a_in, "QUIT");
    append(&s.b_in, "QUIT");
    wait_for(&s.a_out, "BYE", TIMEOUT);
    wait_for(&s.b_out, "BYE", TIMEOUT);
    handle.join().unwrap();
}

/// The same five-round UMPIRE match driven through the in-process referee.
fn play_umpire() -> RefereeKind {
    let mut referee = RefereeKind::new("umpire", Config::new(7, 42)).unwrap();
    let fp = referee.contract().fingerprint();
    referee.join(0, fp, "mailbox-A").unwrap();
    referee.join(1, fp, "mailbox-B").unwrap();
    for (seat0, seat1) in UMPIRE_MOVES {
        referee
            .submit(0, format!("MOVE {seat0}").as_bytes())
            .unwrap();
        referee
            .submit(1, format!("MOVE {seat1}").as_bytes())
            .unwrap();
    }
    referee
}

#[test]
fn umpire_mailbox_transcript_matches_in_process_hash() {
    let dir = TempDir::new("umpire");
    let transcript = dir.path().join("transcript");
    let handle = start("umpire", dir.path(), Some(transcript.clone()));
    let s = wait_ready(dir.path());

    for (round, (move0, move1)) in UMPIRE_MOVES.iter().enumerate() {
        append(&s.a_in, &format!("SUBMIT MOVE {move0}"));
        wait_for(
            &s.a_out,
            &format!("EVENT ACK 0 SUBMITTED {}", round + 1),
            TIMEOUT,
        );

        append(&s.b_in, &format!("SUBMIT MOVE {move1}"));
        if round + 1 < UMPIRE_MOVES.len() {
            // Only the resolving submitter receives the ROUND event.
            wait_for(&s.b_out, &format!("EVENT ROUND {}", round + 1), TIMEOUT);
        } else {
            wait_for(&s.b_out, "EVENT ROUND 5 ", TIMEOUT);
            wait_for(&s.b_out, "EVENT MATCH_OVER", TIMEOUT);
        }
    }

    // The final view is public in both out files.
    append(&s.a_in, "VIEW");
    let a_view = wait_for(&s.a_out, "VIEW_END", TIMEOUT);
    assert!(a_view.contains("VIEW_BEGIN"));
    assert!(a_view.contains("LAST ROUND 5 P S LOSS WIN"));
    assert!(a_view.contains("SCORE 0 3/1/1 1 1/3/1"));
    assert!(a_view.contains("WINNER 0"));

    quit_both(&s, handle);

    // The server appends the canonical transcript on match over.
    let written = fs::read_to_string(&transcript).unwrap();
    let expected = play_umpire();
    assert_eq!(written, expected.transcript());
    assert!(written.contains(" HASH "));
    // Deterministic: drive it a second time and compare the exact bytes.
    let dir2 = TempDir::new("umpire-again");
    let transcript2 = dir2.path().join("transcript");
    let handle2 = start("umpire", dir2.path(), Some(transcript2.clone()));
    let s2 = wait_ready(dir2.path());
    for (round, (move0, move1)) in UMPIRE_MOVES.iter().enumerate() {
        append(&s2.a_in, &format!("SUBMIT MOVE {move0}"));
        wait_for(&s2.a_out, &format!("EVENT ACK 0 SUBMITTED {}", round + 1), TIMEOUT);
        append(&s2.b_in, &format!("SUBMIT MOVE {move1}"));
        if round + 1 < UMPIRE_MOVES.len() {
            wait_for(&s2.b_out, &format!("EVENT ROUND {}", round + 1), TIMEOUT);
        } else {
            wait_for(&s2.b_out, "EVENT MATCH_OVER", TIMEOUT);
        }
    }
    quit_both(&s2, handle2);
    assert_eq!(fs::read_to_string(&transcript2).unwrap(), written);
}

#[test]
fn checkers_mailbox_opening_events_reach_the_right_seat_files() {
    let dir = TempDir::new("checkers");
    let handle = start("checkers", dir.path(), None);
    let s = wait_ready(dir.path());

    append(&s.a_in, "SUBMIT MOVE 20 16");
    let a_text = wait_for(&s.a_out, "EVENT MOVE 0 20 16 S - -", TIMEOUT);
    assert!(a_text.contains("WELCOME 0 "));

    // Alternating game: B's move is accepted only after A's.
    append(&s.b_in, "SUBMIT MOVE 8 12");
    wait_for(&s.b_out, "EVENT MOVE 1 8 12 S - -", TIMEOUT);

    // Open-information game: resolved events are broadcast to both seats.
    let a_all = fs::read_to_string(&s.a_out).unwrap_or_default();
    let b_all = fs::read_to_string(&s.b_out).unwrap_or_default();
    assert!(a_all.contains("MOVE 0 20 16"));
    assert!(a_all.contains("MOVE 1 8 12"));
    assert!(b_all.contains("MOVE 0 20 16"));
    assert!(b_all.contains("MOVE 1 8 12"));

    quit_both(&s, handle);
}

#[test]
fn partial_line_waits_for_newline_and_malformed_line_rejects() {
    let dir = TempDir::new("partial");
    let handle = start("umpire", dir.path(), None);
    let s = wait_ready(dir.path());

    // Two chunks of one command: nothing may be processed before the newline.
    append_raw(&s.a_in, b"SUBMIT MOVE");
    thread::sleep(Duration::from_millis(150));
    let text = fs::read_to_string(&s.a_out).unwrap_or_default();
    assert!(!text.contains("EVENT"), "partial command was processed: {text}");
    assert!(!text.contains("REJECT"), "partial command was rejected: {text}");

    append_raw(&s.a_in, b" R\n");
    wait_for(&s.a_out, "EVENT ACK 0 SUBMITTED 1", TIMEOUT);

    append(&s.a_in, "NOT_A_COMMAND");
    wait_for(&s.a_out, "REJECT bad_line", TIMEOUT);

    // A bare SUBMIT is also rejected without touching game state.
    append(&s.a_in, "SUBMIT");
    wait_for_count(&s.a_out, "REJECT bad_line", 2, TIMEOUT);

    quit_both(&s, handle);
}

#[test]
fn pending_moves_do_not_leak_across_seat_files() {
    let dir = TempDir::new("leak");
    let handle = start("umpire", dir.path(), None);
    let s = wait_ready(dir.path());

    // B submits first; A must not see B's pending move anywhere.
    append(&s.b_in, "SUBMIT MOVE S");
    wait_for(&s.b_out, "EVENT ACK 1 SUBMITTED 1", TIMEOUT);

    append(&s.a_in, "VIEW");
    let a_view = wait_for(&s.a_out, "VIEW_END", TIMEOUT);
    assert!(a_view.contains("SUBMITTED YOU no OPP yes"));
    assert!(!a_view.contains("MOVE S"));
    assert!(!a_view.contains("LAST"));
    // Broadcast events may reveal that B submitted, but never B's move.
    assert!(!a_view.contains("MOVE S"));
    assert!(!a_view.contains("EVENT ROUND"));

    let b_text = fs::read_to_string(&s.b_out).unwrap();
    assert!(b_text.contains("EVENT ACK 1 SUBMITTED 1"));
    assert!(!b_text.contains("VIEW_BEGIN"), "A's view leaked into B: {b_text}");

    quit_both(&s, handle);
}

#[test]
fn listen_and_mailbox_arguments_are_mutually_exclusive() {
    use referee_cli::{parse_args, DEFAULT_LISTEN};

    assert!(parse_args([
        "--listen".to_string(),
        "127.0.0.1:0".to_string(),
        "--mailbox".to_string(),
        "dir".to_string(),
    ])
    .is_err());
    assert!(parse_args([
        "--mailbox".to_string(),
        "dir".to_string(),
        "--listen".to_string(),
        "127.0.0.1:0".to_string(),
    ])
    .is_err());

    let options = parse_args(["--mailbox".to_string(), "dir".to_string()]).unwrap();
    assert_eq!(options.mailbox, Some(PathBuf::from("dir")));
    // The default transport is still TCP.
    let options = parse_args(std::iter::empty()).unwrap();
    assert_eq!(options.mailbox, None);
    assert_eq!(options.listen, DEFAULT_LISTEN);
}

#[test]
fn tempdir_and_mailbox_files_are_removed_on_drop() {
    let path;
    {
        let dir = TempDir::new("cleanup");
        path = dir.path().to_path_buf();
        // Creating the layout directly keeps this test free of threads while
        // still proving the exact four-file arrangement exists.
        for seat in ["A", "B"] {
            fs::create_dir_all(path.join(seat)).unwrap();
            fs::write(path.join(seat).join("in"), b"").unwrap();
            fs::write(path.join(seat).join("out"), b"").unwrap();
        }
        assert!(path.join("A/in").exists());
        assert!(path.join("B/out").exists());
    }
    assert!(!path.exists(), "tempdir survived drop: {}", path.display());
}
