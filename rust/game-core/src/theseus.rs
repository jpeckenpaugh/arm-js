//! Theseus — Claude Shannon's maze-solving mouse, single player.
//!
//! A thin, transport-neutral GAP/1 adapter over the vendored pure rules engine
//! in [`crate::theseus_sm`]. The adapter owns no rules: it parses the four
//! direction intents, walks the machine with [`Theseus::apply`], and projects
//! the resulting `StepResult` into canonical lines, a text view, and an action
//! set.
//!
//! The mouse starts at `(0,0)` and the goal is `(4,4)` on the 5x5 maze from
//! `TheseusSimProcessing`'s `video1.maze` (compiled in via
//! [`DEFAULT_MAZE_ASCII`]). Bumping a wall is a normal, valid machine event: it
//! does not move the mouse and rotates the relay memory, exactly like the
//! hardware.
//!
//! Intents are a direction token — `N`/`north`, `E`/`east`, `S`/`south`,
//! `W`/`west`, case-insensitive — optionally prefixed with `MOVE`.
//!
//! Hash: FNV-1a 64 over `SEED <hex>\n`, then one canonical
//! `MOVE <dir> <MOVED|BUMP|SOLVED> <from>-><to>\n` line per accepted intent, and
//! (if the goal was reached) one `SOLVED <moves> <state-key>\n` terminal line.
//! The terminal line reports the machine's own `run_moves`/`state_key` before
//! the terminal line itself is folded, so replaying the same intents with the
//! same seed reproduces the hash.
//!
//! Snapshot/restore: **not implemented** (trait defaults). The vendored machine
//! has private strategy latches (`entry`, `entry_lock`, `just_entered`,
//! `goal_moves`, `run_moves`, `status`) with no public setters, so a faithful
//! mid-match reconstruction would need either an upstream snapshot API or a
//! private intent log; replaying the canonical transcript is the supported
//! route today. The referee's own log snapshot is unaffected.

use core::fmt::{self, Write as _};

use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;
use crate::theseus_sm::{
    Action as TheseusAction, Cell, Direction, Maze, Mode, Status, Theseus, GRID,
};

/// The default `TheseusSimProcessing` maze, 11 ASCII lines.
pub const DEFAULT_MAZE_ASCII: &str = include_str!("theseus_maze.txt");

/// Start cell index (`(0,0)`).
pub const START_INDEX: u8 = 0;
/// Goal cell index (`(4,4)`).
pub const GOAL_INDEX: u8 = 24;

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi theseus-solo 1
game theseus
variant solo
seats 1
turn_mode alternating
visibility open
board 5x5
start (0,0)
goal (4,4)
moves N E S W
intent move(direction:N|E|S|W)
events move solved
bump valid
hash fnv1a64(seed+accepted_moves+terminal)
snapshot none
";

/// Declared action vocabulary for Theseus.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "n/e/s/w",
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

/// The Theseus 1P contract.
pub const CONTRACT: Contract = Contract {
    game: "theseus",
    variant: "solo",
    version: 1,
    manifest: MANIFEST,
    seats: 1,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// One accepted intent, retained for views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastStep {
    pub direction: Direction,
    pub moved: bool,
    pub bumped: bool,
    pub solved: bool,
    pub from: Cell,
    pub to: Cell,
}

/// Fixed-state Theseus game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TheseusGame {
    state: Theseus,
    initial: Maze,
    start: Cell,
    goal: Cell,
    seed: u64,
    hash: u64,
    last: Option<LastStep>,
    phase: GamePhase,
    moves: u32,
}

/// Cell at a row-major index in `0..25`.
fn cell(index: u8) -> Cell {
    Cell::from_index(index).expect("cell index is within the 5x5 grid")
}

impl TheseusGame {
    /// A fresh game on the default `video1.maze` layout.
    pub fn new() -> Self {
        // The fixture is compiled in; fall back to the open board rather than
        // panicking if it were ever edited into an unparseable shape.
        let maze = Maze::from_ascii(DEFAULT_MAZE_ASCII).unwrap_or_else(|_| Maze::open());
        Self::from_maze(maze)
    }

    /// A fresh game on a caller-supplied maze, with the standard `(0,0)` start
    /// and `(4,4)` goal. Intended for tests and custom boards.
    pub fn with_maze(maze: Maze) -> Self {
        Self::from_maze(maze)
    }

    fn from_maze(maze: Maze) -> Self {
        let start = cell(START_INDEX);
        let goal = cell(GOAL_INDEX);
        Self {
            state: Theseus::new(maze, start, goal),
            initial: maze,
            start,
            goal,
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            last: None,
            phase: GamePhase::Waiting,
            moves: 0,
        }
    }

