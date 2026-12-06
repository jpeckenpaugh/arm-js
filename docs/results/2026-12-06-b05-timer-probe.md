# B05 — SP804 timer probe for KI-1 (`sleep 1` never expires)

Date: **2026-12-06**
Scope: diagnostic only. No default emulator behavior changed. All tracing is
gated behind `HEADLESS_TIMER_DEBUG=1` and is a no-op in the browser.

Full log: `/tmp/b05_probe.log` (123,963 bytes)
Driver (throwaway): `/tmp/b05_probe.py`
Guest probe: `eval/timer_probe.sh`

## How to reproduce

1. `js/vexpress.js` DualTimer tracing enabled by env var:

   ```sh
   cd /Users/jarad/git/arm-js
   mkdir -p /tmp/b05share
   cp eval/timer_probe.sh /tmp/b05share/probe.sh
   HEADLESS_TIMER_DEBUG=1 node misc/headless.js --9p /tmp/b05share
   ```

2. At `~ # `:

   ```sh
   sh /v9fs/probe.sh
   ```

3. Exit with `exit` (PID 1 panic is expected and auto-detaches).

The throwaway driver automates exactly this and writes `/tmp/b05_probe.log`:

```sh
python3 /tmp/b05_probe.py
```

## Exact PROBE output

```text
PROBE_CLOCKSOURCE absent
PROBE_UPTIME_A 0.93 0.22
PROBE_TIMERLIST_A_BEGIN
... (see below)
PROBE_TIMERLIST_A_END
PROBE_INTERRUPTS_A_BEGIN
           CPU0
 34:        108       GIC  timer
 37:        112       GIC  uart-pl011
 47:          9       GIC  virtio0
Err:          0
PROBE_INTERRUPTS_A_END
PROBE_BUSY_DONE
PROBE_UPTIME_B 4.77 0.22
PROBE_INTERRUPTS_B_BEGIN
           CPU0
 34:        479       GIC  timer
 37:        130       GIC  uart-pl011
 47:         10       GIC  virtio0
Err:          0
PROBE_INTERRUPTS_B_END
PROBE_TIMERLIST_B_BEGIN
... (see below)
PROBE_TIMERLIST_B_END
__PROBE_DONE__
```

`PROBE_CLOCKSOURCE absent`: the guest initramfs has no
`/sys/devices/system/clocksource/clocksource0/current_clocksource`, so the
kernel's selected clocksource name could not be read. `/proc/timer_list` and
the `[sp804]` register trace supply the answer instead.

### `/proc/timer_list` (trimmed, `[sp804]` lines removed)

```text
Timer List Version: v0.7
HRTIMER_MAX_CLOCK_BASES: 4
now at 0000960000000 nsecs        <- A: 0.96 s (decimal, zero-padded)

cpu: 0
 clock 0:  .resolution: 10000000 nsecs  .get_time: <c003ba74>
 clock 1:  .resolution: 10000000 nsecs  .get_time: <c003c214>
 clock 2:  .resolution: 10000000 nsecs  .get_time: <c003c938>
 clock 3:  .resolution: 10000000 nsecs  .get_time: <c003bd54>
active timers: (all four bases empty)

Tick Device: mode:     0
Per CPU device: 0
Clock Event Device: arm,sp804
 max_delta_ns:   4294966591001
 min_delta_ns:   15000
 mult:           2147484
 shift:          31
 mode:           2                    <- CLOCK_EVT_MODE_PERIODIC
 next_event:     9223372036854775807 nsecs
 set_next_event: <c00164a8>
```

And at B:

```text
now at 0004830000000 nsecs        <- B: 4.83 s
Clock Event Device: arm,sp804
 mode:           2
 next_event:     9223372036854775807 nsecs
```

## 1. Does `/proc/uptime` advance?

**Yes.** `PROBE_UPTIME_A 0.93 0.22` → `PROBE_UPTIME_B 4.77 0.22`.

- Monotonic time advanced **3.84 s** while the bounded `yes | head` workload
  ran.
- `now at` in `/proc/timer_list` advanced 0.96 s → 4.83 s (**+3.87 s**),
  which independently agrees with `/proc/uptime`.
- Therefore the guest timekeeper sees a clocksource that advances; the guest
  clock is not frozen.

