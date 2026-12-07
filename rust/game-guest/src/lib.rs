//! Freestanding ARM text menu for the arm-rs game appliance.
//!
//! This is the `no_std` guest side of WP5. It is a thin terminal adapter over
//! `game-core` (UMPIRE 2P, Checkers 2P) and `umpire-core` (UMPIRE 1P vs the
//! deterministic AI). It owns no rules: every move is validated and resolved by
//! the libraries.
//!
//! I/O is three raw Linux syscalls supplied by `misc/game-app.c`:
//! `guest_read(fd=0)`, `guest_write(fd=1)`, and `guest_exit`. Input is
//! line-oriented so it works on the guest's canonical serial console and the
//! wasm32 machine's line queue.
//!
//! The menu:
//!
//! ```text
//! 1) UMPIRE - 1P vs AI
//! 2) UMPIRE - 2P hot-seat
//! 3) Checkers - 2P hot-seat
//! q) quit
//! ```
//!
//! In every sub-game `q` returns to the menu; `q` at the menu exits 0.

#![no_std]

use core::fmt::{self, Write as _};

use game_core::{CheckersGame, EventSink, Game, GamePhase, UmpireGame};
use umpire_core::{Authority, Event, Intent, Move, Phase};

const LINE_CAP: usize = 127;

extern "C" {
    fn guest_read(fd: i32, buf: *mut u8, len: usize) -> isize;
    fn guest_write(fd: i32, buf: *const u8, len: usize) -> isize;
    #[allow(dead_code)]
    fn guest_exit(code: i32) -> !;
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

// ---------------------------------------------------------------------------
// Raw output
// ---------------------------------------------------------------------------

fn write_bytes(mut buf: &[u8]) {
    while !buf.is_empty() {
        let written = unsafe { guest_write(1, buf.as_ptr(), buf.len()) };
        if written <= 0 {
            return;
        }
        let written = written as usize;
        if written >= buf.len() {
            return;
        }
        buf = &buf[written..];
    }
}

fn write_text(text: &str) {
    write_bytes(text.as_bytes());
}

/// A `core::fmt::Write` that sends each fragment straight to fd 1.
struct FdOut;

impl fmt::Write for FdOut {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write_text(text);
        Ok(())
    }
}

fn print(args: fmt::Arguments<'_>) {
    let mut out = FdOut;
    let _ = out.write_fmt(args);
}

// ---------------------------------------------------------------------------
// Line input
// ---------------------------------------------------------------------------

/// Read one line from fd 0 into `buf`, trimming CR/LF. Returns the byte count.
///
/// `None` means EOF (or an unrecoverable read error) before any bytes. A
/// partial line at EOF is returned as a line.
fn read_line(buf: &mut [u8]) -> Option<usize> {
    let mut len = 0usize;
    loop {
        let mut byte = 0u8;
        let read = unsafe { guest_read(0, &mut byte, 1) };
        if read <= 0 {
            if len == 0 {
                return None;
            }
            break;
        }
        match byte {
            b'\n' => break,
            b'\r' => {}
            _ => {
                if len < buf.len() {
                    buf[len] = byte;
                    len += 1;
                }
            }
        }
    }
    while len > 0 && matches!(buf[len - 1], b' ' | b'\t') {
        len -= 1;
    }
    Some(len)
}

fn first_token(line: &[u8]) -> Option<u8> {
    line.iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
}

/// Normalise a hot-seat intent. `game-core` parses `MOVE ...`, while the web
/// buttons and a human may type just `r`, `p`, `s` or `20 16`; accept both by
/// adding the `MOVE ` command prefix when it is missing.
fn with_move_prefix<'a>(line: &[u8], buf: &'a mut [u8]) -> Option<&'a [u8]> {
    let start = line
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(line.len());
    let rest = &line[start..];
    if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case(b"MOVE") {
        let len = rest.len().min(buf.len());
        buf[..len].copy_from_slice(&rest[..len]);
        Some(&buf[..len])
    } else {
        if rest.len() + 5 > buf.len() {
            return None;
        }
        buf[..5].copy_from_slice(b"MOVE ");
        buf[5..5 + rest.len()].copy_from_slice(rest);
        Some(&buf[..5 + rest.len()])
    }
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

fn print_menu() {
    print(format_args!(
        "\nARM APPLIANCE MENU\n\
         1) UMPIRE - 1P vs AI\n\
         2) UMPIRE - 2P hot-seat\n\
         3) Checkers - 2P hot-seat\n\
         q) quit\n\
         > "
    ));
}

/// `#[no_mangle] game_app_main` — the C `_start` calls this and exits with the
/// returned status.
#[no_mangle]
pub extern "C" fn game_app_main() -> i32 {
    let mut line = [0u8; LINE_CAP + 1];
    loop {
        print_menu();
        let Some(len) = read_line(&mut line) else {
            return 0;
        };
        match first_token(&line[..len]) {
            Some(b'1') => run_umpire_1p(),
            Some(b'2') => run_umpire_2p(),
            Some(b'3') => run_checkers_2p(),
            Some(b'q') | Some(b'Q') => return 0,
            Some(_) => print(format_args!("? choose 1, 2, 3, or q\n")),
            None => {}
        }
    }
}

// ---------------------------------------------------------------------------
// UMPIRE 1P vs AI (umpire-core)
// ---------------------------------------------------------------------------

