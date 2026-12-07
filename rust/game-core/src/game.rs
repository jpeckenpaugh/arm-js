//! The game seam.
//!
//! A game owns its rules and its hidden state. It never performs I/O and never
//! sees a seat name. The referee guarantees that `submit` and `view` are only
//! called for an occupied seat in the right phase; the game still checks its
//! own turn/duplicate rules because the referee is not the rules authority.

use crate::action::ActionSet;
use crate::contract::{Contract, GamePhase, Reject};
use crate::event::EventSink;

/// A two-seat game driven by a referee.
pub trait Game {
    /// The immutable declared shape.
    fn contract(&self) -> &'static Contract;

    /// Start a fresh match at `seed`. Also clears any prior match state.
    fn reset(&mut self, seed: u64);

    /// May `seat` submit now?
    fn can_submit(&self, seat: u8) -> bool;

    /// Accept one intent line from `seat` and render the seat's events.
    ///
    /// On `Err` the game must leave observable state unchanged. On `Ok` the
    /// rendered text is canonical and newline-terminated.
    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject>;

    /// Render the per-seat view. Must not expose hidden pending intents.
    fn view(&self, seat: u8, out: &mut EventSink<'_>);

    /// Fill `out` with the actions valid for `seat` in the current phase.
    ///
    /// The set is cleared first. It must contain no hidden information (for
    /// example, UMPIRE never labels a pending move).
    fn actions(&self, seat: u8, out: &mut ActionSet);

    /// Deterministic state hash, excluding private pending intents when the
    /// game's contract says `Hidden`.
    fn hash(&self) -> u64;

    fn phase(&self) -> GamePhase;

    /// Match winner, if the game is over and the rules produce one.
    fn winner(&self) -> Option<u8>;

    /// Optional game-private snapshot. `None` means the game does not support
    /// snapshotting.
    fn snapshot(&self, _out: &mut [u8]) -> Option<usize> {
        None
    }

    /// Restore a snapshot produced by [`Game::snapshot`].
    fn restore(&mut self, _bytes: &[u8]) -> bool {
        false
    }
}
