//! Checkers (English Draughts) PvP adapter.
//!
//! This is a thin, transport-neutral adapter over the vendored pure rules
//! engine in [`crate::checkers_sm`]. It owns no rules of its own beyond the
//! wire format, seat mapping, hashing, and text rendering.
//!
//! Seats: seat `0` is RED (`PLAYER_RED`, `1`), seat `1` is BLACK
//! (`PLAYER_BLACK`, `-1`). Red moves first.
//!
//! Intents are `MOVE <from> <to>` with decimal square indices in `0..31`
//! (English Draughts PDN `1..32` minus one). The rules engine enforces
//! mandatory captures, multi-jump continuation, crowning, and the draw rule;
//! this adapter never re-implements them.
//!
//! Hash: FNV-1a 64 over `SEED <hex>\n`, then one canonical
//! `MOVE <seat> <from> <to> <J|S> <CROWN|-> <CONT|->\n` line per accepted hop,
//! then (if the match ended) one
//! `CHECKERS_OVER <winner-seat|DRAW> <state-hash>\n` terminal line. The
//! terminal line reports the board's own state hash before the terminal line
//! itself is folded, so replaying the transcript with the same seed reproduces
//! the match hash.
//!
//! Winner mapping: the rules engine's `winner` is `0` ongoing, `1` red, `2`
//! black, `3` draw. [`Game::winner`] returns `Some(0)` for red, `Some(1)` for
//! black, and `None` for a draw (the view then says `TURN DRAW`).

use core::fmt::{self, Write as _};

use umpire_core::Fnv1a64;

use crate::action::{ActionId, ActionSet, ActionSpec, ControlKind};
use crate::checkers_sm::{
    index_to_coord, ApplyResult, CheckersState, BLACK_KING, BLACK_MAN, EMPTY, PLAYER_BLACK,
    PLAYER_RED, RED_KING, RED_MAN,
};
use crate::contract::{Contract, GamePhase, Reject, TurnMode, Visibility};
use crate::event::EventSink;
use crate::game::Game;
use crate::text::{parse_u64_hex, parse_u8_dec};

/// Canonical declared shape. Append-only within version 1.
const MANIFEST: &str = "\
abi checkers-pvp 1
game checkers
variant pvp
seats 2
turn_mode alternating
visibility open
board 8x8
squares 32
notation index0_31
seat0 red player1
seat1 black player-1
opening red
mandatory_jumps yes
multi_jump yes
crowning ends_turn yes
draw half_moves_no_progress 80
intent move(from:u8,to:u8)
events move checkers_over
hash fnv1a64(seed+accepted_moves+terminal)
snapshot v1 text
";

/// Declared action vocabulary for Checkers PvP.
pub const ACTIONS: &[ActionSpec] = &[
    ActionSpec {
        id: ActionId::PlayMove,
        name: "play_move",
        label: "Move",
        key: "",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::ShowMoves,
        name: "show_moves",
        label: "Moves",
        key: "moves",
        control: ControlKind::Button,
    },
    ActionSpec {
        id: ActionId::ShowHelp,
        name: "show_help",
        label: "Help",
        key: "help",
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

/// The Checkers 2P contract.
pub const CONTRACT: Contract = Contract {
    game: "checkers",
    variant: "pvp",
    version: 1,
    manifest: MANIFEST,
    seats: 2,
    turn_mode: TurnMode::Alternating,
    visibility: Visibility::Open,
    actions: ACTIONS,
};

/// One accepted hop, retained for views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastMove {
    pub seat: u8,
    pub from: u8,
    pub to: u8,
    pub is_jump: bool,
    pub crowned: bool,
    /// The same seat must hop again (multi-jump continuation).
    pub continuation: bool,
}

/// Fixed-state Checkers game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckersGame {
    state: CheckersState,
    seed: u64,
    hash: u64,
    last: Option<LastMove>,
    phase: GamePhase,
    winner: Option<u8>,
}

impl CheckersGame {
    pub const fn new() -> Self {
        Self {
            state: CheckersState::new_const(),
            seed: 0,
            hash: Fnv1a64::OFFSET_BASIS,
            last: None,
            phase: GamePhase::Waiting,
            winner: None,
        }
    }

    pub const fn seed(&self) -> u64 {
        self.seed
    }

    pub fn state(&self) -> &CheckersState {
        &self.state
    }

    pub const fn last(&self) -> Option<LastMove> {
        self.last
    }

