# ADR 0014 — bare-metal UMPIRE on the Rust core (`arm-run --baremetal`)

- **Status:** accepted (Sprint 5, B17a)
- **Date:** 2026-12-06
- **Supersedes:** none
- **Related:** ADR 0013 (`arm-run` loader skeleton), B17 instruction coverage

## Context

The Rust port has a checked loader (`arm-run --check`) but no way to execute
guest code without a full vexpress machine (MMU, CP15, PL011, GIC, timers). The
freestanding UMPIRE menu client (`share/umpire-play`) is a static ARM ELF that
only needs the CPU, flat RAM, and three Linux syscalls. Running it on the Rust
core is a small, real end-to-end exercise of the instruction decoder before the
kernel boot work (B18–B19), and qemu-arm gives an independent oracle.

## Decision

Add a **bare-metal mode** rather than a partial Linux machine:

- `rust/arm-core` implements the A32 classes the client uses, including
  `SVC`, and reports it as `Trap::Syscall(imm)` **without committing state**.
- `rust/arm-run --baremetal FILE` parses ELF32 program headers itself (no
  dependencies), maps every `PT_LOAD` at `p_paddr`, zeroes `p_memsz - p_filesz`,
  sets `PC = e_entry` and `SP = 0x0020_0000` in 4 MiB of flat RAM.
- The host shim services only `read(0)`, `write(1/2)`, and `exit_group`:
  it sets `r0` to the result and resumes at `PC + 4`.
- `--input FILE` makes stdin deterministic; without it the real terminal is
  used. Nothing is printed on stdout by `arm-run` itself in this mode, so the
  transcript is directly comparable to qemu-arm.

The loader mode and `--check` remain unchanged.

## Why this shape

- **A syscall trap, not a vector table.** The client is statically linked and
  never installs a handler. Emulating SVC delivery would require mode banking,
  SPSR restoration, and a vector base that this slice does not have. Trapping to
  the host is the smallest seam that exercises the real binary.
- **Flat RAM, no devices.** The client touches no MMIO. A flat bus keeps the
  differential meaningful: any mismatch is CPU or syscall semantics, not device
  timing.
- **ELF in `arm-run`, not `arm-core`.** The core stays `no_std` and I/O-free;
  parsing and file access belong to the std CLI.
- **qemu-arm as the oracle.** `share/umpire-play` is the same binary Linux runs;
  qemu-arm's syscall results and exit status are the reference.

## Consequences

- `arm-core` gained a public `Trap::Syscall` and PC accessors
  (`pc()`/`resume_at()`); `step()` still leaves the PC at the trapped
  instruction.
- `arm-run` now builds and links a tiny syscall shim; no `libc` or `mmap` is
  needed for this mode.
- `make umpire-core` is interactive; `make umpire-core-check` is the scripted
  differential and writes `eval/umpire_core_diff.json`.
- The shim deliberately does not implement `brk`, `open`, `mmap`, or signals.
  A guest that needs them traps or receives `-ENOSYS`; that is visible and
  fixable, not silent.

## Alternatives considered

1. **Boot a minimal Linux image.** Too much of B18/B19 for one task and the
   signal would be dominated by MMU/device bugs.
2. **Skip ELF and load a raw binary.** Loses the real link addresses and BSS
   behavior; program-header parsing is ~80 lines and already pays off.
3. **Run the JS core as the host oracle for this binary.** The JS core is the
   instruction oracle for micro-programs, but qemu-arm is the syscall/Linux
   oracle and the sprint's arbitration rule.

## Artifacts

- `rust/arm-core/src/{cpu,trap}.rs`
- `rust/arm-run/src/main.rs`
- `scripts/umpire_core_diff.py`
- `scripts/armcore_diff.py` (eight new micro-programs)
- `Makefile` (`umpire-core`, `umpire-core-check`)
- `docs/results/2026-12-06-b17a-umpire-core.md`
