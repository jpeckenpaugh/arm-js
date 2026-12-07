//! Colour Cube — single-player 3×3×3 puzzle over the vendored
//! [`color_cube_core`] engine.
//!
//! A thin, transport-neutral GAP/1 adapter. The vendored engine owns the cubie
//! state, the 18 face turns, seeded scrambles, facelet projection, and solved
//! detection. This adapter owns only the intent grammar, the canonical event
//! lines, the text view, and the match hash. It never reimplements a rule.
//!
//! ## Moves
//!
//! The cube starts on a pruned 25-turn seeded scramble ([`Cube::from_scramble`]).
//! An intent is one Singmaster move token — `U`, `U2`, `U'`, … through
//! `B'` — optionally prefixed with `MOVE`, matched case-insensitively against
//! [`Move::ALL`] (so `u`, `r2` and `f'` are accepted). Exactly one token per
//! line; an unknown or extra token is rejected.
//!
//! ## Events
//!
//! - `MOVE <name>\n` after an accepted turn.
//! - `SOLVED\n` immediately after the turn that restores the solved state.
//!
//! A rejected intent writes nothing and leaves the cube, hash, and phase
//! unchanged.
//!
//! ## Hash
//!
//! FNV-1a 64 over `SEED <hex>\n` followed by each accepted `MOVE <name>\n`
//! line. The scramble itself is not folded; replaying the same seed and the
//! same accepted moves reproduces the hash.
//!
//! ## View
//!
//! Six 3×3 faces in facelet order `U R F D L B` with colour letters
//! `W Y G B R O` (`U` white, `D` yellow, `F` green, `B` blue, `R` red,
//! `L` orange). The scramble is reported only by length, never as a move list.
//!
//! ## Snapshot/restore
//!
//! Not implemented (trait defaults). The engine state is small and `Copy`, so a
//! later version can add a canonical text snapshot; today replaying the accepted
//! transcript is the supported route.

use core::fmt::{self, Write as _};

use color_cube_core::{Color, Cube, Move, Scramble};
use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;

/// Turns in the seeded demo scramble. Fits `MAX_SCRAMBLE_LEN` (32).
pub const SCRAMBLE_TURNS: u8 = 25;

/// Number of face turns the engine exposes.
pub const MOVES: usize = 18;

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi colour-cube-solo 1
game colour-cube
variant solo
seats 1
turn_mode alternating
visibility open
moves 18
faces U R F D L B
colors W Y G B R O
scramble seeded turns=25
intent move(move:U|U2|U'|R|R2|R'|F|F2|F'|D|D2|D'|L|L2|L'|B|B2|B')
events move solved
hash fnv1a64(seed+accepted_moves)
snapshot none
";

/// Declared action vocabulary for Colour Cube.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "U/U2/U'/R/.../B'",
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

/// The Colour Cube 1P contract.
pub const CONTRACT: Contract = Contract {
    game: "colour-cube",
    variant: "solo",
    version: 1,
    manifest: MANIFEST,
    seats: 1,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// Fixed-state single-player Colour Cube.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorCubeGame {
    cube: Cube,
    scramble: Scramble,
    seed: u64,
    hash: u64,
    moves: u16,
    last: Option<Move>,
    phase: GamePhase,
}

impl ColorCubeGame {
    /// A fresh, unstarted game. Call [`Game::reset`] before submitting.
    pub fn new() -> Self {
        Self {
            cube: Cube::SOLVED,
            scramble: Scramble {
                moves: [Move(0); color_cube_core::MAX_SCRAMBLE_LEN],
                len: 0,
            },
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            moves: 0,
            last: None,
            phase: GamePhase::Waiting,
        }
    }

    /// The live cubie state, for diagnostics and tests.
    pub const fn cube(&self) -> &Cube {
        &self.cube
    }

