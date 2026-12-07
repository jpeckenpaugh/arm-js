# 0013 — `arm-run` loader skeleton: validate images now, boot later

**Status:** accepted (2026-12-06)
**Turn:** Sprint 4.5 / preconditions for the Rust boot
**Related:** ADR 0012 (`arm-core` skeleton), ADR 0009 (reproducible gate),
`docs/reviews/2026-12-06-arm-js-review-synthesis.md`

## Context

B16 landed a `no_std` A32 micro-core and a JS-oracle differential, but the Rust
side had no way to name the actual boot inputs. Before B17–B19 port the wider
CPU, MMU/CP15, and devices, the loader seam must exist and be checked in CI so a
missing, truncated, misplaced, or overlapping blob fails loudly instead of
surfacing halfway through a multi-turn CPU port.

The stock vexpress layout is already fixed by `misc/headless.js` and the JS
harness:

```text
vexpress-armjs.dtb   0x00000100
Image-3.10.29        0x00008000   (raw ARM Image; entry = load address)
initramfs.cpio.lzo   0x00800000
```

## Decision

### 1. A separate std crate, not more `arm-core`

`rust/arm-run` is a standalone std binary with a path dependency on `arm-core`.
The core stays `no_std`, pure, and I/O-free; loading files is a host concern.
The crate also contains a small bytes-backed `SparseBus` implementing
`arm_core::Bus`, so B17's CPU can run against loaded memory without a new
interface.

### 2. The loader validates; it does not boot

- `--check` reads all three blobs from `--root DIR` (default `.`), rejects
  empty files, out-of-range loads, and overlapping regions, and requires the
  big-endian DTB magic `0xd00dfeed` **at the load address** (`0x100`), not just
  in the file.
- It prints the load address, size, end address, and total bytes for each blob,
  plus the image entry/load address and first instruction word.
- `--check` exits 0. Default mode prints the same summary and then exits with
  `EXIT_NOT_PORTED` (`3`) after saying that CPU/MMU/devices are not ported
  (B17–B19). It never prints a prompt or otherwise fakes a boot.
- Usage/load/validation errors exit `2`.

### 3. Gate wiring

- `make arm-run-check` runs `cargo run --quiet --manifest-path
  rust/arm-run/Cargo.toml -- --check` (~0.2 s warm).
- It is a prerequisite of `make ci-local` (Docker-free). `make fast` is left
  unchanged apart from already depending on `arm-core-test`.
- The qemu payload lane is promoted separately: `make payload-gate` runs all 15
  payloads and is required in CI on push; `make cpu-gate` remains the fast local
  subset in `make check`.

## Consequences

- **It is not evidence of a boot.** The loader proves the three inputs exist,
  are placed where the machine expects them, do not collide, and carry the DTB
  magic. It says nothing about instruction coverage, MMU translation, device
  models, or the kernel's entry path.
- **`SparseBus` is deliberately minimal.** It is RAM only: no MMIO, no
  permissions, no alignment policy, and no banked/exception state. B19 replaces
  or extends it with a vexpress-like bus.
- **Raw `Image` has no header.** The entry is reported as the documented load
  address (`0x8000`); the first word (`0xeb00288e`, a branch) is shown so a
  future zImage/uImage wrapper cannot be silently mistaken for a raw Image.
- **Next:** B17 widens `arm-core` and runs loaded words through `SparseBus`;
  B18 adds CP15/MMU; B19 adds devices and the actual boot gate.