    /// The board's own hash (excludes the match transcript). Used as the
    /// terminal payload and available for diagnostics.
    pub fn state_hash(&self) -> u64 {
        let mut hash = Fnv1a64::new();
        for &piece in self.state.board.iter() {
            hash.write(&[piece as u8]);
        }
        hash.write(&[self.state.turn as u8]);
        let cont = match self.state.must_continue_from {
            Some(square) => square,
            None => 0xFF,
        };
        hash.write(&[cont]);
        hash.write(&self.state.half_moves_no_progress.to_le_bytes());
        hash.write(&self.state.move_count.to_le_bytes());
        hash.write(&[self.state.winner as u8]);
        hash.finish()
    }

    fn fold(state: u64, bytes: &[u8]) -> u64 {
        let mut hash = state;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(Fnv1a64::PRIME);
        }
        hash
    }

    fn winner_token(&self) -> &'static str {
        match self.state.winner {
            1 => "0",
            2 => "1",
            _ => "DRAW",
        }
    }

    /// Parse `MOVE <from> <to>` with decimal indices in `0..31`.
    fn parse_move(line: &[u8]) -> Result<(u8, u8), Reject> {
        let text = core::str::from_utf8(line).map_err(|_| Reject::BadLine)?;
        let mut tokens = text.split_ascii_whitespace();
        let command = match tokens.next() {
            Some(command) => command,
            None => return Err(Reject::BadLine),
        };
        if !command.eq_ignore_ascii_case("MOVE") {
            return Err(Reject::Invalid);
        }
        let from = tokens
            .next()
            .and_then(parse_u8_dec)
            .ok_or(Reject::Invalid)?;
        let to = tokens
            .next()
            .and_then(parse_u8_dec)
            .ok_or(Reject::Invalid)?;
        if tokens.next().is_some() {
            return Err(Reject::Invalid);
        }
        if from >= 32 || to >= 32 {
            return Err(Reject::Invalid);
        }
        Ok((from, to))
    }

    /// Apply one hop and render the canonical move line (plus terminal line).
    fn apply(&mut self, seat: u8, from: u8, to: u8, out: &mut EventSink<'_>) -> Result<(), Reject> {
        let before = *self;
        let result: ApplyResult = self.state.apply_hop(from, to);
        if !result.valid {
            // `apply_hop` does not mutate on an invalid hop; be explicit.
            *self = before;
            return Err(Reject::Invalid);
        }

        let last = LastMove {
            seat,
            from,
            to,
            is_jump: result.is_jump,
            crowned: result.crowned,
            continuation: result.can_continue_jump,
        };

        let mut move_buf = [0u8; 96];
        let move_len = {
            let mut sink = EventSink::new(&mut move_buf);
            write!(
                sink,
                "MOVE {} {} {} {} {} {}\n",
                seat,
                from,
                to,
                if result.is_jump { "J" } else { "S" },
                if result.crowned { "CROWN" } else { "-" },
                if result.can_continue_jump {
                    "CONT"
                } else {
                    "-"
                }
            )
            .map_err(|_| {
                *self = before;
                Reject::Overflow
            })?;
            sink.len()
        };
        let move_line = core::str::from_utf8(&move_buf[..move_len]).unwrap_or("");
        self.hash = Self::fold(self.hash, move_line.as_bytes());
        self.last = Some(last);

        if self.state.winner != 0 {
            self.phase = GamePhase::Over;
            self.winner = match self.state.winner {
                1 => Some(0),
                2 => Some(1),
                _ => None,
            };
        }

        // Publish the move line. The write is atomic; restore on failure.
        if out.write_str(move_line).is_err() {
            *self = before;
            return Err(Reject::Overflow);
        }

        if self.phase == GamePhase::Over {
            let mut over_buf = [0u8; 96];
            let over_len = {
                let mut sink = EventSink::new(&mut over_buf);
                write!(
                    sink,
                    "CHECKERS_OVER {} {:016x}\n",
                    self.winner_token(),
                    self.state_hash()
                )
                .map_err(|_| {
                    *self = before;
                    Reject::Overflow
                })?;
                sink.len()
            };
            let over_line = core::str::from_utf8(&over_buf[..over_len]).unwrap_or("");
            self.hash = Self::fold(self.hash, over_line.as_bytes());
            if out.write_str(over_line).is_err() {
                *self = before;
                return Err(Reject::Overflow);
            }
        }
        Ok(())
    }

    fn write_board<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        writeln!(out, "BOARD 8x8 dark_squares index0_31")?;
        writeln!(out, "    a b c d e f g h")?;
        for row in 0..8i32 {
            let rank = 8 - row;
            write!(out, " {} ", rank)?;
            for col in 0..8i32 {
                let piece = match crate::checkers_sm::coord_to_index(row, col) {
                    Some(index) => self.state.board[usize::from(index)],
                    None => {
                        // Light square: not playable.
                        write!(out, " -")?;
                        continue;
                    }
                };
                write!(out, " {}", piece_char(piece))?;
            }
            writeln!(out)?;
        }
        Ok(())
    }
}

