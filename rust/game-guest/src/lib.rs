//! Freestanding ARM text menu for the arm-rs game appliance.
//!
//! This is the `no_std` guest side of WP5. It is a thin terminal adapter over
//! `game-core` (UMPIRE 2P, Checkers 2P, Theseus, Lokarta, Chess, Minesweeper,
//! Colour Cube, Byte-Y-Mice) and `umpire-core` (UMPIRE 1P vs the deterministic
//! AI). It owns no rules: every move is validated and resolved by the libraries.
//! The adapter only turns their events and snapshots into human-facing
//! game-client prose.
//!
//! I/O is three raw Linux syscalls supplied by `misc/game-app.c`:
//! `guest_read(fd=0)`, `guest_write(fd=1)`, and `guest_exit`. Input is
//! line-oriented so it works on the guest's canonical serial console and the
//! wasm32 machine's line queue.
//!
//! The top-level menu selects a game, then a play mode:
//!
//! ```text
//! 1) Rock, Paper, Scissors   -> 1P vs computer / 2P hot-seat
//! 2) Checkers                -> 2P hot-seat
//! 3) Theseus                 -> 1P autopilot puzzle
//! 4) Lokarta                 -> 1P story
//! 5) Chess                   -> 1P vs computer / 2P hot-seat
//! 6) Minesweeper             -> 1P classic
//! 7) Colour Cube             -> 1P puzzle
//! 8) Byte-Y-Mice             -> 1P maze chase
//! 9) Lokarta: World Maker    -> 1P adventure
//! 10) GPU demo               -> one deterministic 128×128 frame
//! 11) 3D Workloads           -> select a host GLES sidecar model
//! Q) Quit
//! ```
//!
//! In every sub-game `q` returns to the menu; `q` at the menu exits 0.
//!
//! Lokarta is the vendored `textcore` state machine (see
//! [`game_core::textcore`]). It allocates; the fixed [`Bump`] allocator below
//! serves it on this freestanding target.

#![no_std]

mod gpu_demo;
mod spin_demo;

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::fmt::{self, Write as _};

use game_core::checkers_sm::{
    coord_to_index, index_to_coord, CheckersState, BLACK_KING, BLACK_MAN, PLAYER_RED, RED_KING,
    RED_MAN,
};
use game_core::{
    ActionId, ActionInstance, ActionSet, ByteYMiceGame, CheckersGame, ChessGame, ColorCubeGame,
    EventSink, Game, GamePhase, MinesweeperGame, TextcoreGame, TheseusGame, UmpireGame,
};
use umpire_core::{Authority, Event, Intent, Move, Outcome, Phase};

const LINE_CAP: usize = 127;

// ---------------------------------------------------------------------------
// Fixed allocator for the vendored textcore core
// ---------------------------------------------------------------------------
//
// Lokarta (`game_core::textcore_sm`) uses `alloc::String`/`Vec`. This is a
// bump allocator over a static heap: `dealloc` is a no-op, so memory is only
// reclaimed by leaving Lokarta (`reset_allocator` at entry). That is enough for
// the appliance's short text sessions; a free-list allocator is a later
// hardening step if sessions grow long enough to exhaust the heap.
//
// 1 MiB keeps the heap below arm-run/arm-wasm's stack top (0x0020_0000) with
// room for the stack above it. If the ARM link or transcript needs more stack,
// drop this to 512 KiB.
const HEAP_SIZE: usize = 1024 * 1024;

struct Heap(UnsafeCell<[u8; HEAP_SIZE]>);

// SAFETY: the bump allocator is the only writer; single-threaded guest.
unsafe impl Sync for Heap {}

static HEAP: Heap = Heap(UnsafeCell::new([0u8; HEAP_SIZE]));
static mut HEAP_USED: usize = 0;

/// A single-threaded bump allocator with a no-op free.
pub struct Bump;

// SAFETY: single-threaded guest; no interior mutation outside `alloc`.
unsafe impl Sync for Bump {}

unsafe impl GlobalAlloc for Bump {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let used = HEAP_USED;
        let align = layout.align();
        let start = match used.checked_add(align - 1) {
            Some(value) => value & !(align - 1),
            None => return core::ptr::null_mut(),
        };
        let end = match start.checked_add(layout.size()) {
            Some(value) => value,
            None => return core::ptr::null_mut(),
        };
        if end > HEAP_SIZE {
            return core::ptr::null_mut();
        }
        HEAP_USED = end;
        (HEAP.0.get() as *mut u8).add(start)
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // Bump allocator: intentionally a no-op.
    }
}

#[global_allocator]
static ALLOC: Bump = Bump;

/// Reclaim every allocation. Only safe when no allocation is live (entry to
/// Lokarta, before constructing [`TextcoreGame`]).
pub fn reset_allocator() {
    // SAFETY: single-threaded guest; callers guarantee no live allocations.
    unsafe {
        HEAP_USED = 0;
    }
}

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

/// ANSI clear-home. Rendered by the browser hypervisor into a fresh terminal
/// buffer; a real terminal clears; captured logs strip it.
const CLEAR: &str = "\x1b[2J\x1b[H";

