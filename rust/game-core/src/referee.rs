//! Seat lifecycle, intent routing, transcript, hash, and snapshot.
//!
//! The referee is transport-neutral. It owns:
//!
//! - two fixed seats with display names;
//! - the `Lobby -> Active -> Over` phase;
//! - a private, fixed-capacity [`MatchLog`] of canonical game events;
//! - the combined hash of log and game state.
//!
//! Snapshot format (canonical text):
//!
//! ```text
//! GAME <game> <fingerprint-hex>
//! LOG <log-hash-hex>
//! <log lines...>
//! ```
//!
//! Limits: restore validates the game name and fingerprint and round-trips the
//! log, but it does **not** reconstruct the game's internal state. The game is
//! reset from the configured seed and the referee returns to `Lobby`. This is
//! enough to audit/replay a transcript; a full mid-match restore would need a
//! game-private envelope (the [`crate::game::Game`] snapshot hooks exist for a
//! later version).

use core::fmt::Write as _;

use umpire_core::Fnv1a64;

use crate::contract::{Contract, GamePhase, Reject, SERVER_ABI};
use crate::event::{EventBatch, EventSink, MatchLog};
use crate::game::Game;
use crate::text::parse_u64_hex;

/// Server-side phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefereePhase {
    Lobby,
    Active,
    Over,
}

impl RefereePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            RefereePhase::Lobby => "lobby",
            RefereePhase::Active => "active",
            RefereePhase::Over => "over",
        }
    }
}

/// Fixed seat identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatState {
    pub occupied: bool,
    pub name: [u8; 32],
    pub name_len: usize,
}

impl SeatState {
    pub const fn new() -> Self {
        Self {
            occupied: false,
            name: [0u8; 32],
            name_len: 0,
        }
    }

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("")
    }

    fn set_name(&mut self, name: &str) {
        // Truncate on a character boundary so `name()` always yields text.
        let mut used = 0;
        for ch in name.chars() {
            let len = ch.len_utf8();
            if used + len > self.name.len() {
                break;
            }
            let end = used + len;
            self.name[used..end].copy_from_slice(ch.encode_utf8(&mut [0u8; 4]).as_bytes());
            used = end;
        }
        self.name_len = used;
    }
}

impl Default for SeatState {
    fn default() -> Self {
        Self::new()
    }
}

/// Match identity and initial game seed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub match_id: u64,
    pub seed: u64,
}

impl Config {
    pub const fn new(match_id: u64, seed: u64) -> Self {
        Self { match_id, seed }
    }
}

/// One authoritative match.
#[derive(Debug)]
pub struct Referee<G: Game> {
    pub log: MatchLog<32768>,
    seats: [SeatState; 2],
    phase: RefereePhase,
    config: Config,
    game: G,
}

impl<G: Game> Referee<G> {
    pub fn new(config: Config, game: G) -> Self {
        Self {
            log: MatchLog::new(),
            seats: [SeatState::new(); 2],
            phase: RefereePhase::Lobby,
            config,
            game,
        }
    }

