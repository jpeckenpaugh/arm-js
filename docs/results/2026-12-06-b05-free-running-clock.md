# B05 follow-up — free-running SP804 clock and deterministic time mode

> **Update (later 2026-12-06):** the corpus referenced below later grew to
> 15/15; see `docs/status.md`. The deterministic trace is now fully
> byte-identical (the host-timed debug snapshot is disabled in deterministic
> mode).

Date: **2026-12-06**
Scope: `js/vexpress.js` only. Defaults unchanged for the browser; the new
`HEADLESS_DETERMINISTIC_TIME=1` switch is Node/headless-only.

## Problem (before)

`DualTimer.timeout_timer1` advanced `Value2` by the fixed `Value1` (10,000)
once per host `setTimeout` callback. The clocksource therefore moved in a
10 ms staircase and its rate was tied to event-loop cadence, not elapsed host
time. Measured in `results/2026-12-06-b05-timer-probe.md`: 0.64–0.96× wall,
load-dependent, with repeated `Value2` reads between ticks.

## Design (after)

One guest-visible time source: `System.prototype.now_ns()`.

- **realtime** (default): monotonic host clock, `process.hrtime.bigint()`
  when available, else `performance.now()`, else `Date.now()`. All device
  state is derived from it, so guest time tracks wall time.
- **deterministic** (`HEADLESS_DETERMINISTIC_TIME=1`, Node only):
  `n_instructions * NS_PER_INSTRUCTION + idle_offset`, with
  `NS_PER_INSTRUCTION = 1000` (1 µs = one 1 MHz SP804 tick). No host clock is
  read on a guest-visible path.
- `DualTimer` no longer steps counters on IRQ. Each timer keeps
  `{start_ns, start_value}` and interpolates:
  - free-running: `(start_value - elapsed) mod 2^(16|32)`;
  - periodic: `(start_value - elapsed) mod (Load+1)`;
  - one-shot: clamps at 0 after one expiry.
  Reads of `Value1`/`Value2` therefore advance continuously between ticks.
- Deadlines come from `Load`/`Control` writes + `now_ns()`. Realtime mode
  arms `setTimeout` for the computed deadline (and re-checks it on wake);
  deterministic mode stores `next_deadline_ns` and `System.loop` polls it at
  every instruction boundary before the GIC check.
- WFI in deterministic mode fast-forwards virtual time to the next timer
  deadline (bounded to 1 virtual second per jump), then lets the normal IRQ
  path wake the CPU.
- The 24 MHz system-register clock (`CLOCK_24MHZ`, the kernel's `sched_clock`)
  is also derived from `now_ns()` instead of `Date.now()`. Without this, host
  wall time still leaked into the guest scheduler even in deterministic mode.
- `HEADLESS_TIMER_DEBUG` tracing still works; snapshots now print
  interpolated values and absolute deadlines.

## Measurements

Realtime mode, guest `cat /proc/uptime` around a `yes | head -n 200000`
busy window, host wall timed at marker arrival:

| run | guest Δ | host Δ | rate |
|---|---|---|---|
| 1 | 3.970 s | 3.963 s | **1.0017×** |
| 2 | — | — | **1.0021×** |
| 3 | — | — | **1.0010×** |

`Value2` read trace: 50 reads, **0** consecutive repeats (previously many),
median step 9,237 cycles ≈ 9.2 ms of real kernel read spacing.

`sleep 1; echo OK` repeated three times in one session (`OK1 OK2 OK3`,
`ALLDONE`), three separate boots, all returned.

Deterministic mode (`HEADLESS_DETERMINISTIC_TIME=1 HEADLESS_STOP_COUNTER=
2000000`, four consecutive runs): `stdout`, the full host trace, and the
terminal PC are byte-identical (`N_INSTRUCTIONS=2000000 PC=0xc00a83f8`).
Before deriving `CLOCK_24MHZ` from `now_ns()`, guest stdout was already
identical but the terminal PC varied between runs (four different values),
because the kernel's 24 MHz `sched_clock` was still wall-clock-driven. That
variance is what identified the remaining leak. Deadline spacing is constant
(`+10000000ns`, `+10001000ns`), with no host jitter.

## Validation

- `./eval.sh --fast`: green.
- `./eval.sh`: 21 tests, 20 passed, 1 skipped (the documented large-file
  seek placeholder); 46/46 guest checks.
- `python3 eval/payload_diff.py --no-build`: 13/13 PASS.

## Remaining limitations

- Deterministic mode makes guest-visible time instruction-driven; it does not
  make host wall duration reproducible.
- If the host event loop stalls for many periods in realtime mode, missed
  timer ticks are coalesced (the clocksource stays correct because it is
  interpolated; the tick IRQ count may lag under extreme load).
- Browser save/restore still does not serialize the new timer state (that
  path is already non-functional in modern browsers).
- Periodic reload is modelled as `Load+1` cycles between expiries; the ~0.01%
  difference from the kernel's `Load` assumption is below measurement noise.