    /// The underlying machine, for diagnostics and tests.
    pub const fn state(&self) -> &Theseus {
        &self.state
    }

    /// The initial maze this game resets to.
    pub const fn maze(&self) -> &Maze {
        &self.initial
    }

    pub const fn start(&self) -> Cell {
        self.start
    }

    pub const fn goal(&self) -> Cell {
        self.goal
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Successful cell entries in the current run.
    pub fn run_moves(&self) -> u32 {
        self.state.run_moves()
    }

    pub const fn last(&self) -> Option<LastStep> {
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

    fn mode_token(&self) -> &'static str {
        match self.state.mode() {
            Mode::Explore => "explore",
            Mode::Goal => "goal",
        }
    }

    fn status_token(&self) -> &'static str {
        match self.state.status() {
            Status::Running => "running",
            Status::Solved => "solved",
        }
    }

    fn write_board<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        let mouse = self.state.position();
        let maze = self.state.maze();
        for row in 0..GRID as u8 {
            // Horizontal edge above this row.
            for col in 0..GRID as u8 {
                let here = cell(row * GRID as u8 + col);
                write!(out, "+")?;
                if maze.has_wall(here, Direction::North) {
                    write!(out, "--")?;
                } else {
                    write!(out, "  ")?;
                }
            }
            writeln!(out, "+")?;

            // Cell row with vertical partitions.
            for col in 0..GRID as u8 {
                let here = cell(row * GRID as u8 + col);
                if col == 0 {
                    write!(out, "|")?;
                } else if maze.has_wall(here, Direction::West) {
                    write!(out, "|")?;
                } else {
                    write!(out, " ")?;
                }
                if here == mouse {
                    write!(out, "@ ")?;
                } else if here == self.goal {
                    write!(out, "G ")?;
                } else {
                    write!(out, "  ")?;
                }
            }
            writeln!(out, "|")?;
        }

        // Bottom edge.
        let row = GRID as u8 - 1;
        for col in 0..GRID as u8 {
            let here = cell(row * GRID as u8 + col);
            write!(out, "+")?;
            if maze.has_wall(here, Direction::South) {
                write!(out, "--")?;
            } else {
                write!(out, "  ")?;
            }
        }
        writeln!(out, "+")?;
        Ok(())
    }

    /// Parse a direction intent, accepting `n/north` … and an optional `MOVE`
    /// prefix.
    fn parse_direction(line: &[u8]) -> Result<Direction, Reject> {
        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut tokens = text.split_ascii_whitespace();
        let first = match tokens.next() {
            Some(token) => token,
            None => return Err(Reject::BadLine),
        };
        let token = if first.eq_ignore_ascii_case("MOVE") {
            tokens.next().ok_or(Reject::Invalid)?
        } else {
            first
        };
        if tokens.next().is_some() {
            return Err(Reject::Invalid);
        }
        if token.eq_ignore_ascii_case("n") || token.eq_ignore_ascii_case("north") {
            Ok(Direction::North)
        } else if token.eq_ignore_ascii_case("e") || token.eq_ignore_ascii_case("east") {
            Ok(Direction::East)
        } else if token.eq_ignore_ascii_case("s") || token.eq_ignore_ascii_case("south") {
            Ok(Direction::South)
        } else if token.eq_ignore_ascii_case("w") || token.eq_ignore_ascii_case("west") {
            Ok(Direction::West)
        } else {
            Err(Reject::Invalid)
        }
    }
}