fn clear_screen() {
    write_text(CLEAR);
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
// Action manifest
// ---------------------------------------------------------------------------

/// Emit the hidden OSC action manifest the browser consumes:
/// `ESC ] 777 ; token|label ; ... BEL`.
///
/// With no actions this is just `ESC ] 777 ; BEL`, which clears the button
/// row. Native terminals ignore OSC 777; visible text never depends on it.
fn emit_actions(set: &ActionSet) {
    write_text("\x1b]777;");
    let mut first = true;
    for action in set.iter() {
        if !first {
            write_text(";");
        }
        first = false;
        write_text(action.token());
        write_text("|");
        write_text(action.label());
    }
    write_text("\x07");
}

fn push_action(set: &mut ActionSet, id: ActionId, token: &str, label: &str) {
    let _ = set.push(id, token, label);
}

fn actions_contain(set: &ActionSet, id: ActionId) -> bool {
    set.iter().any(|action| action.id() == id)
}

/// One `[R]ock`-style key hint. The bracketed token leads, and a matching
/// first letter in the label is dropped so the text and the button agree.
fn write_hint(action: &ActionInstance) {
    let token = action.token();
    let label = action.label();
    write_text("[");
    match single_char(token) {
        Some(ch) => {
            let mut buf = [0u8; 4];
            write_text(ch.to_ascii_uppercase().encode_utf8(&mut buf));
            write_text("]");
            let mut label_chars = label.chars();
            match label_chars.next() {
                Some(first) if first.eq_ignore_ascii_case(&ch) => {
                    write_text(label_chars.as_str());
                }
                _ => {
                    write_text(" ");
                    write_text(label);
                }
            }
        }
        None => {
            write_text(token);
            write_text("]");
            if !label.eq_ignore_ascii_case(token) {
                write_text(" ");
                write_text(label);
            }
        }
    }
}

fn single_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let first = chars.next()?;
    if chars.next().is_some() {
        None
    } else {
        Some(first)
    }
}

/// Write every action in `set` as a compact key-hint run.
fn write_action_hints(set: &ActionSet) {
    let mut first = true;
    for action in set.iter() {
        // A leading underscore marks a host-driven frame action.
        if action.token().starts_with('_') {
            continue;
        }
        if !first {
            write_text(" ");
        }
        first = false;
        write_hint(action);
    }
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

/// The two-digit menu choices (10 GPU demo, 11 3D Workloads) must be checked
/// before `first_token`, which would otherwise route "10"/"11" to game 1.
fn menu_is_two_digit(line: &[u8], tens: u8, ones: u8) -> bool {
    let mut chars = line
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace());
    chars.next() == Some(tens) && chars.next() == Some(ones) && chars.next().is_none()
}

fn menu_is_10(line: &[u8]) -> bool {
    menu_is_two_digit(line, b'1', b'0')
}

fn menu_is_11(line: &[u8]) -> bool {
    menu_is_two_digit(line, b'1', b'1')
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

fn print_umpire_2p_intro() {
    print_frame("Rock, Paper, Scissors — 2 players");
    write_text(
        "  Both players choose in secret; the round resolves when both have chosen.\n  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Keys: [R]ock  [P]aper  [S]cissors  [H]elp  [Q] Menu\n",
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

    let mut line = [0u8; LINE_CAP + 1];
    let mut event_buf = [0u8; 512];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let phase = game.phase();
        let over = phase == GamePhase::Over;

        let seat = if over {
            0u8
        } else if game.can_submit(0) {
            0u8
        } else if game.can_submit(1) {
            1u8
        } else {
            0u8
        };

        let mut set = ActionSet::new();
        game.actions(seat, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_umpire_2p_intro();
            first = false;
        }

        if over {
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
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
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
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        print_umpire_2p_status(&game);
        if let Some(last) = game.last() {
            print(format_args!(
                "  Last: Seat 1 {} · Seat 2 {} · {}\n",
                move_word(last.moves[0]),
                move_word(last.moves[1]),
                two_seat_round_sentence(last.outcomes)
            ));
        }
        if seat == 1 && game.has_submitted(0) {
            write_text("  Seat 1 is locked in. Pass to Seat 2.\n");
        }
        if let Some(text) = notice.take() {
            write_text(text);
        }
        print(format_args!("  Seat {}, choose ", seat + 1));
        write_action_hints(&set);
        write_text(" > ");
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
            notice = Some(
                "  Both players choose in secret; the round resolves after both.\n  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Keys: R/rock, P/paper, S/scissors, H/help, Q/menu.\n",
            );
            continue;
        }
        let Some(mv) = parse_rps(&line[..len]) else {
            notice = Some("  That isn't a move. Use R, P, S, H, or Q.\n");
            continue;
        };

        let mut cmd = [0u8; 8];
        let cmd_len = {
            let mut sink = EventSink::new(&mut cmd);
            let _ = write!(sink, "MOVE {}", mv.as_char());
            sink.len()
        };
        let result = {
            let mut sink = EventSink::new(&mut event_buf);
            game.submit(seat, &cmd[..cmd_len], &mut sink)
        };

        if let Err(_) = result {
            write_text("\n  That move wasn't accepted. Try again.\n");
        }
    }
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GameChoice {
    Rps,
    Checkers,
    Theseus,
    Lokarta,
    Chess,
    Minesweeper,
    ColourCube,
    ByteYMice,
    WorldMaker,
}

const RPS_MODES: &[(&str, &str)] = &[("1", "1P vs computer"), ("2", "2P hot-seat")];
const CHESS_MODES: &[(&str, &str)] = &[("1", "1P vs computer"), ("2", "2P hot-seat")];
const CHECKERS_MODES: &[(&str, &str)] = &[("1", "2P hot-seat")];
const THESEUS_MODES: &[(&str, &str)] = &[("1", "1P autopilot puzzle")];
const LOKARTA_MODES: &[(&str, &str)] = &[("1", "1P story")];
const MINESWEEPER_MODES: &[(&str, &str)] = &[("1", "1P classic")];
const COLOUR_CUBE_MODES: &[(&str, &str)] = &[("1", "1P puzzle")];
const BYTE_Y_MICE_MODES: &[(&str, &str)] = &[("1", "1P maze chase"), ("2", "Demo auto-play")];

impl GameChoice {
    fn title(self) -> &'static str {
        match self {
            Self::Rps => "Rock, Paper, Scissors",
            Self::Checkers => "Checkers",
            Self::Theseus => "Theseus — maze mouse",
            Self::Lokarta => "Lokarta — Crow's Curse",
            Self::Chess => "Chess",
            Self::Minesweeper => "Minesweeper",
            Self::ColourCube => "Colour Cube",
            Self::WorldMaker => "Lokarta: World Maker",
            Self::ByteYMice => "Byte-Y-Mice",
        }
    }

    fn modes(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Rps => RPS_MODES,
            Self::Checkers => CHECKERS_MODES,
            Self::Theseus => THESEUS_MODES,
            Self::Lokarta => LOKARTA_MODES,
            Self::Chess => CHESS_MODES,
            Self::Minesweeper => MINESWEEPER_MODES,
            Self::ColourCube => COLOUR_CUBE_MODES,
            Self::WorldMaker => &[("1", "1P adventure")],
            Self::ByteYMice => BYTE_Y_MICE_MODES,
        }
    }
}

