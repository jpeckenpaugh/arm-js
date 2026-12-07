//! Compile-time game registry.
//!
//! `no_std` has no dynamic loading. A binary contains every game it can host
//! and selects by contract name. Adding a game is one enum variant and one
//! match arm per layer; there is no registration side effect.
//!
//! Checkers is intentionally absent from this workstream. When it lands it
//! becomes `GameKind::Checkers(CheckersGame)` and
//! `RefereeKind::Checkers(Referee<CheckersGame>)`.

use crate::contract::{Contract, GamePhase, Reject};
use crate::event::{EventBatch, EventSink};
use crate::game::Game;
use crate::referee::{Config, Referee, RefereePhase, SeatState};
use crate::umpire::UmpireGame;

/// The set of games this build can construct.
#[derive(Debug)]
pub enum GameKind {
    Umpire(UmpireGame),
}

impl GameKind {
    /// Construct a game by contract name.
    pub fn new(name: &str) -> Option<Self> {
        // One line per game.
        match name {
            "umpire" => Some(GameKind::Umpire(UmpireGame::new())),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            GameKind::Umpire(game) => game.contract(),
        }
    }

    pub fn reset(&mut self, seed: u64) {
        match self {
            GameKind::Umpire(game) => game.reset(seed),
        }
    }

    pub fn can_submit(&self, seat: u8) -> bool {
        match self {
            GameKind::Umpire(game) => game.can_submit(seat),
        }
    }

    pub fn submit(
        &mut self,
        seat: u8,
        line: &[u8],
        out: &mut EventSink<'_>,
    ) -> Result<(), Reject> {
        match self {
            GameKind::Umpire(game) => game.submit(seat, line, out),
        }
    }

    pub fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        match self {
            GameKind::Umpire(game) => game.view(seat, out),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            GameKind::Umpire(game) => game.hash(),
        }
    }

    pub fn phase(&self) -> GamePhase {
        match self {
            GameKind::Umpire(game) => game.phase(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            GameKind::Umpire(game) => game.winner(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            GameKind::Umpire(game) => game.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            GameKind::Umpire(game) => game.restore(bytes),
        }
    }
}

/// A referee whose game was selected by a string.
#[derive(Debug)]
pub enum RefereeKind {
    Umpire(Referee<UmpireGame>),
}

impl RefereeKind {
    /// Construct a referee for `name`, or `None` for an unknown game.
    pub fn new(name: &str, config: Config) -> Option<Self> {
        // One line per game.
        match name {
            "umpire" => Some(RefereeKind::Umpire(Referee::new(
                config,
                UmpireGame::new(),
            ))),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            RefereeKind::Umpire(referee) => referee.contract(),
        }
    }

    pub fn join(&mut self, seat: u8, contract_fp: u64, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.join(seat, contract_fp, name),
        }
    }

    pub fn rename(&mut self, seat: u8, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.rename(seat, name),
        }
    }

    pub fn submit(&mut self, seat: u8, line: &[u8]) -> Result<EventBatch<8192>, Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.submit(seat, line),
        }
    }

    pub fn view(&self, seat: u8) -> EventBatch<8192> {
        match self {
            RefereeKind::Umpire(referee) => referee.view(seat),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.hash(),
        }
    }

    pub fn log_hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.log_hash(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            RefereeKind::Umpire(referee) => referee.winner(),
        }
    }

    pub fn phase(&self) -> RefereePhase {
        match self {
            RefereeKind::Umpire(referee) => referee.phase(),
        }
    }

    pub fn transcript(&self) -> &str {
        match self {
            RefereeKind::Umpire(referee) => referee.transcript(),
        }
    }

    pub fn seat(&self, seat: u8) -> Option<&SeatState> {
        match self {
            RefereeKind::Umpire(referee) => referee.seat(seat),
        }
    }

    pub fn seat_count(&self) -> u8 {
        match self {
            RefereeKind::Umpire(referee) => referee.seat_count(),
        }
    }

    pub fn config(&self) -> Config {
        match self {
            RefereeKind::Umpire(referee) => referee.config(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            RefereeKind::Umpire(referee) => referee.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            RefereeKind::Umpire(referee) => referee.restore(bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_by_name_and_rejects_unknown() {
        assert!(GameKind::new("umpire").is_some());
        assert!(GameKind::new("checkers").is_none());
        assert!(RefereeKind::new("umpire", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("nope", Config::new(1, 2)).is_none());
    }

    #[test]
    fn referee_kind_runs_a_round() {
        let mut referee = RefereeKind::new("umpire", Config::new(3, 9)).unwrap();
        let fp = referee.contract().fingerprint();
        referee.join(0, fp, "a").unwrap();
        referee.join(1, fp, "b").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        referee.submit(0, b"MOVE R").unwrap();
        let events = referee.submit(1, b"MOVE S").unwrap();
        assert!(events.as_str().starts_with("ROUND 1 R S"));
        assert!(referee.transcript().contains("ROUND 1 R S"));
        assert_eq!(referee.seat_count(), 2);
    }
}
