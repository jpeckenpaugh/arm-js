//! C ABI shim for the UMPIRE RPS-0 authority, for the freestanding ARM guest
//! client (`misc/umpire-guest.c`).
//!
//! This is an adapter: it parses intent lines and renders canonical event
//! JSONL, exactly like `umpire-cli --intent --json`. It owns no rules.
//! `umpire-core` stays `no_std` and `forbid(unsafe)`; only this thin shim uses
//! `unsafe` for the static authority and output buffer.
#![no_std]

use umpire_core::{
    parse_intent, write_event_json, Authority, Event, Move, Outcome, ParseError, Phase,
    RejectReason,
};
use umpire_core::ai::{splitmix64, PURPOSE_RPS_AI};

const OUT_CAP: usize = 8192;

static mut AUTHORITY: Authority = Authority::new();
static mut OUT: [u8; OUT_CAP] = [0; OUT_CAP];

/* Last-event summary for the menu UI (0..2 = R/P/S, 255 = none). */
static mut LAST_PLAYER: u32 = 255;
static mut LAST_AI: u32 = 255;
static mut LAST_OUTCOME: u32 = 255;
static mut LAST_REJECT: u32 = 0;
static mut LAST_ROUND: u32 = 0;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    // The guest client is a terminal tool; a panic must not unwind or allocate.
    loop {}
}

fn reject_reason_for(error: ParseError) -> RejectReason {
    match error {
        ParseError::BadMove => RejectReason::InvalidMove,
        ParseError::BadRounds => RejectReason::BadRounds,
        _ => RejectReason::InvalidMove,
    }
}

fn move_code(mv: Move) -> u32 {
    match mv {
        Move::Rock => 0,
        Move::Paper => 1,
        Move::Scissors => 2,
    }
}

fn outcome_code(outcome: Outcome) -> u32 {
    match outcome {
        Outcome::Win => 0,
        Outcome::Loss => 1,
        Outcome::Draw => 2,
    }
}

fn reject_code(reason: RejectReason) -> u32 {
    match reason {
        RejectReason::InvalidMove => 1,
        RejectReason::OutOfTurn => 2,
        RejectReason::MatchOver => 3,
        RejectReason::BadRounds => 4,
        RejectReason::NoMatch => 5,
    }
}

fn clear_last() {
    unsafe {
        LAST_PLAYER = 255;
        LAST_AI = 255;
        LAST_OUTCOME = 255;
        LAST_REJECT = 0;
        LAST_ROUND = 0;
    }
}

/// Apply one canonical JSONL intent line and render its events.
///
/// Returns the number of bytes written to the internal output buffer. The
/// caller reads them with [`umpire_out_ptr`]. Returns 0 if nothing was emitted.
///
/// # Safety
/// `line` must point to at least `len` readable bytes (or be null).
#[no_mangle]
pub unsafe extern "C" fn umpire_apply(line: *const u8, len: usize) -> usize {
    if line.is_null() {
        return 0;
    }
    let input = core::slice::from_raw_parts(line, len);
    let out = &mut *core::ptr::addr_of_mut!(OUT);
    let auth = &mut *core::ptr::addr_of_mut!(AUTHORITY);

    clear_last();
    let mut used = 0usize;
    match parse_intent(input) {
        Ok(intent) => {
            let log = auth.apply(intent);
            for event in log.iter() {
                match event {
                    Event::MoveAccepted { mv, .. } => unsafe {
                        LAST_PLAYER = move_code(mv);
                    },
                    Event::AiMoved { mv, .. } => unsafe {
                        LAST_AI = move_code(mv);
                    },
                    Event::RoundResolved { round, outcome, .. } => unsafe {
                        LAST_ROUND = round as u32;
                        LAST_OUTCOME = outcome_code(outcome);
                    },
                    Event::Rejected { reason } => unsafe {
                        LAST_REJECT = reject_code(reason);
                    },
                    Event::MatchStarted { .. } | Event::MatchOver { .. } => {}
                }
                used += push_event(out, used, event);
            }
        }
        Err(error) => {
            let reason = reject_reason_for(error);
            unsafe {
                LAST_REJECT = reject_code(reason);
            }
            let event = Event::Rejected { reason };
            auth.record(event);
            used += push_event(out, used, event);
        }
    }
    used
}

fn push_event(out: &mut [u8], used: usize, event: Event) -> usize {
    if used >= OUT_CAP {
        return 0;
    }
    let Some(n) = write_event_json(&mut out[used..], event) else {
        return 0;
    };
    let mut total = n;
    if used + total < OUT_CAP {
        out[used + total] = b'\n';
        total += 1;
    }
    total
}

#[no_mangle]
pub extern "C" fn umpire_out_ptr() -> *const u8 {
    core::ptr::addr_of!(OUT) as *const u8
}

#[no_mangle]
pub extern "C" fn umpire_hash() -> u64 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().hash()
}

#[no_mangle]
pub extern "C" fn umpire_wins() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().wins as u32
}

#[no_mangle]
pub extern "C" fn umpire_losses() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().losses as u32
}

#[no_mangle]
pub extern "C" fn umpire_draws() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().draws as u32
}

#[no_mangle]
pub extern "C" fn umpire_round() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().round as u32
}

#[no_mangle]
pub extern "C" fn umpire_rounds() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().rounds as u32
}

#[no_mangle]
pub extern "C" fn umpire_seed() -> u64 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    auth.state().seed
}

#[no_mangle]
pub extern "C" fn umpire_phase() -> u32 {
    let auth = unsafe { &*core::ptr::addr_of!(AUTHORITY) };
    match auth.state().phase {
        Phase::Idle => 0,
        Phase::Playing => 1,
        Phase::MatchOver => 2,
    }
}

#[no_mangle]
pub extern "C" fn umpire_last_player() -> u32 {
    unsafe { LAST_PLAYER }
}

#[no_mangle]
pub extern "C" fn umpire_last_ai() -> u32 {
    unsafe { LAST_AI }
}

#[no_mangle]
pub extern "C" fn umpire_last_outcome() -> u32 {
    unsafe { LAST_OUTCOME }
}

#[no_mangle]
pub extern "C" fn umpire_last_reject() -> u32 {
    unsafe { LAST_REJECT }
}

#[no_mangle]
pub extern "C" fn umpire_last_round() -> u32 {
    unsafe { LAST_ROUND }
}

/* Diagnostics: splitmix64 for the basic scenario (seed 42, rounds 1..5). */
fn diag_mixed(round: u32) -> u64 {
    splitmix64(42u64 ^ round as u64 ^ PURPOSE_RPS_AI)
}

#[no_mangle]
pub extern "C" fn umpire_diag_hi(round: u32) -> u32 {
    (diag_mixed(round) >> 32) as u32
}

#[no_mangle]
pub extern "C" fn umpire_diag_lo(round: u32) -> u32 {
    diag_mixed(round) as u32
}

#[no_mangle]
pub extern "C" fn umpire_diag_move(round: u32) -> u32 {
    (diag_mixed(round) % 3) as u32
}