    /// The seeded scramble this match started from.
    pub const fn scramble(&self) -> &Scramble {
        &self.scramble
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Accepted turns since the seed.
    pub const fn moves(&self) -> u16 {
        self.moves
    }

    pub const fn last(&self) -> Option<Move> {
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
        if self.cube.is_solved() {
            "solved"
        } else {
            "scrambled"
        }
    }

    /// Parse one move intent: an optional `MOVE` prefix and exactly one
    /// Singmaster token, matched by exact or ASCII-lowercase spelling.
    fn parse_move(line: &[u8]) -> Result<Move, Reject> {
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

        Move::ALL
            .iter()
            .copied()
            .find(|mv| {
                let name = mv.to_singmaster();
                name == token || name.eq_ignore_ascii_case(token)
            })
            .ok_or(Reject::Invalid)
    }

    /// Write the six faces in `U R F D L B` facelet order.
    fn write_faces<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        const FACE_NAMES: [(&str, &str); 6] = [
            ("U", "white"),
            ("R", "red"),
            ("F", "green"),
            ("D", "yellow"),
            ("L", "orange"),
            ("B", "blue"),
        ];
        let facelets = self.cube.facelets();
        for (face, (name, color_name)) in FACE_NAMES.iter().enumerate() {
            writeln!(out, "FACE {} ({})", name, color_name)?;
            for row in 0..3 {
                for col in 0..3 {
                    if col > 0 {
                        write!(out, " ")?;
                    }
                    let color = facelets[face * 9 + row * 3 + col];
                    write!(out, "{}", color_letter(color))?;
                }
                writeln!(out)?;
            }
        }
        Ok(())
    }
}

/// Fixed-width letter for a sticker colour.
fn color_letter(color: Color) -> char {
    match color {
        Color::U => 'W',
        Color::D => 'Y',
        Color::F => 'G',
        Color::B => 'B',
        Color::R => 'R',
        Color::L => 'O',
    }
}

