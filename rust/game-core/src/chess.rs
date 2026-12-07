//! Chess PvP adapter.
//!
//! A thin, transport-neutral GAP/1 adapter over the vendored pure rules engine
//! in [`crate::chess_sm`]. The adapter owns no chess rules: it maps seats to
//! colours, projects the legal move list into a piece-first action set, parses
//! square/coordinate intents, and renders canonical lines.
//!
//! Seats: seat `0` is white, seat `1` is black. White moves first.
//!
//! ## Intents
//!
//! Selection is a two-step, piece-first flow:
//!
//! 1. Submit a legal origin square (`e2`) to select it. The adapter answers
//!    `SELECT e2\n` (not hashed) and then offers one destination per legal
//!    move from that square.
//! 2. Submit a destination square (`e4`) to play the move, or `back`/`b` to
//!    clear the selection. A promotion destination may carry a piece suffix
//!    (`e8q`, `e8r`, `e8b`, `e8n`); without a suffix it defaults to queen.
//!
//! A full UCI move (`e2e4`, `e7e8q`) is accepted as a one-shot debug path, with
//! or without a leading `MOVE`. `help`/`h` and `menu`/`q` are accepted as
//! no-ops so a host can route text controls; the referee owns those screens.
//!
//! Accepted moves render `MOVE <uci>` plus a status suffix when relevant
//! (` CHECK`, ` CHECKMATE`, ` STALEMATE`, ` DRAW`).
//!
//! ## 1P hosts
//!
//! [`ChessGame::ai_step`] applies one move chosen by the vendored Alpha-Beta
//! search and renders `AI <uci>` (plus the same status suffix). The host owns
//! 1P pacing: `submit` never plays the computer's move automatically.
//!
//! ## Hash
//!
//! FNV-1a 64 over `SEED <hex>\n` followed by every accepted `MOVE`/`AI` line
//! (including the newline). Selection lines are deliberately excluded, so two
//! transcripts that reach the same position by different clicking paths hash
//! the same.
//!
//! ## Snapshot
//!
//! Snapshot/restore use the trait defaults (unsupported). Replaying the
//! canonical intent transcript with the same seed is the supported route; the
//! vendored state is plain data but the adapter does not serialise it yet.

use core::fmt::{self, Write as _};

use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::chess_sm::{
    is_piece, is_white, opponent_color, piece_type, select_ai_move, square_file, square_rank,
    ChessMove, ChessState, GameStatus, MoveBuffer, COLOR_BLACK, COLOR_WHITE, PIECE_BISHOP,
    PIECE_KING, PIECE_KNIGHT, PIECE_PAWN, PIECE_QUEEN, PIECE_ROOK,
};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi chess-pvp 1
game chess
variant pvp
seats 2
turn_mode alternating
visibility open
board 8x8
coords a1..h8 rank1_white
seat0 white
seat1 black
opening white
selection piece_first
promotion default_queen
intent play_move(square|uci)
events move select ai
hash fnv1a64(seed+accepted_moves)
replay seed+intents
snapshot none
";

/// Declared action vocabulary for Chess PvP.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "",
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
        key: "n",
        control: ControlKind::Button,
    },
];

/// The Chess 2P contract.
pub const CONTRACT: Contract = Contract {
    game: "chess",
    variant: "pvp",
    version: 1,
    manifest: MANIFEST,
    seats: 2,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// Fixed-state Chess game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChessGame {
    state: ChessState,
    selected: Option<u8>,
    seed: u64,
    hash: u64,
    last: Option<ChessMove>,
    phase: GamePhase,
}

