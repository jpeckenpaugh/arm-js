//! UMPIRE PvP — simultaneous two-seat Rock/Paper/Scissors.
//!
//! Five rounds. Each seat submits at most one `MOVE R|P|S` per round. The
//! referee holds both pending moves and only reveals them in the resolved
//! `ROUND` line; before that a view says only whether each seat has submitted.
//!
//! Scoring: a win is 1 in `wins`, a loss is 1 in `losses`, and a draw is 1 in
//! `draws`, per seat. The match winner is the seat with more wins; equal wins
//! is a draw (this simple rule is part of the contract manifest).
//!
//! Hash: FNV-1a 64 over `SEED <hex>\n` followed by one canonical
//! `ROUND ...` line per resolved round. `MATCH_OVER` reports the hash before
//! itself, so replaying the transcript with the same seed reproduces it.

use core::fmt::{self, Write as _};

use umpire_core::state::{Move, Outcome};
use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;
use crate::text::{parse_u64_hex, parse_u8_dec, yes_no};

/// Default rounds in a match.
pub const ROUNDS: u8 = 5;

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi umpire-pvp 1
game umpire
variant pvp
seats 2
turn_mode simultaneous
visibility hidden
rounds 5
moves R P S
intent move(move:R|P|S)
events ack round match_over
rejections invalid duplicate out_of_phase
score wins losses draws
winner more_wins_else_draw
hash fnv1a64(seed+resolved_rounds)
snapshot v1 text
";

/// Declared action vocabulary for UMPIRE PvP.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::NewMatch,
        name: "new_match",
        label: "New match",
        key: "n",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Play",
        key: "r/p/s",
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
];

/// The UMPIRE 2P contract.
pub const CONTRACT: Contract = Contract {
    game: "umpire",
    variant: "pvp",
    version: 1,
    manifest: MANIFEST,
    seats: 2,
    turn_mode: TurnMode::Simultaneous,
    visibility: Visibility::Hidden,
    actions: ACTIONS,
};

/// One resolved round, retained for views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundResult {
    pub round: u8,
    pub moves: [Move; 2],
    pub outcomes: [Outcome; 2],
}

impl RoundResult {
    fn write<W: fmt::Write>(
        &self,
        out: &mut W,
        wins: &[u8; 2],
        losses: &[u8; 2],
        draws: &[u8; 2],
    ) -> fmt::Result {
        write!(
            out,
            "ROUND {} {} {} {} {} {} {} {} {} {} {}\n",
            self.round,
            self.moves[0].as_char(),
            self.moves[1].as_char(),
            self.outcomes[0].as_str(),
            self.outcomes[1].as_str(),
            wins[0],
            losses[0],
            draws[0],
            wins[1],
            losses[1],
            draws[1]
        )
    }
}

/// Fixed-state UMPIRE game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UmpireGame {
    round: u8,
    rounds: u8,
    wins: [u8; 2],
    losses: [u8; 2],
    draws: [u8; 2],
    pending: [Option<Move>; 2],
    phase: GamePhase,
    hash: u64,
    seed: u64,
    last: Option<RoundResult>,
}

impl UmpireGame {
    pub const fn new() -> Self {
        Self {
            round: 0,
            rounds: ROUNDS,
            wins: [0; 2],
            losses: [0; 2],
            draws: [0; 2],
            pending: [None; 2],
            phase: GamePhase::Waiting,
            hash: Fnv1a64::OFFSET_BASIS,
            seed: 0,
            last: None,
        }
    }

    pub const fn round(&self) -> u8 {
        self.round
    }

    pub const fn rounds(&self) -> u8 {
        self.rounds
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub const fn score(&self, seat: u8) -> Option<(u8, u8, u8)> {
        if seat > 1 {
            return None;
        }
        let index = seat as usize;
        Some((self.wins[index], self.losses[index], self.draws[index]))
    }

    /// The last resolved round, for human-facing views.
    pub const fn last(&self) -> Option<RoundResult> {
        self.last
    }

    /// Whether this seat has already committed a move this round.
    pub fn has_submitted(&self, seat: u8) -> bool {
        self.pending
            .get(usize::from(seat))
            .map(|pending| pending.is_some())
            .unwrap_or(false)
    }

    fn winner_token(&self) -> &'static str {
        match self.winner() {
            Some(0) => "0",
            Some(1) => "1",
            _ => "DRAW",
        }
    }

