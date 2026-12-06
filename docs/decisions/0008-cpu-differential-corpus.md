# 0008 — qemu-arm differential payload corpus

**Status:** accepted (2026-12-06)

## Context

The JavaScript CPU core had no independent acceptance oracle beyond booting
Linux and busybox. That missed instruction-level defects: the payload corpus
and the UMPIRE guest client exposed wrong shift counts, `SMULL` high half,
register `ROR`, `MOVT` bit ranges, missing DSP halfword multiply/`PKH`, and a
`Number64` borrow bug.

## Decision

Use a small corpus of **freestanding static ARM binaries** in `eval/payloads/`,
built with `arm-linux-gnueabi-gcc` (`-O2 -static -nostdlib -ffreestanding`),
and compare each binary's stdout and exit status between:

- **oracle:** `qemu-arm` user mode (inside the cached Docker image), and
- **guest:** the arm-js Linux guest executing the binary from `/v9fs`.

`eval/payload_diff.py` runs both sides, prints a PASS/FAIL table, writes
`last_diff.json`, and exits non-zero on a mismatch. The corpus is extensible;
payloads are deterministic and print one labelled value per line.

## Alternatives

- Boot-level UART diff only: too coarse to localize an instruction bug.
- QEMU `vexpress-a9` system boot: needs an external DTB and a full guest image;
  heavier and less stable than user-mode payloads.
- Random instruction fuzzing against the JS core: no independent oracle.

## Consequences

- The corpus is the acceptance gate for B16–B20 (Rust core) and future CPU work.
- Docker and the `qemu-arm` toolchain are required for `make payloads`; the
  default `./eval.sh` stays Docker-free.
- Static glibc payloads remain out of scope until the guest kernel is rebuilt
  with `CONFIG_KUSER_HELPERS=y`.
- Supersections, large pages, and `SCTLR.A` alignment faults remain host-fatal
  and are not covered by the corpus yet.
