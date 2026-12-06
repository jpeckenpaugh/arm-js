//! C ABI shim for the UMPIRE RPS-0 authority, for the freestanding ARM guest
//! client (`misc/umpire-guest.c`).
//!
//! This is an adapter: it parses intent lines and renders canonical event
//! JSONL, exactly like `umpire-cli --intent --json`. It owns no rules.
//! `umpire-core` stays `no_std` and `forbid(unsafe)`; only this thin shim uses
//! `unsafe` for the static authority and output buffer.
#![no_std]

use umpire_core::{
    parse_intent, write_event_json, Authority, Event, ParseError, RejectReason,
};
use umpire_core::ai::{splitmix64, PURPOSE_RPS_AI};

const OUT_CAP: usize = 8192;

static mut AUTHORITY: Authority = Authority::new();
static mut OUT: [u8; OUT_CAP] = [0; OUT_CAP];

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

    let mut used = 0usize;
    match parse_intent(input) {
        Ok(intent) => {
            let log = auth.apply(intent);
            for event in log.iter() {
                used += push_event(out, used, event);
            }
        }
        Err(error) => {
            let event = Event::Rejected {
                reason: reject_reason_for(error),
            };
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