    pub fn contract(&self) -> &'static Contract {
        self.game.contract()
    }

    pub const fn config(&self) -> Config {
        self.config
    }

    pub const fn phase(&self) -> RefereePhase {
        self.phase
    }

    pub fn seat(&self, seat: u8) -> Option<&SeatState> {
        self.seats.get(usize::from(seat))
    }

    pub fn seat_count(&self) -> u8 {
        self.game.contract().seats
    }

    pub fn game(&self) -> &G {
        &self.game
    }

    /// Seat a player after checking the contract fingerprint.
    ///
    /// `name` is display-only and is truncated to 32 bytes on a character
    /// boundary. Once both seats are occupied the game resets from the
    /// configured seed.
    pub fn join(&mut self, seat: u8, contract_fp: u64, name: &str) -> Result<(), Reject> {
        if seat >= self.seat_count() || usize::from(seat) >= self.seats.len() {
            return Err(Reject::WrongSeat);
        }
        if !self.contract().matches(contract_fp) {
            return Err(Reject::ContractMismatch);
        }
        if self.phase != RefereePhase::Lobby {
            return Err(Reject::SeatsFull);
        }
        let slot = &mut self.seats[usize::from(seat)];
        if slot.occupied {
            return Err(Reject::SeatsFull);
        }
        slot.occupied = true;
        slot.set_name(name);

        let required = usize::from(self.seat_count()).min(self.seats.len());
        if self.seats[..required].iter().all(|seat| seat.occupied) {
            self.phase = RefereePhase::Active;
            self.game.reset(self.config.seed);
        }
        Ok(())
    }

    /// Change a seat's display name (used by the `HELLO` transport extension).
    pub fn rename(&mut self, seat: u8, name: &str) -> Result<(), Reject> {
        let slot = self
            .seats
            .get_mut(usize::from(seat))
            .ok_or(Reject::WrongSeat)?;
        if !slot.occupied {
            return Err(Reject::WrongSeat);
        }
        slot.set_name(name);
        Ok(())
    }

    /// Route one intent line and return the submitter's canonical events.
    pub fn submit(&mut self, seat: u8, line: &[u8]) -> Result<EventBatch<8192>, Reject> {
        match self.phase {
            RefereePhase::Lobby => return Err(Reject::NotActive),
            RefereePhase::Over => return Err(Reject::Over),
            RefereePhase::Active => {}
        }
        if seat >= self.seat_count() || usize::from(seat) >= self.seats.len() {
            return Err(Reject::WrongSeat);
        }
        if !self.seats[usize::from(seat)].occupied {
            return Err(Reject::WrongSeat);
        }
        if self.game.phase() == GamePhase::Over {
            self.phase = RefereePhase::Over;
            return Err(Reject::Over);
        }
        if !self.game.can_submit(seat) {
            return Err(Reject::NotYourTurn);
        }

        let mut batch = EventBatch::<8192>::new();
        let len = {
            let mut sink = batch.sink();
            self.game.submit(seat, line, &mut sink)?;
            sink.len()
        };
        batch.commit_len(len);

        for line in batch.as_str().lines() {
            if line.is_empty() {
                continue;
            }
            if !self.log.append(line) {
                return Err(Reject::Overflow);
            }
        }

        if self.game.phase() == GamePhase::Over {
            self.phase = RefereePhase::Over;
        }
        Ok(batch)
    }

    /// Render a seat's private view.
    pub fn view(&self, seat: u8) -> EventBatch<8192> {
        let mut batch = EventBatch::<8192>::new();
        if usize::from(seat) < self.seats.len() && self.seats[usize::from(seat)].occupied {
            let len = {
                let mut sink = batch.sink();
                self.game.view(seat, &mut sink);
                sink.len()
            };
            batch.commit_len(len);
        }
        batch
    }

    /// Combined hash: log commitment then game commitment.
    pub fn hash(&self) -> u64 {
        let mut hash = Fnv1a64::new();
        hash.write(&self.log.hash().to_le_bytes());
        hash.write(&self.game.hash().to_le_bytes());
        hash.finish()
    }

    /// The log's own commitment (excludes game state).
    pub fn log_hash(&self) -> u64 {
        self.log.hash()
    }

    /// Match winner, if the game is over and its rules produce one.
    pub fn winner(&self) -> Option<u8> {
        self.game.winner()
    }

    /// The canonical event transcript (each line newline-terminated).
    pub fn transcript(&self) -> &str {
        self.log.as_str()
    }

    /// Write the canonical snapshot envelope. Returns bytes written, or
    /// `None` if `out` is too small.
    pub fn snapshot(&self, out: &mut [u8]) -> Option<usize> {
        let mut used;
        {
            let mut sink = EventSink::new(out);
            write!(
                sink,
                "GAME {} {:016x}\nLOG {:016x}\n",
                self.contract().game,
                self.contract().fingerprint(),
                self.log.hash()
            )
            .ok()?;
            used = sink.len();
        }
        let log = self.log.as_str().as_bytes();
        let end = used.checked_add(log.len())?;
        if end > out.len() {
            return None;
        }
        out[used..end].copy_from_slice(log);
        used = end;
        Some(used)
    }

    /// Restore the log envelope. The game is reset from the configured seed
    /// and the referee returns to `Lobby` (see the module limits).
    pub fn restore(&mut self, bytes: &[u8]) -> bool {
        let text = match core::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return false,
        };
        let mut parts = text.splitn(3, '\n');
        let game_line = match parts.next() {
            Some(line) => line,
            None => return false,
        };
        let log_line = match parts.next() {
            Some(line) => line,
            None => return false,
        };
        let log_text = parts.next().unwrap_or("");

        let mut game = game_line.split_ascii_whitespace();
        if game.next() != Some("GAME") {
            return false;
        }
        let name = match game.next() {
            Some(name) => name,
            None => return false,
        };
        let fingerprint = match game.next().and_then(parse_u64_hex) {
            Some(fingerprint) => fingerprint,
            None => return false,
        };
        if game.next().is_some() {
            return false;
        }
        if name != self.contract().game || !self.contract().matches(fingerprint) {
            return false;
        }

        let mut log = log_line.split_ascii_whitespace();
        if log.next() != Some("LOG") {
            return false;
        }
        let expected = match log.next().and_then(parse_u64_hex) {
            Some(expected) => expected,
            None => return false,
        };
        if log.next().is_some() {
            return false;
        }

        self.log.clear();
        for line in log_text.split('\n') {
            if line.is_empty() {
                continue;
            }
            if !self.log.append(line) {
                return false;
            }
        }
        if self.log.hash() != expected {
            return false;
        }

        self.game.reset(self.config.seed);
        self.seats = [SeatState::new(); 2];
        self.phase = RefereePhase::Lobby;
        true
    }
}

