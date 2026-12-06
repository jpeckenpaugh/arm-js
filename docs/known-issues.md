# Known issues

Reproducible defects and constraints. The default `./eval.sh` skips the
destructive ones; keep the repros here so they are not lost.

Status as of **2026-12-06**.

---

## KI-1 — `sleep` never expires / `MCR p1` on the sleep path — **resolved**

**Severity:** high. Blocked timer/scheduler evals and any guest command using
`sleep`.

**Root cause (two independent bugs)**

1. **CP1 is FPA, not garbage.** The guest busybox is a soft-float/FPA build
   (upstream's `busybox-1.20.2.config` has `CONFIG_FEATURE_FLOAT_SLEEP=y`), so
   its double arithmetic uses FPA coprocessor 1/2 instructions. The kernel
   supplies `CONFIG_FPE_NWFPE=y` and prints
   `NetWinder Floating Point Emulator V0.97 (double precision)`. On real
   hardware those instructions trap as undefined and the kernel's NWFPE
   emulates them. arm-js instead threw a host JS exception from `mcr_a1`/
   `mrc_a1` for any cp != 15, which killed `System.loop`.
2. **`ldrt_a1` did not write back the post-indexed base.** `nwfpe_enter`'s
   look-ahead loop uses `ldrt r6, [r5], #4` (`.Lx1` in
   `arch/arm/nwfpe/entry.S`). Because the emulator dropped the writeback, `r5`
   never advanced; NWFPE re-emulated the same FPA instruction forever. That is
   why merely silencing CP1 left the CPU spinning (not idling) in
   `nwfpe_enter`/`emulate`.

**Fix**

- `mcr_a1`/`mrc_a1` now throw `"UND"` for unimplemented coprocessors and
  `System.loop`'s execute-time catch calls `cpu.undefined_instruction()`,
  taking the guest's undefined-instruction vector (same path CDP/LDC already
  used). This lets NWFPE emulate FPA and skip the instruction.
- `ldrt_a1` now implements P/U/W semantics: pre/post indexing, add/subtract,
  and writeback, matching `ldr_imm`.

**Evidence**

- On-disk `/bin/busybox` at VA `0x1d580` really contains
  `ee010190` (`MCR p1, #0, r0, c1, c0, #4`); guest memory at that address
  matched the file byte-for-byte, with `T=0`, `mode=USR`. The instruction was
  not a misdecode, wrong T state, or bad fetch.
- It is `FLT_CODE` (`0xee010190 & 0x0e000010 == 0x0e000010`): integer→double
  conversion in `sleep_main`'s `duration += xatoul_sfx(...)`.
- After the fix `sleep 1`, `sleep 0.2`, `sleep 1s`, and `sleep 2` all return;
  `echo AFTER; date` runs and the emulator stays running.

**Verification:** `eval/guest_eval.sh` now runs `sleep 1` (`RESULT sleep
PASS`), and `test_boot.py` expects it. `./eval.sh --fast` stays green.

**Still separate:** guest time advances slower than wall time because the
SP804 model is driven by host `setTimeout` callback count (see
`results/2026-12-06-b05-timer-probe.md`). That affects sleep duration scaling,
not whether sleep returns. **Workaround no longer needed.**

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
