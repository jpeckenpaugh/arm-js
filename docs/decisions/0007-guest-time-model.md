# 0007 — Guest time: free-running SP804 and a deterministic mode

**Status:** accepted (2026-12-06)

## Context

The SP804 was modelled as two `setTimeout`-driven timers: `Value2` only moved
when the timer-1 callback fired, by a fixed `Value1` step. Guest time was
therefore a 10 ms staircase whose rate tracked host callback cadence
(measured 0.64–0.96× wall, load-dependent). `sleep` itself was blocked earlier
by a CPU/FPA bug, not the clock, but the clock remained non-deterministic and
coarse.

## Decision

There is one guest-visible time source, `System.now_ns()`:

- **realtime** (default): monotonic host clock (`process.hrtime.bigint()`,
  `performance.now()`, `Date.now()` fallback).
- **deterministic** (`HEADLESS_DETERMINISTIC_TIME=1`, Node): instruction count
  × 1000 ns plus an idle fast-forward offset. No host clock is read on a
  guest-visible path.

`DualTimer` keeps `{start_ns, start_value}` per timer and interpolates
`Value1`/`Value2` on read (free-running/periodic/one-shot, prescale, 16/32-bit).
Deadlines come from `Load`/`Control`; realtime arms a host timeout, deterministic
polls at instruction boundaries. The 24 MHz `CLOCK_24MHZ` system clock (the
kernel's `sched_clock`) also derives from `now_ns()`; otherwise host wall time
leaks into guest scheduling. The host-timed 250 ms debug snapshot is disabled
in deterministic mode so traces stay comparable.

## Alternatives

- Keep the `setTimeout` staircase: rejected; non-deterministic and load-dependent.
- Virtual time only: rejected; interactive use should track wall time.
- Host wall time only: rejected; impossible to replay traces byte-for-byte.

## Consequences

- Realtime guest time tracks wall at ~1.00×; `Value2` advances continuously.
- Deterministic traces are byte-identical across runs (stdout, host trace, PC).
- Deterministic mode does not make host wall duration reproducible.
- Browser save/restore does not serialize timer state (that path is already
  non-functional).
- Periodic reload is modelled as `Load+1` cycles; the ~0.01% difference is below
  measurement noise.
