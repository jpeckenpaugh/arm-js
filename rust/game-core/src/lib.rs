//! `game-core` — the transport-agnostic referee for arm-rs games.
//!
//! The crate is deliberately small and pure: no I/O, no host clock, no ambient
//! randomness, and `#![forbid(unsafe_code)]`. (The vendored
//! [`textcore_sm`]/[`textcore`] port is the one exception to "no allocation":
//! it uses `alloc::String`/`Vec`.) The referee is the single authority for a
//! two-seat match. Clients send intents; the referee validates them against a
//! declared [`contract::Contract`], mutates game state through the
//! [`game::Game`] trait, and returns rendered events.
//!
//! Layers:
//!
//! - [`contract`] — declared shape, fingerprint, phases, and rejection names.
//! - [`event`] — fixed-capacity event and transcript buffers.
//! - [`game`] — the game seam.
//! - [`referee`] — seats, lifecycle, log, hash, snapshot.
//! - [`umpire`] — the first game: simultaneous two-player Rock/Paper/Scissors.
//! - [`checkers`] — alternating two-player English Draughts over the published
//!   `ldlt-checkers` rules engine.
//! - [`chess`] — alternating two-player Chess over the published `ldlt-chess`
//!   rules engine, with a piece-first action projection and a 1P AI step.
//! - [`byte_y_mice`] — single-player Byte-Y-Mice maze-chase over the published
//!   `ldlt-bym` engine.
//! - [`minesweeper`] — single-player Minesweeper with a cursor UI over the
//!   published `ldlt-mines` engine.
//! - [`color_cube`] — single-player Colour Cube over the published
//!   `ldlt-color-cube` 3×3×3 engine.
//! - [`theseus`] — single-player Theseus maze over the published
//!   `ldlt-theseus` machine.
//! - [`textcore`] — single-player Lokarta: Crow's Curse over the vendored
//!   [`textcore_sm`] state machine. This adapter is the one place the crate
//!   relies on `alloc` (`String`/`Vec` from the vendored core).
//! - [`registry`] — compile-time game selection (no dynamic loading).
//!
//! Hidden information is the game's responsibility. The referee only routes
//! intents and never broadcasts a game's internal state: `submit` returns the
//! events the submitting seat earned, and `view` is rendered per seat.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod action;
pub mod byte_y_mice;
pub use ldlt_checkers as checkers_sm;
pub use ldlt_chess as chess_sm;
pub use ldlt_mines as mine_sm;

pub mod checkers;
pub mod chess;
pub mod color_cube;
pub mod contract;
pub mod event;
pub mod game;
pub mod minesweeper;
pub mod referee;
pub mod registry;
mod text;
pub mod textcore;
pub mod textcore_art;
pub mod textcore_sm;
pub mod theseus;
pub use ldlt_theseus as theseus_sm;
pub mod umpire;
pub mod world_maker;

pub use action::{
    ActionId, ActionInstance, ActionSet, ActionSpec, ControlKind, ACTION_CAP, ACTION_LABEL_CAP,
    ACTION_TOKEN_CAP,
};
pub use byte_y_mice::{ByteYMiceGame, CONTRACT as BYTE_Y_MICE_CONTRACT};
pub use checkers::{CheckersGame, CONTRACT as CHECKERS_CONTRACT};
pub use chess::{ChessGame, CONTRACT as CHESS_CONTRACT};
pub use color_cube::{ColorCubeGame, CONTRACT as COLOR_CUBE_CONTRACT};
pub use contract::{Contract, GamePhase, Reject, TurnMode, Visibility, CONTRACT_ABI, SERVER_ABI};
pub use event::{EventBatch, EventSink, MatchLog};
pub use game::Game;
pub use minesweeper::{MinesweeperGame, CONTRACT as MINESWEEPER_CONTRACT};
pub use referee::{Config, Referee, RefereePhase, SeatState};
pub use registry::{GameKind, RefereeKind};
pub use textcore::{TextcoreGame, CONTRACT as LOKARTA_CONTRACT};
pub use theseus::{TheseusGame, CONTRACT as THESEUS_CONTRACT};
pub use umpire::{UmpireGame, CONTRACT as UMPIRE_CONTRACT, ROUNDS as UMPIRE_ROUNDS};
