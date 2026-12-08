# Rust core boots Linux 3.10 to a guest shell (2026-12-08)

**Milestone:** P0 of the Rust boot SOW —
[`../sprints/2026-12-08-rust-linux-boot-sow.md`](../sprints/2026-12-08-rust-linux-boot-sow.md).

The stock `Image-3.10.29` + `initramfs.cpio.lzo` + `vexpress-armjs.dtb` now
boot on `rust/arm-core` + `rust/arm-devs` + `rust/arm-run`, with no JavaScript
CPU/MMU/device path involved. The guest reaches the busybox prompt `~ #`, and
a command typed on stdin is echoed back.

## Commands

```sh
# Interactive (release build; Ctrl-] to detach)
make rust-boot

# Non-interactive P0 gate: boot, send `echo RUST_BOOT_OK`, require it back
make rust-boot-check

# P1: mount a host share at /v9fs and read/write it
make rust-9p-check

# P1: run the full 46-check guest eval on the Rust appliance
make rust-eval

# Boot with a real share (tag `armjs`)
make rust-boot RUST_BOOT_ARGS="--9p ./share"

# Stop as soon as the prompt appears (scripted boot-time measurement)
make rust-boot RUST_BOOT_ARGS="--stop-at-shell"

# Just the devices / core / native host FS
make arm-devs-test arm9p-native-test arm-core-test arm-core-diff
```

## Evidence

`make rust-boot RUST_BOOT_ARGS="--stop-at-shell"`:

```text
arm-run: boot loaded dtb       0x00000100        3771 bytes
arm-run: boot loaded image     0x00008000     1701248 bytes
arm-run: boot loaded initramfs 0x00800000      135433 bytes
arm-run: boot starting at pc 0x00008000 (r1=2272, dtb=0x00000100, 20000000 steps max, deterministic)
...
console [ttyAMA0] enabled, bootconsole disabled
Switching to clocksource arm,sp804
Unpacking initramfs...
NetWinder Floating Point Emulator V0.97 (double precision)
9p: Installing v9fs 9p2000 file system support
TCP: cubic registered
Mounting procfs
Mounting v9fs at /v9fs
9pnet_virtio: no channels available
mount: mounting armjs on /v9fs failed: No such file or directory
~ #
arm-run: guest shell reached
```

- Steps to prompt: **13,995,356**
- PC at prompt: `0x000d1648` (kernel virtual `0xc00d1648`)
- CPSR: `0x60000093` (SVC mode)
- Traps: `svc=115 irq=1179 undefined=21 data_abort=76 prefetch_abort=160`
- The 21 undefined instructions are the same busybox VFP/coprocessor probe the
  JS oracle sees (PC `0x000335bc`, `STC`/`LDC` p2); they become guest SIGILLs.

Repeatability: two consecutive `--stop-at-shell` runs produced **byte-identical
stdout and stderr** and the same step count.

Interactive input: `make rust-boot-check` reaches `~ #`, writes
`echo RUST_BOOT_OK`, and requires the marker back. It exits 0. A bare `exit`
is intercepted host-side and detaches cleanly (exit 0) before it can kill PID 1,
so the guest does not print a kernel panic.

## P1 — Rust virtio-9p and the guest suite

`make rust-9p-check` boots with a temporary host share, lists it, reads a host
file, creates a directory, writes a file from the guest, reads it back, and
verifies the bytes on the host. `make rust-eval` then runs the **same**
`eval/guest_eval.sh` the JS boot suite uses:

```text
rust-eval: 46/46 guest checks passed, /v9fs host sync ok (3.2s)
```

The 46 checks include `sleep` (the FPA/NWFPE path — userspace `MCR p1` is now
vectored to the guest UND handler instead of stopping the emulator), pipes,
fork/exec, 2 KiB/10 KiB `/v9fs` writes, host-script execution with mode bits,
rename/remove/append, and shell constructs. The only difference from the JS
appliance is that the whole run takes seconds and uses no JavaScript.

## Performance

The boot-to-prompt run takes **~0.39 s** (release, `--stop-at-shell`) on this
machine, versus ~3.9 s for the JS census boot. Sampling devices/IRQs every 64
instructions and skipping the UART marker scan when no bytes were produced
removed the per-instruction overhead; `lto = "thin"` + `codegen-units = 1` on
the `arm-run` release profile covers the cross-crate hot path.

## What landed

| Area | Change |
|---|---|
| `rust/arm-core` | CPU modes/banking/SPSR, exception entry/return, `MRS`/`MSR`, `CPS`, `SWP`, exclusives, saturating/DSP, `UXTAx`, `LDRT/STRT`, user/exception `LDM/STM`, `PLD`, barriers, `BKPT`; **CP15 + short-descriptor MMU** (`mmu.rs`) with sections/small pages, domains, AP, faults (`DFSR/DFAR/IFSR/IFAR`), high vectors |
| `rust/arm-devs` | New `no_std` VExpress machine: PL011, GIC-400, SP804 dual timer, sysregs, sysctl, 20 MiB RAM, full `Bus` routing; **legacy virtio-9p** device (magic `virt`, v1, device 9, IRQ 47, scatter/gather, used-ring wrap) |
| `rust/arm9p-native` | New std `StdHostFs` over a host directory with id/path tables, containment (`../`, symlink escapes), read/write/rename/remove/truncate/modes |
| `rust/arm-run` | `--boot` mode: blob loader, deterministic 1 µs/instruction time, batched device tick, GIC IRQ vectoring, guest SVC/UND/abort delivery, UART stdio, stdin line handling (`exit` detaches), `--9p DIR` |
| Bus | Native `read_u16`/`write_u16` so halfword MMIO is one device access (fixes UART NUL interleaving) |
| Eval | `make arm-devs-test`, `arm9p-native-test`, `rust-boot`, `rust-boot-check`, `rust-9p-check`, `rust-eval`; CI runs core/device/9P tests and both Rust boot gates |
| Census | `make instruction-census` + `../results/2026-12-08-rust-boot-instruction-census.md` |

## Verification

- `cargo test --manifest-path rust/arm-core/Cargo.toml`: **51 + 18 tests pass**
- `cargo test --manifest-path rust/arm-devs/Cargo.toml`: **25 tests pass**
- `cargo test --manifest-path rust/arm9p/Cargo.toml`: **11 + 4 tests pass**
- `cargo test --manifest-path rust/arm9p-native/Cargo.toml`: **8 tests pass**
- `python3 scripts/armcore_diff.py`: **22/22** (MMU off stays identity)
- `./eval.sh --fast`: passes
- `make arm-run-check`: passes
- `make rust-boot-check`: passes (prompt + marker echo)
- `make rust-9p-check`: passes (mount, read, write, host sync)
- `make rust-eval`: **46/46** guest checks on the Rust appliance

## Known limits / next

- **P2 differential parity** is not claimed yet: the 15-payload qemu corpus has
  not been run on the Rust appliance, and normalized JS-vs-Rust trace parity
  has not been published. The JS core remains the oracle.
- **P3 performance** is not formally benchmarked; the release boot is ~0.4 s
  to prompt on this machine.
- Idle time still burns host instructions because WFI/WFE are not modelled
  (the guest idle loop uses a CP15 WFI write treated as a no-op). A future
  slice can halt/fast-forward to the next timer deadline.
- One stray NUL byte appears in the console stream just before
  `Freeing unused kernel memory`; it is cosmetic and deterministic.