    fn fold_line(state: u64, line: &str) -> u64 {
        let mut hash = state;
        for &byte in line.as_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(Fnv1a64::PRIME);
        }
        hash
    }

    /// Parse `MOVE R|P|S`, case-insensitive and whitespace tolerant.
    fn parse_move(line: &[u8]) -> Result<Move, Reject> {
        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut tokens = text.split_ascii_whitespace();
        let command = tokens.next().ok_or(Reject::BadLine)?;
        if !command.eq_ignore_ascii_case("MOVE") {
            return Err(Reject::Invalid);
        }
        let token = tokens.next().ok_or(Reject::Invalid)?;
        if tokens.next().is_some() {
            return Err(Reject::Invalid);
        }
        let mut chars = token.chars();
        let first = chars.next().ok_or(Reject::Invalid)?;
        if chars.next().is_some() {
            return Err(Reject::Invalid);
        }
        Move::parse(first).ok_or(Reject::Invalid)
    }

    fn outcome_for(player: Move, opponent: Move) -> Outcome {
        if player.beats(opponent) {
            Outcome::Win
        } else if opponent.beats(player) {
            Outcome::Loss
        } else {
            Outcome::Draw
        }
    }
}

impl Default for UmpireGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for UmpireGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.round = 1;
        self.rounds = ROUNDS;
        self.wins = [0; 2];
        self.losses = [0; 2];
        self.draws = [0; 2];
        self.pending = [None; 2];
        self.phase = GamePhase::Active;
        self.seed = seed;
        self.last = None;

        let mut buf = [0u8; 64];
        let mut sink = EventSink::new(&mut buf);
        let _ = write!(sink, "SEED {:016x}\n", seed);
        self.hash = Self::fold_line(Fnv1a64::OFFSET_BASIS, sink.as_str());
    }

    fn can_submit(&self, seat: u8) -> bool {
        self.phase == GamePhase::Active
            && seat < 2
            && self
                .pending
                .get(usize::from(seat))
                .map(|pending| pending.is_none())
                .unwrap_or(false)
    }

    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        if seat >= 2 {
            return Err(Reject::WrongSeat);
        }
        match self.phase {
            GamePhase::Waiting => return Err(Reject::NotReady),
            GamePhase::Over => return Err(Reject::Over),
            GamePhase::Active => {}
        }
        if self.pending[usize::from(seat)].is_some() {
            return Err(Reject::Invalid);
        }

        let mv = Self::parse_move(line)?;
        self.pending[usize::from(seat)] = Some(mv);

        let other = 1 - usize::from(seat);
        if self.pending[other].is_none() {
            // Acknowledge without echoing the move: this line is also appended
            // to the shared transcript, so it must not leak.
            write!(out, "ACK {} SUBMITTED {}\n", seat, self.round).map_err(|_| Reject::Overflow)?;
            return Ok(());
        }

        let moves = [self.pending[0].unwrap(), self.pending[1].unwrap()];
        let outcomes = [
            Self::outcome_for(moves[0], moves[1]),
            Self::outcome_for(moves[1], moves[0]),
        ];
        for index in 0..2 {
            match outcomes[index] {
                Outcome::Win => self.wins[index] += 1,
                Outcome::Loss => self.losses[index] += 1,
                Outcome::Draw => self.draws[index] += 1,
            }
        }

        let resolved = RoundResult {
            round: self.round,
            moves,
            outcomes,
        };

        let mut buf = [0u8; 192];
        {
            let mut sink = EventSink::new(&mut buf);
            let _ = resolved.write(&mut sink, &self.wins, &self.losses, &self.draws);
            self.hash = Self::fold_line(self.hash, sink.as_str());
        }
        resolved
            .write(out, &self.wins, &self.losses, &self.draws)
            .map_err(|_| Reject::Overflow)?;

        self.last = Some(resolved);
        self.pending = [None; 2];

        if self.round >= self.rounds {
            self.phase = GamePhase::Over;
            write!(
                out,
                "MATCH_OVER {} {} {} {} {} {} WINNER {} HASH {:016x}\n",
                self.wins[0],
                self.losses[0],
                self.draws[0],
                self.wins[1],
                self.losses[1],
                self.draws[1],
                self.winner_token(),
                self.hash
            )
            .map_err(|_| Reject::Overflow)?;
        } else {
            self.round += 1;
        }
        Ok(())
    }

    fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        let _ = writeln!(out, "UMPIRE PVP");
        let _ = writeln!(out, "ROUND {}/{}", self.round.min(self.rounds), self.rounds);
        let _ = writeln!(out, "PHASE {}", self.phase.as_str());
        let _ = writeln!(out, "YOU {}", seat);
        let _ = writeln!(
            out,
            "SCORE 0 {}/{}/{} 1 {}/{}/{}",
            self.wins[0],
            self.losses[0],
            self.draws[0],
            self.wins[1],
            self.losses[1],
            self.draws[1]
        );
        let other = if seat == 0 { 1 } else { 0 };
        let _ = writeln!(
            out,
            "SUBMITTED YOU {} OPP {}",
            yes_no(self.has_submitted(seat)),
            yes_no(self.has_submitted(other))
        );
        if let Some(last) = self.last {
            let _ = writeln!(
                out,
                "LAST ROUND {} {} {} {} {}",
                last.round,
                last.moves[0].as_char(),
                last.moves[1].as_char(),
                last.outcomes[0].as_str(),
                last.outcomes[1].as_str()
            );
        }
        if self.phase == GamePhase::Over {
            let _ = writeln!(out, "WINNER {}", self.winner_token());
        }
        let _ = writeln!(out, "HASH {:016x}", self.hash);
    }

    fn actions(&self, seat: u8, out: &mut ActionSet) {
        out.clear();
        match self.phase {
            GamePhase::Over => {
                out.push(ActionId::NewMatch, "n", "New match");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Active => {
                if self.can_submit(seat) {
                    // The three moves are the only tokens that can be
                    // submitted; their labels reveal nothing pending.
                    out.push(ActionId::PlayMove, "r", "Rock");
                    out.push(ActionId::PlayMove, "p", "Paper");
                    out.push(ActionId::PlayMove, "s", "Scissors");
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
        if self.phase != GamePhase::Over {
            return None;
        }
        if self.wins[0] > self.wins[1] {
            Some(0)
        } else if self.wins[1] > self.wins[0] {
            Some(1)
        } else {
            None
        }
    }

    fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        let used;
        {
            let mut sink = EventSink::new(out);
            write!(
                sink,
                "UMPIRE 1\nSEED {:016x}\nROUND {}\nROUNDS {}\nPHASE {}\nSCORE {} {} {} {} {} {}\nPENDING {} {}\nHASH {:016x}\n",
                self.seed,
                self.round,
                self.rounds,
                self.phase.as_str(),
                self.wins[0],
                self.losses[0],
                self.draws[0],
                self.wins[1],
                self.losses[1],
                self.draws[1],
                pending_token(self.pending[0]),
                pending_token(self.pending[1]),
                self.hash
            )
            .ok()?;
            match self.last {
                Some(last) => {
                    writeln!(
                        sink,
                        "LAST {} {} {} {} {}",
                        last.round,
                        last.moves[0].as_char(),
                        last.moves[1].as_char(),
                        last.outcomes[0].as_str(),
                        last.outcomes[1].as_str()
                    )
                    .ok()?;
                }
                None => {
                    writeln!(sink, "LAST -").ok()?;
                }
            }
            used = sink.len();
        }
        Some(used)
    }

    fn restore(&mut self, bytes: &[u8]) -> bool {
        let text = match core::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return false,
        };
        let mut restored = UmpireGame::new();
        let mut magic = false;
        let mut hash_seen = false;

        for line in text.lines() {
            let mut tokens = line.split_ascii_whitespace();
            let Some(key) = tokens.next() else {
                continue;
            };
            match key {
                "UMPIRE" => {
                    if tokens.next() != Some("1") {
                        return false;
                    }
                    magic = true;
                }
                "SEED" => match tokens.next().and_then(parse_u64_hex) {
                    Some(seed) => restored.seed = seed,
                    None => return false,
                },
                "ROUND" => match tokens.next().and_then(parse_u8_dec) {
                    Some(round) => restored.round = round,
                    None => return false,
                },
                "ROUNDS" => match tokens.next().and_then(parse_u8_dec) {
                    Some(rounds) => restored.rounds = rounds,
                    None => return false,
                },
                "PHASE" => {
                    restored.phase = match tokens.next() {
                        Some("waiting") => GamePhase::Waiting,
                        Some("active") => GamePhase::Active,
                        Some("over") => GamePhase::Over,
                        _ => return false,
                    };
                }
                "SCORE" => {
                    let mut values = [0u8; 6];
                    for value in &mut values {
                        match tokens.next().and_then(parse_u8_dec) {
                            Some(parsed) => *value = parsed,
                            None => return false,
                        }
                    }
                    restored.wins = [values[0], values[3]];
                    restored.losses = [values[1], values[4]];
                    restored.draws = [values[2], values[5]];
                }
                "PENDING" => {
                    let first = match tokens.next().and_then(parse_pending) {
                        Some(value) => value,
                        None => return false,
                    };
                    let second = match tokens.next().and_then(parse_pending) {
                        Some(value) => value,
                        None => return false,
                    };
                    restored.pending = [first, second];
                }
                "HASH" => match tokens.next().and_then(parse_u64_hex) {
                    Some(hash) => {
                        restored.hash = hash;
                        hash_seen = true;
                    }
                    None => return false,
                },
                "LAST" => match tokens.next() {
                    Some("-") => restored.last = None,
                    Some(round) => {
                        let round = match parse_u8_dec(round) {
                            Some(round) => round,
                            None => return false,
                        };
                        let move0 = match tokens.next().and_then(parse_move_token) {
                            Some(mv) => mv,
                            None => return false,
                        };
                        let move1 = match tokens.next().and_then(parse_move_token) {
                            Some(mv) => mv,
                            None => return false,
                        };
                        let outcome0 = match tokens.next().and_then(parse_outcome) {
                            Some(outcome) => outcome,
                            None => return false,
                        };
                        let outcome1 = match tokens.next().and_then(parse_outcome) {
                            Some(outcome) => outcome,
                            None => return false,
                        };
                        restored.last = Some(RoundResult {
                            round,
                            moves: [move0, move1],
                            outcomes: [outcome0, outcome1],
                        });
                    }
                    None => return false,
                },
                _ => {}
            }
        }

        if !magic || !hash_seen {
            return false;
        }
        *self = restored;
        true
    }
}

fn pending_token(mv: Option<Move>) -> &'static str {
    match mv {
        Some(Move::Rock) => "R",
        Some(Move::Paper) => "P",
        Some(Move::Scissors) => "S",
        None => "-",
    }
}