impl Default for ColorCubeGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for ColorCubeGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        let (cube, scramble) = Cube::from_scramble(seed, SCRAMBLE_TURNS);
        self.cube = cube;
        self.scramble = scramble;
        self.seed = seed;
        self.moves = 0;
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

        let mv = Self::parse_move(line)?;
        let name = mv.to_singmaster();

        // Apply to a scratch copy first. Every engine turn is legal, but the
        // clone keeps the "reject changes nothing" contract local and obvious.
        let mut next = self.cube;
        next.apply(mv);
        let solved = next.is_solved();

        // Build the canonical event text, remembering the byte length of the
        // `MOVE` line itself: only that line is folded into the hash.
        let mut buf = [0u8; 32];
        let (move_len, len) = {
            let mut sink = EventSink::new(&mut buf);
            if write!(sink, "MOVE {}\n", name).is_err() {
                return Err(Reject::Overflow);
            }
            let move_len = sink.len();
            if solved && sink.write_str("SOLVED\n").is_err() {
                return Err(Reject::Overflow);
            }
            (move_len, sink.len())
        };
        let text = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(text).is_err() {
            return Err(Reject::Overflow);
        }

        // Commit only after the sink accepted the whole line.
        self.cube = next;
        self.hash = Self::fold(self.hash, &buf[..move_len]);
        self.moves = self.moves.saturating_add(1);
        self.last = Some(mv);
        if solved {
            self.phase = GamePhase::Over;
        }
        Ok(())
    }

    fn view(&self, _seat: u8, out: &mut EventSink<'_>) {
        let result = (|| -> fmt::Result {
            self.write_faces(out)?;
            let last = self.last.map(Move::to_singmaster).unwrap_or("-");
            writeln!(
                out,
                "MOVES {}  SCRAMBLE {}  STATUS {}  LAST {}",
                self.moves,
                self.scramble.len(),
                self.status_token(),
                last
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
                for mv in Move::ALL {
                    let name = mv.to_singmaster();
                    out.push(ActionId::PlayMove, name, name);
                }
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

    fn active() -> ColorCubeGame {
        let mut game = ColorCubeGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut ColorCubeGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 512];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &ColorCubeGame) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &ColorCubeGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    #[test]
    fn reset_scrambles_and_offers_all_eighteen_moves() {
        let game = active();
        assert!(!game.cube().is_solved());
        assert_eq!(game.scramble().len(), usize::from(SCRAMBLE_TURNS));
        assert!(!game.scramble().is_empty());
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));

        let listed = actions(&game, 0);
        assert_eq!(listed.len(), 20);
        assert_eq!(
            listed
                .iter()
                .filter(|(id, _, _)| *id == ActionId::PlayMove)
                .count(),
            MOVES
        );
        let tokens: Vec<&str> = listed
            .iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .map(|(_, token, _)| token.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "U", "U2", "U'", "R", "R2", "R'", "F", "F2", "F'", "D", "D2", "D'", "L", "L2",
                "L'", "B", "B2", "B'"
            ]
        );
        assert_eq!(
            listed.last(),
            Some(&(ActionId::Menu, "q".to_string(), "Menu".to_string()))
        );
        assert_eq!(
            listed[listed.len() - 2],
            (ActionId::ShowHelp, "h".to_string(), "Help".to_string())
        );
        assert!(actions(&game, 1).is_empty());

        // A fresh, unstarted game offers no moves.
        let mut fresh = ColorCubeGame::new();
        assert_eq!(fresh.phase(), GamePhase::Waiting);
        assert_eq!(actions(&fresh, 0).len(), 2);
        assert_eq!(submit(&mut fresh, 0, "U").0, Err(Reject::NotReady));
    }

    #[test]
    fn a_turn_changes_the_cube_and_the_hash() {
        let mut game = active();
        let before_cube = *game.cube();
        let before_hash = game.hash();
        let before_view = view(&game);

        let (result, text) = submit(&mut game, 0, "U");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE U\n");
        assert_ne!(*game.cube(), before_cube);
        assert_ne!(game.hash(), before_hash);
        assert_eq!(game.moves(), 1);
        assert_eq!(game.last(), Some(Move(0)));
        assert_ne!(view(&game), before_view);
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn a_move_and_its_inverse_restore_the_cube() {
        let mut game = active();
        let start = *game.cube();
        assert_eq!(submit(&mut game, 0, "U").0, Ok(()));
        assert_ne!(*game.cube(), start);
        assert_eq!(submit(&mut game, 0, "U'").0, Ok(()));
        assert_eq!(*game.cube(), start);
        // The hash records both accepted moves even though the cube is back.
        assert_eq!(game.moves(), 2);
        assert_ne!(game.hash(), {
            let mut fresh = active();
            fresh.reset(42);
            fresh.hash()
        });
    }

    #[test]
    fn move_tokens_accept_move_prefix_and_ascii_lowercase() {
        let mut game = active();
        assert_eq!(submit(&mut game, 0, "  move   u  ").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "r2").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "F'").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "b'").0, Ok(()));
        assert_eq!(game.moves(), 4);
    }

    #[test]
    fn invalid_moves_extra_tokens_and_wrong_seat_change_nothing() {
        let mut game = active();
        let before = game.clone();
        for line in [
            "", "x", "MOVE", "MOVE x", "U U2", "U2 U", "U'2", "u u", "5", "MOVE U U",
        ] {
            assert!(submit(&mut game, 0, line).0.is_err(), "{line:?}");
            assert_eq!(game, before, "{line:?}");
        }
        assert_eq!(submit(&mut game, 1, "U").0, Err(Reject::WrongSeat));
        assert_eq!(submit(&mut game, 2, "U").0, Err(Reject::WrongSeat));
        assert_eq!(game, before);
    }

    #[test]
    fn unsolving_then_solving_ends_the_match() {
        // Construct a solved, active game directly: reset from a scramble then
        // walk the scramble back with its inverses. The test uses field access
        // only through the public API for the walk, but builds the solved cube
        // explicitly so the terminal transition is not seed-dependent.
        let mut game = active();
        game.cube = Cube::SOLVED;
        game.hash = 0;
        game.moves = 0;
        game.last = None;
        game.phase = GamePhase::Active;
        assert!(game.cube().is_solved());

        // Any turn leaves the solved state, so the match continues.
        assert_eq!(submit(&mut game, 0, "U").0, Ok(()));
        assert!(!game.cube().is_solved());
        assert_eq!(game.phase(), GamePhase::Active);

        // Undo it to reach solved: the terminal event fires.
        let (result, text) = submit(&mut game, 0, "U'");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE U'\nSOLVED\n");
        assert!(game.cube().is_solved());
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert!(!game.can_submit(0));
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
        assert_eq!(submit(&mut game, 0, "U").0, Err(Reject::Over));
    }

    #[test]
    fn solving_from_the_seeded_scramble_is_detected() {
        // Replay the scramble's inverses in reverse; the engine must report the
        // solved state and the adapter must end the match.
        let mut game = active();
        let scramble = game.scramble().as_slice().to_vec();
        for mv in scramble.iter().rev() {
            let token = mv.inverse().to_singmaster();
            let (result, _) = submit(&mut game, 0, token);
            assert_eq!(result, Ok(()), "{token}");
            if game.phase() == GamePhase::Over {
                break;
            }
        }
        assert!(game.cube().is_solved());
        assert_eq!(game.phase(), GamePhase::Over);
    }

    #[test]
    fn hash_is_deterministic_and_seed_sensitive() {
        let run = |seed: u64| {
            let mut game = ColorCubeGame::new();
            game.reset(seed);
            let mut transcript = String::new();
            for token in ["U", "R2", "F'", "D", "L2", "B'"] {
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

        // Reset returns to the seeded starting hash.
        let mut game = active();
        let start_hash = game.hash();
        assert_eq!(submit(&mut game, 0, "U").0, Ok(()));
        assert_ne!(game.hash(), start_hash);
        game.reset(42);
        assert_eq!(game.hash(), start_hash);
    }

    #[test]
    fn view_renders_six_faces_and_status() {
        let game = active();
        let text = view(&game);
        for face in ["FACE U", "FACE R", "FACE F", "FACE D", "FACE L", "FACE B"] {
            assert!(text.contains(face), "{face} missing:\n{text}");
        }
        // Nine facelet letters per face, each row space-separated.
        for letter in ['W', 'Y', 'G', 'B', 'R', 'O'] {
            assert!(text.contains(letter), "{letter} missing:\n{text}");
        }
        assert!(text.contains("MOVES 0  SCRAMBLE 25  STATUS scrambled  LAST -"), "{text}");
        assert!(text.contains("HASH "), "{text}");
        // The scramble move list is never rendered.
        assert!(!text.contains("U2"), "{text}");
        // Three rows of three letters for each of six faces.
        let rows = text
            .lines()
            .filter(|line| {
                let cells: Vec<&str> = line.split(' ').collect();
                cells.len() == 3 && cells.iter().all(|c| c.len() == 1)
            })
            .count();
        assert_eq!(rows, 18, "{text}");
    }

    #[test]
    fn contract_and_action_vocabulary_are_declared() {
        let contract = ColorCubeGame::new().contract();
        assert_eq!(contract.game, "colour-cube");
        assert_eq!(contract.variant, "solo");
        assert_eq!(contract.seats, 1);
        assert_eq!(contract.version, 1);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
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
        assert!(manifest.contains("game|colour-cube"));
        assert!(manifest.contains("variant|solo"));
        assert!(manifest.contains("seats|1"));
        assert!(manifest.contains("turn_mode|alternating"));
        assert!(manifest.contains("visibility|open"));
        assert!(CONTRACT.manifest.contains("moves 18"));
        assert!(CONTRACT.manifest.contains("turns=25"));
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("Seats: 1"));
        assert!(manual.contains("Visibility: open"));
    }

    #[test]
    fn snapshot_is_declared_unsupported() {
        let game = active();
        let mut buf = [0u8; 256];
        assert!(game.snapshot(&mut buf).is_none());
        let mut target = active();
        assert!(!target.restore(b"COLOUR-CUBE 1\n"));
    }

    #[test]
    fn one_seat_referee_activates_after_its_only_join() {
        use crate::referee::{Config, Referee, RefereePhase};

        let mut referee = Referee::new(Config::new(0, 42), ColorCubeGame::new());
        let fingerprint = referee.contract().fingerprint();
        referee.join(0, fingerprint, "cube").expect("seat 0");
        assert_eq!(referee.phase(), RefereePhase::Active);
        assert_eq!(referee.seat_count(), 1);
    }
}