The counter time is internally exact: **383** `timeout_timer1` callbacks fired
between the A and B markers, and 383 × `Load1` (10,000 cycles) = 3,830,000
cycles = **3.83 s**, matching the 3.84 s uptime delta. So the kernel's
translation of SP804 cycles to nanoseconds is consistent with the emulated
counter.

## 2. Which SP804 registers are written vs read?

Every write seen in the whole run (complete list):

```text
write Control1=00000000 En=0 Mode=0 OneShot=0 IntEnable=0 Pre=0 Size=0
write Control2=00000000 En=0 Mode=0 OneShot=0 IntEnable=0 Pre=0 Size=0
write Control1=00000000 En=0 Mode=0 OneShot=0 IntEnable=0 Pre=0 Size=0
write Control1=00000022 En=0 Mode=0 OneShot=0 IntEnable=1 Pre=0 Size=1
write Control1=00000022 En=0 Mode=0 OneShot=0 IntEnable=1 Pre=0 Size=1
write Control1=00000022 En=0 Mode=0 OneShot=0 IntEnable=1 Pre=0 Size=1
write Load1=00002710 (Value1 set to Load1)
write Control1=000000e2 En=1 Mode=1 OneShot=0 IntEnable=1 Pre=0 Size=1
write Control2=00000000 En=0 Mode=0 OneShot=0 IntEnable=0 Pre=0 Size=0
write Load2=ffffffff (Value2 set to Load2)
write Control2=000000c2 En=1 Mode=1 OneShot=0 IntEnable=0 Pre=0 Size=1
```

Interpretation:

- **Timer 1 = clockevent / tick generator.** `Load1 = 0x2710` = 10,000 cycles
  = 10 ms at 1 MHz. Final `Control1 = 0xe2`: `En=1, Mode=periodic,
  OneShot=0, IntEnable=1, Pre=1:1, Size=32-bit`.
- **Timer 2 = clocksource counter.** `Load2 = 0xffffffff`, `Control2 = 0xc2`:
  `En=1, Mode=periodic (free-run), OneShot=0, IntEnable=0, Pre=1:1,
  Size=32-bit`. It deliberately generates no interrupt.
- **Reads: only `Value2`.** `grep -c 'read Value1'` = **0**; all 50 logged
  reads are `Value2`. The kernel clocksource therefore reads
  `TIMER_VALUE2`, and it is a down-counter.

## 3. Does the register the clocksource reads advance?

**Yes, monotonically (counting down), 10,000 cycles per timer-1 tick.**