impl ChessGame {
    pub const fn new() -> Self {
        Self {
            state: ChessState::new(),
            selected: None,
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            last: None,
            phase: GamePhase::Waiting,
        }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// The underlying engine state, for diagnostics and tests.
    pub const fn state(&self) -> &ChessState {
        &self.state
    }

    pub const fn selected(&self) -> Option<u8> {
        self.selected
    }

    pub const fn last(&self) -> Option<ChessMove> {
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

    fn update_phase(&mut self) {
        self.phase = if is_terminal(self.state.status) {
            GamePhase::Over
        } else {
            GamePhase::Active
        };
    }

    /// Select a legal origin square, or reject without changing anything.
    fn select_square(&mut self, square: u8, out: &mut EventSink<'_>) -> Result<(), Reject> {
        let mut legal = MoveBuffer::new();
        self.state.legal_moves(&mut legal);
        if !legal.as_slice().iter().any(|m| m.from == square) {
            return Err(Reject::Invalid);
        }

        let name = square_name(square);
        let mut buf = [0u8; 16];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            write!(
                sink,
                "SELECT {}\n",
                core::str::from_utf8(&name).unwrap_or("")
            )
            .map_err(|_| Reject::Overflow)?;
            sink.len()
        };
        let line = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(line).is_err() {
            return Err(Reject::Overflow);
        }
        self.selected = Some(square);
        Ok(())
    }

    /// Apply a legal move (looked up by square/promotion) and render it.
    fn apply_and_emit(
        &mut self,
        from: u8,
        to: u8,
        promo: u8,
        prefix: &str,
        out: &mut EventSink<'_>,
    ) -> Result<(), Reject> {
        let Some(mv) = find_legal(&self.state, from, to, promo) else {
            return Err(Reject::Invalid);
        };

        let before = *self;
        if !self.state.apply_move(mv) {
            *self = before;
            return Err(Reject::Invalid);
        }
        self.selected = None;
        self.last = Some(mv);
        self.update_phase();

        let mut uci = [0u8; 5];
        let uci_len = uci_bytes(&mv, &mut uci);
        let mut buf = [0u8; 64];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            write!(sink, "{} ", prefix).map_err(|_| Reject::Overflow)?;
            sink.write_str(core::str::from_utf8(&uci[..uci_len]).unwrap_or(""))
                .map_err(|_| Reject::Overflow)?;
            sink.write_str(status_suffix(self.state.status))
                .map_err(|_| Reject::Overflow)?;
            sink.write_str("\n").map_err(|_| Reject::Overflow)?;
            sink.len()
        };
        let line = core::str::from_utf8(&buf[..len]).unwrap_or("");

        if out.write_str(line).is_err() {
            *self = before;
            return Err(Reject::Overflow);
        }
        self.hash = Self::fold(self.hash, line.as_bytes());
        Ok(())
    }

    fn submit_unselected(&mut self, token: &str, out: &mut EventSink<'_>) -> Result<(), Reject> {
        let bytes = token.as_bytes();
        if bytes.len() == 2 {
            let square = parse_square(bytes).ok_or(Reject::Invalid)?;
            return self.select_square(square, out);
        }

        let (from, to, promo) = parse_uci(token).ok_or(Reject::Invalid)?;
        self.apply_and_emit(from, to, promo, "MOVE", out)
    }

    fn submit_selected(
        &mut self,
        selected: u8,
        token: &str,
        out: &mut EventSink<'_>,
    ) -> Result<(), Reject> {
        let (from, to, promo) = if let Some((to, promo)) = parse_destination(token) {
            (selected, to, promo)
        } else if let Some((from, to, promo)) = parse_uci(token) {
            if from != selected {
                return Err(Reject::Invalid);
            }
            (from, to, promo)
        } else {
            return Err(Reject::Invalid);
        };
        self.apply_and_emit(from, to, promo, "MOVE", out)
    }

    /// Apply one engine-chosen move for the side to move (1P host pacing).
    ///
    /// Returns `false` (without changing anything) if the match is over or the
    /// search finds no legal move.
    pub fn ai_step(&mut self, depth: usize, out: &mut EventSink<'_>) -> bool {
        if self.phase != GamePhase::Active {
            return false;
        }
        let Some(mv) = select_ai_move(&self.state, depth) else {
            return false;
        };

        let before = *self;
        if !self.state.apply_move(mv) {
            return false;
        }
        self.selected = None;
        self.last = Some(mv);
        self.update_phase();

        let mut uci = [0u8; 5];
        let uci_len = uci_bytes(&mv, &mut uci);
        let mut buf = [0u8; 64];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            if write!(sink, "AI ").is_err() {
                *self = before;
                return false;
            }
            if sink
                .write_str(core::str::from_utf8(&uci[..uci_len]).unwrap_or(""))
                .is_err()
                || sink.write_str(status_suffix(self.state.status)).is_err()
                || sink.write_str("\n").is_err()
            {
                *self = before;
                return false;
            }
            sink.len()
        };
        let line = core::str::from_utf8(&buf[..len]).unwrap_or("");
        if out.write_str(line).is_err() {
            *self = before;
            return false;
        }
        self.hash = Self::fold(self.hash, line.as_bytes());
        true
    }

    fn write_board(&self, out: &mut EventSink<'_>) -> fmt::Result {
        writeln!(out, "BOARD 8x8")?;
        writeln!(out, "    a b c d e f g h")?;
        for rank in (0..8i8).rev() {
            write!(out, " {} ", rank + 1)?;
            for file in 0..8i8 {
                let square = (rank * 8 + file) as u8;
                let piece = self.state.board[usize::from(square)];
                let glyph = piece_char(piece);
                if self.selected == Some(square) {
                    write!(out, "{}*", glyph)?;
                } else {
                    write!(out, " {}", glyph)?;
                }
            }
            writeln!(out)?;
        }
        Ok(())
    }
}