impl Default for CheckersGame {
    fn default() -> Self {
        Self::new()
    }
}

fn piece_char(piece: i8) -> char {
    if piece == RED_MAN {
        'r'
    } else if piece == RED_KING {
        'R'
    } else if piece == BLACK_MAN {
        'b'
    } else if piece == BLACK_KING {
        'B'
    } else {
        '.'
    }
}

/// Two-byte square name (`a1`..`h8`) for a `0..31` index.
fn square_bytes(index: u8) -> [u8; 2] {
    let (row, col) = index_to_coord(index);
    [b'a' + col as u8, b'1' + (7 - row) as u8]
}

/// Render a small decimal into `buf` without allocating.
fn dec_str(buf: &mut [u8; 4], mut value: usize) -> &str {
    let mut index = buf.len();
    loop {
        index -= 1;
        buf[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    core::str::from_utf8(&buf[index..]).unwrap_or("")
}

fn player_for_seat(seat: u8) -> Option<i8> {
    match seat {
        0 => Some(PLAYER_RED),
        1 => Some(PLAYER_BLACK),
        _ => None,
    }
}

fn seat_for_player(player: i8) -> Option<u8> {
    if player == PLAYER_RED {
        Some(0)
    } else if player == PLAYER_BLACK {
        Some(1)
    } else {
        None
    }
}

impl Game for CheckersGame {
    fn contract(&self) -> &'static Contract {
        &CONTRACT
    }

    fn reset(&mut self, seed: u64) {
        self.state = CheckersState::new_const();
        self.seed = seed;
        self.last = None;
        self.phase = GamePhase::Active;
        self.winner = None;

        let mut buf = [0u8; 64];
        let len = {
            let mut sink = EventSink::new(&mut buf);
            let _ = write!(sink, "SEED {:016x}\n", seed);
            sink.len()
        };
        self.hash = Self::fold(Fnv1a64::OFFSET_BASIS, &buf[..len]);
    }

    fn can_submit(&self, seat: u8) -> bool {
        if self.phase != GamePhase::Active || self.state.winner != 0 {
            return false;
        }
        match player_for_seat(seat) {
            Some(player) => self.state.turn == player,
            None => false,
        }
    }

    fn submit(&mut self, seat: u8, line: &[u8], out: &mut EventSink<'_>) -> Result<(), Reject> {
        match player_for_seat(seat) {
            Some(player) => {
                match self.phase {
                    GamePhase::Waiting => return Err(Reject::NotReady),
                    GamePhase::Over => return Err(Reject::Over),
                    GamePhase::Active => {}
                }
                if self.state.winner != 0 {
                    return Err(Reject::Over);
                }
                if self.state.turn != player {
                    return Err(Reject::NotYourTurn);
                }
            }
            None => return Err(Reject::WrongSeat),
        }

        let (from, to) = Self::parse_move(line)?;
        self.apply(seat, from, to, out)
    }

    fn view(&self, seat: u8, out: &mut EventSink<'_>) {
        let _ = writeln!(out, "CHECKERS PVP");
        let _ = self.write_board(out);
        let (red, black) = self.state.piece_counts();
        let (red_kings, black_kings) = self.state.king_counts();
        let _ = writeln!(
            out,
            "PIECES RED {} BLACK {} KINGS {}/{}",
            red, black, red_kings, black_kings
        );
        let _ = writeln!(out, "YOU {}", seat);

        if self.phase == GamePhase::Over {
            if self.winner.is_some() {
                let _ = writeln!(out, "TURN OVER");
                let _ = writeln!(out, "WINNER {}", seat_token(self.winner));
            } else {
                let _ = writeln!(out, "TURN DRAW");
                let _ = writeln!(out, "WINNER DRAW");
            }
        } else {
            let turn = seat_for_player(self.state.turn).unwrap_or(0);
            let _ = writeln!(out, "TURN {}", turn);
            if self.state.must_continue_from.is_some() {
                let _ = writeln!(
                    out,
                    "CONTINUE {}",
                    seat_for_player(self.state.turn).unwrap_or(0)
                );
            }
        }

        match self.last {
            Some(last) => {
                let _ = writeln!(
                    out,
                    "LAST {} {} {} {} {} {}",
                    last.seat,
                    last.from,
                    last.to,
                    if last.is_jump { "J" } else { "S" },
                    if last.crowned { "CROWN" } else { "-" },
                    if last.continuation { "CONT" } else { "-" }
                );
            }
            None => {
                let _ = writeln!(out, "LAST -");
            }
        }

        let _ = writeln!(out, "MOVE <from> <to> index0_31");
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
                    let legal = self.state.legal_moves();
                    // Keep room for the three fixed controls.
                    for (index, mv) in legal.as_slice().iter().enumerate() {
                        if out.len() + 3 >= crate::action::ACTION_CAP {
                            break;
                        }
                        let mut token_buf = [0u8; 4];
                        let token = dec_str(&mut token_buf, index + 1);
                        let from = square_bytes(mv.from);
                        let to = square_bytes(mv.to);
                        let mut label_buf = [0u8; 7];
                        label_buf[0] = from[0];
                        label_buf[1] = from[1];
                        // EN DASH, matching the declared `a3–b4` label shape.
                        label_buf[2] = 0xE2;
                        label_buf[3] = 0x80;
                        label_buf[4] = 0x93;
                        label_buf[5] = to[0];
                        label_buf[6] = to[1];
                        let label = core::str::from_utf8(&label_buf).unwrap_or("");
                        out.push(ActionId::PlayMove, token, label);
                    }
                }
                out.push(ActionId::ShowMoves, "moves", "Moves");
                out.push(ActionId::ShowHelp, "help", "Help");
                out.push(ActionId::Menu, "q", "Menu");
            }
            GamePhase::Waiting => {
                out.push(ActionId::ShowMoves, "moves", "Moves");
                out.push(ActionId::ShowHelp, "help", "Help");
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
            self.winner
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
                "CHECKERS 1\nSEED {:016x}\nTURN {}\nCONT {}\nHALF {}\nMOVES {}\nSMWIN {}\nPHASE {}\nGWIN {}\nBOARD ",
                self.seed,
                self.state.turn,
                match self.state.must_continue_from {
                    Some(square) => square_token(square),
                    None => "-",
                },
                self.state.half_moves_no_progress,
                self.state.move_count,
                self.state.winner,
                self.phase.as_str(),
                seat_token(self.winner)
            )
            .ok()?;
            for &piece in self.state.board.iter() {
                write!(sink, "{}", piece_char(piece)).ok()?;
            }
            writeln!(sink).ok()?;
            match self.last {
                Some(last) => {
                    writeln!(
                        sink,
                        "LAST {} {} {} {} {} {}",
                        last.seat,
                        last.from,
                        last.to,
                        if last.is_jump { "J" } else { "S" },
                        if last.crowned { "CROWN" } else { "-" },
                        if last.continuation { "CONT" } else { "-" }
                    )
                    .ok()?;
                }
                None => {
                    writeln!(sink, "LAST -").ok()?;
                }
            }
            writeln!(sink, "HASH {:016x}", self.hash).ok()?;
            used = sink.len();
        }
        Some(used)
    }

    fn restore(&mut self, bytes: &[u8]) -> bool {
        let text = match core::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => return false,
        };
        let mut restored = CheckersGame::new();
        let mut magic = false;
        let mut board_seen = false;
        let mut hash_seen = false;

        for line in text.lines() {
            let mut tokens = line.split_ascii_whitespace();
            let Some(key) = tokens.next() else {
                continue;
            };
            match key {
                "CHECKERS" => {
                    if tokens.next() != Some("1") {
                        return false;
                    }
                    magic = true;
                }
                "SEED" => match tokens.next().and_then(parse_u64_hex) {
                    Some(seed) => restored.seed = seed,
                    None => return false,
                },
                "TURN" => match tokens.next().and_then(parse_i8_dec) {
                    Some(turn) => restored.state.turn = turn,
                    None => return false,
                },
                "CONT" => match tokens.next() {
                    Some("-") => restored.state.must_continue_from = None,
                    Some(token) => match parse_u8_dec(token) {
                        Some(square) if square < 32 => {
                            restored.state.must_continue_from = Some(square)
                        }
                        _ => return false,
                    },
                    None => return false,
                },
                "HALF" => match tokens.next().and_then(parse_u16_dec) {
                    Some(half) => restored.state.half_moves_no_progress = half,
                    None => return false,
                },
                "MOVES" => match tokens.next().and_then(parse_u32_dec) {
                    Some(moves) => restored.state.move_count = moves,
                    None => return false,
                },
                "SMWIN" => match tokens.next().and_then(parse_i8_dec) {
                    Some(winner) => restored.state.winner = winner,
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
                "GWIN" => match tokens.next() {
                    Some("-") => restored.winner = None,
                    Some(token) => match parse_u8_dec(token) {
                        Some(seat) if seat < 2 => restored.winner = Some(seat),
                        _ => return false,
                    },
                    None => return false,
                },
                "BOARD" => {
                    let token = match tokens.next() {
                        Some(token) => token,
                        None => return false,
                    };
                    let bytes = token.as_bytes();
                    if bytes.len() != 32 {
                        return false;
                    }
                    for (index, &byte) in bytes.iter().enumerate() {
                        restored.state.board[index] = match byte {
                            b'.' => EMPTY,
                            b'r' => RED_MAN,
                            b'R' => RED_KING,
                            b'b' => BLACK_MAN,
                            b'B' => BLACK_KING,
                            _ => return false,
                        };
                    }
                    board_seen = true;
                }
                "LAST" => match tokens.next() {
                    Some("-") => restored.last = None,
                    Some(seat) => {
                        let seat = match parse_u8_dec(seat) {
                            Some(seat) if seat < 2 => seat,
                            _ => return false,
                        };
                        let from = match tokens.next().and_then(parse_u8_dec) {
                            Some(from) if from < 32 => from,
                            _ => return false,
                        };
                        let to = match tokens.next().and_then(parse_u8_dec) {
                            Some(to) if to < 32 => to,
                            _ => return false,
                        };
                        let is_jump = match tokens.next() {
                            Some("J") => true,
                            Some("S") => false,
                            _ => return false,
                        };
                        let crowned = match tokens.next() {
                            Some("CROWN") => true,
                            Some("-") => false,
                            _ => return false,
                        };
                        let continuation = match tokens.next() {
                            Some("CONT") => true,
                            Some("-") => false,
                            _ => return false,
                        };
                        restored.last = Some(LastMove {
                            seat,
                            from,
                            to,
                            is_jump,
                            crowned,
                            continuation,
                        });
                    }
                    None => return false,
                },
                "HASH" => match tokens.next().and_then(parse_u64_hex) {
                    Some(hash) => {
                        restored.hash = hash;
                        hash_seen = true;
                    }
                    None => return false,
                },
                _ => {}
            }
        }

        if !magic || !board_seen || !hash_seen {
            return false;
        }
        *self = restored;
        true
    }
}

