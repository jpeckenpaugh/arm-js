//! Minesweeper — single-player 8x8 board over the vendored
//! [`crate::mine_sm`] state machine.
//!
//! A thin, transport-neutral GAP/1 adapter. The vendored engine owns the mine
//! layout (SplitMix64 from the seed), adjacency counts, the first-reveal
//! guarantee, flood fill, flags, strikes, and the win/loss condition. This
//! adapter only owns the cursor, the intent grammar, the canonical event lines,
//! and the text projection. It never reimplements a rule.
//!
//! ## Board and cursor
//!
//! Cells are row-major `0..63`, `index = row * 8 + col`. Row 0 is the top row,
//! so the view reads like a normal board. The cursor starts at `(0,0)`.
//! Cursor movement **clamps** at the edges (it does not wrap): `up` on row 0,
//! `down` on row 7, `left` on column 0, and `right` on column 7 are no-ops that
//! still emit a fresh `CURSOR` line.
//!
//! ## Intents
//!
//! `up`/`u`, `down`/`d`, `left`/`l`, `right`/`r`, `reveal`/`enter`, and
//! `flag`/`f`, case-insensitive, each optionally prefixed with `MOVE`. One
//! intent per line. `reveal` and `flag` act on the cursor cell.
//!
//! ## Events
//!
//! - `CURSOR <row> <col>\n` after a move.
//! - `REVEAL <row> <col> <newly> <HIT|SAFE> <terminal> <won>\n`
//! - `FLAG <row> <col> <ON|OFF> <terminal> <won>\n`
//!
//! `terminal`/`won` are `yes`/`no`. A rejected intent writes nothing and leaves
//! the board and cursor exactly as they were.
//!
//! ## Hash
//!
//! FNV-1a 64 over `SEED <hex>\n` followed by each accepted `REVEAL`/`FLAG`
//! line. Cursor movement is UI state and is deliberately **not** folded into
//! the match hash, so replaying the same reveal/flag sequence with the same
//! seed reproduces the hash regardless of how the player navigated.
//!
//! ## Snapshot/restore
//!
//! Not implemented (trait defaults). The vendored engine exposes its full
//! state publicly, so a later version can add a canonical text snapshot; today
//! replaying the accepted transcript is the supported route.

use core::fmt::{self, Write as _};

use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;
use crate::mine_sm::{Action as MineAction, ActionType, BoardState, Rules, StepResult};

/// Board edge length. The vendored engine is fixed at 8.
pub const SIZE: u8 = 8;
/// Number of cells on the board.
pub const CELLS: u8 = SIZE * SIZE;
/// Bombs in the classic 1P board.
pub const BOMBS: u8 = 10;

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi minesweeper-solo 1
game minesweeper
variant solo
seats 1
turn_mode alternating
visibility hidden
board 8x8
bombs 10
rules classic strikes=1
intent move(direction:up|down|left|right) reveal flag
events cursor reveal flag
hash fnv1a64(seed+accepted_reveal_flag)
snapshot none
";

/// Declared action vocabulary for single-player Minesweeper.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "up/down/left/right/reveal/flag",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::ShowHelp,
        name: "show_help",
        label: "Help",
        key: "h",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::Menu,
        name: "menu",
        label: "Menu",
        key: "q",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::NewMatch,
        name: "new_match",
        label: "New match",
        key: "new",
        control: ControlKind::Button,
    },
];

/// The Minesweeper 1P contract.
pub const CONTRACT: Contract = Contract {
    game: "minesweeper",
    variant: "solo",
    version: 1,
    manifest: MANIFEST,
    seats: 1,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Hidden,
    actions: ACTIONS,
};

/// Cursor direction intents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// One parsed intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Cursor(Direction),
    Reveal,
    Flag,
}

/// Fixed-state single-player Minesweeper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinesweeperGame {
    board: BoardState,
    cursor: u8,
    seed: u64,
    hash: u64,
    last: Option<StepResult>,
    phase: GamePhase,
}

