# Known issues

Reproducible defects and constraints discovered during the headless/9P work.
The default `./eval.sh` skips the destructive ones; keep the repros here so
they are not lost.

---

## KI-1 — `sleep` hits `MCR p1` and stops the emulator

**Severity:** high. Blocks timer/scheduler evals and any guest command using
`sleep`.

**Repro**

```sh
node misc/headless.js
# wait for ~ #
sleep 1
```

**Observed**

```text
Catch an exception(0001d580): GenerateCoprocessorException(cp=1, mcr inst=ee010190, addr=0001d580)
[state] booted=true running=false
```

The instruction decodes as `mcr p1, 0, r0, c1, c0, 4` (CP1 is not a standard
ARMv7 coprocessor). Only CP15 is accepted.

**Where**

- `js/armv7-cpu.js`: `coproc_accepted()` returns `cp == 15`.
- `mcr_a1()` / `mrc_a1()` throw `GenerateCoprocessorException(...)`.

**Hypotheses**

1. The instruction is a misdecode (e.g. Thumb state, or a SWP/VFP encoding)
   rather than a real CP1 access.
2. Memory/instruction fetch corruption changed a CP15 instruction into CP1.
3. The kernel expects an implementation-defined CP1 operation that should be
   a no-op on this platform.

**Next investigation**

- Log CPSR `T` bit and surrounding instructions at the failure PC; compare
  with QEMU or a disassembler.
- Check whether `sleep` reaches the same PC under the original browser build.
- If it is a misdecoded Thumb/SWP path, fix decode, not the exception.

**Workaround:** avoid `sleep`; use `yes | head -n N` for delays/workloads.

---

## KI-2 — ~2 KiB guest write to `/v9fs` returns `EFAULT`

**Severity:** high. Blocks moderate/large guest→host writes and file
benchmarks.

**Repro**

```sh
./run-9p.sh
# in guest:
yes | head -n 1000 > /v9fs/med.txt
wc -c < /v9fs/med.txt
```

**Observed**

```text
head: standard output: Bad address
0
```

Small writes work: `echo hello-armjs > /v9fs/guest.txt` succeeds.

**Hypotheses**

- A `copy_from_user` / page-fault path fails when the user buffer spans or
  exceeds one page.
- The virtio request is scatter/gather: `Virtio9P.receive_request` reads only
  descriptor 0 (`desc.addr`/`desc.len`), so only part of the TWRITE payload is
  seen by the server. This would corrupt data, though EFAULT suggests the
  kernel-side copy failed first.
- `msize`/descriptor sizing mismatch for writes.

**Next investigation**

- Instrument `Virtio9P.receive_request` to log descriptor chain fields and
  request `size` vs `desc.len` for TWRITE.
- Try smaller sizes (64 B, 256 B, 512 B, 1 KiB) to find the threshold.
- Test `cat /tmp/a > /v9fs/x` vs `head > /v9fs/x` to distinguish buffer
  size/alignment from `head`-specific behavior.

**Workaround:** keep guest writes small in default tests; cover 9P with
host→guest reads and small appends.

---

## KI-3 — ~10 KiB guest write corrupts tty and oopses the kernel

**Severity:** critical (memory corruption).

**Repro**

```sh
./run-9p.sh
# in guest:
yes | head -n 5000 > /v9fs/big.txt
```

**Observed**

```text
bad magic number for tty struct (204:64) in tty_write
Unable to handle kernel NULL pointer dereference at virtual address 00000021
Internal error: Oops: 7 [#1] ARM
CPU: 0 PID: 44 Comm: head ...
Fixing recursive fault but reboot is needed!
```

`204:64` is `ttyAMA0`. This looks like guest memory being overwritten, not a
simple 9P error.

**Next investigation**

- Fix KI-2 first; the same path is likely involved.
- Audit `Virtio9P._write_reply()`: it walks descriptors 1,2,3… without
  following the `next` chain and without checking total writable capacity. A
  reply larger than the chain could write into unrelated guest memory.
- Verify total reply length against the chain’s writable byte count before
  writing.

**Workaround:** do not perform large guest writes; documented skip in eval.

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

`date` returns `Thu Jan 1 00:00:0N UTC 1970`, advancing from boot. No RTC is
emulated. Do not build evals that assume wall-clock calendar time.

---

## KI-7 — Fixed 9P stat mode (no exec bit)

**Severity:** low/medium (blocks running compiled payloads from `/v9fs`).

Both the JS and Rust stat paths hard-code file mode `0644` (dirs
`DMDIR|0755`). A static ARM test binary copied into `./share` will not be
executable from `/v9fs`. Options: add host mode bits to `HostFs`/`build_stat`,
or rebuild the initramfs with the payloads, or invoke non-executable scripts
with `sh /v9fs/script`.
