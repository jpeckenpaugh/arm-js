//! Freestanding ARM text menu for the arm-rs game appliance.
//!
//! This is the `no_std` guest side of WP5. It is a thin terminal adapter over
//! `game-core` (UMPIRE 2P, Checkers 2P) and `umpire-core` (UMPIRE 1P vs the
//! deterministic AI). It owns no rules: every move is validated and resolved by
//! the libraries. The adapter only turns their events and snapshots into
//! human-facing game-client prose.
//!
//! I/O is three raw Linux syscalls supplied by `misc/game-app.c`:
//! `guest_read(fd=0)`, `guest_write(fd=1)`, and `guest_exit`. Input is
//! line-oriented so it works on the guest's canonical serial console and the
//! wasm32 machine's line queue.
//!
//! The menu:
//!
//! ```text
//! 1) Rock, Paper, Scissors (UMPIRE) — 1 player vs computer
//! 2) Rock, Paper, Scissors (UMPIRE) — 2 players, same keyboard
//! 3) Checkers — 2 players, same keyboard
//! Q) Quit
//! ```
//!
//! In every sub-game `q` returns to the menu; `q` at the menu exits 0.

#![no_std]

use core::fmt::{self, Write as _};

use game_core::checkers_sm::{
    coord_to_index, index_to_coord, CheckersState, MoveList, BLACK_KING, BLACK_MAN, PLAYER_RED,
    RED_KING, RED_MAN,
};
use game_core::{CheckersGame, EventSink, Game, GamePhase, UmpireGame};
use umpire_core::{Authority, Event, Intent, Move, Outcome, Phase};

const LINE_CAP: usize = 127;

/// The 60-column frame rule used by every header.
const SEP: &str = "============================================================";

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

/// A framed title block, reused by the menu and every game screen.
fn print_frame(title: &str) {
    print(format_args!("\n{}\n  {}\n{}\n", SEP, title, SEP));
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

// ---------------------------------------------------------------------------
// Shared game words
// ---------------------------------------------------------------------------

fn move_word(mv: Move) -> &'static str {
    match mv {
        Move::Rock => "Rock",
        Move::Paper => "Paper",
        Move::Scissors => "Scissors",
    }
}

/// Parse `r`/`rock`, `p`/`paper`, `s`/`scissors` (case-insensitive).
fn parse_rps(line: &[u8]) -> Option<Move> {
    let text = core::str::from_utf8(line).ok()?;
    let token = text.trim();
    if token.eq_ignore_ascii_case("r") || token.eq_ignore_ascii_case("rock") {
        Some(Move::Rock)
    } else if token.eq_ignore_ascii_case("p") || token.eq_ignore_ascii_case("paper") {
        Some(Move::Paper)
    } else if token.eq_ignore_ascii_case("s") || token.eq_ignore_ascii_case("scissors") {
        Some(Move::Scissors)
    } else {
        None
    }
}

/// `"<input>" isn't a move. Enter R, P, S, or Q.`
fn print_rps_invalid(input: &[u8]) {
    write_text("\n  \"");
    write_bytes(input);
    write_text("\" isn't a move. Enter R, P, S, or Q.\n");
}

fn rps_round_sentence(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Win => "You win the round.",
        Outcome::Loss => "Computer wins the round.",
        Outcome::Draw => "It's a draw this round.",
    }
}

fn two_seat_round_sentence(outcomes: [Outcome; 2]) -> &'static str {
    if matches!(outcomes[0], Outcome::Win) {
        "Seat 1 wins the round."
    } else if matches!(outcomes[1], Outcome::Win) {
        "Seat 2 wins the round."
    } else {
        "It's a draw this round."
    }
}

fn print_pvp_score(game: &UmpireGame) {
    let s0 = game.score(0).unwrap_or((0, 0, 0));
    let s1 = game.score(1).unwrap_or((0, 0, 0));
    print(format_args!(
        "  Seat 1 {}-{}-{} · Seat 2 {}-{}-{}\n",
        s0.0, s0.1, s0.2, s1.0, s1.1, s1.2
    ));
}

fn print_umpire_2p_intro() {
    print_frame("Rock, Paper, Scissors — 2 players");
    write_text(
        "  Both players choose in secret; the round resolves when both have chosen.\n  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Keys: [R]ock  [P]aper  [S]cissors  [H]elp  [Q]uit\n",
    );
}

fn print_umpire_2p_status(game: &UmpireGame) {
    let s0 = game.score(0).unwrap_or((0, 0, 0));
    let s1 = game.score(1).unwrap_or((0, 0, 0));
    print(format_args!(
        "  Round {}/{}  ·  Seat 1 {}-{}-{}  ·  Seat 2 {}-{}-{}\n",
        game.round().min(game.rounds()),
        game.rounds(),
        s0.0,
        s0.1,
        s0.2,
        s1.0,
        s1.1,
        s1.2
    ));
}

