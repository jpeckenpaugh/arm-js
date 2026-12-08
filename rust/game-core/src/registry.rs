//! Compile-time game registry.
//!
//! `no_std` has no dynamic loading. A binary contains every game it can host
//! and selects by contract name. Adding a game is one enum variant and one
//! match arm per layer; there is no registration side effect.

use crate::action::ActionSet;
use crate::world_maker::WorldMakerGame;
use crate::byte_y_mice::ByteYMiceGame;
use crate::checkers::CheckersGame;
use crate::chess::ChessGame;
use crate::color_cube::ColorCubeGame;
use crate::contract::{Contract, GamePhase, Reject};
use crate::event::{EventBatch, EventSink};
use crate::game::Game;
use crate::minesweeper::MinesweeperGame;
use crate::referee::{Config, Referee, RefereePhase, SeatState};
use crate::textcore::TextcoreGame;
use crate::theseus::TheseusGame;
use crate::umpire::UmpireGame;

/// The set of games this build can construct.
#[derive(Debug)]
pub enum GameKind {
    Umpire(UmpireGame),
    Checkers(CheckersGame),
    Chess(ChessGame),
    Theseus(TheseusGame),
    Lokarta(TextcoreGame),
    Minesweeper(MinesweeperGame),
    ColorCube(ColorCubeGame),
    WorldMaker(WorldMakerGame),
    ByteYMice(ByteYMiceGame),
}

impl GameKind {
    /// Construct a game by contract name.
    pub fn new(name: &str) -> Option<Self> {
        // One line per game.
        match name {
            "umpire" => Some(GameKind::Umpire(UmpireGame::new())),
            "checkers" => Some(GameKind::Checkers(CheckersGame::new())),
            "chess" => Some(GameKind::Chess(ChessGame::new())),
            "theseus" => Some(GameKind::Theseus(TheseusGame::new())),
            "lokarta" => Some(GameKind::Lokarta(TextcoreGame::new())),
            "minesweeper" => Some(GameKind::Minesweeper(MinesweeperGame::new())),
            "colour-cube" => Some(GameKind::ColorCube(ColorCubeGame::new())),
            "lokarta-world-maker" => Some(GameKind::WorldMaker(WorldMakerGame::new())),
            "byte-y-mice" => Some(GameKind::ByteYMice(ByteYMiceGame::new())),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            GameKind::Umpire(game) => game.contract(),
            GameKind::Checkers(game) => game.contract(),
            GameKind::Chess(game) => game.contract(),
            GameKind::Theseus(game) => game.contract(),
            GameKind::Lokarta(game) => game.contract(),
            GameKind::Minesweeper(game) => game.contract(),
            GameKind::ColorCube(game) => game.contract(),
            GameKind::WorldMaker(game) => game.contract(),
            GameKind::ByteYMice(game) => game.contract(),
        }
    }

    pub fn reset(&mut self, seed: u64) {
        match self {
            GameKind::Umpire(game) => game.reset(seed),
            GameKind::Checkers(game) => game.reset(seed),
            GameKind::Chess(game) => game.reset(seed),
            GameKind::Theseus(game) => game.reset(seed),
            GameKind::Lokarta(game) => game.reset(seed),
            GameKind::Minesweeper(game) => game.reset(seed),
            GameKind::ColorCube(game) => game.reset(seed),
            GameKind::WorldMaker(game) => game.reset(seed),
            GameKind::ByteYMice(game) => game.reset(seed),
        }
    }

    pub fn can_submit(&self, seat: u8) -> bool {
        match self {
            GameKind::Umpire(game) => game.can_submit(seat),
            GameKind::Checkers(game) => game.can_submit(seat),
            GameKind::Chess(game) => game.can_submit(seat),
            GameKind::Theseus(game) => game.can_submit(seat),
            GameKind::Lokarta(game) => game.can_submit(seat),
            GameKind::Minesweeper(game) => game.can_submit(seat),
            GameKind::ColorCube(game) => game.can_submit(seat),
            GameKind::WorldMaker(game) => game.can_submit(seat),
            GameKind::ByteYMice(game) => game.can_submit(seat),
        }
    }