fn game_menu_actions() -> ActionSet {
    let mut set = ActionSet::new();
    push_action(&mut set, ActionId::SelectGame, "1", "Rock, Paper, Scissors");
    push_action(&mut set, ActionId::SelectGame, "2", "Checkers");
    push_action(&mut set, ActionId::SelectGame, "3", "Theseus");
    push_action(&mut set, ActionId::SelectGame, "4", "Lokarta");
    push_action(&mut set, ActionId::SelectGame, "5", "Chess");
    push_action(&mut set, ActionId::SelectGame, "6", "Minesweeper");
    push_action(&mut set, ActionId::SelectGame, "7", "Colour Cube");
    push_action(&mut set, ActionId::SelectGame, "8", "Byte-Y-Mice");
    push_action(&mut set, ActionId::SelectGame, "9", "Lokarta: World Maker");
    push_action(&mut set, ActionId::SelectGame, "10", "GPU demo");
    push_action(&mut set, ActionId::SelectGame, "11", "3D Workloads");
    push_action(&mut set, ActionId::Quit, "q", "Quit");
    set
}

fn print_game_menu(set: &ActionSet) {
    print(format_args!("\n{}\n  ARM GAME APPLIANCE\n{}\n", SEP, SEP));
    for action in set.iter() {
        match single_char(action.token()) {
            Some(ch) => print(format_args!(
                "  {}) {}\n",
                ch.to_ascii_uppercase(),
                action.label()
            )),
            None => print(format_args!("  {}) {}\n", action.token(), action.label())),
        }
    }
    write_text("\n  Choose a game (1-11 or Q): ");
}

fn mode_actions(choice: GameChoice) -> ActionSet {
    let mut set = ActionSet::new();
    for (token, label) in choice.modes() {
        push_action(&mut set, ActionId::SelectGame, token, label);
    }
    push_action(&mut set, ActionId::Menu, "q", "Back");
    set
}

fn print_mode_menu(choice: GameChoice, set: &ActionSet) {
    print_frame(choice.title());
    write_text("  Choose a play mode.\n\n");
    for action in set.iter() {
        match single_char(action.token()) {
            Some(ch) => print(format_args!(
                "  {}) {}\n",
                ch.to_ascii_uppercase(),
                action.label()
            )),
            None => print(format_args!("  {}) {}\n", action.token(), action.label())),
        }
    }
    match choice.modes().len() {
        0 | 1 => write_text("\n  Choose 1 or Q: "),
        count => print(format_args!("\n  Choose 1-{} or Q: ", count)),
    }
}

fn choose_mode(choice: GameChoice) -> Option<u8> {
    let mut line = [0u8; LINE_CAP + 1];
    loop {
        let set = mode_actions(choice);
        clear_screen();
        emit_actions(&set);
        print_mode_menu(choice, &set);
        let len = read_line(&mut line)?;
        let command = match first_token(&line[..len]) {
            Some(command) => command,
            None => continue,
        };
        if command == b'q' || command == b'Q' {
            return None;
        }
        if (b'1'..=b'9').contains(&command) {
            let number = usize::from(command - b'0');
            if number >= 1 && number <= choice.modes().len() {
                return Some(number as u8);
            }
        }
        write_text("\n  Please choose a listed mode, or Q to go back.\n");
    }
}