fn run_umpire_2p() {
    let mut game = UmpireGame::new();
    game.reset(42);
    print_umpire_2p_intro();

    let mut line = [0u8; LINE_CAP + 1];
    let mut event_buf = [0u8; 512];
    let mut announced = false;

    loop {
        let phase = game.phase();

        if phase == GamePhase::Over {
            if !announced {
                let result = match game.winner() {
                    Some(0) => "Seat 1 wins",
                    Some(1) => "Seat 2 wins",
                    _ => "Draw",
                };
                print(format_args!(
                    "\n  Match over — {}.  Hash 0x{:016x}\n",
                    result,
                    game.hash()
                ));
                announced = true;
            }
            write_text("  [N] New match  [Q] Menu > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            if command == b'q' || command == b'Q' {
                return;
            }
            if command == b'n' || command == b'N' {
                game.reset(42);
                announced = false;
                print_umpire_2p_intro();
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        let seat = if game.can_submit(0) {
            0u8
        } else if game.can_submit(1) {
            1u8
        } else {
            0u8
        };

        print_umpire_2p_status(&game);
        print(format_args!(
            "  Seat {}, choose [R]ock [P]aper [S]cissors [H]elp [Q]uit > ",
            seat + 1
        ));
        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        if is_help(&line[..len]) {
            write_text(
                "  Both players choose in secret; the round resolves after both.\n\
                 Rock beats scissors · Scissors beat paper · Paper beats rock.\n\
                 Keys: R/rock, P/paper, S/scissors, H/help, Q/menu.\n",
            );
            continue;
        }
        let Some(mv) = parse_rps(&line[..len]) else {
            print_rps_invalid(&line[..len]);
            continue;
        };

        let mut cmd = [0u8; 8];
        let cmd_len = {
            let mut sink = EventSink::new(&mut cmd);
            let _ = write!(sink, "MOVE {}", mv.as_char());
            sink.len()
        };
        let prev_round = game.last().map(|last| last.round);
        let result = {
            let mut sink = EventSink::new(&mut event_buf);
            game.submit(seat, &cmd[..cmd_len], &mut sink)
        };

        match result {
            Ok(()) => {
                let now = game.last().map(|last| last.round);
                if now != prev_round {
                    if let Some(last) = game.last() {
                        print(format_args!(
                            "\n  Seat 1 {} · Seat 2 {} · {}\n",
                            move_word(last.moves[0]),
                            move_word(last.moves[1]),
                            two_seat_round_sentence(last.outcomes)
                        ));
                        print_pvp_score(&game);
                    }
                } else {
                    let other = 1 - seat;
                    print(format_args!(
                        "\n  Seat {} locked in. Pass to Seat {}.\n",
                        seat + 1,
                        other + 1
                    ));
                }
            }
            Err(_) => {
                write_text("\n  That move wasn't accepted. Try again.\n");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

fn print_menu() {
    print(format_args!("\n{}\n  ARM GAME APPLIANCE\n{}\n", SEP, SEP));
    write_text(
        "  1) Rock, Paper, Scissors (UMPIRE) — 1 player vs computer\n  2) Rock, Paper, Scissors (UMPIRE) — 2 players, same keyboard\n  3) Checkers — 2 players, same keyboard\n  Q) Quit\n\n  Choose a game (1-3 or Q): ",
    );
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
            Some(_) => write_text("\n  Please choose 1, 2, 3, or Q.\n"),
            None => {}
        }
    }
}

// ---------------------------------------------------------------------------
// UMPIRE 1P vs AI (umpire-core)
// ---------------------------------------------------------------------------

fn start_umpire_1p(authority: &mut Authority) {
    *authority = Authority::new();
    let _ = authority.apply(Intent::NewMatch {
        seed: 42,
        rounds: 5,
    });
}

fn print_umpire_1p_score(state: &umpire_core::State) {
    // The computer's wins are the human's losses and vice versa.
    print(format_args!(
        "  You {}-{}-{} · Computer {}-{}-{}\n",
        state.wins, state.losses, state.draws, state.losses, state.wins, state.draws
    ));
}

fn print_umpire_1p_intro() {
    print_frame("Rock, Paper, Scissors — You vs Computer");
    write_text(
        "  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Each round you choose one move; the computer answers immediately.\n  Keys: [R]ock  [P]aper  [S]cissors  [H]elp  [Q]uit\n",
    );
}

fn print_umpire_1p_status(state: &umpire_core::State) {
    print(format_args!(
        "  Round {}/{}  ·  You {}-{}-{}  ·  Computer {}-{}-{}\n",
        state.round,
        state.rounds,
        state.wins,
        state.losses,
        state.draws,
        state.losses,
        state.wins,
        state.draws
    ));
}

fn is_help(line: &[u8]) -> bool {
    let text = core::str::from_utf8(line).unwrap_or("").trim();
    text.eq_ignore_ascii_case("help") || text == "?"
}

fn run_umpire_1p() {
    let mut authority = Authority::new();
    start_umpire_1p(&mut authority);
    print_umpire_1p_intro();

    let mut line = [0u8; LINE_CAP + 1];
    let mut announced = false;

    loop {
        let state = *authority.state();

        if state.phase == Phase::MatchOver {
            if !announced {
                print(format_args!(
                    "\n  Match over — you {}–{}–{} · hash 0x{:016x}\n",
                    state.wins,
                    state.losses,
                    state.draws,
                    state.hash()
                ));
                announced = true;
            }
            write_text("  [N] New match  [Q] Menu > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            if command == b'q' || command == b'Q' {
                return;
            }
            if command == b'n' || command == b'N' {
                start_umpire_1p(&mut authority);
                announced = false;
                print_umpire_1p_intro();
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        print_umpire_1p_status(&state);
        write_text("  Your move [R]ock [P]aper [S]cissors [H]elp [Q]uit > ");
        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        if is_help(&line[..len]) {
            write_text(
                "  Rock beats scissors · Scissors beat paper · Paper beats rock.\n\
                 Keys: R/rock, P/paper, S/scissors, H/help, Q/quit.\n",
            );
            continue;
        }
        let Some(mv) = parse_rps(&line[..len]) else {
            print_rps_invalid(&line[..len]);
            continue;
        };

        let log = authority.apply(Intent::PlayMove { mv });
        let mut ai = None;
        let mut outcome = None;
        for event in log.iter() {
            match event {
                Event::AiMoved { mv, .. } => ai = Some(mv),
                Event::RoundResolved { outcome: o, .. } => outcome = Some(o),
                _ => {}
            }
        }
        if let (Some(ai), Some(outcome)) = (ai, outcome) {
            print(format_args!(
                "\n  You {} · Computer {} · {}\n",
                move_word(mv),
                move_word(ai),
                rps_round_sentence(outcome)
            ));
            let after = *authority.state();
            print_umpire_1p_score(&after);
        }
    }
}


// ---------------------------------------------------------------------------
// Checkers 2P hot-seat (game-core)
// ---------------------------------------------------------------------------

/// A 32-square index rendered as a board coordinate (`a1`..`h8`).
struct Square(u8);

impl fmt::Display for Square {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (row, col) = index_to_coord(self.0);
        let file = (b'a' + col as u8) as char;
        let rank = 8 - row;
        write!(f, "{}{}", file, rank)
    }
}

fn piece_char(piece: i8) -> char {
    if piece == RED_MAN {
        'r'
    } else if piece == RED_KING {
        'R'
    } else if piece == BLACK_MAN {
        'b'
    } else if piece == BLACK_KING {
        'B'
    } else {
        '.'
    }
}

fn print_checkers_header() {
    print_frame("Checkers — 2 players");
    write_text("  Seat 1 = Red (bottom) · Seat 2 = Black (top)\n  Red moves first\n");
}

fn print_checkers_board(state: &CheckersState) {
    write_text("    a b c d e f g h\n");
    for row in 0..8i32 {
        let rank = 8 - row;
        print(format_args!(" {} ", rank));
        for col in 0..8i32 {
            match coord_to_index(row, col) {
                Some(index) => print(format_args!(
                    " {}",
                    piece_char(state.board[usize::from(index)])
                )),
                None => write_text(" -"),
            }
        }
        write_text("\n");
    }
}

fn print_checkers_legend() {
    write_text("  r/R = Red man/king · b/B = Black man/king · . = empty · - = light square\n");
}

fn print_checkers_moves(moves: &MoveList) {
    if moves.is_empty() {
        write_text("\n  No legal moves available.\n");
        return;
    }
    write_text("\n  Legal moves:\n");
    for index in 0..moves.len {
        let mv = moves.moves[index];
        print(format_args!(
            "   {}. {}–{}{}\n",
            index + 1,
            Square(mv.from),
            Square(mv.to),
            if mv.is_jump { "  (jump)" } else { "" }
        ));
    }
}

/// Parse one square token: a decimal index `0..31` or a coordinate like `c3`.
fn parse_square(token: &str) -> Option<u8> {
    let bytes = token.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes.iter().all(|byte| byte.is_ascii_digit()) {
        let mut value = 0u32;
        for &byte in bytes {
            value = value
                .checked_mul(10)?
                .checked_add(u32::from(byte - b'0'))?;
        }
        if value < 32 {
            return Some(value as u8);
        }
        return None;
    }
    if bytes.len() == 2 {
        let file = bytes[0];
        let rank = bytes[1];
        if file.is_ascii_alphabetic() && rank.is_ascii_digit() {
            let col = i32::from(file.to_ascii_lowercase() - b'a');
            let number = i32::from(rank - b'0');
            if (0..8).contains(&col) && (1..=8).contains(&number) {
                return coord_to_index(8 - number, col);
            }
        }
    }
    None
}

fn run_checkers_2p() {
    let mut game = CheckersGame::new();
    game.reset(42);
    print_checkers_header();
    print_checkers_legend();

    let mut line = [0u8; LINE_CAP + 1];
    let mut event_buf = [0u8; 256];
    let mut announced = false;

    loop {
        let state = *game.state();
        print_checkers_board(&state);

        if game.phase() == GamePhase::Over {
            if !announced {
                let result = match game.winner() {
                    Some(0) => "Seat 1 wins",
                    Some(1) => "Seat 2 wins",
                    _ => "Draw",
                };
                print(format_args!(
                    "\n  Checkers over — {}.  Hash 0x{:016x}\n",
                    result,
                    game.hash()
                ));
                announced = true;
            }
            write_text("  [N] New game  [Q] Menu > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            if command == b'q' || command == b'Q' {
                return;
            }
            if command == b'n' || command == b'N' {
                game.reset(42);
                announced = false;
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        let (red, black) = state.piece_counts();
        let seat = if state.turn == PLAYER_RED { 0u8 } else { 1u8 };
        let color = if seat == 0 { "Red" } else { "Black" };
        print(format_args!(
            "\n  Seat {} ({}) to move  ·  Red {} / Black {}\n",
            seat + 1,
            color,
            red,
            black
        ));
        write_text("  Last: ");
        if let Some(last) = game.last() {
            print(format_args!(
                "Seat {} {}–{}",
                last.seat + 1,
                Square(last.from),
                Square(last.to)
            ));
            if last.is_jump {
                write_text(" (capture)");
            }
            if last.crowned {
                write_text(" (kinged)");
            }
            write_text("\n");
        } else {
            write_text("—\n");
        }
        let moves = state.legal_moves();
        print_checkers_moves(&moves);
        print(format_args!(
            "  Choose 1-{} · 'moves' · 'help' · 'q' > ",
            moves.len
        ));

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }

        let text = core::str::from_utf8(&line[..len]).unwrap_or("");
        let trimmed = text.trim();
        if trimmed.eq_ignore_ascii_case("help") || trimmed == "?" {
            print_checkers_legend();
            write_text(
                "  Choose a numbered move above, or type 'from to' (e.g. c3 d4 / 20 16).\n",
            );
            continue;
        }
        if trimmed.eq_ignore_ascii_case("hint") || trimmed.eq_ignore_ascii_case("moves") {
            print_checkers_moves(&moves);
            continue;
        }

        let mut tokens = trimmed.split_ascii_whitespace();
        let first = tokens.next();
        let second = tokens.next();
        let third = tokens.next();
        let parsed = match (first, second, third) {
            (Some(token), None, None) => token.parse::<usize>().ok().and_then(|number| {
                if number >= 1 && number <= moves.len {
                    let mv = moves.moves[number - 1];
                    Some((mv.from, mv.to))
                } else {
                    None
                }
            }),
            (Some(from), Some(to), None) => match (parse_square(from), parse_square(to)) {
                (Some(from), Some(to)) => Some((from, to)),
                _ => None,
            },
            _ => None,
        };
        let Some((from, to)) = parsed else {
            print(format_args!(
                "\n  Choose 1-{}, or type 'moves', 'help', 'q'.\n",
                moves.len
            ));
            continue;
        };

        let mut cmd = [0u8; 24];
        let cmd_len = {
            let mut sink = EventSink::new(&mut cmd);
            let _ = write!(sink, "MOVE {} {}", from, to);
            sink.len()
        };
        let result = {
            let mut sink = EventSink::new(&mut event_buf);
            game.submit(seat, &cmd[..cmd_len], &mut sink)
        };

        match result {
            Ok(()) => {
                if let Some(last) = game.last() {
                    print(format_args!(
                        "  Seat {} moved {} to {}.",
                        last.seat + 1,
                        Square(last.from),
                        Square(last.to)
                    ));
                    if last.is_jump {
                        write_text(" Capture!");
                    }
                    if last.crowned {
                        write_text(" Kinged!");
                    }
                    if last.continuation {
                        print(format_args!(
                            " Seat {} must continue the jump.",
                            last.seat + 1
                        ));
                    }
                    write_text("\n");
                }
            }
            Err(_) => {
                print(format_args!(
                    "\n  Choose 1-{}, or type 'moves', 'help', 'q'.\n",
                    moves.len
                ));
            }
        }
    }
}