impl Default for TheseusGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for TheseusGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.state = Theseus::new(self.initial, self.start, self.goal);
        self.seed = seed;
        self.last = None;
        self.phase = GamePhase::Active;
        self.moves = 0;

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

        let direction = Self::parse_direction(line)?;
        let saved = self.clone();
        let result = self.state.apply(TheseusAction::Move(direction));

        if !result.valid {
            *self = saved;
            return Err(Reject::Over);
        }

        let outcome = if result.reached_goal {
            "SOLVED"
        } else if result.moved {
            "MOVED"
        } else {
            "BUMP"
        };

        let mut move_buf = [0u8; 96];
        let move_len = {
            let mut sink = EventSink::new(&mut move_buf);
            if write!(
                sink,
                "MOVE {} {} {}->{}\n",
                result.direction, outcome, result.from, result.to
            )
            .is_err()
            {
                *self = saved;
                return Err(Reject::Overflow);
            }
            sink.len()
        };
        let move_line = core::str::from_utf8(&move_buf[..move_len]).unwrap_or("");

        if out.write_str(move_line).is_err() {
            *self = saved;
            return Err(Reject::Overflow);
        }
        self.hash = Self::fold(self.hash, move_line.as_bytes());
        self.last = Some(LastStep {
            direction: result.direction,
            moved: result.moved,
            bumped: result.bumped,
            solved: result.reached_goal,
            from: result.from,
            to: result.to,
        });
        self.moves = self.state.run_moves();

        if result.reached_goal {
            let mut solved_buf = [0u8; 96];
            let solved_len = {
                let mut sink = EventSink::new(&mut solved_buf);
                if write!(
                    sink,
                    "SOLVED {} {:032x}\n",
                    self.state.run_moves(),
                    self.state.state_key()
                )
                .is_err()
                {
                    *self = saved;
                    return Err(Reject::Overflow);
                }
                sink.len()
            };
            let solved_line = core::str::from_utf8(&solved_buf[..solved_len]).unwrap_or("");
            if out.write_str(solved_line).is_err() {
                *self = saved;
                return Err(Reject::Overflow);
            }
            self.hash = Self::fold(self.hash, solved_line.as_bytes());
            self.phase = GamePhase::Over;
        }

        Ok(())
    }

    fn view(&self, _seat: u8, out: &mut EventSink<'_>) {
        let result = (|| -> fmt::Result {
            self.write_board(out)?;
            writeln!(
                out,
                "POS {}  HEAD {}  GOAL {}",
                self.state.position(),
                self.state.heading(),
                self.goal
            )?;
            writeln!(
                out,
                "MODE {}  STATUS {}  MOVES {}",
                self.mode_token(),
                self.status_token(),
                self.state.run_moves()
            )?;
            writeln!(out, "HASH {:016x}", self.hash)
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
                out.push(ActionId::PlayMove, "n", "North");
                out.push(ActionId::PlayMove, "e", "East");
                out.push(ActionId::PlayMove, "s", "South");
                out.push(ActionId::PlayMove, "w", "West");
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
        if self.phase == GamePhase::Over {
            Some(0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active() -> TheseusGame {
        let mut game = TheseusGame::new();
        game.reset(42);
        game
    }

    #[test]
    fn one_seat_referee_activates_after_its_only_join() {
        use crate::referee::{Config, Referee, RefereePhase};

        let mut referee = Referee::new(Config::new(0, 42), TheseusGame::new());
        let fingerprint = referee.contract().fingerprint();
        referee.join(0, fingerprint, "mouse").expect("seat 0");
        assert_eq!(referee.phase(), RefereePhase::Active);
        assert_eq!(referee.seat_count(), 1);
    }

    fn submit(game: &mut TheseusGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 512];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &TheseusGame) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &TheseusGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    #[test]
    fn default_maze_loads() {
        let game = TheseusGame::new();
        let expected = Maze::from_ascii(DEFAULT_MAZE_ASCII).expect("fixture parses");
        assert_eq!(game.maze(), &expected);
        assert_ne!(game.maze(), &Maze::open());
        assert_eq!(game.state().position(), cell(START_INDEX));
        assert_eq!(game.state().goal(), cell(GOAL_INDEX));
        assert_eq!(game.phase(), GamePhase::Waiting);
    }

    #[test]
    fn open_maze_solves_and_ends_the_run() {
        let mut game = TheseusGame::with_maze(Maze::open());
        game.reset(7);
        for _ in 0..4 {
            let (result, text) = submit(&mut game, 0, "e");
            assert_eq!(result, Ok(()));
            assert!(text.contains("MOVED"), "{text}");
        }
        for _ in 0..3 {
            assert_eq!(submit(&mut game, 0, "s").0, Ok(()));
        }
        let (result, text) = submit(&mut game, 0, "south");
        assert_eq!(result, Ok(()));
        assert!(text.starts_with("MOVE S SOLVED (3,4)->(4,4)\n"), "{text}");
        assert!(text.contains("SOLVED 8 "), "{text}");
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert_eq!(game.run_moves(), 8);
        assert!(!game.can_submit(0));
    }

    #[test]
    fn wall_bump_is_valid_and_does_not_move() {
        let mut game = active();
        let start = game.state().position();
        let (result, text) = submit(&mut game, 0, "n");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE N BUMP (0,0)->(0,0)\n");
        assert_eq!(game.state().position(), start);
        let last = game.last().unwrap();
        assert!(last.bumped);
        assert!(!last.moved);
        assert!(!last.solved);
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn illegal_direction_and_seat_are_rejected() {
        let mut game = active();
        let before = game.clone();
        for line in ["", "x", "MOVE", "MOVE x", "north east", "5"] {
            assert!(submit(&mut game, 0, line).0.is_err(), "{line:?}");
            assert_eq!(game, before);
        }
        assert_eq!(submit(&mut game, 1, "n").0, Err(Reject::WrongSeat));
        assert_eq!(submit(&mut game, 2, "n").0, Err(Reject::WrongSeat));
        assert_eq!(game, before);

        // Full words and an explicit MOVE prefix are accepted.
        assert_eq!(submit(&mut game, 0, "  MOVE   NORTH  ").0, Ok(()));
    }

    #[test]
    fn waiting_and_over_are_rejected() {
        let mut game = TheseusGame::new();
        assert_eq!(submit(&mut game, 0, "n").0, Err(Reject::NotReady));
        let mut game = TheseusGame::with_maze(Maze::open());
        game.reset(1);
        for _ in 0..4 {
            let _ = submit(&mut game, 0, "e");
        }
        for _ in 0..4 {
            let _ = submit(&mut game, 0, "s");
        }
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(submit(&mut game, 0, "n").0, Err(Reject::Over));
    }

    #[test]
    fn view_renders_board_status_and_hash() {
        let game = active();
        let view = view(&game);
        assert!(view.contains("@ "), "{view}");
        assert!(view.contains("G "), "{view}");
        assert!(view.contains("POS (0,0)  HEAD E  GOAL (4,4)"), "{view}");
        assert!(view.contains("MODE explore  STATUS running  MOVES 0"), "{view}");
        assert!(view.contains("HASH "), "{view}");
        assert!(!view.contains("panic"));
    }

    #[test]
    fn actions_track_the_phase() {
        let game = active();
        assert_eq!(
            actions(&game, 0),
            vec![
                (ActionId::PlayMove, "n".to_string(), "North".to_string()),
                (ActionId::PlayMove, "e".to_string(), "East".to_string()),
                (ActionId::PlayMove, "s".to_string(), "South".to_string()),
                (ActionId::PlayMove, "w".to_string(), "West".to_string()),
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        // Only seat 0 exists.
        assert!(actions(&game, 1).is_empty());

        let mut solved = TheseusGame::with_maze(Maze::open());
        solved.reset(1);
        for _ in 0..4 {
            let _ = submit(&mut solved, 0, "e");
        }
        for _ in 0..4 {
            let _ = submit(&mut solved, 0, "s");
        }
        assert_eq!(
            actions(&solved, 0),
            vec![
                (ActionId::NewMatch, "new".to_string(), "New match".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
    }

    #[test]
    fn hash_and_transcript_are_deterministic() {
        let run = || {
            let mut game = TheseusGame::with_maze(Maze::open());
            game.reset(99);
            let mut transcript = String::new();
            for token in ["e", "e", "e", "e", "s", "s", "s", "s"] {
                let (result, text) = submit(&mut game, 0, token);
                assert_eq!(result, Ok(()));
                transcript.push_str(&text);
            }
            (game, transcript)
        };
        let (a, text_a) = run();
        let (b, text_b) = run();
        assert_eq!(text_a, text_b);
        assert_eq!(a.hash(), b.hash());
        assert_eq!(a.phase(), GamePhase::Over);
        assert!(!text_a.is_empty());

        // Reset reproduces the cleaned-seed hash; a different seed differs.
        let cleaned = active();
        let mut again = a.clone();
        again.reset(42);
        assert_eq!(again.hash(), cleaned.hash());
        let mut other = cleaned;
        other.reset(43);
        assert_ne!(other.hash(), again.hash());
    }

    #[test]
    fn action_specs_are_declared_and_fingerprinted() {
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
        assert!(manifest.contains("game|theseus"));
        assert!(manifest.contains("variant|solo"));
        assert!(manifest.contains("seats|1"));
        assert!(manifest.contains("turn_mode|alternating"));
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("Seats: 1"));
        assert!(manual.contains("Visibility: open"));
    }

    #[test]
    fn contract_shape_is_declared() {
        let contract = TheseusGame::new().contract();
        assert_eq!(contract.game, "theseus");
        assert_eq!(contract.variant, "solo");
        assert_eq!(contract.seats, 1);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
        assert_eq!(contract.version, 1);
        assert_ne!(contract.fingerprint(), 0);
    }

    #[test]
    fn snapshot_is_declared_unsupported() {
        let game = active();
        let mut buf = [0u8; 256];
        assert!(game.snapshot(&mut buf).is_none());
        let mut target = active();
        assert!(!target.restore(b"THESEUS 1\n"));
    }
}