fn parse_pending(token: &str) -> Option<Option<Move>> {
    if token == "-" {
        Some(None)
    } else {
        parse_move_token(token).map(Some)
    }
}

fn parse_move_token(token: &str) -> Option<Move> {
    let mut chars = token.chars();
    let first = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Move::parse(first)
}

fn parse_outcome(token: &str) -> Option<Outcome> {
    match token {
        "WIN" => Some(Outcome::Win),
        "LOSS" => Some(Outcome::Loss),
        "DRAW" => Some(Outcome::Draw),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active() -> UmpireGame {
        let mut game = UmpireGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut UmpireGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 1024];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    #[test]
    fn both_submits_resolve_exactly_one_round() {
        let mut game = active();
        assert!(game.can_submit(0));
        assert!(game.can_submit(1));

        let (result, text) = submit(&mut game, 0, "MOVE R");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "ACK 0 SUBMITTED 1\n");
        assert!(!game.has_submitted(1));
        assert_eq!(game.score(0), Some((0, 0, 0)));

        let (result, text) = submit(&mut game, 1, "MOVE S");
        assert_eq!(result, Ok(()));
        assert!(text.starts_with("ROUND 1 R S WIN LOSS 1 0 0 0 1 0\n"));
        assert_eq!(game.score(0), Some((1, 0, 0)));
        assert_eq!(game.score(1), Some((0, 1, 0)));
        assert_eq!(game.round(), 2);
        assert!(!game.has_submitted(0));
        assert!(!game.has_submitted(1));
    }

    #[test]
    fn duplicate_submit_is_rejected_without_state_change() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE R");
        let before = game;
        let (result, text) = submit(&mut game, 0, "MOVE P");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(text, "");
        assert_eq!(game, before);
    }

    #[test]
    fn invalid_lines_are_rejected() {
        let mut game = active();
        for line in ["", "MOVE", "MOVE X", "MOVE R S", "PLAY R", "MOVE RR"] {
            assert!(submit(&mut game, 0, line).0.is_err(), "{line:?}");
        }
        // Parsing is case-insensitive and tolerates whitespace.
        assert_eq!(submit(&mut game, 0, "  move   r  ").0, Ok(()));
    }

    #[test]
    fn out_of_phase_and_over_are_rejected() {
        let mut game = UmpireGame::new();
        assert_eq!(submit(&mut game, 0, "MOVE R").0, Err(Reject::NotReady));
        game.reset(1);
        for _ in 0..ROUNDS {
            let _ = submit(&mut game, 0, "MOVE R");
            let _ = submit(&mut game, 1, "MOVE R");
        }
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(submit(&mut game, 0, "MOVE R").0, Err(Reject::Over));
    }

    #[test]
    fn ack_and_view_do_not_leak_a_pending_move() {
        let mut game = active();
        let (_, ack) = submit(&mut game, 0, "MOVE P");
        assert!(!ack.contains('P'));
        assert!(!ack.contains("PAPER"));

        let mut buf = [0u8; 1024];
        let mut sink = EventSink::new(&mut buf);
        game.view(1, &mut sink);
        let view = sink.as_str();
        assert!(view.contains("SUBMITTED YOU no OPP yes"));
        assert!(!view.contains("LAST"));
        assert!(!view.contains("ROUND 1 P"));
    }

    #[test]
    fn resolved_view_shows_both_moves() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE P");
        let _ = submit(&mut game, 1, "MOVE R");
        let mut buf = [0u8; 1024];
        let mut sink = EventSink::new(&mut buf);
        game.view(0, &mut sink);
        let view = sink.as_str();
        assert!(view.contains("LAST ROUND 1 P R WIN LOSS"));
        assert!(view.contains("SCORE 0 1/0/0 1 0/1/0"));
    }

    #[test]
    fn five_round_hash_is_stable_and_reset_is_clean() {
        let moves = [("R", "S"), ("P", "R"), ("S", "P"), ("R", "R"), ("P", "S")];
        let run = || {
            let mut game = active();
            let mut final_text = String::new();
            for (round, (a, b)) in moves.iter().enumerate() {
                let _ = submit(&mut game, 0, &format!("MOVE {a}"));
                let (_, text) = submit(&mut game, 1, &format!("MOVE {b}"));
                if round == moves.len() - 1 {
                    final_text.push_str(&text);
                }
            }
            (game, final_text)
        };

        let (a, text_a) = run();
        let (b, text_b) = run();
        assert_eq!(a.hash(), b.hash());
        assert_eq!(text_a, text_b);
        assert!(text_a.starts_with("ROUND 5 P S LOSS WIN"));
        assert!(text_a.contains("MATCH_OVER 3 1 1 1 3 1 WINNER 0 HASH "));
        assert_eq!(a.phase(), GamePhase::Over);
        assert_eq!(a.winner(), Some(0));
        assert_eq!(a.score(0), Some((3, 1, 1)));
        assert_eq!(a.score(1), Some((1, 3, 1)));

        let old_hash = a.hash();
        let mut reset = a;
        reset.reset(42);
        assert_eq!(reset.phase(), GamePhase::Active);
        assert_eq!(reset.round(), 1);
        assert_eq!(reset.score(0), Some((0, 0, 0)));
        assert_ne!(reset.hash(), old_hash);
        assert_eq!(reset.hash(), active().hash());
    }

    #[test]
    fn snapshot_restores_pending_and_finished_states() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE R");
        let _ = submit(&mut game, 1, "MOVE S");
        let _ = submit(&mut game, 0, "MOVE P");

        let mut buf = [0u8; 512];
        let n = game.snapshot(&mut buf).expect("fits");
        let mut restored = UmpireGame::new();
        assert!(restored.restore(&buf[..n]));
        assert_eq!(restored, game);

        // Continue both and compare the resolution line and hash.
        let (_, original) = submit(&mut game, 1, "MOVE R");
        let (_, replay) = submit(&mut restored, 1, "MOVE R");
        assert_eq!(original, replay);
        assert_eq!(game.hash(), restored.hash());

        let mut finished = active();
        for _ in 0..ROUNDS {
            let _ = submit(&mut finished, 0, "MOVE R");
            let _ = submit(&mut finished, 1, "MOVE P");
        }
        let n = finished.snapshot(&mut buf).expect("fits");
        let mut restored = UmpireGame::new();
        assert!(restored.restore(&buf[..n]));
        assert_eq!(restored, finished);
        assert_eq!(restored.phase(), GamePhase::Over);
    }

    #[test]
    fn restore_rejects_garbage() {
        let mut game = UmpireGame::new();
        assert!(!game.restore(b""));
        assert!(!game.restore(b"UMPIRE 2\nHASH 00\n"));
        assert!(!game.restore(b"UMPIRE 1\nHASH nope\n"));
    }

    fn actions(game: &UmpireGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    #[test]
    fn actions_ids_are_unique_and_declared() {
        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
            assert!(CONTRACT.actions.contains(action));
        }
        assert_eq!(CONTRACT.actions.len(), ACTIONS.len());
        assert!(ACTIONS.iter().any(|a| a.id == ActionId::PlayMove));
        assert!(ACTIONS.iter().any(|a| a.id == ActionId::ShowHelp));
        assert!(ACTIONS.iter().any(|a| a.id == ActionId::Menu));
        assert!(ACTIONS.iter().any(|a| a.id == ActionId::NewMatch));
    }

    #[test]
    fn active_seat_gets_three_moves_help_and_menu() {
        let game = active();
        let list = actions(&game, 0);
        assert_eq!(
            list,
            vec![
                (ActionId::PlayMove, "r".to_string(), "Rock".to_string()),
                (ActionId::PlayMove, "p".to_string(), "Paper".to_string()),
                (ActionId::PlayMove, "s".to_string(), "Scissors".to_string()),
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
    }

    #[test]
    fn submitted_seat_loses_move_actions() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE R");
        let list = actions(&game, 0);
        assert_eq!(
            list,
            vec![
                (ActionId::ShowHelp, "h".to_string(), "Help".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        // The other seat still has its moves, and no label reveals which move
        // seat 0 committed.
        let other = actions(&game, 1);
        assert_eq!(other.len(), 5);
        assert!(other
            .iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .all(|(_, _, label)| matches!(label.as_str(), "Rock" | "Paper" | "Scissors")));
    }

    #[test]
    fn over_gets_new_match_and_menu() {
        let mut game = active();
        for _ in 0..ROUNDS {
            let _ = submit(&mut game, 0, "MOVE R");
            let _ = submit(&mut game, 1, "MOVE R");
        }
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(
            actions(&game, 0),
            vec![
                (ActionId::NewMatch, "n".to_string(), "New match".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
    }

    #[test]
    fn waiting_has_no_move_actions() {
        let game = UmpireGame::new();
        let list = actions(&game, 0);
        assert!(list.iter().all(|(id, _, _)| *id != ActionId::PlayMove));
        assert!(list.iter().any(|(id, _, _)| *id == ActionId::Menu));
    }

    #[test]
    fn generated_docs_include_umpire_actions_and_fingerprint() {
        let mut manifest = String::new();
        CONTRACT.write_manifest(&mut manifest).unwrap();
        for action in ACTIONS {
            assert!(manifest.contains(action.label), "{}", action.label);
            assert!(manifest.contains(action.name), "{}", action.name);
        }
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut help = String::new();
        CONTRACT.write_help(&mut help).unwrap();
        assert!(help.contains("Rock") || help.contains("Play"));
        assert!(help.contains("New match"));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("Turn mode: simultaneous"));
        assert!(manual.contains("Visibility: hidden"));
    }

    #[test]
    fn contract_shape_is_declared() {
        let contract = UmpireGame::new().contract();
        assert_eq!(contract.game, "umpire");
        assert_eq!(contract.variant, "pvp");
        assert_eq!(contract.seats, 2);
        assert_eq!(contract.turn_mode, TurnMode::Simultaneous);
        assert_eq!(contract.visibility, Visibility::Hidden);
        assert_eq!(contract.version, 1);
        assert_ne!(contract.fingerprint(), 0);
    }
}