impl MinesweeperGame {
    /// A fresh, unstarted game. Call [`Game::reset`] before submitting.
    pub fn new() -> Self {
        Self {
            board: BoardState::new(0, BOMBS, Rules { max_strikes: 1 }),
            cursor: 0,
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            last: None,
            phase: GamePhase::Waiting,
        }
    }

    /// The underlying engine state, for diagnostics and tests. Exposes the
    /// hidden mine mask; never render this directly to a player.
    pub const fn board(&self) -> &BoardState {
        &self.board
    }

    /// Cursor index in `0..64`.
    pub const fn cursor(&self) -> u8 {
        self.cursor
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The last accepted move's raw engine result.
    pub const fn last(&self) -> Option<StepResult> {
        self.last
    }

    fn fold(state: u64, bytes: &[u8]) -> u64 {
        let mut hash = state;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(Fnv1a64::PRIME);
        }
        hash
    }

    fn status_token(&self) -> &'static str {
        if self.board.is_terminal {
            if self.board.is_won {
                "won"
            } else {
                "lost"
            }
        } else {
            "playing"
        }
    }

    /// Render the masked grid. Hidden cells are `#`, flags `F`, detonated
    /// mines `*`, revealed safe cells a digit or `.` for a zero. The cursor
    /// cell is bracketed (`[#]`, `[1]`, ...).
    fn write_board<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "   ")?;
        for col in 0..SIZE {
            write!(out, " {}  ", col)?;
        }
        writeln!(out)?;

        for row in 0..SIZE {
            write!(out, "{}  ", row)?;
            for col in 0..SIZE {
                let index = row * SIZE + col;
                let bit = 1u64 << index;
                let glyph = if (self.board.detonated_mask & bit) != 0 {
                    '*'
                } else if (self.board.flagged_mask & bit) != 0 {
                    'F'
                } else if (self.board.revealed_mask & bit) != 0 {
                    let adjacent = self.board.adj_counts[index as usize];
                    if adjacent == 0 {
                        '.'
                    } else {
                        (b'0' + adjacent) as char
                    }
                } else {
                    '#'
                };
                if index == self.cursor {
                    write!(out, "[{}] ", glyph)?;
                } else {
                    write!(out, " {}  ", glyph)?;
                }
            }
            writeln!(out)?;
        }
        Ok(())
    }

    /// Parse one intent line: a cursor direction, `reveal`, or `flag`,
    /// optionally prefixed with `MOVE`.
    fn parse_command(line: &[u8]) -> Result<Command, Reject> {
        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut tokens = text.split_ascii_whitespace();
        let first = tokens.next().ok_or(Reject::BadLine)?;
        let token = if first.eq_ignore_ascii_case("MOVE") {
            let token = tokens.next().ok_or(Reject::Invalid)?;
            if tokens.next().is_some() {
                return Err(Reject::Invalid);
            }
            token
        } else {
            if tokens.next().is_some() {
                return Err(Reject::Invalid);
            }
            first
        };

        if token.eq_ignore_ascii_case("up") || token.eq_ignore_ascii_case("u") {
            Ok(Command::Cursor(Direction::Up))
        } else if token.eq_ignore_ascii_case("down") || token.eq_ignore_ascii_case("d") {
            Ok(Command::Cursor(Direction::Down))
        } else if token.eq_ignore_ascii_case("left") || token.eq_ignore_ascii_case("l") {
            Ok(Command::Cursor(Direction::Left))
        } else if token.eq_ignore_ascii_case("right") || token.eq_ignore_ascii_case("r") {
            Ok(Command::Cursor(Direction::Right))
        } else if token.eq_ignore_ascii_case("reveal") || token.eq_ignore_ascii_case("enter") {
            Ok(Command::Reveal)
        } else if token.eq_ignore_ascii_case("flag") || token.eq_ignore_ascii_case("f") {
            Ok(Command::Flag)
        } else {
            Err(Reject::Invalid)
        }
    }

    /// Move the cursor, clamping at the board edges. Emits `CURSOR`; does not
    /// touch the match hash.
    fn move_cursor(&mut self, direction: Direction, out: &mut EventSink<'_>) -> Result<(), Reject> {
        let saved = self.cursor;
        let row = self.cursor / SIZE;
        let col = self.cursor % SIZE;
        let (next_row, next_col) = match direction {
            Direction::Up => (row.saturating_sub(1), col),
            Direction::Down => ((row + 1).min(SIZE - 1), col),
            Direction::Left => (row, col.saturating_sub(1)),
            Direction::Right => (row, (col + 1).min(SIZE - 1)),
        };
        self.cursor = next_row * SIZE + next_col;

        let mut buf = [0u8; 32];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            if write!(sink, "CURSOR {} {}\n", next_row, next_col).is_err() {
                self.cursor = saved;
                return Err(Reject::Overflow);
            }
            sink.len()
        };
        let line = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(line).is_err() {
            self.cursor = saved;
            return Err(Reject::Overflow);
        }
        Ok(())
    }

    /// Apply a reveal or flag at the cursor. Rejects without mutating when the
    /// engine reports the action invalid.
    fn apply(&mut self, action_type: ActionType, out: &mut EventSink<'_>) -> Result<(), Reject> {
        let saved = self.clone();
        let cell = self.cursor;
        let result = self.board.step(MineAction { action_type, cell });
        if !result.valid_move {
            *self = saved;
            return Err(Reject::Invalid);
        }
        self.last = Some(result);

        let row = cell / SIZE;
        let col = cell % SIZE;
        let mut buf = [0u8; 80];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            let written = match action_type {
                ActionType::Reveal => write!(
                    sink,
                    "REVEAL {} {} {} {} {} {}\n",
                    row,
                    col,
                    result.newly_revealed,
                    if result.hit_bomb { "HIT" } else { "SAFE" },
                    if result.terminal { "yes" } else { "no" },
                    if result.won { "yes" } else { "no" }
                ),
                ActionType::Flag => {
                    let on = (self.board.flagged_mask & (1u64 << cell)) != 0;
                    write!(
                        sink,
                        "FLAG {} {} {} {} {}\n",
                        row,
                        col,
                        if on { "ON" } else { "OFF" },
                        if result.terminal { "yes" } else { "no" },
                        if result.won { "yes" } else { "no" }
                    )
                }
            };
            if written.is_err() {
                *self = saved;
                return Err(Reject::Overflow);
            }
            sink.len()
        };
        let line = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(line).is_err() {
            *self = saved;
            return Err(Reject::Overflow);
        }

        self.hash = Self::fold(self.hash, line.as_bytes());
        if result.terminal {
            self.phase = GamePhase::Over;
        }
        Ok(())
    }
}