fn run_game_choice(choice: GameChoice, world: &mut game_core::world_maker::WorldMakerGame) {
    let Some(mode) = choose_mode(choice) else {
        return;
    };
    match choice {
        GameChoice::WorldMaker => run_world_maker(world),
        GameChoice::Rps => {
            if mode == 1 {
                run_umpire_1p();
            } else {
                run_umpire_2p();
            }
        }
        GameChoice::Checkers => run_checkers_2p(),
        GameChoice::Theseus => run_theseus(),
        GameChoice::Lokarta => run_lokarta(),
        GameChoice::Chess => {
            if mode == 1 {
                run_chess_1p();
            } else {
                run_chess_2p();
            }
        }
        GameChoice::Minesweeper => run_minesweeper(),
        GameChoice::ColourCube => run_colour_cube(),
        GameChoice::ByteYMice => run_byte_y_mice(mode == 2),
    }
}

/// `#[no_mangle] game_app_main` — the C `_start` calls this and exits with the
/// returned status.
#[no_mangle]
pub extern "C" fn game_app_main() -> i32 {
    let mut world = game_core::world_maker::WorldMakerGame::new();
    let mut line = [0u8; LINE_CAP + 1];
    loop {
        let set = game_menu_actions();
        clear_screen();
        emit_actions(&set);
        print_game_menu(&set);
        let Some(len) = read_line(&mut line) else {
            return 0;
        };
        if menu_is_10(&line[..len]) {
            gpu_demo::run_gpu_demo();
            continue;
        }
        if menu_is_11(&line[..len]) {
            spin_demo::run_spin_demo();
            continue;
        }
        match first_token(&line[..len]) {
            Some(b'1') => run_game_choice(GameChoice::Rps, &mut world),
            Some(b'2') => run_game_choice(GameChoice::Checkers, &mut world),
            Some(b'3') => run_game_choice(GameChoice::Theseus, &mut world),
            Some(b'4') => run_game_choice(GameChoice::Lokarta, &mut world),
            Some(b'5') => run_game_choice(GameChoice::Chess, &mut world),
            Some(b'6') => run_game_choice(GameChoice::Minesweeper, &mut world),
            Some(b'7') => run_game_choice(GameChoice::ColourCube, &mut world),
            Some(b'8') => run_game_choice(GameChoice::ByteYMice, &mut world),
            Some(b'9') => run_game_choice(GameChoice::WorldMaker, &mut world),
            Some(b'q') | Some(b'Q') => return 0,
            Some(_) => write_text("\n  Please choose 1-11 or Q.\n"),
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

fn print_umpire_1p_intro() {
    print_frame("Rock, Paper, Scissors — You vs Computer");
    write_text(
        "  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Each round you choose one move; the computer answers immediately.\n  Keys: [R]ock  [P]aper  [S]cissors  [H]elp  [Q] Menu\n",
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

    let mut line = [0u8; LINE_CAP + 1];
    let mut announced = false;
    let mut first = true;
    let mut last: Option<(Move, Move, Outcome)> = None;
    let mut notice: Option<&'static str> = None;

    loop {
        let state = *authority.state();
        let over = state.phase == Phase::MatchOver;

        let mut set = ActionSet::new();
        if over {
            push_action(&mut set, ActionId::NewMatch, "n", "New match");
            push_action(&mut set, ActionId::Menu, "q", "Menu");
        } else {
            push_action(&mut set, ActionId::PlayMove, "r", "Rock");
            push_action(&mut set, ActionId::PlayMove, "p", "Paper");
            push_action(&mut set, ActionId::PlayMove, "s", "Scissors");
            push_action(&mut set, ActionId::ShowHelp, "h", "Help");
            push_action(&mut set, ActionId::Menu, "q", "Menu");
        }

        clear_screen();
        emit_actions(&set);
        if first {
            print_umpire_1p_intro();
            first = false;
        }

        if over {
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
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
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
                first = true;
                last = None;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        print_umpire_1p_status(&state);
        if let Some((you, ai, outcome)) = last {
            print(format_args!(
                "  Last: You {} · Computer {} · {}\n",
                move_word(you),
                move_word(ai),
                rps_round_sentence(outcome)
            ));
        }
        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Your move ");
        write_action_hints(&set);
        write_text(" > ");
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
            notice = Some(
                "  Rock beats scissors · Scissors beat paper · Paper beats rock.\n  Keys: R/rock, P/paper, S/scissors, H/help, Q/menu.\n",
            );
            continue;
        }
        let Some(mv) = parse_rps(&line[..len]) else {
            notice = Some("  That isn't a move. Use R, P, S, H, or Q.\n");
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
            last = Some((mv, ai, outcome));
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

/// Render the `PlayMove` entries of the current action set as a numbered list.
/// Returns the number of legal moves offered (`0` when the seat cannot move).
fn print_checkers_moves(set: &ActionSet) -> usize {
    let mut count = 0usize;
    for action in set.iter() {
        if action.id() == ActionId::PlayMove {
            if count == 0 {
                write_text("\n  Legal moves:\n");
            }
            print(format_args!("   {}. {}\n", action.token(), action.label()));
            count += 1;
        }
    }
    if count == 0 {
        write_text("\n  No legal moves available.\n");
    }
    count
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
            value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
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

    let mut line = [0u8; LINE_CAP + 1];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let state = *game.state();
        let seat = if state.turn == PLAYER_RED { 0u8 } else { 1u8 };
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(if over { 0 } else { seat }, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_checkers_header();
            print_checkers_legend();
            first = false;
        }
        print_checkers_board(&state);

        if over {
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
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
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
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N or Q.\n");
            continue;
        }

        let (red, black) = state.piece_counts();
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
        if state.must_continue_from.is_some() {
            write_text("  Continue the jump with the same piece.\n");
        }
        if let Some(text) = notice.take() {
            write_text(text);
        }
        let moves = state.legal_moves();
        let move_count = print_checkers_moves(&set);
        if move_count > 0 {
            print(format_args!("  Choose 1-{}", move_count));
        } else {
            write_text("  Choose");
        }
        if actions_contain(&set, ActionId::ShowMoves) {
            write_text(" · 'moves'");
        }
        if actions_contain(&set, ActionId::ShowHelp) {
            write_text(" · 'help'");
        }
        if actions_contain(&set, ActionId::Menu) {
            write_text(" · 'q'");
        }
        write_text(" > ");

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
            notice = Some(
                "  r/R = Red man/king · b/B = Black man/king · . = empty · - = light square\n  Choose a numbered move above, or type 'from to' (e.g. c3 d4 / 20 16).\n",
            );
            continue;
        }
        if trimmed.eq_ignore_ascii_case("hint") || trimmed.eq_ignore_ascii_case("moves") {
            print_checkers_moves(&set);
            continue;
        }

        let mut tokens = trimmed.split_ascii_whitespace();
        let first = tokens.next();
        let second = tokens.next();
        let third = tokens.next();
        let parsed = match (first, second, third) {
            (Some(token), None, None) => token.parse::<usize>().ok().and_then(|number| {
                if number >= 1 && number <= move_count {
                    // Action tokens are 1..N in legal-move order; map back.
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
            notice =
                Some("  That move isn't legal. Choose a numbered move, 'moves', 'help', or 'q'.\n");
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
                notice = None;
            }
            Err(_) => {
                notice = Some(
                    "  That move isn't legal. Choose a numbered move, 'moves', 'help', or 'q'.\n",
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Chess 1P vs AI / 2P hot-seat (game-core)
// ---------------------------------------------------------------------------

fn print_chess_intro(solo: bool) {
    if solo {
        print_frame("Chess — You vs Computer");
        write_text(
            "  You play White; the computer answers as Black.\n  Pick a piece square, then a destination square.\n  Promotion defaults to queen; use e7e8q/e7e8r/e7e8b/e7e8n for others.\n  'back' clears a selected piece.  H Help   Q Menu\n",
        );
    } else {
        print_frame("Chess — 2 players");
        write_text(
            "  Seat 1 = White (bottom) · Seat 2 = Black (top) · White moves first.\n  Pick a piece square, then a destination square.\n  Promotion defaults to queen; use e7e8q/e7e8r/e7e8b/e7e8n for others.\n  'back' clears a selected piece.  H Help   Q Menu\n",
        );
    }
}

fn chess_turn_text(game: &ChessGame, solo: bool) {
    if solo {
        write_text("  You are White.  ");
    } else if game.can_submit(0) {
        write_text("  Seat 1 (White) to move.  ");
    } else {
        write_text("  Seat 2 (Black) to move.  ");
    }
    if game.selected().is_some() {
        write_text("Piece selected: choose a destination or 'back'.");
    } else {
        write_text("Choose a piece.");
    }
    write_text("\n");
}

fn run_chess_1p() {
    run_chess(true);
}

fn run_chess_2p() {
    run_chess(false);
}

fn run_chess(solo: bool) {
    let mut game = ChessGame::new();
    game.reset(42);

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 4096];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;
        let seat = if over || solo {
            0u8
        } else if game.can_submit(0) {
            0u8
        } else {
            1u8
        };

        let mut set = ActionSet::new();
        game.actions(if over { 0 } else { seat }, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_chess_intro(solo);
            first = false;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(if over { 0 } else { seat }, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                let result = match (solo, game.winner()) {
                    (true, Some(0)) => "You win",
                    (true, Some(1)) => "Computer wins",
                    (false, Some(0)) => "White (Seat 1) wins",
                    (false, Some(1)) => "Black (Seat 2) wins",
                    _ => "Draw",
                };
                print(format_args!(
                    "\n  Chess over — {}.  Hash 0x{:016x}\n",
                    result,
                    game.hash()
                ));
                announced = true;
            }
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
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
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new match) or Q (menu).\n");
            continue;
        }

        chess_turn_text(&game, solo);
        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Action ");
        write_action_hints(&set);
        write_text(" > ");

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
            notice = Some(
                "  Pick a highlighted from-square, then a destination square.\n  Example: e2, then e4 (or type e2e4). 'back' clears a selection.\n  Promotion defaults to queen; use e7e8q, e7e8r, e7e8b, or e7e8n.\n  H/help, Q/menu. Over: N/new, Q/menu.\n",
            );
            continue;
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(seat, &line[..len], &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
                if solo && game.phase() == GamePhase::Active && !game.can_submit(0) {
                    let mut ai_buf = [0u8; 128];
                    let ai_len = {
                        let mut sink = EventSink::new(&mut ai_buf);
                        let moved = game.ai_step(2, &mut sink);
                        if !moved {
                            notice = Some("  The computer has no legal reply.\n");
                        }
                        sink.len()
                    };
                    if ai_len > 0 {
                        let events = core::str::from_utf8(&ai_buf[..ai_len]).unwrap_or("");
                        write_text("\n  ");
                        write_text(events);
                    }
                }
            }
            Err(_) => {
                notice = Some(
                    "  That move isn't legal. Pick a highlighted from-square, then a destination.\n",
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Minesweeper 1P (game-core)
// ---------------------------------------------------------------------------

fn print_minesweeper_intro() {
    print_frame("Minesweeper — 1 player");
    write_text(
        "  8x8 board, 10 mines. Move the cursor with Up/Down/Left/Right,\n  then Reveal or Flag the bracketed cell. The first reveal is safe.\n  H Help   Q Menu\n",
    );
}

fn run_minesweeper() {
    let mut game = MinesweeperGame::new();
    game.reset(42);

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 2048];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(0, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_minesweeper_intro();
            first = false;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(0, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                let result = if game.winner().is_some() {
                    "Board cleared"
                } else {
                    "Mine detonated"
                };
                print(format_args!(
                    "\n  Minesweeper over — {}.  Hash 0x{:016x}\n",
                    result,
                    game.hash()
                ));
                announced = true;
            }
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            let text = core::str::from_utf8(&line[..len]).unwrap_or("").trim();
            if command == b'q' || command == b'Q' {
                return;
            }
            if command == b'n' || command == b'N' || text.eq_ignore_ascii_case("new") {
                game.reset(42);
                announced = false;
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new board) or Q (menu).\n");
            continue;
        }

        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Action ");
        write_action_hints(&set);
        write_text(" > ");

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
            notice = Some(
                "  Move the cursor with Up/Down/Left/Right (u/d/l/r).\n  Reveal (enter) or Flag (f) the bracketed cell.\n  The first reveal is always safe. H/help, Q/menu.\n",
            );
            continue;
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(0, &line[..len], &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
            }
            Err(_) => {
                notice = Some("  That action isn't valid here. Use Up/Down/Left/Right, Reveal, or Flag.\n");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Colour Cube 1P (game-core / published ldlt-color-cube)
// ---------------------------------------------------------------------------

fn print_colour_cube_intro() {
    print_frame("Colour Cube — 1 player");
    write_text(
        "  A seeded 25-turn scramble of a 3x3 cube. Apply face turns U/R/F/D/L/B;\n  each has a clockwise, half-turn (2), and counter-clockwise (') form.\n  Solve every face to one colour.  H Help   Q Menu\n",
    );
}

fn run_colour_cube() {
    let mut game = ColorCubeGame::new();
    game.reset(42);

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 4096];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(0, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_colour_cube_intro();
            first = false;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(0, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                print(format_args!(
                    "\n  Solved!  Hash 0x{:016x}\n",
                    game.hash()
                ));
                announced = true;
            }
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            let text = core::str::from_utf8(&line[..len]).unwrap_or("").trim();
            if command == b'q' || command == b'Q' {
                return;
            }
            if command == b'n' || command == b'N' || text.eq_ignore_ascii_case("new") {
                game.reset(42);
                announced = false;
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new scramble) or Q (menu).\n");
            continue;
        }

        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Action ");
        write_action_hints(&set);
        write_text(" > ");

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
            notice = Some(
                "  Face turns: U/R/F/D/L/B, plus 2 for a half-turn and ' for\n  counter-clockwise (for example R2 or U'). H/help, Q/menu.\n",
            );
            continue;
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(0, &line[..len], &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
            }
            Err(_) => {
                notice = Some("  That isn't a face turn. Use U/R/F/D/L/B, 2, or '.\n");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Byte-Y-Mice 1P maze chase (game-core / published ldlt-bym)
// ---------------------------------------------------------------------------

fn print_byte_y_mice_intro() {
    print_frame("Byte-Y-Mice — maze chase");
    write_text(
        "  Eat every crumb and cheese while avoiding the cats and other creatures.\n  Move: Up/Down/Left/Right · Wait advances one tick · Step repeats your last\n  direction. Demo mode auto-plays with the guest's own simple policy; choose\n  Take control to return to manual play. Jump jumps two cells when you have\n  boot charges. Cheese scares cats; a shield calms dogs; waiting calms owls.\n  H Help   Q Menu\n",
    );
}

enum SeedChoice {
    Seed(u64),
    Invalid,
    Eof,
}

fn ask_seed() -> SeedChoice {
    let mut buf = [0u8; LINE_CAP + 1];
    write_text("  Seed (decimal or 0x hex, blank = 42) > ");
    loop {
        let Some(len) = read_line(&mut buf) else {
            return SeedChoice::Eof;
        };
        let text = core::str::from_utf8(&buf[..len]).unwrap_or("").trim();
        // Presentation frames can arrive while this blocking prompt is open.
        if text.eq_ignore_ascii_case("_frame") || text.eq_ignore_ascii_case("frame") {
            continue;
        }
        if text.is_empty() {
            return SeedChoice::Seed(42);
        }
        let parsed = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            u64::from_str_radix(hex, 16).ok()
        } else {
            text.parse::<u64>().ok()
        };
        return parsed.map_or(SeedChoice::Invalid, SeedChoice::Seed);
    }
}

fn run_byte_y_mice(demo: bool) {
    let mut game = ByteYMiceGame::new();
    game.reset(42);
    if demo {
        game.arm_demo();
    }

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 4096];
    let mut event_buf = [0u8; 512];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(0, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_byte_y_mice_intro();
            first = false;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(0, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                let result = if game.winner().is_some() {
                    "Level cleared"
                } else {
                    "Caught — game over"
                };
                print(format_args!(
                    "\n  Byte-Y-Mice over — {}.  Score {}.  Hash 0x{:016x}\n",
                    result,
                    game.game().score(),
                    game.hash()
                ));
                announced = true;
            }
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
            let Some(len) = read_line(&mut line) else {
                return;
            };
            let Some(command) = first_token(&line[..len]) else {
                continue;
            };
            let text = core::str::from_utf8(&line[..len]).unwrap_or("").trim();
            if command == b'q' || command == b'Q' {
                return;
            }
            if text.eq_ignore_ascii_case("seed") {
                match ask_seed() {
                    SeedChoice::Seed(seed) => {
                        game.reset(seed);
                        if demo {
                            game.arm_demo();
                        }
                        announced = false;
                        first = true;
                        notice = None;
                    }
                    SeedChoice::Invalid => {
                        notice = Some("  Seed must be decimal or 0x hexadecimal.\n");
                    }
                    SeedChoice::Eof => return,
                }
                continue;
            }
            if command == b'n' || command == b'N' || text.eq_ignore_ascii_case("new") {
                game.reset(42);
                if demo {
                    game.arm_demo();
                }
                announced = false;
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new maze) or Q (menu).\n");
            continue;
        }

        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Action ");
        write_action_hints(&set);
        write_text(" > ");

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let Some(command) = first_token(&line[..len]) else {
            continue;
        };
        if command == b'q' || command == b'Q' {
            return;
        }
        let text = core::str::from_utf8(&line[..len]).unwrap_or("").trim();
        if text.eq_ignore_ascii_case("seed") {
            match ask_seed() {
                SeedChoice::Seed(seed) => {
                    game.reset(seed);
                    if demo {
                        game.arm_demo();
                    }
                    announced = false;
                    first = true;
                    notice = None;
                }
                SeedChoice::Invalid => {
                    notice = Some("  Seed must be decimal or 0x hexadecimal.\n");
                }
                SeedChoice::Eof => return,
            }
            continue;
        }
        if is_help(&line[..len]) {
            notice = Some(
                "  Move with up/down/left/right; wait advances one tick.\n  Step repeats your last direction (the browser can auto-step it).\n  Demo mode auto-plays; manual takes control back. Jumps use boots.\n  Cheese scares cats, shield calms dogs, and waiting calms owls.\n  Seed starts a new board from a decimal/hex seed.\n  H/help, Q/menu.\n",
            );
            continue;
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(0, &line[..len], &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
            }
            Err(_) => {
                notice = Some(
                    "  That isn't a valid action. Use up/down/left/right, wait, step, or jump-<dir>.\n",
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Theseus 1P (game-core)
// ---------------------------------------------------------------------------

fn print_theseus_intro() {
    print_frame("Theseus — maze mouse");
    write_text(
        "  Guide Shannon's mouse to the goal (G) at (4,4). Its arrow shows the\n  current heading: ^ north, > east, v south, < west. Bumping a wall is safe:\n  the mouse stays put and the relay memory turns.\n  Manual keys: N/E/S/W. Autopilot [A] hands over to the mouse's own\n  explore/goal strategy; [Space] Step advances one decision; M takes control\n  back so N/E/S/W return. The MEM grid shows the relay memory per cell.\n  H Help   Q Menu\n",
    );
}

fn run_theseus() {
    let mut game = TheseusGame::new();
    game.reset(42);

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 2048];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut first = true;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(0, &mut set);

        clear_screen();
        emit_actions(&set);
        if first {
            print_theseus_intro();
            first = false;
        }

        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(0, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                print(format_args!(
                    "\n  Solved!  Hash 0x{:016x}\n",
                    game.hash()
                ));
                announced = true;
            }
            write_text("  ");
            write_action_hints(&set);
            write_text(" > ");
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
                first = true;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new match) or Q (menu).\n");
            continue;
        }

        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  Action ");
        write_action_hints(&set);
        write_text(" > ");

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
            notice = Some(
                "  Guide the mouse (^ > v < shows its heading) to G at (4,4).\n  A bump is a valid move: you stay put.\n  Manual mode: N/north, E/east, S/south, W/west.\n  Autopilot: A/auto to hand over, Space/Step to advance one decision,\n  M/manual to take control back. The MEM grid is the relay memory.\n  H/help, Q/menu. Solved: N/new, Q/menu.\n",
            );
            continue;
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(0, &line[..len], &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
            }
            Err(_) => {
                notice = Some(
                    "  That isn't a valid action. Manual: N, E, S, W, A (autopilot).\n  Autopilot: Step, M (take control). H help, Q menu.\n",
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Lokarta: Crow's Curse 1P (game-core / vendored textcore)
// ---------------------------------------------------------------------------

/// `true` when the action set offers `token` (case-insensitive).
fn actions_have_token(set: &ActionSet, token: &str) -> bool {
    set.iter()
        .any(|action| action.token().eq_ignore_ascii_case(token))
}

fn is_lokarta_help(line: &[u8]) -> bool {
    let text = core::str::from_utf8(line).unwrap_or("").trim();
    text.eq_ignore_ascii_case("help") || text.eq_ignore_ascii_case("h") || text == "?"
}

/// The debug escape hatch: the view never prints the hash, so Help does.
fn print_lokarta_help(hash: u64) {
    print(format_args!(
        "  Lokarta — Crow's Curse\n  Choose a number from the Actions menu. Enter accepts the first choice.\n  On the custom-name screen, type a name and press Enter.\n  H help  ·  Q menu  ·  N new match after the run ends.\n  Hash 0x{:016x}\n\n  Press Enter to return.\n",
        hash
    ));
}

fn run_lokarta() {
    // No textcore allocation is live at entry. The bump allocator never frees;
    // this is the only safe point to reclaim its whole heap.
    reset_allocator();

    let mut game = TextcoreGame::new();
    game.reset(42);

    let mut line = [0u8; LINE_CAP + 1];
    let mut view_buf = [0u8; 8192];
    let mut event_buf = [0u8; 256];
    let mut announced = false;
    let mut notice: Option<&'static str> = None;

    loop {
        let over = game.phase() == GamePhase::Over;

        let mut set = ActionSet::new();
        game.actions(0, &mut set);

        clear_screen();
        emit_actions(&set);

        // The view owns the title, art, HUD, body, log, and numbered actions.
        {
            let mut sink = EventSink::new(&mut view_buf);
            game.view(0, &mut sink);
            write_text(sink.as_str());
        }

        if over {
            if !announced {
                let result = match game.winner() {
                    Some(0) => "Victory",
                    _ => "Defeat",
                };
                print(format_args!("\n  Run over — {}.\n", result));
                announced = true;
            }
            write_text("  > ");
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
                // Reset in place; do not reset the allocator while the current
                // game's strings are still reachable.
                game.reset(42);
                announced = false;
                notice = None;
                continue;
            }
            write_text("\n  Please enter N (new match) or Q (menu).\n");
            continue;
        }

        if let Some(text) = notice.take() {
            write_text(text);
        }
        write_text("  > ");

        let Some(len) = read_line(&mut line) else {
            return;
        };
        let text = core::str::from_utf8(&line[..len]).unwrap_or("").trim();

        // Empty Enter takes the sensible default: confirm typed text on the
        // custom-name screen, otherwise the first PlayMove action.
        let mut input: &[u8] = &line[..len];
        if text.is_empty() {
            if actions_have_token(&set, "text") {
                input = b"enter";
            } else if actions_contain(&set, ActionId::PlayMove) {
                input = b"1";
            } else {
                continue;
            }
        } else {
            if text.eq_ignore_ascii_case("q") {
                return;
            }
            if is_lokarta_help(&line[..len]) {
                print_lokarta_help(game.hash());
                let Some(_) = read_line(&mut line) else {
                    return;
                };
                continue;
            }
        }

        let (result, event_len) = {
            let mut sink = EventSink::new(&mut event_buf);
            let result = game.submit(0, input, &mut sink);
            (result, sink.len())
        };
        match result {
            Ok(()) => {
                notice = None;
                if event_len > 0 {
                    let events = core::str::from_utf8(&event_buf[..event_len]).unwrap_or("");
                    write_text("\n  ");
                    write_text(events);
                }
            }
            Err(_) => {
                notice = Some(
                    "  That input wasn't accepted here. Pick a number from the menu,\n  press Enter for the first choice, H/help, or Q/menu.\n",
                );
            }
        }
    }
}

fn run_world_maker(game: &mut game_core::world_maker::WorldMakerGame) {
    reset_allocator();
    game.return_to_title();
    let mut line = [0; LINE_CAP + 1];
    let mut frame = [0; 3200];
    loop {
        let mut actions = ActionSet::new();
        game.actions(0, &mut actions);
        push_action(&mut actions, ActionId::Menu, "q", "Appliance menu");
        clear_screen();
        emit_actions(&actions);
        let mut out = EventSink::new(&mut frame);
        game.view(0, &mut out);
        write_text(out.as_str());
        write_action_hints(&actions);
        write_text(" > ");
        let Some(len) = read_line(&mut line) else { return; };
        let input = &line[..len];
        if input.eq_ignore_ascii_case(b"q") { return; }
        out.clear();
        let _ = game.submit(0, input, &mut out);
    }
}