fn seat_token(seat: Option<u8>) -> &'static str {
    match seat {
        Some(0) => "0",
        Some(1) => "1",
        _ => "-",
    }
}

fn square_token(square: u8) -> &'static str {
    match square {
        0 => "0",
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        5 => "5",
        6 => "6",
        7 => "7",
        8 => "8",
        9 => "9",
        10 => "10",
        11 => "11",
        12 => "12",
        13 => "13",
        14 => "14",
        15 => "15",
        16 => "16",
        17 => "17",
        18 => "18",
        19 => "19",
        20 => "20",
        21 => "21",
        22 => "22",
        23 => "23",
        24 => "24",
        25 => "25",
        26 => "26",
        27 => "27",
        28 => "28",
        29 => "29",
        30 => "30",
        _ => "31",
    }
}

fn parse_i8_dec(text: &str) -> Option<i8> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if digits.is_empty() {
        return None;
    }
    let mut value = 0u16;
    for byte in digits.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u16::from(byte - b'0'))?;
        if value > 128 {
            return None;
        }
    }
    if negative {
        if value == 0 {
            Some(0)
        } else if value == 128 {
            Some(i8::MIN)
        } else {
            Some(-(value as i8))
        }
    } else if value <= 127 {
        Some(value as i8)
    } else {
        None
    }
}

