# Known issues

Reproducible defects and constraints. The default `./eval.sh` skips the
destructive ones; keep the repros here so they are not lost.

Status as of **2026-12-06**.

---

## KI-1 — `sleep` never expires / `MCR p1` on the sleep path — **resolved**

**Severity:** high. Blocked timer/scheduler evals and any guest command using
`sleep`. **Scope:** the stock 3.10.29 guest; the 3.19.8 initramfs is an EABI
BusyBox 1.38.0 build and does not take this FPA path.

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

**Still separate (now resolved):** guest time used to advance slower than wall
time because the SP804 model was driven by host `setTimeout` callback count.
That is fixed: the timer is a free-running counter derived from
`System.now_ns()`, guest time tracks wall at ~1.00x, and
`HEADLESS_DETERMINISTIC_TIME=1` provides instruction-derived virtual time.
See `results/2026-12-06-b05-free-running-clock.md`. **Workaround no longer
needed.**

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

## KI-8 — large-file seek/`tail` on `/v9fs` oopses — **resolved**

**Severity:** medium (large-file read path; was misdiagnosed as a seek bug).

**Repro (original report)**

```sh
./run-9p.sh
# in guest:
yes | head -n 500000 > /v9fs/huge.txt   # 1 MiB, succeeds
tail -n 1 /v9fs/huge.txt                # oops
```

**Observed**

```text
bad magic number for tty struct (204:64) in tty_write
...
Unable to handle kernel NULL pointer dereference at virtual address 00000028
Internal error: Oops: 7 [#1] ARM
CPU: 0 PID: 1 Comm: sh ...
pc : [<c00b80ac>]
```

The docs' `Comm: tail` / address `0x82` oops is the same failure: the console
tty struct has been overwritten, so the next tty operation faults. It is not a
seek or `readpage` bug.

**Root cause**

`VirtioVring.consume_desc` (`js/virtio.js`) wrote each used-ring element at
`used->ring[used->idx]` **without reducing `idx` modulo `QueueNum`**. The used
ring array has only `QueueNum` (256) entries; from completion 256 onward the
device wrote each `{id, len}` pair past the array into adjacent guest memory.
After ~900 9p completions those entries reached the console `tty_struct`
(observed at physical `0xd63cc0`, immediately past the queue's used ring at
`0xd62000`), overwriting its magic with a reply length (4107 = `0x100b`). The
guest then reported `bad magic ... tty`, the kref warning, and the oops.

This also explains why the failure looked like a seek problem: `tail -n 1`
does not seek on this mount (its `lseek` is not usable, so it scans forward),
and the crash only appears after enough 9p traffic. Keyboard repro without any
guest write:

```sh
# 1 MiB host file exported as /v9fs/huge.txt
wc -c /v9fs/huge.txt; wc -c /v9fs/huge.txt; tail -n 1 /v9fs/huge.txt
```

Two full reads + the tail scan issue enough completions to cross the tty; one
read + `tail` does not. A guest-written 1 MiB file followed by `wc`/`tail`
fails the same way.

**Fix**

Index the used ring by `idx % QueueNum` (and mask the stored 16-bit used idx).
Writes other than the used-ring element were already in-bounds: every Rread
reply fits its writable descriptor chain exactly, and host file contents were
always byte-correct.

**Verification**

- `node misc/virtio-usedring-test.js` — wraps 20 completions through an
  8-entry ring, asserts slot reuse, no writes past the array, and `0xffff -> 0`
  idx wrap. Fails on the old code, passes now.
- Guest: two `wc -c` plus `tail -n 1` on a host 1 MiB file, on a guest-written
  1 MiB file, and a 2 MiB single read + tail all complete (`tail` prints `y`).
- `cache=loose` and default `cache=none`, and `msize=1024` remounts, all pass.

---

## KI-4 — Upstream browser 9P and save/restore are dead

**Severity:** medium (browser feature parity). **Current workaround:** the
Rust 3.19 console serves a read-only packed `web/linux/v9fs.bin` through
`ArchiveFs`; the upstream JS appliance path and browser save/restore remain
broken.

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

## KI-5 — Stock 3.10 guest `ash` has no arithmetic expansion

**Severity:** low (constraint, not a bug). **Scope:** the stock 3.10.29
BusyBox 1.20.2 image; the 3.19.8 BusyBox 1.38.0 guest supports
`$((...))`.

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

---

## KI-9 — guest memory/undefined-instruction faults killed the emulator — **resolved**

**Severity:** high. Any user process touching an unmapped or protected address,
or executing `udf`, stopped the whole emulator (`[state] running=false`)
instead of receiving `SIGSEGV`/`SIGILL`.

**Root cause**

