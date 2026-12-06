# 2026-12-05 — headless harness, Rust 9P, wasm bridge, eval suite

Provenance for the local work. Canonical status is in `../status.md`; this is
a dated record of what was done and learned.

## Starting point

Reviewed `arm-js`: a browser ES5 ARMv7-A emulator for Versatile Express that
boots Linux 3.10.29 + busybox. Discussed a Rust `no_std` → wasm port, but
agreed to start at the host boundary and move one piece at a time.

## Milestones

### 1. Headless boot

Built `misc/headless.js`: loads the unmodified core into Node via `vm`, shims
`$.get`, display, FileSystem, localStorage, and attaches UART0 to stdio.
Boots the same `Image-3.10.29` / `initramfs.cpio.lzo` / `vexpress-armjs.dtb`
to `~ #` and accepts input. See ADR 0001.

### 2. Teardown

Found `exit` kills PID 1 (`Comm: sh`) → panic → a two-instruction spin loop
(PC `0xc00a1e3c`/`0xc00a1e40`), so Node never exits. Added shutdown-marker
detection, auto-detach, TTY restore on all exit paths, and `Ctrl-]`.
`Ctrl-C` remains forwarded to the guest (raw mode).

### 3. v9fs diagnosis

`/init` runs:

```sh
/bin/mount -t 9p -o trans=virtio armjs /v9fs
```

The host only enables virtio-9p if `fsTestAvailability()` succeeds, which
requires `window.webkitStorageInfo` — removed in modern Chrome. So
`enable_virtio_9p()` is never called; `0x10015000` stays an
`UnimplementedDevice`; the guest sees magic `0`, then
`9pnet_virtio: no channels available` and mount `-ENOENT` (confirmed against
Linux 3.10 `p9_virtio_create`, which defaults `ret = -ENOENT`). Nothing was
missing from the image; `/v9fs` is an empty mountpoint. Save/restore uses a
different legacy directory (`/emulator`).

### 4. Rust 9P engine

Created `rust/arm9p` (`no_std` + `alloc`): wire codec, proto constants,
`HostFs`, and a pure `Machine::handle(frame) -> reply`. Full 9P2000.u message
set, explicit fid table, `Rerror` instead of `abort()`, real u64 offsets,
`Tflush`/`Tauth`. 11 tests. See ADR 0002.

### 5. wasm bridge and real mount

Created `rust/arm9p-wasm` (C ABI) and `misc/rust9p.js` (Node `ShareFs` +
`Rust9p` adapter), added `--9p` to the harness. Added
`misc/rust9p-selftest.js` (15 checks). See ADR 0003.

First end-to-end attempt mounted but aborted on `ls`:

```text
Catch an exception(c00b4b58): reply too long: 334 > 11
```

Root cause: Linux 9p uses a tiny reply-header descriptor plus payload
descriptors; the immediate path only wrote descriptor 1. Fixed by factoring
`Virtio9P._write_reply()` and using it for both immediate and async replies.
See ADR 0005.

Verified: mount, host→guest reads, small guest writes, create/mkdir/rename/
remove, host sync. Added `run-9p.sh` for `./share`.

### 6. Image inventory and eval

Surveyed the guest: one static busybox 1.20.2, 34 applets, empty `/lib`,
minimal `/etc` and `/dev`, no network, no RTC. `busybox --list`:
`ash cat cp cttyhack date df dmesg false free head kill ln ls mkdir more mount
mv printenv ps pstree pwd rm rmdir setsid sh sleep tail time touch true umount
uname wc yes`.

Constraints discovered:

- `$((...))` arithmetic is disabled in ash.
- `sleep 1` stops the emulator:
  `GenerateCoprocessorException(cp=1, mcr inst=ee010190, addr=0001d580)`.
- `yes | head | wc` and fork+kill work.
- ~2 KiB guest write to `/v9fs` returns `EFAULT`.
- ~10 KiB guest write corrupts tty and oopses the kernel.

Built `eval.sh` + `eval/test_boot.py` + `eval/guest_eval.sh` (stdlib
`unittest`, ADR 0004). Default suite: 3 ok, 3 skipped, 31 guest checks pass.
See `../results/2026-12-05-eval.md`.

## Lessons for future sessions

- The headless harness is the oracle; keep core changes minimal and
  intentional.
- Linux 9p virtio is scatter/gather in both directions; audit descriptor
  handling before assuming a single buffer.
- The guest shell is far more limited than a normal Linux userland; check
  `busybox --list` and the busybox config before writing guest tests.
- `sleep`/timer and large 9P writes are the current hard blockers.