impl Default for ChessGame {
    fn default() -> Self {
        Self::new()
    }
}

/// Is this engine status terminal for the match?
fn is_terminal(status: GameStatus) -> bool {
    matches!(
        status,
        GameStatus::Checkmate | GameStatus::Stalemate | GameStatus::Draw50Move
    )
}

fn status_suffix(status: GameStatus) -> &'static str {
    match status {
        GameStatus::InPlay => "",
        GameStatus::Check => " CHECK",
        GameStatus::Checkmate => " CHECKMATE",
        GameStatus::Stalemate => " STALEMATE",
        GameStatus::Draw50Move => " DRAW",
    }
}

fn status_token(status: GameStatus) -> &'static str {
    match status {
        GameStatus::InPlay => "inplay",
        GameStatus::Check => "check",
        GameStatus::Checkmate => "checkmate",
        GameStatus::Stalemate => "stalemate",
        GameStatus::Draw50Move => "draw50",
    }
}

fn seat_color(seat: u8) -> Option<u8> {
    match seat {
        0 => Some(COLOR_WHITE),
        1 => Some(COLOR_BLACK),
        _ => None,
    }
}

fn color_seat(color: u8) -> u8 {
    if color == COLOR_WHITE {
        0
    } else {
        1
    }
}

/// `PNBRQK` white, lowercase black, `.` empty.
fn piece_char(piece: u8) -> char {
    let base = match piece_type(piece) {
        PIECE_PAWN => 'P',
        PIECE_KNIGHT => 'N',
        PIECE_BISHOP => 'B',
        PIECE_ROOK => 'R',
        PIECE_QUEEN => 'Q',
        PIECE_KING => 'K',
        _ => '.',
    };
    if is_piece(piece) && !is_white(piece) {
        base.to_ascii_lowercase()
    } else {
        base
    }
}

/// Two-byte square name (`a1`..`h8`) for a `0..63` index.
fn square_name(square: u8) -> [u8; 2] {
    [
        b'a' + square_file(square) as u8,
        b'1' + square_rank(square) as u8,
    ]
}

fn parse_square(bytes: &[u8]) -> Option<u8> {
    if bytes.len() != 2 {
        return None;
    }
    let file = bytes[0];
    let rank = bytes[1];
    if !(b'a'..=b'h').contains(&file) || !(b'1'..=b'8').contains(&rank) {
        return None;
    }
    Some((rank - b'1') * 8 + (file - b'a'))
}

fn promo_piece(byte: u8) -> Option<u8> {
    match byte.to_ascii_lowercase() {
        b'q' => Some(PIECE_QUEEN),
        b'r' => Some(PIECE_ROOK),
        b'b' => Some(PIECE_BISHOP),
        b'n' => Some(PIECE_KNIGHT),
        _ => None,
    }
}

/// Parse a full UCI move (`e2e4` or `e7e8q`).
fn parse_uci(token: &str) -> Option<(u8, u8, u8)> {
    let bytes = token.as_bytes();
    if bytes.len() != 4 && bytes.len() != 5 {
        return None;
    }
    let from = parse_square(&bytes[0..2])?;
    let to = parse_square(&bytes[2..4])?;
    let promo = if bytes.len() == 5 {
        promo_piece(bytes[4])?
    } else {
        0
    };
    Some((from, to, promo))
}