- `js/armv7-mmu.js` threw descriptive host exceptions for most permission
  faults (`"Permission Fault: ap2 == ..."`), first-level translation faults
  (`format == 3`), and domain faults. `System.loop` only recognises the `"PF"`
  sentinel, so these escaped the per-instruction catch and ended the CPU loop.
- `udf #0` (`cond 0111 1111 ...`) fell through to `abort_unknown_inst`, which
  throws `"UNKNOWN"`; `System.loop` maps only `"UND"` to
  `cpu.undefined_instruction()`. Thus `udf` also halted the emulator.

**Fix**

- Every normal-access MMU fault now records CP15 state (DFAR/IFAR, DFSR/IFSR)
  and throws `"PF"`: permission faults for all AP encodings (including the
  reserved `AP=100`), translation faults at first level (format 0 and 3) and
  second level (format 0), and domain faults (domain 0 and reserved domain 2).
  `System.loop` already turns a fetch `"PF"` into `prefetch_abort()` and an
  execute-time `"PF"` into `data_abort()`, so the guest kernel sees a real
  data/prefetch abort.
- `udf` is recognised in `decode()` and throws `"UND"`, taking the guest
  undefined-instruction vector (same path as the CP1/FPA fix, KI-1).
- Optional diagnostics: `HEADLESS_MMU_DEBUG=1` logs `[mmu] <kind> vaddr=...
  write=... pc=... mode=... T=...` on stderr before the abort.
- `"SUPERVISOR"` is reserved for `svc` (`call_supervisor`); it is **not** used
  for user-mode permission faults, which must abort rather than enter SVC.

**Still host-fatal (emulator limitations, not guest faults)**

- Supersections and large pages are not modelled (`walk_table`).
- Writing `SCTLR.A=1` throws `"Check unaligned access!"`, and the CPU's
  `Unaligned ld/st_*` paths throw when `check_unaligned` is set. These are
  alignment faults on real hardware; converting them would need DFAR/DFSR
  alignment status. Linux does not enable `SCTLR.A`, so they are not on the
  normal path.
- Architecturally implemented but unemulated instructions still throw
  `NOT IMPLEMENTED` and stop the loop.

**Regression:** `eval/payloads/src/13-faults.c` forks two children: one stores
to address 0, one executes `udf #0`. The parent reaps them with `wait4`, prints
raw status/signal (`0x0b` / `0x04`), prints `survived`, and exits 33. Both
qemu-arm and the guest produce identical stdout; the guest shell stays alive.

**Not an emulator bug — static armel glibc / kuser helpers**

The stock guest kernel is built with `CONFIG_KUSER_HELPERS=n`. The kuser helper
page at `0xffff0000` is therefore privileged-only and poisoned with `UDF`
instructions. Static armel glibc startup reads `__kuser_helper_version` at
`0xffff0fe0`, takes the undefined-instruction vector, and dies. This is a
kernel-build constraint, not an MMU/emulator defect (the earlier D4 note in
`results/2026-12-06-b10-payload-corpus.md` misattributed it to a permission
fault). Freestanding raw-syscall binaries remain the supported corpus style.

---

## KI-10 — `MOVT` loaded the high half incorrectly — **resolved**

**Severity:** high (silent wrong constants).

`movt` called `bitops.set_bits(reg, 16, 31, imm16)` with the bit range
reversed; `set_bits` expects `(start, end)` = `(31, 16)`. The immediate's low
bit was shifted to bit 31, so `movt r1, #0x4149` produced `0x8000` in the high
half instead of `0x4149`. Any compiler-generated `movw`/`movt` constant was
corrupt (Rust and modern GCC code); hand-written C payloads that used literal
pools hid it.

**Verification:** `eval/payloads/src/15-movt.c` (qemu-oracle) and the UMPIRE
guest client, which now matches `expected/basic.events` including
`0x48f2082f6ae60e09`.

---

## KI-11 — DSP halfword multiply / `PKH` halted the emulator — **resolved**

**Severity:** medium-high (common compiler patterns stopped the CPU loop).

`smulbb` (and the rest of the `SMULxy`/`SMLAxy`/`SMLALxy`/`SMULWy`/`SMLAWy`
family) hit `abort_not_impl("Halfword multiply and multiply-accumulate")`, and
`PKHBT`/`PKHTB` did `throw "PKH"`. Integer formatting in the Rust client uses
both, so the client stopped with
`Catch an exception(...): NOT IMPLEMENTED` / `PKH`.

**Fix:** implement the whole DSP halfword multiply family in
`js/armv7-cpu.js` (`half_mul_apply` + decode) and `pkhbt`/`pkhtb`.
`Number64.sub` was also corrected to borrow properly for `MLS` in 64-bit
division.

**Verification:** UMPIRE guest client (`misc/umpire-guest-demo.py`), payload
`14-splitmix`, and the full eval.

---