    pub fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        match self {
            GameKind::Umpire(game) => game.submit(seat, line, out),
            GameKind::Checkers(game) => game.submit(seat, line, out),
            GameKind::Chess(game) => game.submit(seat, line, out),
            GameKind::Theseus(game) => game.submit(seat, line, out),
            GameKind::Lokarta(game) => game.submit(seat, line, out),
            GameKind::Minesweeper(game) => game.submit(seat, line, out),
            GameKind::ColorCube(game) => game.submit(seat, line, out),
            GameKind::WorldMaker(game) => game.submit(seat, line, out),
            GameKind::ByteYMice(game) => game.submit(seat, line, out),
        }
    }

    pub fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        match self {
            GameKind::Umpire(game) => game.view(seat, out),
            GameKind::Checkers(game) => game.view(seat, out),
            GameKind::Chess(game) => game.view(seat, out),
            GameKind::Theseus(game) => game.view(seat, out),
            GameKind::Lokarta(game) => game.view(seat, out),
            GameKind::Minesweeper(game) => game.view(seat, out),
            GameKind::ColorCube(game) => game.view(seat, out),
            GameKind::WorldMaker(game) => game.view(seat, out),
            GameKind::ByteYMice(game) => game.view(seat, out),
        }
    }

    /// Forward to the selected game's runtime action projection.
    pub fn actions(&self, seat: u8, out: &mut ActionSet) {
        match self {
            GameKind::Umpire(game) => game.actions(seat, out),
            GameKind::Checkers(game) => game.actions(seat, out),
            GameKind::Chess(game) => game.actions(seat, out),
            GameKind::Theseus(game) => game.actions(seat, out),
            GameKind::Lokarta(game) => game.actions(seat, out),
            GameKind::Minesweeper(game) => game.actions(seat, out),
            GameKind::ColorCube(game) => game.actions(seat, out),
            GameKind::WorldMaker(game) => game.actions(seat, out),
            GameKind::ByteYMice(game) => game.actions(seat, out),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            GameKind::Umpire(game) => game.hash(),
            GameKind::Checkers(game) => game.hash(),
            GameKind::Chess(game) => game.hash(),
            GameKind::Theseus(game) => game.hash(),
            GameKind::Lokarta(game) => game.hash(),
            GameKind::Minesweeper(game) => game.hash(),
            GameKind::ColorCube(game) => game.hash(),
            GameKind::WorldMaker(game) => game.hash(),
            GameKind::ByteYMice(game) => game.hash(),
        }
    }

    pub fn phase(&self) -> GamePhase {
        match self {
            GameKind::Umpire(game) => game.phase(),
            GameKind::Checkers(game) => game.phase(),
            GameKind::Chess(game) => game.phase(),
            GameKind::Theseus(game) => game.phase(),
            GameKind::Lokarta(game) => game.phase(),
            GameKind::Minesweeper(game) => game.phase(),
            GameKind::ColorCube(game) => game.phase(),
            GameKind::WorldMaker(game) => game.phase(),
            GameKind::ByteYMice(game) => game.phase(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            GameKind::Umpire(game) => game.winner(),
            GameKind::Checkers(game) => game.winner(),
            GameKind::Chess(game) => game.winner(),
            GameKind::Theseus(game) => game.winner(),
            GameKind::Lokarta(game) => game.winner(),
            GameKind::Minesweeper(game) => game.winner(),
            GameKind::ColorCube(game) => game.winner(),
            GameKind::WorldMaker(game) => game.winner(),
            GameKind::ByteYMice(game) => game.winner(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            GameKind::Umpire(game) => game.snapshot(out),
            GameKind::Checkers(game) => game.snapshot(out),
            GameKind::Chess(game) => game.snapshot(out),
            GameKind::Theseus(game) => game.snapshot(out),
            GameKind::Lokarta(game) => game.snapshot(out),
            GameKind::Minesweeper(game) => game.snapshot(out),
            GameKind::ColorCube(game) => game.snapshot(out),
            GameKind::WorldMaker(game) => game.snapshot(out),
            GameKind::ByteYMice(game) => game.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            GameKind::Umpire(game) => game.restore(bytes),
            GameKind::Checkers(game) => game.restore(bytes),
            GameKind::Chess(game) => game.restore(bytes),
            GameKind::Theseus(game) => game.restore(bytes),
            GameKind::Lokarta(game) => game.restore(bytes),
            GameKind::Minesweeper(game) => game.restore(bytes),
            GameKind::ColorCube(game) => game.restore(bytes),
            GameKind::WorldMaker(game) => game.restore(bytes),
            GameKind::ByteYMice(game) => game.restore(bytes),
        }
    }
}

/// A referee whose game was selected by a string.
#[derive(Debug)]
pub enum RefereeKind {
    Umpire(Referee<UmpireGame>),
    Checkers(Referee<CheckersGame>),
    Chess(Referee<ChessGame>),
    Theseus(Referee<TheseusGame>),
    Lokarta(Referee<TextcoreGame>),
    Minesweeper(Referee<MinesweeperGame>),
    ColorCube(Referee<ColorCubeGame>),
    WorldMaker(Referee<WorldMakerGame>),
    ByteYMice(Referee<ByteYMiceGame>),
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
            "chess" => Some(RefereeKind::Chess(Referee::new(config, ChessGame::new()))),
            "theseus" => Some(RefereeKind::Theseus(Referee::new(
                config,
                TheseusGame::new(),
            ))),
            "lokarta" => Some(RefereeKind::Lokarta(Referee::new(
                config,
                TextcoreGame::new(),
            ))),
            "minesweeper" => Some(RefereeKind::Minesweeper(Referee::new(
                config,
                MinesweeperGame::new(),
            ))),
            "colour-cube" => Some(RefereeKind::ColorCube(Referee::new(
                config,
                ColorCubeGame::new(),
            ))),
            "lokarta-world-maker" => Some(RefereeKind::WorldMaker(Referee::new(
                config,
                WorldMakerGame::new(),
            ))),
            "byte-y-mice" => Some(RefereeKind::ByteYMice(Referee::new(
                config,
                ByteYMiceGame::new(),
            ))),
            _ => None,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        match self {
            RefereeKind::Umpire(referee) => referee.contract(),
            RefereeKind::Checkers(referee) => referee.contract(),
            RefereeKind::Chess(referee) => referee.contract(),
            RefereeKind::Theseus(referee) => referee.contract(),
            RefereeKind::Lokarta(referee) => referee.contract(),
            RefereeKind::Minesweeper(referee) => referee.contract(),
            RefereeKind::ColorCube(referee) => referee.contract(),
            RefereeKind::WorldMaker(referee) => referee.contract(),
            RefereeKind::ByteYMice(referee) => referee.contract(),
        }
    }

    pub fn join(&mut self, seat: u8, contract_fp: u64, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Checkers(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Chess(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Theseus(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Lokarta(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::Minesweeper(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::ColorCube(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::WorldMaker(referee) => referee.join(seat, contract_fp, name),
            RefereeKind::ByteYMice(referee) => referee.join(seat, contract_fp, name),
        }
    }

    pub fn rename(&mut self, seat: u8, name: &str) -> Result<(), Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.rename(seat, name),
            RefereeKind::Checkers(referee) => referee.rename(seat, name),
            RefereeKind::Chess(referee) => referee.rename(seat, name),
            RefereeKind::Theseus(referee) => referee.rename(seat, name),
            RefereeKind::Lokarta(referee) => referee.rename(seat, name),
            RefereeKind::Minesweeper(referee) => referee.rename(seat, name),
            RefereeKind::ColorCube(referee) => referee.rename(seat, name),
            RefereeKind::WorldMaker(referee) => referee.rename(seat, name),
            RefereeKind::ByteYMice(referee) => referee.rename(seat, name),
        }
    }

    pub fn submit(&mut self, seat: u8, line: &[u8]) -> Result<EventBatch<8192>, Reject> {
        match self {
            RefereeKind::Umpire(referee) => referee.submit(seat, line),
            RefereeKind::Checkers(referee) => referee.submit(seat, line),
            RefereeKind::Chess(referee) => referee.submit(seat, line),
            RefereeKind::Theseus(referee) => referee.submit(seat, line),
            RefereeKind::Lokarta(referee) => referee.submit(seat, line),
            RefereeKind::Minesweeper(referee) => referee.submit(seat, line),
            RefereeKind::ColorCube(referee) => referee.submit(seat, line),
            RefereeKind::WorldMaker(referee) => referee.submit(seat, line),
            RefereeKind::ByteYMice(referee) => referee.submit(seat, line),
        }
    }

    pub fn view(&self, seat: u8) -> EventBatch<8192> {
        match self {
            RefereeKind::Umpire(referee) => referee.view(seat),
            RefereeKind::Checkers(referee) => referee.view(seat),
            RefereeKind::Chess(referee) => referee.view(seat),
            RefereeKind::Theseus(referee) => referee.view(seat),
            RefereeKind::Lokarta(referee) => referee.view(seat),
            RefereeKind::Minesweeper(referee) => referee.view(seat),
            RefereeKind::ColorCube(referee) => referee.view(seat),
            RefereeKind::WorldMaker(referee) => referee.view(seat),
            RefereeKind::ByteYMice(referee) => referee.view(seat),
        }
    }

    pub fn hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.hash(),
            RefereeKind::Checkers(referee) => referee.hash(),
            RefereeKind::Chess(referee) => referee.hash(),
            RefereeKind::Theseus(referee) => referee.hash(),
            RefereeKind::Lokarta(referee) => referee.hash(),
            RefereeKind::Minesweeper(referee) => referee.hash(),
            RefereeKind::ColorCube(referee) => referee.hash(),
            RefereeKind::WorldMaker(referee) => referee.hash(),
            RefereeKind::ByteYMice(referee) => referee.hash(),
        }
    }

    pub fn log_hash(&self) -> u64 {
        match self {
            RefereeKind::Umpire(referee) => referee.log_hash(),
            RefereeKind::Checkers(referee) => referee.log_hash(),
            RefereeKind::Chess(referee) => referee.log_hash(),
            RefereeKind::Theseus(referee) => referee.log_hash(),
            RefereeKind::Lokarta(referee) => referee.log_hash(),
            RefereeKind::Minesweeper(referee) => referee.log_hash(),
            RefereeKind::ColorCube(referee) => referee.log_hash(),
            RefereeKind::WorldMaker(referee) => referee.log_hash(),
            RefereeKind::ByteYMice(referee) => referee.log_hash(),
        }
    }

    pub fn winner(&self) -> Option<u8> {
        match self {
            RefereeKind::Umpire(referee) => referee.winner(),
            RefereeKind::Checkers(referee) => referee.winner(),
            RefereeKind::Chess(referee) => referee.winner(),
            RefereeKind::Theseus(referee) => referee.winner(),
            RefereeKind::Lokarta(referee) => referee.winner(),
            RefereeKind::Minesweeper(referee) => referee.winner(),
            RefereeKind::ColorCube(referee) => referee.winner(),
            RefereeKind::WorldMaker(referee) => referee.winner(),
            RefereeKind::ByteYMice(referee) => referee.winner(),
        }
    }

    pub fn phase(&self) -> RefereePhase {
        match self {
            RefereeKind::Umpire(referee) => referee.phase(),
            RefereeKind::Checkers(referee) => referee.phase(),
            RefereeKind::Chess(referee) => referee.phase(),
            RefereeKind::Theseus(referee) => referee.phase(),
            RefereeKind::Lokarta(referee) => referee.phase(),
            RefereeKind::Minesweeper(referee) => referee.phase(),
            RefereeKind::ColorCube(referee) => referee.phase(),
            RefereeKind::WorldMaker(referee) => referee.phase(),
            RefereeKind::ByteYMice(referee) => referee.phase(),
        }
    }

    pub fn transcript(&self) -> &str {
        match self {
            RefereeKind::Umpire(referee) => referee.transcript(),
            RefereeKind::Checkers(referee) => referee.transcript(),
            RefereeKind::Chess(referee) => referee.transcript(),
            RefereeKind::Theseus(referee) => referee.transcript(),
            RefereeKind::Lokarta(referee) => referee.transcript(),
            RefereeKind::Minesweeper(referee) => referee.transcript(),
            RefereeKind::ColorCube(referee) => referee.transcript(),
            RefereeKind::WorldMaker(referee) => referee.transcript(),
            RefereeKind::ByteYMice(referee) => referee.transcript(),
        }
    }

    pub fn seat(&self, seat: u8) -> Option<&SeatState> {
        match self {
            RefereeKind::Umpire(referee) => referee.seat(seat),
            RefereeKind::Checkers(referee) => referee.seat(seat),
            RefereeKind::Chess(referee) => referee.seat(seat),
            RefereeKind::Theseus(referee) => referee.seat(seat),
            RefereeKind::Lokarta(referee) => referee.seat(seat),
            RefereeKind::Minesweeper(referee) => referee.seat(seat),
            RefereeKind::ColorCube(referee) => referee.seat(seat),
            RefereeKind::WorldMaker(referee) => referee.seat(seat),
            RefereeKind::ByteYMice(referee) => referee.seat(seat),
        }
    }

    pub fn seat_count(&self) -> u8 {
        match self {
            RefereeKind::Umpire(referee) => referee.seat_count(),
            RefereeKind::Checkers(referee) => referee.seat_count(),
            RefereeKind::Chess(referee) => referee.seat_count(),
            RefereeKind::Theseus(referee) => referee.seat_count(),
            RefereeKind::Lokarta(referee) => referee.seat_count(),
            RefereeKind::Minesweeper(referee) => referee.seat_count(),
            RefereeKind::ColorCube(referee) => referee.seat_count(),
            RefereeKind::WorldMaker(referee) => referee.seat_count(),
            RefereeKind::ByteYMice(referee) => referee.seat_count(),
        }
    }

    pub fn config(&self) -> Config {
        match self {
            RefereeKind::Umpire(referee) => referee.config(),
            RefereeKind::Checkers(referee) => referee.config(),
            RefereeKind::Chess(referee) => referee.config(),
            RefereeKind::Theseus(referee) => referee.config(),
            RefereeKind::Lokarta(referee) => referee.config(),
            RefereeKind::Minesweeper(referee) => referee.config(),
            RefereeKind::ColorCube(referee) => referee.config(),
            RefereeKind::WorldMaker(referee) => referee.config(),
            RefereeKind::ByteYMice(referee) => referee.config(),
        }
    }

    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        match self {
            RefereeKind::Umpire(referee) => referee.snapshot(out),
            RefereeKind::Checkers(referee) => referee.snapshot(out),
            RefereeKind::Chess(referee) => referee.snapshot(out),
            RefereeKind::Theseus(referee) => referee.snapshot(out),
            RefereeKind::Lokarta(referee) => referee.snapshot(out),
            RefereeKind::Minesweeper(referee) => referee.snapshot(out),
            RefereeKind::ColorCube(referee) => referee.snapshot(out),
            RefereeKind::WorldMaker(referee) => referee.snapshot(out),
            RefereeKind::ByteYMice(referee) => referee.snapshot(out),
        }
    }

    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        match self {
            RefereeKind::Umpire(referee) => referee.restore(bytes),
            RefereeKind::Checkers(referee) => referee.restore(bytes),
            RefereeKind::Chess(referee) => referee.restore(bytes),
            RefereeKind::Theseus(referee) => referee.restore(bytes),
            RefereeKind::Lokarta(referee) => referee.restore(bytes),
            RefereeKind::Minesweeper(referee) => referee.restore(bytes),
            RefereeKind::ColorCube(referee) => referee.restore(bytes),
            RefereeKind::WorldMaker(referee) => referee.restore(bytes),
            RefereeKind::ByteYMice(referee) => referee.restore(bytes),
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
        assert!(GameKind::new("chess").is_some());
        assert!(GameKind::new("theseus").is_some());
        assert!(GameKind::new("lokarta").is_some());
        assert!(GameKind::new("minesweeper").is_some());
        assert!(GameKind::new("colour-cube").is_some());
        assert!(GameKind::new("byte-y-mice").is_some());
        assert!(GameKind::new("nope").is_none());
        assert!(RefereeKind::new("umpire", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("checkers", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("chess", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("theseus", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("lokarta", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("minesweeper", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("colour-cube", Config::new(1, 2)).is_some());
        assert!(RefereeKind::new("byte-y-mice", Config::new(1, 2)).is_some());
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
    fn game_kind_hosts_minesweeper() {
        let mut game = GameKind::new("minesweeper").unwrap();
        assert_eq!(game.contract().game, "minesweeper");
        assert_eq!(game.contract().variant, "solo");
        assert_eq!(game.contract().seats, 1);
        assert_eq!(game.phase(), GamePhase::Waiting);
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));

        let mut referee = RefereeKind::new("minesweeper", Config::new(8, 42)).unwrap();
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.contract().game, "minesweeper");
        assert_eq!(referee.seat_count(), 1);
        assert_eq!(referee.phase(), RefereePhase::Lobby);
        referee.join(0, fp, "p1").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        let events = referee.submit(0, b"right").unwrap();
        assert_eq!(events.as_str(), "CURSOR 0 1\n");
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
    fn game_kind_hosts_chess_and_referee_plays_opening() {
        let mut game = GameKind::new("chess").unwrap();
        assert_eq!(game.contract().game, "chess");
        assert_eq!(game.contract().variant, "pvp");
        assert_eq!(game.contract().seats, 2);
        assert_eq!(game.phase(), GamePhase::Waiting);
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));

        let mut referee = RefereeKind::new("chess", Config::new(7, 42)).unwrap();
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.contract().game, "chess");
        referee.join(0, fp, "white").unwrap();
        referee.join(1, fp, "black").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        let events = referee.submit(0, b"e2").unwrap();
        assert_eq!(events.as_str(), "SELECT e2\n");
        let events = referee.submit(0, b"e4").unwrap();
        assert_eq!(events.as_str(), "MOVE e2e4\n");
        assert!(referee.transcript().contains("MOVE e2e4"));
        let events = referee.submit(1, b"e7").unwrap();
        assert_eq!(events.as_str(), "SELECT e7\n");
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

    #[test]
    fn game_kind_hosts_colour_cube() {
        let mut game = GameKind::new("colour-cube").unwrap();
        assert_eq!(game.contract().game, "colour-cube");
        assert_eq!(game.contract().variant, "solo");
        assert_eq!(game.contract().seats, 1);
        assert_eq!(game.phase(), GamePhase::Waiting);
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
        let mut buf = [0u8; 32];
        let mut sink = EventSink::new(&mut buf);
        assert_eq!(game.submit(0, b"U", &mut sink), Ok(()));
        assert_eq!(sink.as_str(), "MOVE U\n");

        let mut referee = RefereeKind::new("colour-cube", Config::new(9, 42)).unwrap();
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.contract().game, "colour-cube");
        assert_eq!(referee.seat_count(), 1);
        assert_eq!(referee.phase(), RefereePhase::Lobby);
        referee.join(0, fp, "cube").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        let events = referee.submit(0, b"R2").unwrap();
        assert_eq!(events.as_str(), "MOVE R2\n");
    }

    #[test]
    fn game_kind_hosts_byte_y_mice() {
        let mut game = GameKind::new("byte-y-mice").unwrap();
        assert_eq!(game.contract().game, "byte-y-mice");
        assert_eq!(game.contract().variant, "solo");
        assert_eq!(game.contract().seats, 1);
        assert_eq!(game.phase(), GamePhase::Waiting);
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
        let mut buf = [0u8; 64];
        let mut sink = EventSink::new(&mut buf);
        assert_eq!(game.submit(0, b"right", &mut sink), Ok(()));
        assert!(sink.as_str().starts_with("MOVE 1 2\n"), "{}", sink.as_str());

        let mut referee = RefereeKind::new("byte-y-mice", Config::new(11, 42)).unwrap();
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.contract().game, "byte-y-mice");
        assert_eq!(referee.seat_count(), 1);
        assert_eq!(referee.phase(), RefereePhase::Lobby);
        referee.join(0, fp, "mouse").unwrap();
        assert_eq!(referee.phase(), RefereePhase::Active);
        let events = referee.submit(0, b"right").unwrap();
        assert!(
            events.as_str().starts_with("MOVE 1 2\n"),
            "{}",
            events.as_str()
        );
    }
}