First 50 clocksource reads (all during/just after the kernel delay
calibration; read #1 is the first ever read):

```text
read Value2 #1=ffffffff
read Value2 #2=fffb450f     <- +310,000 cycles (calibration gap)
read Value2 #3=fffb1dff     <- -10,000
read Value2 #4=fffaf6ef     <- -10,000
...
read Value2 #24=fff7e9af
read Value2 #25=fff7e9af    <- repeated: no sub-tick progress
...
read Value2 #36=fff63bff
read Value2 #37=fff63bff    <- repeated
...
read Value2 #50=fff5037f
```

The repeats (#24/#25, #36/#37, #39–#42, #43–#45) are direct proof of the
**10 ms staircase**: the register does not move between timer-1 ticks.
Later reads (#51 … #4999) are not logged by design; no `#5000` line appeared,
so fewer than 5,000 clocksource reads occurred.

Periodic 250 ms snapshots also show continuous advance (sampled values):

```text
Value2=ffffb1df  Value1=00002710 Load1=00002710 Control1=000000e2 Control2=000000c2
Value2=fffccbaf
Value2=fffa5aaf
Value2=fff7e9af
Value2=fff52a8f
Value2=fff2445f   (near PROBE_UPTIME_A)
...
Value2=ffefd35f   (around PROBE_INTERRUPTS_A)
...
Value2=ffbab99f   (just before PROBE_UPTIME_B)
Value2=ffb7372f
...
Value2=ffaab40f   (last snapshot)
```

`Value1` stays pinned at `00002710` in every snapshot and is never read by
the kernel. (That is itself a latent model bug: the SP804 `TIMER_VALUE1`
should count down, but the emulator only ever assigns it from `Load1`.)

### Rate check

The snapshot `setInterval` is 250 ms, so 250,000 cycles of a true 1 MHz
counter must elapse per snapshot interval.

- Between `PROBE_UPTIME_A` and `PROBE_UPTIME_B`: ~4.0 s of wall time
  (16 snapshot intervals) vs 3.84 s of counter time → **~0.96×**.
- Over the whole run: 5.57 s of counter time over at least 6.5 s of wall
  time (26 × 250 ms) → **≤ 0.86×**.
- During early boot the snapshots move only 160,000–190,000 cycles per
  250 ms → **0.64–0.76×**.

So the counter converts to nanosecond time consistently, but **guest time
runs slow, and the slowdown varies with emulator load**: `timeout_timer1`
advances `Value2` by the fixed constant `Load1` (10,000) each time a host
`setTimeout(…, 10 ms)` fires. When the host event loop is busy (boot, the
`yes | head` workload) those callbacks arrive late, but the counter still
advances only 10,000 per callback. The counter is driven by host timer
*callback count*, not by elapsed host time.

## 4. Is the clockevent delivered?

**Yes.** `/proc/interrupts` IRQ 34 (`GIC timer`):

- A (uptime 0.93 s): **108**
- B (uptime 4.77 s): **479**
- Δ = 371 IRQs over 3.84 s = **~96.6 Hz**, matching the 383 timer-1
  callbacks counted in the same window (the difference is sampling skew
  across the `cat` of the two files).

`/proc/timer_list` reports `Clock Event Device: arm,sp804`, `mode: 2`
(periodic), `mult 2147484`, `shift 31` — exactly the 1 MHz ns→cycles
conversion (`1 ns × 2147484 / 2^31 ≈ 0.001 cycles = 1 cycle/µs`), with
`min_delta_ns 15000` (15 cycles). Timer IRQs are delivered, EOI'd, and the
tick keeps running.

## 5. Conclusion

Against the four options:

- **(a) clocksource register never advancing — REJECTED.** `Value2` advances
  monotonically and `/proc/uptime` advances 0.93 → 4.77 s.
- **(b) advancing at the wrong rate / quantization — CONFIRMED.** The
  clocksource is a 10 ms staircase (`Value2` only changes once per timer-1
  interrupt), and its rate is tied to host `setTimeout` callback cadence
  rather than real elapsed time: measured **0.64–0.96× wall**, ≤0.86×
  overall. This makes guest time slow and load-dependent but does **not**
  freeze it.
- **(c) clockevent not delivered — REJECTED.** IRQ 34 fires at ~97 Hz and
  the SP804 tick device is periodic with the correct mult/shift.
- **(d) something else — this is where the `sleep` hang lives.** The SP804
  clocksource and clockevent are both alive. The default `sleep 1` repro
  never reaches a timer wait: busybox `sleep` traps on a CP1 `mcr`
  (`MCR p1`, `ee010190`) and the emulator stops (`[state] running=false`)
  before any clocksource/clockevent behavior matters. If CP1 is no-op'd, the
  remaining suspect is the WFI/idle wake path (`wfi` sets `is_halted` and
  clears `cpsr.i`; `System.loop` then polls at `HALT_PERIOD`), not the
  SP804.

Net: KI-1's "clocksource does not advance" framing is wrong. The SP804
counter advances and the tick is delivered; the only timer-side defect is
coarse 10 ms quantization plus a load-dependent, host-`setTimeout`-driven
rate. Do not spend further effort looking for a frozen clocksource register;
the blocking failure is the CP1 exception (and, secondarily, idle wakeup).

## Instrumentation added (`js/vexpress.js`, all gated)

`DualTimer` gains `this.timer_debug` (true only when
`typeof process !== 'undefined' && process.env.HEADLESS_TIMER_DEBUG`) and
emits to stderr with an `[sp804]` prefix:

- every `Control1`/`Control2` write: raw value + decoded
  `En/Mode/OneShot/IntEnable/Pre/Size`;
- every `Load1`/`Load2` write;
- `Value1`/`Value2` reads: first 50 per timer, then every 5000th, with read
  count and returned value;
- `timeout_timer1`/`timeout_timer2`: current values plus the computed host
  delay when rescheduling;
- a ~250 ms snapshot of `Value1/Value2/Load1/Load2/Control1/Control2`.

When the env var is unset, only a single boolean test is added per traced
operation; the `setInterval` snapshot and all `process.stderr` writes do not
exist, so default/browser behavior is unchanged.