fn parse_u16_dec(text: &str) -> Option<u16> {
    if text.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
        if value > u32::from(u16::MAX) {
            return None;
        }
    }
    Some(value as u16)
}

fn parse_u32_dec(text: &str) -> Option<u32> {
    if text.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for byte in text.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
        if value > u64::from(u32::MAX) {
            return None;
        }
    }
    Some(value as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Reject;
    use crate::referee::{Config, Referee};

    fn active() -> CheckersGame {
        let mut game = CheckersGame::new();
        game.reset(42);
        game
    }

    fn submit(game: &mut CheckersGame, seat: u8, line: &str) -> (Result<(), Reject>, String) {
        let mut buf = [0u8; 1024];
        let mut sink = EventSink::new(&mut buf);
        let result = game.submit(seat, line.as_bytes(), &mut sink);
        (result, sink.as_str().to_string())
    }

    fn view(game: &CheckersGame, seat: u8) -> String {
        let mut buf = [0u8; 2048];
        let mut sink = EventSink::new(&mut buf);
        game.view(seat, &mut sink);
        sink.as_str().to_string()
    }

    #[test]
    fn opening_legal_move_is_accepted() {
        let mut game = active();
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));
        let (result, text) = submit(&mut game, 0, "MOVE 20 16");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE 0 20 16 S - -\n");
        assert_eq!(game.state.turn, PLAYER_BLACK);
        assert!(game.can_submit(1));
        assert!(!game.can_submit(0));
        let last = game.last().unwrap();
        assert_eq!(last.from, 20);
        assert_eq!(last.to, 16);
        assert!(!last.is_jump);
        assert!(!last.continuation);
    }

    #[test]
    fn illegal_move_is_rejected_without_mutation() {
        let mut game = active();
        let before = game;
        // Wrong diagonal / not a legal opening step.
        let (result, text) = submit(&mut game, 0, "MOVE 20 17");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(text, "");
        assert_eq!(game, before);

        // Jumping when no capture exists is illegal.
        let (result, _) = submit(&mut game, 0, "MOVE 20 13");
        assert_eq!(result, Err(Reject::Invalid));
        assert_eq!(game, before);
    }

    #[test]
    fn wrong_turn_and_wrong_seat_are_rejected() {
        let mut game = active();
        assert_eq!(
            submit(&mut game, 1, "MOVE 8 12").0,
            Err(Reject::NotYourTurn)
        );
        assert_eq!(submit(&mut game, 2, "MOVE 20 16").0, Err(Reject::WrongSeat));
        assert_eq!(game, active());
    }

    #[test]
    fn multi_jump_continues_with_the_same_seat() {
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[22] = RED_MAN;
        game.state.board[27] = RED_MAN;
        game.state.board[17] = BLACK_MAN;
        game.state.board[9] = BLACK_MAN;
        game.state.turn = PLAYER_RED;
        game.state.must_continue_from = None;
        game.state.winner = 0;

        // Mandatory capture: only 22 -> 13 is legal.
        let legal = game.state.legal_moves();
        assert_eq!(legal.len, 1);

        let (result, text) = submit(&mut game, 0, "MOVE 22 13");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE 0 22 13 J - CONT\n");
        let last = game.last().unwrap();
        assert!(last.is_jump);
        assert!(last.continuation);
        assert_eq!(game.state.turn, PLAYER_RED);
        assert_eq!(game.state.must_continue_from, Some(13));
        // The same seat continues; the other seat still cannot move.
        assert!(game.can_submit(0));
        assert!(!game.can_submit(1));

        let (result, text) = submit(&mut game, 0, "MOVE 13 6");
        assert_eq!(result, Ok(()));
        assert!(text.starts_with("MOVE 0 13 6 J - -\n"));
        assert!(text.contains("CHECKERS_OVER 0 "));
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), Some(0));
        assert_eq!(game.state.must_continue_from, None);
        assert_eq!(game.state.turn, PLAYER_BLACK);
    }

    #[test]
    fn crowning_a_man_terminates_the_turn() {
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[9] = RED_MAN;
        game.state.board[5] = BLACK_MAN;
        game.state.board[4] = BLACK_MAN;
        game.state.turn = PLAYER_RED;
        game.state.must_continue_from = None;
        game.state.winner = 0;

        let (result, text) = submit(&mut game, 0, "MOVE 9 0");
        assert_eq!(result, Ok(()));
        assert_eq!(text, "MOVE 0 9 0 J CROWN -\n");
        assert_eq!(game.state.board[0], RED_KING);
        assert_eq!(game.state.turn, PLAYER_BLACK);
        assert!(game.last().unwrap().crowned);
        assert!(!game.last().unwrap().continuation);
    }

    #[test]
    fn draw_terminal_maps_to_none_and_emits_over() {
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[20] = RED_KING;
        game.state.board[0] = BLACK_KING;
        game.state.turn = PLAYER_RED;
        game.state.must_continue_from = None;
        game.state.half_moves_no_progress = 79;
        game.state.winner = 0;

        let (result, text) = submit(&mut game, 0, "MOVE 20 16");
        assert_eq!(result, Ok(()));
        assert!(text.contains("CHECKERS_OVER DRAW "));
        assert_eq!(game.phase(), GamePhase::Over);
        assert_eq!(game.winner(), None);
        let view = view(&game, 0);
        assert!(view.contains("TURN DRAW"));
        assert!(view.contains("WINNER DRAW"));
    }

    #[test]
    fn view_renders_board_and_hash_is_deterministic() {
        let run = || {
            let mut game = active();
            let _ = submit(&mut game, 0, "MOVE 20 16");
            let _ = submit(&mut game, 1, "MOVE 8 12");
            (game, view(&game, 0))
        };
        let (a, view_a) = run();
        let (b, view_b) = run();
        assert_eq!(view_a, view_b);
        assert_eq!(a.hash(), b.hash());
        assert!(view_a.contains("CHECKERS PVP"));
        assert!(view_a.contains("BOARD 8x8"));
        assert!(view_a.contains("PIECES RED 12 BLACK 12 KINGS 0/0"));
        assert!(view_a.contains("TURN 0"));
        assert!(view_a.contains("LAST 1 8 12 S - -"));
        assert!(view_a.contains("HASH "));
        assert!(!view_a.contains("panic"));
    }

    #[test]
    fn snapshot_round_trips_mid_and_finished_matches() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE 20 16");
        let _ = submit(&mut game, 1, "MOVE 8 12");

        let mut buf = [0u8; 1024];
        let n = game.snapshot(&mut buf).expect("fits");
        let mut restored = CheckersGame::new();
        assert!(restored.restore(&buf[..n]));
        assert_eq!(restored, game);

        // Both continue identically.
        assert_eq!(
            submit(&mut game, 0, "MOVE 21 17"),
            submit(&mut restored, 0, "MOVE 21 17")
        );
        assert_eq!(game.hash(), restored.hash());

        // Finished match round-trips too.
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[22] = RED_MAN;
        game.state.board[17] = BLACK_MAN;
        game.state.board[9] = BLACK_MAN;
        game.state.turn = PLAYER_RED;
        game.state.winner = 0;
        let _ = submit(&mut game, 0, "MOVE 22 13");
        let _ = submit(&mut game, 0, "MOVE 13 6");
        let n = game.snapshot(&mut buf).expect("fits");
        let mut restored = CheckersGame::new();
        assert!(restored.restore(&buf[..n]));
        assert_eq!(restored, game);
        assert_eq!(restored.phase(), GamePhase::Over);
        assert_eq!(restored.winner(), Some(0));
    }

    #[test]
    fn restore_rejects_garbage() {
        let mut game = active();
        assert!(!game.restore(b""));
        assert!(!game.restore(b"CHECKERS 2\nHASH 00\n"));
        assert!(!game.restore(b"CHECKERS 1\nHASH nope\n"));
        assert!(!game.restore(b"CHECKERS 1\nBOARD short\nHASH 00\n"));
    }

    fn actions(game: &CheckersGame, seat: u8) -> Vec<(ActionId, String, String)> {
        let mut set = ActionSet::new();
        game.actions(seat, &mut set);
        set.iter()
            .map(|a| (a.id(), a.token().to_string(), a.label().to_string()))
            .collect()
    }

    #[test]
    fn action_specs_are_declared_and_dispatched() {
        for (index, action) in ACTIONS.iter().enumerate() {
            for other in ACTIONS.iter().skip(index + 1) {
                assert_ne!(action.id, other.id);
            }
            assert!(CONTRACT.actions.contains(action));
        }
        assert_eq!(CONTRACT.actions.len(), ACTIONS.len());
        for id in [
            ActionId::PlayMove,
            ActionId::ShowMoves,
            ActionId::ShowHelp,
            ActionId::Menu,
            ActionId::NewMatch,
        ] {
            assert!(ACTIONS.iter().any(|a| a.id == id));
        }
    }

    #[test]
    fn opening_seat_gets_one_action_per_legal_move() {
        let game = active();
        let legal = game.state.legal_moves();
        assert_eq!(legal.len, 7);
        let list = actions(&game, 0);

        let moves: Vec<_> = list
            .iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .collect();
        assert_eq!(moves.len(), legal.len);
        for (index, (_, token, label)) in moves.iter().enumerate() {
            assert_eq!(token, &(index + 1).to_string());
            assert!(label.contains('\u{2013}'), "{label}");
            assert_eq!(label.chars().count(), 5, "{label}");
        }
        assert_eq!(moves[0].2, "a3\u{2013}b4");

        let tail: Vec<_> = list.iter().skip(moves.len()).collect();
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0].0, ActionId::ShowMoves);
        assert_eq!(tail[0].1, "moves");
        assert_eq!(tail[2].0, ActionId::Menu);
        assert_eq!(tail[2].1, "q");
    }

    #[test]
    fn after_a_move_the_other_seat_gets_its_legal_moves() {
        let mut game = active();
        assert!(actions(&game, 1)
            .iter()
            .all(|(id, _, _)| *id != ActionId::PlayMove));
        let _ = submit(&mut game, 0, "MOVE 20 16");
        assert!(game.can_submit(1));

        let legal = game.state.legal_moves();
        let list = actions(&game, 1);
        let moves: Vec<_> = list
            .iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .collect();
        assert_eq!(moves.len(), legal.len);
        assert!(moves
            .iter()
            .all(|(_, token, label)| { !token.is_empty() && label.contains('\u{2013}') }));
        assert!(list.iter().any(|(id, _, _)| *id == ActionId::ShowMoves));
    }

    #[test]
    fn continuing_jump_offers_only_the_continuation() {
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[22] = RED_MAN;
        game.state.board[17] = BLACK_MAN;
        game.state.board[9] = BLACK_MAN;
        game.state.turn = PLAYER_RED;
        game.state.must_continue_from = None;
        game.state.winner = 0;
        let _ = submit(&mut game, 0, "MOVE 22 13");

        let list = actions(&game, 0);
        let moves: Vec<_> = list
            .iter()
            .filter(|(id, _, _)| *id == ActionId::PlayMove)
            .collect();
        // The engine already filters to continuation hops.
        assert_eq!(moves.len(), game.state.legal_moves().len);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].1, "1");
        assert_eq!(moves[0].2, "c5\u{2013}e7");
    }

    #[test]
    fn over_gets_new_match_and_menu() {
        let mut game = active();
        game.state.board = [EMPTY; 32];
        game.state.board[22] = RED_MAN;
        game.state.board[17] = BLACK_MAN;
        game.state.board[9] = BLACK_MAN;
        game.state.turn = PLAYER_RED;
        game.state.winner = 0;
        let _ = submit(&mut game, 0, "MOVE 22 13");
        let _ = submit(&mut game, 0, "MOVE 13 6");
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
    fn generated_docs_include_checkers_actions_and_fingerprint() {
        let mut manifest = String::new();
        CONTRACT.write_manifest(&mut manifest).unwrap();
        for action in ACTIONS {
            assert!(manifest.contains(action.label), "{}", action.label);
            assert!(manifest.contains(action.name), "{}", action.name);
        }
        assert!(manifest.contains(&format!("0x{:016x}", CONTRACT.fingerprint())));

        let mut manual = String::new();
        CONTRACT.write_manual(&mut manual).unwrap();
        assert!(manual.contains("`play_move`"));
        assert!(manual.contains("Turn mode: alternating"));
        assert!(manual.contains("Visibility: open"));
    }

    #[test]
    fn contract_shape_is_declared() {
        let contract = CheckersGame::new().contract();
        assert_eq!(contract.game, "checkers");
        assert_eq!(contract.variant, "pvp");
        assert_eq!(contract.seats, 2);
        assert_eq!(contract.turn_mode, TurnMode::Alternating);
        assert_eq!(contract.visibility, Visibility::Open);
        assert_eq!(contract.version, 1);
        assert_ne!(contract.fingerprint(), 0);
    }

    #[test]
    fn referee_runs_two_seats_and_transcript() {
        let mut referee = Referee::new(Config::new(0, 42), CheckersGame::new());
        let fp = referee.contract().fingerprint();
        assert!(referee.join(0, fp, "red").is_ok());
        assert!(referee.join(1, fp, "black").is_ok());

        let events = referee.submit(0, b"MOVE 20 16").expect("red opens");
        assert_eq!(events.as_str(), "MOVE 0 20 16 S - -\n");
        let events = referee.submit(1, b"MOVE 8 12").expect("black replies");
        assert_eq!(events.as_str(), "MOVE 1 8 12 S - -\n");

        let transcript = referee.transcript();
        assert!(transcript.contains("MOVE 0 20 16 S - -"));
        assert!(transcript.contains("MOVE 1 8 12 S - -"));
        assert_eq!(referee.contract().game, "checkers");

        let mut snap = [0u8; 512];
        let n = referee.snapshot(&mut snap).expect("snapshot fits");
        let snap = core::str::from_utf8(&snap[..n]).unwrap();
        assert!(snap.starts_with("GAME checkers "));
    }

    #[test]
    fn reset_is_clean_and_hash_changes_with_seed() {
        let mut game = active();
        let _ = submit(&mut game, 0, "MOVE 20 16");
        let moved = game.hash();
        game.reset(42);
        assert_eq!(game.phase(), GamePhase::Active);
        assert_eq!(game.state.piece_counts(), (12, 12));
        assert_ne!(game.hash(), moved);
        assert_eq!(game.hash(), active().hash());

        let mut other = CheckersGame::new();
        other.reset(43);
        assert_ne!(game.hash(), other.hash());
    }
}
