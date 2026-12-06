# wasm-fb time model — research note

**Date:** 2026-12-06
**Submodule:** `vendor/wasm-fb-livive-net` at `f9bdfa3` (`main`)
**Relevant code:** `v2/` (Rust `#![no_std]` → wasm32), `web/v2/host.js`,
`web/trajectory.js`, `v1/` C clock docs (`docs/clock.md`).

## How it handles time

The guest is a deterministic `#![no_std]` state machine, but it does **not**
own a clock. Time is **host-injected state**:

- Guest exports:
  - `app_set_time(hour, minute, second, msec)` — `msec` is currently ignored.
  - `app_set_date(year, month, day, weekday)` — `weekday` is ignored.
  - `app_set_utc(year, month, day, hour, minute, second, tz_offset_min)`.
  - `app_tick()` — increments `anim_tick`, re-renders, returns 1 (except when
    not ready or showing a test pattern).
- Guest state:
  - `WmState` stores `hour/minute/second/year/month/day` for the title bar.
  - `SystemApp` stores separate UTC fields and `tz_offset_min`.
  - Formatting is pure: `fmt::datetime24`, `fmt::title_right`,
    `fmt::tz_offset`.
- Host (`web/v2/host.js`):
  - `syncWallClock()` reads browser `new Date()` and pushes local time, date,
    and UTC/timezone into the guest.
  - `pumpClock()` calls `syncWallClock()`, then `app_tick()`, renders if it
    returns 1, and schedules the next call with
    `setTimeout(pumpClock, max(50, 1000 - Date.now() % 1000))`.
  - A `visibilitychange` handler pumps on return; inactive tabs are not
    pumped.
- Guest requested deadlines:
  - v1 C has `app_next_timeout_ms()` and `clock_advance()` dirty tracking:
    1 s when seconds are visible, 60 s otherwise.
  - v2 Rust does **not** export `app_next_timeout_ms`; the host uses a fixed
    ~1 Hz wall-clock cadence and `app_tick()` always re-renders.
- Deterministic replay:
  - `web/trajectory.js` injects **virtual time** from
    `metadata.initialClock + cumulativeDt`, calling `app_set_time/date/utc`
    before each step. The default live host uses real `Date`; determinism comes
    from the trajectory harness, not from the guest.

The architectural claim in `docs/v3-entangled-hypervisors.md` is accurate at the
state-transition level: **no wall-clock reads inside the guest or game/state
logic**. Time is always an input to the state machine.

## What to learn for arm-js / B05

1. **Make time an explicit input.**
   For arm-js, the guest-visible time must come from emulated hardware state,
   not from host wall time. Model an RTC/clock source and a timer device, and
   advance them deterministically.

2. **Separate “set the clock” from “advance the machine.”**
   `app_set_time` sets a value; `app_tick` advances/repaints. For the emulator,
   separate “set virtual time” from “advance N cycles and deliver due timer
   interrupts.” Do not conflate rendering cadence with time.

3. **Honor guest-requested deadlines.**
   v1’s `app_next_timeout_ms()` is the right idea: the guest computes when it
   next needs attention; the host schedules it. For arm-js the kernel programs
   the SP804 (load/control). The emulator should convert that to a **virtual
   cycle deadline** and raise the IRQ exactly then. This is the missing piece
   for `sleep`.

4. **Record/replay time.**
   Injecting `initialClock + dt` is a good deterministic-replay pattern. For
   arm-js evals, record virtual-time advances and timer deadlines in the trace;
   never compare against `Date.now()`.

5. **Test time as data.**
   v1’s `test_clock` covers dirty tracking, midnight rollover, timeout math, and
   both granularities. arm-js needs equivalent tests for timer load/control →
   deadline → IRQ → sleep wakeup, plus clock rollover.

## What to avoid inheriting

1. **`setTimeout` as the source of guest time.** v2’s `pumpClock` is fine for a
   kiosk UI but wrong for an emulated OS: it is wall-clock-driven,
   non-deterministic, drifts, and cannot model timer IRQs. B05 will not be fixed
   by copying this model.
2. **Unconditional 1 Hz repaint.** v2’s `app_tick()` always returns 1 and
   re-renders; there is no dirty tracking and no guest-requested deadline.
   Don’t import this into the emulator.
3. **Dropping sub-second precision.** v2 ignores `msec` and `weekday`. Sleep and
   timer evals need at least millisecond/cycle precision.
4. **Duplicate time state.** v2 keeps local `hour/min/sec`, a separate UTC
   clock, and a system timezone. For arm-js, use one virtual time base and
   derive local/UTC from it to avoid inconsistency.
5. **Mistaking the display clock for a hardware clock.** The appliance only
   formats injected fields; it has no RTC or timer interrupt. It does not solve
   SP804/clockevent/WFI semantics.
6. **Default nondeterminism.** The live host reads `new Date()` every second;
   only the trajectory player is deterministic. For evals, make virtual time the
   default or record/replay injected time.
7. **UI-only lifecycle rules.** “Inactive tabs are not pumped” is correct for a
   dashboard, not for an emulator that must advance guest time during
   fast-forward/background execution.
8. **No-alloc / panic-abort as a template.** Borrow the time boundary, not the
   memory model; arm-js needs `alloc` for 9P.

## Concrete B05 direction

Replace wall-clock `setTimeout`-driven timer emulation with a virtual clock:

- Maintain a `now_cycles` counter advanced by the CPU execution budget.
- On SP804 `Load`/`Control` writes, compute `deadline_cycles`.
- Deliver the timer IRQ when `now_cycles >= deadline_cycles`, before the next
  instruction fetch.
- Expose a host hook to advance time deterministically for evals.
- Keep wall-clock only for UI pacing and optional real-time mode.

This is the same abstraction the wasm-fb appliance exposes (`app_set_time` /
`app_tick`), but applied to hardware timer semantics rather than display fields.