fn run_umpire_1p() {
    let mut authority = Authority::new();
    let _ = authority.apply(Intent::NewMatch {
        seed: 42,
        rounds: 5,
    });
    print(format_args!("UMPIRE 1P vs AI  seed 42  rounds 5 (q menu)\n"));

    let mut line = [0u8; LINE_CAP + 1];
    let mut announced = false;
    loop {
        let state = authority.state();
        if state.phase == Phase::MatchOver {
            if !announced {
                print(format_args!(
                    "FINAL {} WINS {} LOSSES {} DRAWS  HASH 0x{:016x}\n",
                    state.wins,
                    state.losses,
                    state.draws,
                    state.hash()
                ));
                announced = true;
            }
            print(format_args!("q menu\n> "));
        } else {
            print(format_args!(
                "ROUND {}/{}  score {}-{}-{}  R/P/S (q menu)\n> ",
                state.round,
                state.rounds,
                state.wins,
                state.losses,
                state.draws
            ));
        }

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        if state.phase == Phase::MatchOver {
            print(format_args!("match over -- q menu\n"));
            continue;
        }
        match Move::parse(command as char) {
            Some(mv) => {
                let log = authority.apply(Intent::PlayMove { mv });
                print_umpire_events(&log);
            }
            None => print(format_args!("? R/P/S or q\n")),
        }
    }
}

fn print_umpire_events(log: &umpire_core::EventLog) {
    for event in log.iter() {
        match event {
            Event::MatchStarted { seed, rounds } => {
                print(format_args!("SEED {} ROUNDS {}\n", seed, rounds));
            }
            Event::MoveAccepted { round, mv } => {
                print(format_args!("ROUND {} YOU {}\n", round, mv.as_char()));
            }
            Event::AiMoved { mv, .. } => {
                print(format_args!("        AI {}\n", mv.as_char()));
            }
            Event::RoundResolved {
                round,
                outcome,
                wins,
                losses,
                draws,
            } => {
                print(format_args!(
                    "        R{} {}  SCORE {}-{}-{}\n",
                    round,
                    outcome.as_str(),
                    wins,
                    losses,
                    draws
                ));
            }
            Event::MatchOver { .. } => {}
            Event::Rejected { reason } => {
                print(format_args!("REJECTED {}\n", reason.as_str()));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// UMPIRE 2P hot-seat (game-core)
// ---------------------------------------------------------------------------

fn run_umpire_2p() {
    serve_hot_seat(
        UmpireGame::new(),
        "UMPIRE 2P hot-seat  seed 42 (q menu)",
        "SEAT {} MOVE R|P|S (q menu)\n> ",
    );
}

// ---------------------------------------------------------------------------
// Checkers 2P hot-seat (game-core)
// ---------------------------------------------------------------------------

fn run_checkers_2p() {
    serve_hot_seat(
        CheckersGame::new(),
        "CHECKERS 2P hot-seat  seed 42 (q menu)",
        "SEAT {} MOVE <from> <to> index0_31 (q menu)\n> ",
    );
}

/// Drive any two-seat `game_core` game as a local hot-seat terminal.
///
/// Seats alternate; a multi-jump continuation keeps the same seat. Rejections
/// leave the game untouched and re-prompt the same seat.
fn serve_hot_seat<G: Game>(mut game: G, title: &str, prompt: &str) {
    game.reset(42);
    print(format_args!("{}\n", title));

    let mut seat: u8 = 0;
    let mut line = [0u8; LINE_CAP + 1];
    let mut normalised = [0u8; LINE_CAP + 8];
    let mut view_buf = [0u8; 4096];
    let mut event_buf = [0u8; 2048];
    let mut announced = false;

    loop {
        if game.phase() == GamePhase::Over && !announced {
            print(format_args!("FINAL HASH 0x{:016x}\n", game.hash()));
            announced = true;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(seat, &mut sink);
            write_text(sink.as_str());
        }

        if game.phase() == GamePhase::Over {
            print(format_args!("q menu\n> "));
        } else {
            print(format_args!("{}", prompt_text(prompt, seat)));
        }

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        if game.phase() == GamePhase::Over {
            print(format_args!("match over -- q menu\n"));
            continue;
        }

        let Some(intent) = with_move_prefix(&line[..len], &mut normalised) else {
            print(format_args!("? line too long\n"));
            continue;
        };
        let (result, used) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(seat, intent, &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                write_bytes(&event_buf[..used]);
                let other = 1 - seat;
                if game.can_submit(other) {
                    seat = other;
                }
            }
            Err(reason) => print(format_args!("REJECTED {}\n", reason.as_str())),
        }
    }
}

/// Render the seat-parameterised prompt without allocating. `prompt` contains
/// exactly one `{}` placeholder.
fn prompt_text(prompt: &str, seat: u8) -> FdPrompt<'_> {
    FdPrompt { prompt, seat }
}

struct FdPrompt<'a> {
    prompt: &'a str,
    seat: u8,
}

impl fmt::Display for FdPrompt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `prompt` is a compile-time literal with one `{}` in it; split on the
        // first placeholder and write the seat in between.
        match self.prompt.split_once("{}") {
            Some((before, after)) => {
                f.write_str(before)?;
                write!(f, "{}", self.seat)?;
                f.write_str(after)
            }
            None => f.write_str(self.prompt),
        }
    }
}
