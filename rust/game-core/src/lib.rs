//! `game-core` — the transport-agnostic referee for arm-rs games.
//!
//! The crate is deliberately small and pure: no I/O, no allocation, no host
//! clock, no ambient randomness, and `#![forbid(unsafe_code)]`. The referee is
//! the single authority for a two-seat match. Clients send intents; the
//! referee validates them against a declared [`contract::Contract`], mutates
//! game state through the [`game::Game`] trait, and returns rendered events.
//!
//! Layers:
//!
//! - [`contract`] — declared shape, fingerprint, phases, and rejection names.
//! - [`event`] — fixed-capacity event and transcript buffers.
//! - [`game`] — the game seam.
//! - [`referee`] — seats, lifecycle, log, hash, snapshot.
//! - [`umpire`] — the first game: simultaneous two-player Rock/Paper/Scissors.
//! - [`registry`] — compile-time game selection (no dynamic loading).
//!
//! Hidden information is the game's responsibility. The referee only routes
//! intents and never broadcasts a game's internal state: `submit` returns the
//! events the submitting seat earned, and `view` is rendered per seat.
//!
//! Checkers is intentionally not implemented here; the registry is shaped so
//! adding it is a one-line match arm plus a module.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod contract;
pub mod event;
pub mod game;
pub mod referee;
pub mod registry;
mod text;
pub mod umpire;

pub use contract::{
    Contract, GamePhase, Reject, TurnMode, Visibility, CONTRACT_ABI, SERVER_ABI,
};
pub use event::{EventBatch, EventSink, MatchLog};
pub use game::Game;
pub use referee::{Config, Referee, RefereePhase, SeatState};
pub use registry::{GameKind, RefereeKind};
pub use umpire::{UmpireGame, CONTRACT as UMPIRE_CONTRACT, ROUNDS as UMPIRE_ROUNDS};