impl Default for MinesweeperGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for MinesweeperGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.board = BoardState::new(seed, BOMBS, Rules { max_strikes: 1 });
        self.cursor = 0;
        self.seed = seed;
        self.last = None;
        self.phase = GamePhase::Active;

        let mut buf = [0u8; 32];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            let _ = write!(sink, "SEED {:016x}\n", seed);
            sink.len()
        };
        self.hash = Self::fold(Fnv1a64::OFFSET_BASIS, &buf[..len]);
    }

    fn can_submit(&self, seat: u8) -> bool {
        seat == 0 && self.phase == GamePhase::Active
    }

    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        if seat != 0 {
            return Err(Reject::WrongSeat);
        }
        match self.phase {
            GamePhase::Waiting => return Err(Reject::NotReady),
            GamePhase::Over => return Err(Reject::Over),
            GamePhase::Active => {}
        }

        match Self::parse_command(line)? {
            Command::Cursor(direction) => self.move_cursor(direction, out),
            Command::Reveal => self.apply(ActionType::Reveal, out),
            Command::Flag => self.apply(ActionType::Flag, out),
        }
    }

    fn view(&self, _seat: u8, out: &mut EventSink<'_>) {
        let result = (|| -> fmt::Result {
            self.write_board(out)?;
            let flags = self.board.flagged_mask.count_ones();
            writeln!(
                out,
                "BOMBS {}  FLAGS {}  LEFT {}",
                self.board.num_bombs,
                flags,
                u32::from(self.board.num_bombs).saturating_sub(flags)
            )?;
            writeln!(
                out,
                "STRIKES {}/{}  STATUS {}  MOVES {}",
                self.board.strikes,
                self.board.rules.max_strikes,
                self.status_token(),
                self.board.move_count
            )?;
            writeln!(
                out,
                "CURSOR {} {}  HASH {:016x}",
                self.cursor / SIZE,
                self.cursor % SIZE,
                self.hash
            )
        })();
        let _ = result;
    }

    fn actions(&self, seat: u8, out: &mut ActionSet) {
        out.clear();
        if seat != 0 {
            return;
        }
        match self.phase {
            GamePhase::Over => {
                out.push(ActionId::NewMatch, "new", "New match");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Active => {
                out.push(ActionId::PlayMove, "up", "Up");
                out.push(ActionId::PlayMove, "down", "Down");
                out.push(ActionId::PlayMove, "left", "Left");
                out.push(ActionId::PlayMove, "right", "Right");
                out.push(ActionId::PlayMove, "reveal", "Reveal");
                out.push(ActionId::PlayMove, "flag", "Flag");
                out.push(ActionId::ShowHelp, "h", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Waiting => {
                out.push(ActionId::ShowHelp, "h", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
        }
    }

    fn hash(&self) -> u64 {
        self.hash
    }

    fn phase(&self) -> GamePhase {
        self.phase
    }

    fn winner(&self) -> Option<u8> {
        if self.phase == GamePhase::Over && self.board.is_won {
            Some(0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active() -> MinesweeperGame {
        let mut game = MinesweeperGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut MinesweeperGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 512];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &MinesweeperGame) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &MinesweeperGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    fn board_with(mine_mask: u64) -> MinesweeperGame {
        let mut game = active();
        game.board = BoardState::from_mine_mask(mine_mask, Rules { max_strikes: 1 });
        game
    }

    #[test]
    fn initial_view_masks_mines_and_offers_cursor_actions() {
        let game = active();
        let text = view(&game);
        // Every cell is hidden; the only `#` glyphs are the eight wide grid.
        assert_eq!(text.matches('#').count(), usize::from(CELLS), "{text}");
        assert!(!text.contains("[F]"), "{text}");
        assert!(!text.contains('*'), "{text}");
        assert!(text.contains("BOMBS 10  FLAGS 0  LEFT 10"), "{text}");
        assert!(text.contains("STATUS playing  MOVES 0"), "{text}");
        assert!(text.contains("CURSOR 0 0  HASH "), "{text}");
        // Cursor starts on cell 0 and is bracketed.
        assert!(text.contains("[#]"), "{text}");

        assert_eq!(
            actions(&game, 0),
            vec![
                (ActionId::PlayMove, "up".to_string(), "Up".to_string()),
                (ActionId::PlayMove, "down".to_string(), "Down".to_string()),
                (ActionId::PlayMove, "left".to_string(), "Left".to_string()),
                (ActionId::PlayMove, "right".to_string(), "Right".to_string()),
                (
                    ActionId::PlayMove,
                    "reveal".to_string(),
                    "Reveal".to_string()
                ),
                (ActionId::PlayMove, "flag".to_string(), "Flag".to_string()),
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        assert!(actions(&game, 1).is_empty());
    }

    #[test]
    fn cursor_moves_and_clamps_at_the_edges() {
        let mut game = active();
        assert_eq!(submit(&mut game, 0, "up").0, Ok(()));
        assert_eq!(game.cursor(), 0);
        assert_eq!(submit(&mut game, 0, "left").0, Ok(()));
        assert_eq!(game.cursor(), 0);

        let (result, text) = submit(&mut game, 0, "right");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "CURSOR 0 1\n");
        assert_eq!(game.cursor(), 1);
        assert_eq!(submit(&mut game, 0, "down").0, Ok(()));
        assert_eq!(game.cursor(), 9);

        for _ in 0..20 {
            assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        }
        assert_eq!(game.cursor(), 15); // row 1, col 7 (clamped)
        for _ in 0..20 {
            assert_eq!(submit(&mut game, 0, "d").0, Ok(()));
        }
        assert_eq!(game.cursor(), 63); // bottom-right (clamped)
        assert!(view(&game).contains("CURSOR 7 7 "), "{}", view(&game));

        // Optional `MOVE` prefix and case-insensitivity are accepted.
        assert_eq!(submit(&mut game, 0, "  MOVE   UP  ").0, Ok(()));
        assert_eq!(game.cursor(), 55);
    }

    #[test]
    fn first_reveal_is_always_safe() {
        let mut game = active();
        let before = game.hash();
        let (result, text) = submit(&mut game, 0, "reveal");
        assert_eq!(result, Ok(()), "{text}");
        assert!(text.starts_with("REVEAL 0 0 "), "{text}");
        assert!(text.contains(" SAFE "), "{text}");
        assert_eq!(game.board().strikes, 0);
        assert_eq!(game.board().detonated_mask, 0);
        assert_eq!(game.phase(), GamePhase::Active);
        assert_ne!(game.hash(), before);
        assert!(game.board().revealed_mask & 1 != 0);
    }

    #[test]
    fn flag_toggles_and_the_view_counts_it() {
        let mut game = active();
        let before = game.hash();

        let (result, text) = submit(&mut game, 0, "flag");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "FLAG 0 0 ON no no\n");
        assert!(game.board().flagged_mask & 1 != 0);
        assert_ne!(game.hash(), before);
        let flagged = view(&game);
        assert!(flagged.contains("FLAGS 1  LEFT 9"), "{flagged}");
        assert!(flagged.contains("[F]"), "{flagged}");

        let (result, text) = submit(&mut game, 0, "f");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "FLAG 0 0 OFF no no\n");
        assert_eq!(game.board().flagged_mask & 1, 0);
        assert!(view(&game).contains("FLAGS 0  LEFT 10"), "{}", view(&game));
    }

    #[test]
    fn revealing_a_known_mine_loses_without_a_winner() {
        // A single mine at cell 1: cell 0 is safe, then stepping right and
        // revealing detonates it.
        let mut game = board_with(1 << 1);
        assert_eq!(submit(&mut game, 0, "reveal").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));

        let (result, text) = submit(&mut game, 0, "reveal");
        assert_eq!(result, Ok(()), "{text}");
        assert!(text.contains(" HIT yes no\n"), "{text}");
        assert_eq!(game.board().strikes, 1);
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), None);
        assert!(!game.can_submit(0));
        assert!(view(&game).contains("STATUS lost"), "{}", view(&game));
        assert!(view(&game).contains('*'), "{}", view(&game));
        assert_eq!(submit(&mut game, 0, "reveal").0, Err(Reject::Over));
    }

    #[test]
    fn clearing_a_bomb_free_board_wins() {
        let mut game = board_with(0);
        let (result, text) = submit(&mut game, 0, "reveal");
        assert_eq!(result, Ok(()), "{text}");
        assert!(text.contains(" SAFE yes yes\n"), "{text}");
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert!(view(&game).contains("STATUS won"), "{}", view(&game));
        assert_eq!(
            actions(&game, 0),
            vec![
                (
                    ActionId::NewMatch,
                    "new".to_string(),
                    "New match".to_string()
                ),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
    }

    #[test]
    fn invalid_and_wrong_seat_leave_state_unchanged() {
        let mut game = active();
        // Make cell 0 revealed so a second reveal and a flag there are invalid.
        assert_eq!(submit(&mut game, 0, "reveal").0, Ok(()));
        let before = game.clone();

        assert_eq!(submit(&mut game, 0, "reveal").0, Err(Reject::Invalid));
        assert_eq!(game, before);
        assert_eq!(submit(&mut game, 0, "flag").0, Err(Reject::Invalid));
        assert_eq!(game, before);

        for line in ["", "x", "MOVE", "MOVE x", "up down", "5"] {
            assert!(submit(&mut game, 0, line).0.is_err(), "{line:?}");
            assert_eq!(game, before);
        }

        assert_eq!(submit(&mut game, 1, "up").0, Err(Reject::WrongSeat));
        assert_eq!(submit(&mut game, 2, "reveal").0, Err(Reject::WrongSeat));
        assert_eq!(game, before);

        // A fresh game has not started.
        let mut fresh = MinesweeperGame::new();
        assert_eq!(submit(&mut fresh, 0, "reveal").0, Err(Reject::NotReady));
        assert_eq!(fresh.phase(), GamePhase::Waiting);
    }

    #[test]
    fn hash_is_deterministic_and_cursor_is_excluded() {
        let run = |seed: u64| {
            let mut game = MinesweeperGame::new();
            game.reset(seed);
            let mut transcript = String::new();
            for token in [
                "flag", "flag", "reveal", "down", "right", "left", "up", "right",
            ] {
                let (result, text) = submit(&mut game, 0, token);
                assert_eq!(result, Ok(()), "{token}: {text}");
                transcript.push_str(&text);
            }
            (game.hash(), transcript)
        };
        let (hash_a, text_a) = run(42);
        let (hash_b, text_b) = run(42);
        assert_eq!(text_a, text_b);
        assert_eq!(hash_a, hash_b);

        let (hash_c, _) = run(43);
        assert_ne!(hash_a, hash_c);

        // Cursor movement alone never folds into the match hash.
        let mut game = active();
        let before = game.hash();
        for token in ["up", "down", "left", "right", "right", "down", "left"] {
            assert_eq!(submit(&mut game, 0, token).0, Ok(()));
        }
        assert_eq!(game.hash(), before);
    }

    #[test]
    fn reset_reproduces_a_fresh_board() {
        let mut game = active();
        assert_eq!(submit(&mut game, 0, "right").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "reveal").0, Ok(()));
        assert_ne!(game, active());

        game.reset(42);
        assert_eq!(game, active());
        assert_eq!(game.cursor(), 0);
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn contract_and_action_vocabulary_are_declared() {
        let contract = MinesweeperGame::new().contract();
        assert_eq!(contract.game, "minesweeper");
        assert_eq!(contract.variant, "solo");
        assert_eq!(contract.seats, 1);
        assert_eq!(contract.version, 1);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Hidden);
        assert_ne!(contract.fingerprint(), 0);
        assert!(contract.matches(contract.fingerprint()));

        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
            assert!(CONTRACT.actions.contains(action));
        }
        for id in [
            ActionId::PlayMove,
            ActionId::ShowHelp,
            ActionId::Menu,
            ActionId::NewMatch,
        ] {
            assert!(ACTIONS.iter().any(|a| a.id == id));
        }

        let mut manifest = String::new();
        CONTRACT.write_manifest(&mut manifest).unwrap();
        assert!(manifest.contains("game|minesweeper"));
        assert!(manifest.contains("variant|solo"));
        assert!(manifest.contains("seats|1"));
        assert!(manifest.contains("turn_mode|alternating"));
        assert!(manifest.contains("visibility|hidden"));
        assert!(CONTRACT.manifest.contains("board 8x8"));
        assert!(CONTRACT.manifest.contains("bombs 10"));
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("Seats: 1"));
        assert!(manual.contains("Visibility: hidden"));
    }

    #[test]
    fn snapshot_is_declared_unsupported() {
        let game = active();
        let mut buf = [0u8; 256];
        assert!(game.snapshot(&mut buf).is_none());
        let mut target = active();
        assert!(!target.restore(b"MINESWEEPER 1\n"));
    }

    #[test]
    fn one_seat_referee_activates_after_its_only_join() {
        use crate::referee::{Config, Referee, RefereePhase};

        let mut referee = Referee::new(Config::new(0, 42), MinesweeperGame::new());
        let fingerprint = referee.contract().fingerprint();
        referee.join(0, fingerprint, "p1").expect("seat 0");
        assert_eq!(referee.phase(), RefereePhase::Active);
        assert_eq!(referee.seat_count(), 1);
    }
}