/// Parse a destination token: `e4` or `e8q` → `(square, promo)`.
fn parse_destination(token: &str) -> Option<(u8, u8)> {
    let bytes = token.as_bytes();
    match bytes.len() {
        2 => Some((parse_square(bytes)?, 0)),
        3 => Some((parse_square(&bytes[0..2])?, promo_piece(bytes[2])?)),
        _ => None,
    }
}

/// Find the legal move matching `from`/`to` and the requested promotion.
///
/// `promo == 0` means "no explicit promotion": a plain move matches, and a
/// promotion defaults to queen.
fn find_legal(state: &ChessState, from: u8, to: u8, promo: u8) -> Option<ChessMove> {
    let mut legal = MoveBuffer::new();
    state.legal_moves(&mut legal);

    let mut queen_fallback = None;
    for mv in legal.as_slice() {
        if mv.from != from || mv.to != to {
            continue;
        }
        if promo != 0 {
            if mv.promo == promo {
                return Some(*mv);
            }
        } else if mv.promo == 0 {
            return Some(*mv);
        } else if mv.promo == PIECE_QUEEN {
            queen_fallback = Some(*mv);
        }
    }
    queen_fallback
}

/// Render a move as UCI bytes (`e2e4`, `e7e8q`) into `buf`; returns the length.
fn uci_bytes(mv: &ChessMove, buf: &mut [u8; 5]) -> usize {
    let from = square_name(mv.from);
    let to = square_name(mv.to);
    buf[0] = from[0];
    buf[1] = from[1];
    buf[2] = to[0];
    buf[3] = to[1];
    if mv.promo == 0 {
        return 4;
    }
    buf[4] = match mv.promo {
        PIECE_QUEEN => b'q',
        PIECE_ROOK => b'r',
        PIECE_BISHOP => b'b',
        PIECE_KNIGHT => b'n',
        _ => b'q',
    };
    5
}