/// Server ABI marker, exposed for CLI welcome banners.
pub const fn server_abi() -> u32 {
    SERVER_ABI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::umpire::UmpireGame;

    fn joined() -> Referee<UmpireGame> {
        let mut referee = Referee::new(Config::new(7, 42), UmpireGame::new());
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.join(0, fp, "alice"), Ok(()));
        assert_eq!(referee.phase(), RefereePhase::Lobby);
        assert_eq!(referee.join(1, fp, "bob"), Ok(()));
        assert_eq!(referee.phase(), RefereePhase::Active);
        referee
    }

    #[test]
    fn both_seats_activate_the_game_once() {
        let referee = joined();
        assert_eq!(referee.seat(0).unwrap().name(), "alice");
        assert_eq!(referee.seat(1).unwrap().name(), "bob");
        assert_eq!(referee.phase(), RefereePhase::Active);
        assert_eq!(referee.game().phase(), GamePhase::Active);
    }

    #[test]
    fn contract_and_seat_validation() {
        let mut referee = Referee::new(Config::new(1, 1), UmpireGame::new());
        let fp = referee.contract().fingerprint();
        assert_eq!(referee.join(0, fp ^ 1, "a"), Err(Reject::ContractMismatch));
        assert_eq!(referee.join(2, fp, "c"), Err(Reject::WrongSeat));
        assert_eq!(referee.submit(0, b"MOVE R"), Err(Reject::NotActive));
        assert_eq!(referee.join(0, fp, "a"), Ok(()));
        assert_eq!(referee.join(0, fp, "again"), Err(Reject::SeatsFull));
    }

    #[test]
    fn wrong_seat_cannot_submit() {
        let mut referee = joined();
        assert_eq!(referee.submit(5, b"MOVE R"), Err(Reject::WrongSeat));
        assert_eq!(referee.submit(0, b"MOVE R").is_ok(), true);
        assert_eq!(referee.submit(0, b"MOVE P"), Err(Reject::NotYourTurn));
    }

    #[test]
    fn transcript_appends_and_hash_is_deterministic() {
        let mut a = joined();
        let mut b = joined();
        for referee in [&mut a, &mut b] {
            referee.submit(0, b"MOVE R").unwrap();
            referee.submit(1, b"MOVE S").unwrap();
        }
        assert_eq!(a.transcript(), b.transcript());
        assert_eq!(a.hash(), b.hash());
        assert!(a.transcript().contains("ROUND 1 R S WIN LOSS"));
        assert_eq!(a.log.seq(), 2);
    }

    #[test]
    fn snapshot_round_trips_log_and_resets_game() {
        let mut source = joined();
        source.submit(0, b"MOVE R").unwrap();
        source.submit(1, b"MOVE S").unwrap();
        source.submit(0, b"MOVE P").unwrap();
        let source_log = source.transcript().to_string();
        let source_log_hash = source.log.hash();

        let mut buf = [0u8; 4096];
        let n = source.snapshot(&mut buf).expect("fits");
        let mut target = Referee::new(Config::new(7, 42), UmpireGame::new());
        assert!(target.restore(&buf[..n]));
        assert_eq!(target.transcript(), source_log);
        assert_eq!(target.log.hash(), source_log_hash);
        assert_eq!(target.phase(), RefereePhase::Lobby);
        assert_eq!(target.game().phase(), GamePhase::Active);

        // A transcript from the same seed replays identically once re-joined.
        let fp = target.contract().fingerprint();
        target.join(0, fp, "alice").unwrap();
        target.join(1, fp, "bob").unwrap();
        target.submit(0, b"MOVE R").unwrap();
        target.submit(1, b"MOVE S").unwrap();
        assert!(target.transcript().starts_with(&source_log));
    }

    #[test]
    fn restore_rejects_bad_envelope() {
        let mut referee = joined();
        assert!(!referee.restore(b""));
        assert!(!referee.restore(b"GAME umpire 0000000000000000\nLOG 0\n"));
        assert!(!referee.restore(b"GAME other 0000000000000000\nLOG 0\n"));
        assert!(!referee.restore(b"GARBAGE"));
    }

    #[test]
    fn snapshot_reports_small_buffer() {
        let referee = joined();
        let mut tiny = [0u8; 4];
        assert_eq!(referee.snapshot(&mut tiny), None);
    }

    #[test]
    fn seats_and_names_are_truncated_safely() {
        let mut referee = Referee::new(Config::new(1, 1), UmpireGame::new());
        let fp = referee.contract().fingerprint();
        referee
            .join(0, fp, "abcdefghijklmnopqrstuvwxyz0123456789")
            .unwrap();
        assert_eq!(
            referee.seat(0).unwrap().name(),
            "abcdefghijklmnopqrstuvwxyz012345"
        );
        assert_eq!(referee.rename(0, "alice"), Ok(()));
        assert_eq!(referee.seat(0).unwrap().name(), "alice");
        assert_eq!(referee.rename(1, "nobody"), Err(Reject::WrongSeat));
    }
}
