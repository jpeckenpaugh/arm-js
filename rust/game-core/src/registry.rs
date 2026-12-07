//! Compile-time game registry.
//!
//! `no_std` has no dynamic loading. A binary contains every game it can host
//! and selects by contract name. Adding a game is one enum variant and one
//! match arm per layer; there is no registration side effect.

use crate::action::ActionSet;
use crate::checkers::CheckersGame;
use crate::contract::{Contract, GamePhase, Reject};
use crate::event::{EventBatch, EventSink};
use crate::game::Game;
use crate::referee::{Config, Referee, RefereePhase, SeatState};
use crate::textcore::TextcoreGame;
use crate::theseus::TheseusGame;
use crate::umpire::UmpireGame;

/// The set of games this build can construct.
#[derive(Debug)]
pub enum GameKind {
    Umpire(UmpireGame),
    Checkers(CheckersGame),
    Theseus(TheseusGame),
    Lokarta(TextcoreGame),
}

impl GameKind {
    /// Construct a game by contract name.
    pub fn new(name: &str) -> Option<Self> {
        // One line per game.
        match name {
            "umpire" => Some(GameKind::Umpire(UmpireGame::new())),
            "checkers" => Some(GameKind::Checkers(CheckersGame::new())),
            "theseus" => Some(GameKind::Theseus(TheseusGame::new())),
            "lokarta" => Some(GameKind::Lokarta(TextcoreGame::new())),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            GameKind::Umpire(game) => game.contract(),
            GameKind::Checkers(game) => game.contract(),
            GameKind::Theseus(game) => game.contract(),
            GameKind::Lokarta(game) => game.contract(),
        }
    }

    pub fn reset(&mut self, seed: u64) {
        match self {
            GameKind::Umpire(game) => game.reset(seed),
            GameKind::Checkers(game) => game.reset(seed),
            GameKind::Theseus(game) => game.reset(seed),
            GameKind::Lokarta(game) => game.reset(seed),
        }
    }

    pub fn can_submit(&self, seat: u8) -> bool {
        match self {
            GameKind::Umpire(game) => game.can_submit(seat),
            GameKind::Checkers(game) => game.can_submit(seat),
            GameKind::Theseus(game) => game.can_submit(seat),
            GameKind::Lokarta(game) => game.can_submit(seat),
        }
    }