impl Game for ChessGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.state = ChessState::new();
        self.selected = None;
        self.last = None;
        self.seed = seed;
        self.phase = GamePhase::Active;

        let mut buf = [0u8; 64];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            let _ = write!(sink, "SEED {:016x}\n", seed);
            sink.len()
        };
        self.hash = Self::fold(Fnv1a64::OFFSET_BASIS, &buf[..len]);
    }

    fn can_submit(&self, seat: u8) -> bool {
        if self.phase != GamePhase::Active || is_terminal(self.state.status) {
            return false;
        }
        match seat_color(seat) {
            Some(color) => self.state.turn == color,
            None => false,
        }
    }

    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        let color = seat_color(seat).ok_or(Reject::WrongSeat)?;
        match self.phase {
            GamePhase::Waiting => return Err(Reject::NotReady),
            GamePhase::Over => return Err(Reject::Over),
            GamePhase::Active => {}
        }
        if is_terminal(self.state.status) {
            return Err(Reject::Over);
        }
        if self.state.turn != color {
            return Err(Reject::NotYourTurn);
        }

        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut parts = text.split_ascii_whitespace();
        let first = match parts.next() {
            Some(first) => first,
            None => return Err(Reject::BadLine),
        };
        let token = if first.eq_ignore_ascii_case("move") {
            match parts.next() {
                Some(token) => token,
                None => return Err(Reject::BadLine),
            }
        } else {
            first
        };
        if parts.next().is_some() {
            return Err(Reject::Invalid);
        }

        if token.eq_ignore_ascii_case("back") || token.eq_ignore_ascii_case("b") {
            self.selected = None;
            let _ = out.write_str("SELECT none\n");
            return Ok(());
        }
        if token.eq_ignore_ascii_case("help")
            || token.eq_ignore_ascii_case("h")
            || token.eq_ignore_ascii_case("menu")
            || token.eq_ignore_ascii_case("q")
        {
            return Ok(());
        }

        match self.selected {
            None => self.submit_unselected(token, out),
            Some(selected) => self.submit_selected(selected, token, out),
        }
    }

    fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        let _ = writeln!(out, "CHESS PVP");
        let _ = self.write_board(out);
        let _ = writeln!(out, "YOU {}", seat);
        let _ = writeln!(out, "TURN {}", color_seat(self.state.turn));
        let _ = writeln!(out, "STATUS {}", status_token(self.state.status));
        match self.selected {
            Some(square) => {
                let name = square_name(square);
                let _ = writeln!(
                    out,
                    "SELECTED {}",
                    core::str::from_utf8(&name).unwrap_or("")
                );
            }
            None => {
                let _ = writeln!(out, "SELECTED -");
            }
        }
        match self.last {
            Some(mv) => {
                let mut uci = [0u8; 5];
                let len = uci_bytes(&mv, &mut uci);
                let _ = writeln!(
                    out,
                    "LAST {}",
                    core::str::from_utf8(&uci[..len]).unwrap_or("")
                );
            }
            None => {
                let _ = writeln!(out, "LAST -");
            }
        }
        if let Some(winner) = self.winner_seat() {
            let _ = writeln!(out, "WINNER {}", winner);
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
            GamePhase::Waiting => {
                out.push(ActionId::ShowHelp, "h", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Active => {
                if !self.can_submit(seat) {
                    out.push(ActionId::ShowHelp, "h", "Help");
                    out.push(ActionId::Menu, "q", "Menu");
                    return;
                }

                let mut legal = MoveBuffer::new();
                self.state.legal_moves(&mut legal);

                match self.selected {
                    None => {
                        // One action per unique legal origin square, piece-first.
                        let mut seen = [false; 64];
                        for mv in legal.as_slice() {
                            let from = usize::from(mv.from);
                            if seen[from] {
                                continue;
                            }
                            seen[from] = true;
                            if out.len() + 2 >= crate::action::ACTION_CAP {
                                break;
                            }
                            let name = square_name(mv.from);
                            let token = core::str::from_utf8(&name).unwrap_or("");
                            out.push(ActionId::PlayMove, token, token);
                        }
                    }
                    Some(selected) => {
                        // One action per unique destination (promotion suffixes
                        // are distinct destinations).
                        let mut seen = [0u8; 64];
                        for mv in legal.as_slice() {
                            if mv.from != selected {
                                continue;
                            }
                            let bit = match mv.promo {
                                0 => 0x01,
                                PIECE_QUEEN => 0x02,
                                PIECE_ROOK => 0x04,
                                PIECE_BISHOP => 0x08,
                                PIECE_KNIGHT => 0x10,
                                _ => 0x20,
                            };
                            let slot = usize::from(mv.to);
                            if seen[slot] & bit != 0 {
                                continue;
                            }
                            seen[slot] |= bit;
                            if out.len() + 3 >= crate::action::ACTION_CAP {
                                break;
                            }
                            let mut token_buf = [0u8; 4];
                            let name = square_name(mv.to);
                            token_buf[0] = name[0];
                            token_buf[1] = name[1];
                            let len = if mv.promo == 0 {
                                2
                            } else {
                                token_buf[2] = match mv.promo {
                                    PIECE_QUEEN => b'q',
                                    PIECE_ROOK => b'r',
                                    PIECE_BISHOP => b'b',
                                    PIECE_KNIGHT => b'n',
                                    _ => b'q',
                                };
                                3
                            };
                            let token = core::str::from_utf8(&token_buf[..len]).unwrap_or("");
                            out.push(ActionId::PlayMove, token, token);
                        }
                        // `back` reuses the Reset vocabulary id: it only clears
                        // the local selection and never mutates the match.
                        out.push(ActionId::Reset, "back", "Back");
                    }
                }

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
            self.winner_seat()
        } else {
            None
        }
    }
}

impl ChessGame {
    /// Winner derived from the engine status: checkmate hands the match to the
    /// side that did **not** just move (`state.turn` is the mated colour).
    fn winner_seat(&self) -> Option<u8> {
        match self.state.status {
            GameStatus::Checkmate => Some(color_seat(opponent_color(self.state.turn))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::ACTION_CAP;
    use crate::chess_sm::{EMPTY, PIECE_PAWN};
    use crate::contract::Reject;

    fn active(seed: u64) -> ChessGame {
        let mut game = ChessGame::new();
        game.reset(seed);
        game
    }

    fn submit(game: &mut ChessGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 1024];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &ChessGame, seat: u8) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(seat, &mut sink);
        sink.as_str().to_string()
    }

    fn actions(game: &ChessGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    fn move_tokens(list: &[(ActionId, String, String)]) -> Vec<String> {
        list.iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .map(|(_, token, _)| token.clone())
            .collect()
    }

    fn play(game: &mut ChessGame, seat: u8, from: &str, to: &str) {
        assert_eq!(submit(game, seat, from).0, Ok(()), "select {from}");
        assert_eq!(submit(game, seat, to).0, Ok(()), "move {from}{to}");
    }

    /// A one-pawn promotion position: white Ka1/e7 pawn vs black Ka6.
    fn promotion_game() -> ChessGame {
        let mut game = active(1);
        game.state.board = [EMPTY; 64];
        game.state.board[0] = COLOR_WHITE | PIECE_KING;
        game.state.board[40] = COLOR_BLACK | PIECE_KING;
        game.state.board[52] = COLOR_WHITE | PIECE_PAWN;
        game.state.turn = COLOR_WHITE;
        game.state.castling = 0;
        game.state.status = GameStatus::InPlay;
        game.phase = GamePhase::Active;
        game
    }

    #[test]
    fn opening_actions_are_piece_first_from_squares() {
        let game = active(42);
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));

        let list = actions(&game, 0);
        let tokens = move_tokens(&list);
        assert_eq!(tokens.len(), 10);
        for square in ["b1", "g1", "a2", "b2", "c2", "d2", "e2", "f2", "g2", "h2"] {
            assert!(tokens.iter().any(|t| t == square), "missing {square}");
        }
        assert!(tokens.contains(&"e2".to_string()));
        assert!(tokens.contains(&"d2".to_string()));
        assert!(!tokens.contains(&"e7".to_string()));

        // Labels are the square itself for the selection pass.
        for (id, token, label) in &list {
            if *id == ActionId::PlayMove {
                assert_eq!(token, label);
            }
        }

        let tail: Vec<_> = list.iter().skip(tokens.len()).collect();
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[0].0, ActionId::ShowHelp);
        assert_eq!(tail[0].1, "h");
        assert_eq!(tail[1].0, ActionId::Menu);
        assert_eq!(tail[1].1, "q");

        // The idle seat gets only Help/Menu while it is not its turn.
        let idle = actions(&game, 1);
        assert!(move_tokens(&idle).is_empty());
        assert_eq!(
            idle.iter().map(|(id, _, _)| *id).collect::<Vec<_>>(),
            vec![ActionId::ShowHelp, ActionId::Menu]
        );
    }

    #[test]
    fn select_then_move_promotes_selection_to_destinations() {
        let mut game = active(42);
        let before = game.hash();

        let (result, text) = submit(&mut game, 0, "e2");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "SELECT e2\n");
        assert_eq!(game.selected(), Some(12));
        // Selection is not hashed.
        assert_eq!(game.hash(), before);

        let list = actions(&game, 0);
        let tokens = move_tokens(&list);
        assert_eq!(tokens, vec!["e3".to_string(), "e4".to_string()]);
        assert_eq!(list.last().map(|(id, _, _)| *id), Some(ActionId::Menu));
        assert!(list.iter().any(|(id, token, label)| *id == ActionId::Reset
            && token == "back"
            && label == "Back"));

        let (result, text) = submit(&mut game, 0, "e4");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE e2e4\n");
        assert_eq!(game.selected(), None);
        assert_eq!(game.state().turn, COLOR_BLACK);
        assert_eq!(game.last().map(|m| (m.from, m.to)), Some((12, 28)));
        assert!(game.can_submit(1));
        assert!(!game.can_submit(0));
        assert_ne!(game.hash(), before);

        let tokens = move_tokens(&actions(&game, 1));
        assert!(tokens.contains(&"e7".to_string()));
    }

    #[test]
    fn back_clears_selection_without_touching_the_hash() {
        let mut game = active(42);
        assert_eq!(submit(&mut game, 0, "e2").0, Ok(()));
        let hash = game.hash();
        let (result, text) = submit(&mut game, 0, "back");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "SELECT none\n");
        assert_eq!(game.selected(), None);
        assert_eq!(game.hash(), hash);

        // `b` is the same intent.
        assert_eq!(submit(&mut game, 0, "e2").0, Ok(()));
        let (result, text) = submit(&mut game, 0, "b");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "SELECT none\n");
        assert_eq!(game.selected(), None);
    }

    #[test]
    fn promotion_defaults_to_queen_and_accepts_an_explicit_piece() {
        let game = promotion_game();
        assert_eq!(
            find_legal(game.state(), 52, 60, 0).map(|m| m.promo),
            Some(PIECE_QUEEN)
        );
        assert_eq!(
            find_legal(game.state(), 52, 60, PIECE_ROOK).map(|m| m.promo),
            Some(PIECE_ROOK)
        );
        assert_eq!(
            find_legal(game.state(), 52, 60, PIECE_KNIGHT).map(|m| m.promo),
            Some(PIECE_KNIGHT)
        );

        let mut default_queen = promotion_game();
        default_queen.selected = Some(52);
        let (result, text) = submit(&mut default_queen, 0, "e8");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE e7e8q\n");
        assert_eq!(default_queen.state().board[60], COLOR_WHITE | PIECE_QUEEN);

        let mut explicit = promotion_game();
        explicit.selected = Some(52);
        let (result, text) = submit(&mut explicit, 0, "e8r");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE e7e8r\n");
        assert_eq!(explicit.state().board[60], COLOR_WHITE | PIECE_ROOK);

        // One-shot UCI also works without a prior selection.
        let mut uci = promotion_game();
        let (result, text) = submit(&mut uci, 0, "e7e8n");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE e7e8n\n");
        assert_eq!(uci.state().board[60], COLOR_WHITE | PIECE_KNIGHT);
    }

    #[test]
    fn illegal_intents_are_rejected_without_mutation() {
        let mut game = active(42);
        let before = game;

        let (result, text) = submit(&mut game, 0, "e5");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(text, "");
        assert_eq!(game, before);

        assert_eq!(submit(&mut game, 0, "e2").0, Ok(()));
        let selected = game;

        // A destination with no legal move from the selected pawn.
        let (result, text) = submit(&mut game, 0, "e5");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(text, "");
        assert_eq!(game, selected);
        assert_eq!(game.selected(), Some(12));

        // A UCI move whose origin disagrees with the selection.
        let (result, _) = submit(&mut game, 0, "d2d4");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(game, selected);

        // Out-of-turn and bad-seat intents never mutate either.
        assert_eq!(submit(&mut game, 1, "e7").0, Err(Reject::NotYourTurn));
        assert_eq!(submit(&mut game, 2, "e4").0, Err(Reject::WrongSeat));
        assert_eq!(game, selected);
    }

    #[test]
    fn ai_step_makes_a_legal_move_and_flips_the_turn() {
        let mut game = active(7);
        let before = game.hash();

        let mut buf = [0u8; 128];
        let moved = {
            let mut sink = EventSink::new(&mut buf);
            assert!(game.ai_step(1, &mut sink));
            sink.as_str().to_string()
        };
        assert!(moved.starts_with("AI "), "{moved}");
        assert!(moved.ends_with('\n'));
        assert_eq!(game.state().turn, COLOR_BLACK);
        assert!(game.can_submit(1));
        assert!(!game.can_submit(0));
        assert_ne!(game.hash(), before);
        assert!(game.selected().is_none());

        let last = game.last().expect("AI recorded a move");
        let mut legal = MoveBuffer::new();
        ChessState::new().legal_moves(&mut legal);
        assert!(legal
            .as_slice()
            .iter()
            .any(|m| m.from == last.from && m.to == last.to && m.promo == last.promo));
    }

    #[test]
    fn fools_mate_maps_to_over_and_the_winner_seat() {
        let mut game = active(42);
        play(&mut game, 0, "f2", "f3");
        play(&mut game, 1, "e7", "e5");
        play(&mut game, 0, "g2", "g4");

        assert_eq!(submit(&mut game, 1, "d8").0, Ok(()));
        let (result, text) = submit(&mut game, 1, "h4");
        assert_eq!(result, Ok(()));
        assert_eq!(game.state().status, GameStatus::Checkmate);
        assert!(text.contains("CHECKMATE"), "{text}");
        assert_eq!(game.phase(), GamePhase::Over);
        // White (seat 0) is mated, so black (seat 1) wins.
        assert_eq!(game.winner(), Some(1));
        assert!(!game.can_submit(0));
        assert!(!game.can_submit(1));

        assert_eq!(
            actions(&game, 0),
            vec![
                (ActionId::NewMatch, "n".to_string(), "New match".to_string()),
                (ActionId::Menu, "q".to_string(), "Menu".to_string()),
            ]
        );
        assert_eq!(submit(&mut game, 0, "e2").0, Err(Reject::Over));

        let text = view(&game, 0);
        assert!(text.contains("STATUS checkmate"));
        assert!(text.contains("WINNER 1"));
    }

    #[test]
    fn hash_is_deterministic_and_independent_of_selection_path() {
        fn run(seed: u64) -> ChessGame {
            let mut game = active(seed);
            play(&mut game, 0, "e2", "e4");
            play(&mut game, 1, "e7", "e5");
            game
        }

        let a = run(42);
        let b = run(42);
        assert_eq!(a, b);
        assert_eq!(a.hash(), b.hash());
        assert_ne!(a.hash(), run(43).hash());

        let mut clicked = active(42);
        assert_eq!(submit(&mut clicked, 0, "e2").0, Ok(()));
        assert_eq!(submit(&mut clicked, 0, "back").0, Ok(()));
        assert_eq!(submit(&mut clicked, 0, "e2").0, Ok(()));
        assert_eq!(submit(&mut clicked, 0, "e4").0, Ok(()));
        let mut one_shot = active(42);
        assert_eq!(submit(&mut one_shot, 0, "e2e4").0, Ok(()));
        assert_eq!(clicked.hash(), one_shot.hash());
    }

    #[test]
    fn a_queen_destination_list_fits_the_action_cap() {
        let mut game = active(1);
        game.state.board = [EMPTY; 64];
        game.state.board[0] = COLOR_WHITE | PIECE_KING;
        game.state.board[63] = COLOR_BLACK | PIECE_KING;
        game.state.board[28] = COLOR_WHITE | PIECE_QUEEN; // e4
        game.state.turn = COLOR_WHITE;
        game.state.castling = 0;
        game.state.status = GameStatus::InPlay;
        game.selected = Some(28);

        let list = actions(&game, 0);
        let tokens = move_tokens(&list);
        assert_eq!(tokens.len(), 27);
        assert_eq!(list.len(), 30); // 27 moves + Back + Help + Menu
        assert!(list.len() <= ACTION_CAP);
        for square in ["e8", "a4", "h4", "h1", "a8", "b1"] {
            assert!(tokens.iter().any(|t| t == square), "missing {square}");
        }
    }

    #[test]
    fn view_renders_board_turn_selection_and_hash() {
        let mut game = active(42);
        assert_eq!(submit(&mut game, 0, "e2").0, Ok(()));
        let text = view(&game, 0);
        assert!(text.contains("CHESS PVP"));
        assert!(text.contains("BOARD 8x8"));
        // Rank 8 is at the top; rank 1 at the bottom.
        assert!(text.lines().any(|line| line.contains("r n b q k b n r")));
        assert!(text.lines().any(|line| line.contains("R N B Q K B N R")));
        assert!(text.contains("TURN 0"));
        assert!(text.contains("STATUS inplay"));
        assert!(text.contains("SELECTED e2"));
        assert!(text.contains("LAST -"));
        assert!(text.contains("HASH "));
    }

    #[test]
    fn contract_shape_and_actions_are_declared() {
        let contract = ChessGame::new().contract();
        assert_eq!(contract.game, "chess");
        assert_eq!(contract.variant, "pvp");
        assert_eq!(contract.version, 1);
        assert_eq!(contract.seats, 2);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
        assert_ne!(contract.fingerprint(), 0);
        assert_eq!(contract.fingerprint(), 0xcd01_78b3_de26_453e);

        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
            assert!(CONTRACT.actions.contains(action));
        }
        assert_eq!(CONTRACT.actions.len(), ACTIONS.len());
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
        assert!(manifest.contains("game|chess\n"));
        assert!(manifest.contains("action|1|play_move|Move||button\n"));
        assert!(manifest.contains("fingerprint|0x"));
    }

    #[test]
    fn snapshot_is_unsupported_and_restore_refuses() {
        let game = active(42);
        let mut buf = [0u8; 64];
        assert_eq!(game.snapshot(&mut buf), None);
        let mut game = game;
        assert!(!game.restore(b"CHESS 1\n"));
        assert_eq!(game.phase(), GamePhase::Active);
    }

    #[test]
    fn help_and_menu_tokens_are_noops() {
        let mut game = active(42);
        let before = game;
        assert_eq!(submit(&mut game, 0, "help").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "h").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "menu").0, Ok(()));
        assert_eq!(submit(&mut game, 0, "q").0, Ok(()));
        assert_eq!(game, before);
    }
}