## KI-12 — JS `MULS` never sets Z for a zero product — **resolved**

**Severity:** low. Affected the JS oracle's flags for `MULS`/`MLAS` with a zero
product; no current workload branches on it.

**Symptom.** Found by the B16 differential micro-trace harness: the Rust
`arm-core` sets Z correctly for `mul r0, r1, r2` when the product is zero, but
the JS core leaves Z unchanged. The JS code compares a `Number64` object to
`0`, which is always false, so the zero test never fires.

**Root cause (two sites).** Both `mul` and `mla` in `js/armv7-cpu.js` used
`this.cpsr.z = (ret === 0) ? 1 : 0;` on the `Number64` result. `mla` had the
same defect: its product+addend result is also a `Number64`, so `MLAS` never
set Z either. (`mov_reg`'s `ret === 0` is correct: that `ret` is a plain
number.)

**Fix.** `js/armv7-cpu.js` now tests the low 32 bits (`ret.low === 0`) at both
32-bit multiply sites; the long-multiply sites keep `ret.is_zero()` because
ARM derives their Z from the full 64-bit result.
`scripts/armcore_diff.py` gained `mul_zero_flags` (MULS with a zero operand →
Z=1, N=0), `mul_low_word_zero_flags` (`0x10000 * 0x10000`: low word zero while
the high word is non-zero → Z=1 per ARM), and `mla_zero_flags` (MLAS whose
product+addend is zero → Z=1), so the differential corpus is 15/15 against the
JS oracle. `docs/fork-delta.md` and
`scripts/check_fork_delta.py` record both patches with those programs as the
covering artifacts.

**Repro.** `make arm-core-diff` (15/15). Before the fix the zero-product and
low-word-zero programs diverge on CPSR.Z; after it they match.


---

## KI-13 — Clean clones cannot resolve the local crate patches — **resolved**

**Severity:** high (fresh-clone build and the CI boot gate).

**Observed.** On GitHub Actions and in any fresh checkout, the boot gate stops
during Cargo resolution:

```text
error: patch location `.../ldlt-arm-core` does not contain packages matching `ldlt-arm-core`
```

**Cause.** `rust/arm-run/Cargo.toml` and `rust/arm-linux-wasm/Cargo.toml`
patch `crates-io` to sibling checkouts outside the repository
(`../../../ldlt-arm-core`, `ldlt-gles`, `ldlt-gpu-*`). They exist only on the
development machine. The 3.19 fixes (ARMv7 ID registers and barrier option
nibbles) are not in the published `ldlt-arm-core` 0.1.1, and the local GPU
crates differ from their published 0.1.0s. The Pages deploy is unaffected
(it uses committed `web/` artifacts), but `make rust-boot-check` cannot build
in CI.

**Workaround (historical).** Develop with the sibling checkouts present.

**Resolution.** `ldlt-arm-core` 0.1.2 was published on 2026-12-12 with the
ARMv7 ID-register and barrier-option fixes. The `[patch.crates-io]` blocks
were removed from `rust/arm-run`, `rust/arm-linux-wasm`, and
`rust/game-guest`; the locks now resolve `ldlt-arm-core` 0.1.2 and the
published `ldlt-gles`/`ldlt-gpu-*` 0.1.0 crates. Verified:
`make rust-boot-check`, `make linux-3.19-check`, `make linux-wasm-check`,
`make gpu-selftest`, `make gpu-frame-check` (hash `0x09bf7db223e17525`), and
`make arm-core-diff` (22/22) all pass without the sibling paths.

---

## KI-14 — 4.19 `v7_invalidate_l1` uses unmodelled `DCISW`

**Severity:** medium (4.19 boot only; no effect on 3.10/3.19).

**Observed.** The first 4.19 boot traps at
`MCR p15, 0, r5, c7, c6, 2` (`DCISW`, set/way invalidate) in
`v7_invalidate_l1()`, which 4.19 calls unconditionally from `__v7_setup`.

**Cause.** `ldlt-arm-core` 0.1.2 models cache maintenance by MVA
(`DCIMVAC`/`DCCMVAC`/`DCCMVAU`/`DCCIMVAC`) but not the set/way forms
(`DCISW`/`DCCSW`/`DCCISW`). 3.19 used `v7_flush_dcache_louis()`, which returns
immediately because `CLIDR` reads zero.

**Workaround.** `misc/linux-4.19/build-in-container.sh` patches the extracted
`arch/arm/mm/cache-v7.S` so `v7_invalidate_l1` is an immediate `ret lr`; the
emulator has no cache to invalidate. The committed kernel tarball is
unchanged; the patch is applied only in the build container.

**Fix.** Add the set/way maintenance encodings to `ldlt-arm-core` (a no-op is
sufficient for this memory model), then drop the build patch.