    pub fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        match self {
            GameKind::Umpire(game) => game.submit(seat, line, out),
            GameKind::Checkers(game) => game.submit(seat, line, out),
            GameKind::Theseus(game) => game.submit(seat, line, out),
            GameKind::Lokarta(game) => game.submit(seat, line, out),
        }
    }

    pub fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        match self {
            GameKind::Umpire(game) => game.view(seat, out),
            GameKind::Checkers(game) => game.view(seat, out),
            GameKind::Theseus(game) => game.view(seat, out),
            GameKind::Lokarta(game) => game.view(seat, out),
        }
    }

    /// Forward to the selected game's runtime action projection.
    pub fn actions(&self, seat: u8, out: &mut ActionSet) {
        match self {
            GameKind::Umpire(game) => game.actions(seat, out),
            GameKind::Checkers(game) => game.actions(seat, out),
            GameKind::Theseus(game) => game.actions(seat, out),
            GameKind::Lokarta(game) => game.actions(seat, out),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            GameKind::Umpire(game) => game.hash(),
            GameKind::Checkers(game) => game.hash(),
            GameKind::Theseus(game) => game.hash(),
            GameKind::Lokarta(game) => game.hash(),
        }
    }

    pub fn phase(&self) -> GamePhase {
        match self {
            GameKind::Umpire(game) => game.phase(),
            GameKind::Checkers(game) => game.phase(),
            GameKind::Theseus(game) => game.phase(),
            GameKind::Lokarta(game) => game.phase(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            GameKind::Umpire(game) => game.winner(),
            GameKind::Checkers(game) => game.winner(),
            GameKind::Theseus(game) => game.winner(),
            GameKind::Lokarta(game) => game.winner(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            GameKind::Umpire(game) => game.snapshot(out),
            GameKind::Checkers(game) => game.snapshot(out),
            GameKind::Theseus(game) => game.snapshot(out),
            GameKind::Lokarta(game) => game.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            GameKind::Umpire(game) => game.restore(bytes),
            GameKind::Checkers(game) => game.restore(bytes),
            GameKind::Theseus(game) => game.restore(bytes),
            GameKind::Lokarta(game) => game.restore(bytes),
        }
    }
}

/// A referee whose game was selected by a string.
#[derive(Debug)]
pub enum RefereeKind {
    Umpire(Referee<UmpireGame>),
    Checkers(Referee<CheckersGame>),
    Theseus(Referee<TheseusGame>),
    Lokarta(Referee<TextcoreGame>),
}

impl RefereeKind {
    /// Construct a referee for `name`, or `None` for an unknown game.
    pub fn new(name: &str, config: Config) -> Option<Self> {
        // One line per game.
        match name {
            "umpire" => Some(RefereeKind::Umpire(Referee::new(config, UmpireGame::new()))),
            "checkers" => Some(RefereeKind::Checkers(Referee::new(
                config,
                CheckersGame::new(),
            ))),
            "theseus" => Some(RefereeKind::Theseus(Referee::new(
                config,
                TheseusGame::new(),
            ))),
            "lokarta" => Some(RefereeKind::Lokarta(Referee::new(
                config,
                TextcoreGame::new(),
            ))),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            RefereeKind::Umpire(referee) => referee.contract(),
            RefereeKind::Checkers(referee) => referee.contract(),
            RefereeKind::Theseus(referee) => referee.contract(),
            RefereeKind::Lokarta(referee) => referee.contract(),
        }
    }

    pub fn join(&mut self, seat: u8, contract_fp: u64, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Checkers(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Theseus(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Lokarta(referee) => referee.join(seat, contract_fp, name),
        }
    }

    pub fn rename(&mut self, seat: u8, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.rename(seat, name),
            RefereeKind::Checkers(referee) => referee.rename(seat, name),
            RefereeKind::Theseus(referee) => referee.rename(seat, name),
            RefereeKind::Lokarta(referee) => referee.rename(seat, name),
        }
    }

    pub fn submit(&mut self, seat: u8, line: &[u8]) -> Result<EventBatch<8192>, Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.submit(seat, line),
            RefereeKind::Checkers(referee) => referee.submit(seat, line),
            RefereeKind::Theseus(referee) => referee.submit(seat, line),
            RefereeKind::Lokarta(referee) => referee.submit(seat, line),
        }
    }

    pub fn view(&self, seat: u8) -> EventBatch<8192> {
        match self {
            RefereeKind::Umpire(referee) => referee.view(seat),
            RefereeKind::Checkers(referee) => referee.view(seat),
            RefereeKind::Theseus(referee) => referee.view(seat),
            RefereeKind::Lokarta(referee) => referee.view(seat),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.hash(),
            RefereeKind::Checkers(referee) => referee.hash(),
            RefereeKind::Theseus(referee) => referee.hash(),
            RefereeKind::Lokarta(referee) => referee.hash(),
        }
    }

    pub fn log_hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.log_hash(),
            RefereeKind::Checkers(referee) => referee.log_hash(),
            RefereeKind::Theseus(referee) => referee.log_hash(),
            RefereeKind::Lokarta(referee) => referee.log_hash(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            RefereeKind::Umpire(referee) => referee.winner(),
            RefereeKind::Checkers(referee) => referee.winner(),
            RefereeKind::Theseus(referee) => referee.winner(),
            RefereeKind::Lokarta(referee) => referee.winner(),
        }
    }

    pub fn phase(&self) -> RefereePhase {
        match self {
            RefereeKind::Umpire(referee) => referee.phase(),
            RefereeKind::Checkers(referee) => referee.phase(),
            RefereeKind::Theseus(referee) => referee.phase(),
            RefereeKind::Lokarta(referee) => referee.phase(),
        }
    }

    pub fn transcript(&self) -> &str {
        match self {
            RefereeKind::Umpire(referee) => referee.transcript(),
            RefereeKind::Checkers(referee) => referee.transcript(),
            RefereeKind::Theseus(referee) => referee.transcript(),
            RefereeKind::Lokarta(referee) => referee.transcript(),
        }
    }

    pub fn seat(&self, seat: u8) -> Option<&SeatState> {
        match self {
            RefereeKind::Umpire(referee) => referee.seat(seat),
            RefereeKind::Checkers(referee) => referee.seat(seat),
            RefereeKind::Theseus(referee) => referee.seat(seat),
            RefereeKind::Lokarta(referee) => referee.seat(seat),
        }
    }

    pub fn seat_count(&self) -> u8 {
        match self {
            RefereeKind::Umpire(referee) => referee.seat_count(),
            RefereeKind::Checkers(referee) => referee.seat_count(),
            RefereeKind::Theseus(referee) => referee.seat_count(),
            RefereeKind::Lokarta(referee) => referee.seat_count(),
        }
    }

    pub fn config(&self) -> Config {
        match self {
            RefereeKind::Umpire(referee) => referee.config(),
            RefereeKind::Checkers(referee) => referee.config(),
            RefereeKind::Theseus(referee) => referee.config(),
            RefereeKind::Lokarta(referee) => referee.config(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            RefereeKind::Umpire(referee) => referee.snapshot(out),
            RefereeKind::Checkers(referee) => referee.snapshot(out),
            RefereeKind::Theseus(referee) => referee.snapshot(out),
            RefereeKind::Lokarta(referee) => referee.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            RefereeKind::Umpire(referee) => referee.restore(bytes),
            RefereeKind::Checkers(referee) => referee.restore(bytes),
            RefereeKind::Theseus(referee) => referee.restore(bytes),
            RefereeKind::Lokarta(referee) => referee.restore(bytes),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_by_name_and_rejects_unknown() {
        assert!(GameKind::new("umpire").is_some());
        assert!(GameKind::new("checkers").is_some());
        assert!(GameKind::new("theseus").is_some());
        assert!(GameKind::new("lokarta").is_some());
        assert!(GameKind::new("nope").is_none());
        assert!(RefereeKind::new("umpire", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("checkers", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("theseus", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("lokarta", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("nope", Config::new(1, 2)).is_none());

        let mut game = GameKind::new("theseus").unwrap();
        assert_eq!(game.contract().game, "theseus");
        assert_eq!(game.contract().seats, 1);
        assert_eq!(game.phase(), GamePhase::Waiting);
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
    }

    #[test]
    fn referee_kind_hosts_one_seat_theseus() {
        let referee = RefereeKind::new("theseus", Config::new(5, 42)).unwrap();
        assert_eq!(referee.contract().game, "theseus");
        assert_eq!(referee.contract().seats, 1);
        assert_eq!(referee.seat_count(), 1);
        assert_eq!(referee.phase(), RefereePhase::Lobby);

        // The appliance drives TheseusGame directly; a referee would need a
        // one-seat lifecycle, which is out of scope for this port.
        let mut referee = referee;
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.join(1, fp, "extra"), Err(Reject::WrongSeat));
    }

    #[test]
    fn game_kind_hosts_lokarta() {
        let mut game = GameKind::new("lokarta").unwrap();
        assert_eq!(game.contract().game, "lokarta");
        assert_eq!(game.contract().variant, "crow-curse");
        assert_eq!(game.contract().seats, 1);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);

        let referee = RefereeKind::new("lokarta", Config::new(6, 42)).unwrap();
        assert_eq!(referee.contract().game, "lokarta");
        assert_eq!(referee.seat_count(), 1);
        assert_eq!(referee.phase(), RefereePhase::Lobby);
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

    #[test]
    fn referee_kind_runs_checkers_opening() {
        let mut referee = RefereeKind::new("checkers", Config::new(4, 42)).unwrap();
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.contract().game, "checkers");
        referee.join(0, fp, "red").unwrap();
        referee.join(1, fp, "black").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        let events = referee.submit(0, b"MOVE 20 16").unwrap();
        assert_eq!(events.as_str(), "MOVE 0 20 16 S - -\n");
        let events = referee.submit(1, b"MOVE 8 12").unwrap();
        assert_eq!(events.as_str(), "MOVE 1 8 12 S - -\n");
        assert!(referee.transcript().contains("MOVE 0 20 16 S - -"));
        assert!(referee.transcript().contains("MOVE 1 8 12 S - -"));
    }
}
