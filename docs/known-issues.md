# Known issues

Reproducible defects and constraints. The default `./eval.sh` skips the
destructive ones; keep the repros here so they are not lost.

Status as of **2026-12-05**.

---

## KI-1 — `sleep` never expires / `MCR p1` on the sleep path — **blocked**

**Severity:** high. Blocks timer/scheduler evals and any guest command using
`sleep`.

**Repro**

```sh
node misc/headless.js
# wait for ~ #
sleep 1
```

**Observed**

Before the CP1 experiment:

```text
Catch an exception(0001d580): GenerateCoprocessorException(cp=1, mcr inst=ee010190, addr=0001d580)
[state] booted=true running=false
```

The instruction decodes as `mcr p1, #0, r0, c1, c0, #4`. CP1 is not
architecturally defined on ARMv7; only CP15 is accepted.

**What was tried**

- Treating CP1 accesses as no-ops removed the exception, but `sleep` still
  never returned. The CPU idled at `cpu_v7_do_idle+8` (`0xc0015b08`).
- Instrumented the SP804: timer IRQs were delivered and EOI'd about 6,500
  times in an 18 s window (~100 Hz). So the GIC/IRQ path is alive.
- The SP804 `TIMCLK` was 100 kHz; the DTB clock is 1 MHz. Corrected to
  1 MHz (`js/vexpress.js`). Guest `date` now tracks wall time much better, but
  `sleep 1` still never expires.
- CP1 no-op was reverted; the truthful exception is preserved.

**Likely next hypotheses**

1. Clockevent/clocksource conversion: `clockevents`/`clocksource` math or the
   SP804 down-counter semantics (`Value2` updates, wrap) produce a monotonic
   clock that does not advance as the kernel expects.
2. A 64-bit multiply/divide instruction used by `clocksource_cyc2ns` is
   mis-emulated.
3. WFI wakeup semantics: `wfi` clears `cpsr.i` and sets `is_halted`; the IRQ
   may be taken, but timer/hrtimer state is not advanced correctly.

**Workaround:** avoid `sleep`; use `yes | head -n N` for delays/workloads.
See `results/2026-12-05-b05-blocked.md` for the full evidence.

---

## KI-2 — ~2 KiB guest write to `/v9fs` returned `EFAULT` — **resolved**

**Resolution:** fixed by correct virtio descriptor-chain handling.
`VirtioVring.get_desc` had `flags`/`next` swapped (spec: flags at offset 12,
next at 14), requests were read only from descriptor 0, and replies always
started at descriptor 1. Linux's 9p virtio uses zero-copy chains: TWRITE
carries the 23-byte header in descriptor 0 and the payload in following
*readable* descriptors, while the writable reply header comes later.

`js/virtio.js` now:

- uses the correct descriptor layout,
- walks the chain,
- gathers the full readable request (using the TWRITE `count` at offset 19 and
  patching the 9P `size` field),
- writes replies across the writable chain and follows `next`.

**Verification:** guest writes of 2 KiB (2,000 bytes), 10 KiB (10,000 bytes),
and 1 MiB (1,000,000 bytes) produce byte-correct host files; 37/37 guest eval
checks pass.

---

## KI-3 — ~10 KiB guest write corrupted tty and oopsed the kernel — **resolved**

**Resolution:** same root cause as KI-2. The old code wrote RWRITE replies into
the TWRITE payload descriptors, corrupting guest memory.

**Verification:** `yes | head -n 5000 > /v9fs/big.txt` (10 KiB) and
`yes | head -n 500000 > /v9fs/huge.txt` (1 MiB) both complete; host contents
and sizes match; no tty corruption or oops.

---

## KI-8 — large-file seek/`tail` on `/v9fs` oopses — **open**

**Severity:** medium (large-file seek/read path).

**Repro**

```sh
./run-9p.sh
# in guest:
yes | head -n 500000 > /v9fs/huge.txt   # 1 MiB, succeeds
tail -n 1 /v9fs/huge.txt                # oops
```

**Observed**

```text
Unable to handle kernel NULL pointer dereference at virtual address 00000082
Internal error: Oops: 7 [#1] ARM
CPU: 0 PID: 25 Comm: tail ...
pc : [<c00b5dd0>]    lr : [<c00bd4bc>]
```

Sequential full reads (`wc -c`, `wc -l`) and `head -n 1` on a 10 KiB file
work. `tail` on a 1 MiB file triggers the oops, likely in the v9fs
readpage/seek path or an Rread scatter edge case.

**Workaround:** avoid `tail`/large seeks on large `/v9fs` files in default
evals. Documented skip: `test_large_9p_seek`.

---

## KI-4 — Browser 9P and save/restore are dead

**Severity:** medium (browser feature parity).

**Cause**

`arm-js.html` only calls `system.enable_virtio_9p()` when
`fsTestAvailability()` succeeds. `js/filesystem.js` checks
`window.webkitStorageInfo`, which modern Chrome removed (announced for M106).
So the virtio device stays `UnimplementedDevice`, the guest sees magic `0`,
and `mount -t 9p ... armjs /v9fs` fails with `no channels available` /
`No such file or directory`.

Save/restore uses the same legacy File System API (`/emulator`), so it is
also dead.

**Workaround:** headless Node `--9p` share works. The browser needs an OPFS
(or File System Access API) backend.

---

## KI-5 — Guest `ash` has no arithmetic expansion

**Severity:** low (constraint, not a bug).

**Observed**

```text
/bin/sh: syntax error: you disabled math support for $((arith)) syntax
```

The busybox build (`misc/busybox-1.20.2.config`) disables shell math. Guest
test scripts must use applets and `[ ]` numeric tests; no counters, `seq`,
`expr`, `awk`, etc.

**Workaround:** generate data with `yes | head`, compare with `[ "$n" -eq N ]`,
and keep loops over literal lists.

---

## KI-6 — No RTC / date starts at 1970

**Severity:** low (cosmetic/constraint).

`date` starts at `Thu Jan 1 00:00:0N UTC 1970` and advances from boot. No RTC
is emulated. The SP804 TIMCLK correction makes guest time track wall time much
better, but calendar time still starts at the epoch.

---

## KI-7 — Fixed 9P stat mode (no exec bit) — **resolved**

**Resolution:** `Meta` now carries host permission bits; `HostFs` returns them;
`build_stat` uses `meta.mode` (dirs `DMDIR | mode`, files `mode`), defaulting to
`0755`/`0644` when the host reports 0. The Node `ShareFs` sends `statSync().mode
& 0o7777`.

**Verification:** a host script `exec.sh` (`#!/bin/sh`, mode 0755) is executed
directly from `/v9fs` in the guest eval (`p9_exec PASS`). Static ARM binaries
can now be run from `/v9fs` as well (B10).
