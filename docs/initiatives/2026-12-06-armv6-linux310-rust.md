# Initiative: Rust ARMv6Z + Linux 3.10 armel with no_std side-cars

**Status:** proposed dimensional-reduction spike. No implementation committed.
**Date:** 2026-12-06
**Related:** [`frontier/README.md`](../frontier/README.md),
[`research/2026-12-06-wasm-fb-time-model.md`](../research/2026-12-06-wasm-fb-time-model.md),
[`research/2026-12-06-entangled-time-random.md`](../research/2026-12-06-entangled-time-random.md),
[`research/2026-12-06-output-parity-python-rust.md`](../research/2026-12-06-output-parity-python-rust.md).

## One-line description

Build a Rust `no_std` ARMv6Z emulator that boots a **rebuilt Linux 3.10.29
armel** guest on a **RealView PB1176 / ARM1176JZF-S** target, using small
`no_std` **side-car state machines** for services that would otherwise pull in
`std` or an ambient host OS — primarily clock/time, console, loader/ATAGS, and
trace.

## Why this reduction

The current arm-js experiment is ARMv7-A + Versatile Express with Linux
3.10.29 and 3.19.8; this proposal keeps the 3.10 era for the ARMv6 target.
This initiative holds the **kernel version/era** and the **peripheral
families** (PL011 UART, SP804 timer, GIC) nearly constant while changing the
**CPU/ISA**, **MMU**, **board memory map**, and **boot protocol**. That isolates
the part the Rust port actually has to get right: ARMv6 CPU/MMU/CP15 behavior.

“Same Linux 3.10” means **same source/version**, not the same binary. The
existing `Image-3.10.29` is an ARMv7 kernel and cannot run on ARMv6. The kernel
is rebuilt for ARMv6/PB1176, and the userland is rebuilt for armel
(soft-float).

| Axis | Current arm-js | This initiative |
|---|---|---|
| Kernel version/era | 3.10.29 | **3.10.29** (same source era) |
| Kernel binary/config | Versatile Express, ARMv7 | **PB1176/ARM1176, ARMv6** |
| Peripheral families | PL011, SP804, GIC | **PL011, SP804, GIC** (different board map) |
| CPU | ARMv7-A (Cortex-A9 class) | **ARMv6Z / ARM1176JZF-S** |
| Cores | single | single |
| Userland | busybox, ARMv7 | **busybox, armel/soft-float** |
| Boot protocol | zImage + DTB + initrd | **ATAGS/board file** (3.10 RealView has no DT) |
| MMU | ARMv7 short-descriptor | **ARMv6 short-descriptor + domains** |
| VFP | present/possible | optional; armel can use `CONFIG_VFP=n` |
| Devices | minimal | minimal (UART, timer, GIC, RAM) |

## Target

- **CPU:** ARM1176JZF-S class, ARMv6Z, single core.
- **Board:** RealView PB1176.
  - Linux 3.10 `realview_defconfig` includes `ARCH_REALVIEW`,
    `MACH_REALVIEW_EB`, `MACH_REALVIEW_PB1176`, `AEABI`, `VFP`.
  - `MACH_REALVIEW_PB1176` selects `CPU_V6` and `ARM_GIC`.
  - 3.10’s DTS Makefile has no RealView DTBs, so PB1176 is an
    **ATAGS/board-file** target.
- **Kernel:** Linux 3.10.29, minimal config, initramfs built in, no SMP, no
  modules, no PCI/USB/MMC/network, PL011 console, SP804 clocksource/clockevent.
- **Userland:** armel/soft-float busybox; same shell scripts/tests as arm-js
  where possible.
- **Emulator:** Rust `#![no_std]`, single-threaded, deterministic state
  machine.

Precondition: establish a **reference boot** of PB1176 + 3.10 armel (QEMU
`realview`/PB1176 if it matches, or real hardware) before writing the Rust
core. If no usable reference exists, use the fallback gate below.

## Architecture

```text
host adapter (CLI / wasm / eval harness)
  ├── arm-core (no_std)
  │     CPU v6, CP15, MMU v6, traps, bus
  ├── platform-realview (no_std)
  │     PL011 UART, SP804 timer, GIC, RAM, system controller
  └── side-cars (no_std state machines)
        clock/time   Start + ticks, timer deadlines, WFI fast-forward
        console      UART TX/RX queues, terminal bridge
        loader       kernel/initrd/ATAGS staging, input digests
        trace        timer/IRQ/exception/UART event log
        entropy      later: stream-keyed PRF, replay/independent
        storage/9P   later: host-backed, deterministic queues
```

### Principles

- The CPU core is pure: no `std`, no ambient clock, no ambient I/O.
- Side-cars are **state machines with mailboxes**, driven by the host; they are
  not blocking services.
- Time is an explicit input: `Start` + monotonic ticks. Wall-clock pacing is a
  host adapter concern, not guest time.
- Randomness, when added, is a stream-keyed service (replay vs independent),
  not an ambient RNG.
- Every side-car has a deterministic trace and unit tests.

Start narrow: **clock, console, loader/trace**. Add entropy and storage only
when the boot path demands them. A side-car that exists before its requirement
is a second system to debug.

## Work plan

### M0 — Reference boot (decision gate)

- Build 3.10.29 armel for PB1176 with `realview_defconfig` +
  `MACH_REALVIEW_PB1176`, `CPU_V6`, `AEABI`, `VFP=n`.
- Boot the reference (QEMU `realview`/PB1176 or hardware) with a minimal armel
  initramfs to `~ #`; capture UART, `uname -a`, `/proc/cpuinfo`, shell session.
- **Gate:** a reproducible golden output exists. If not, choose a fallback.

### M1 — ARMv6 core skeleton

- `arm-core` no_std: bus/trap traits, CPU state, ARMv6 decode for the boot path,
  basic CP15.
- Acceptance: micro-program traces and ARMv6 instruction tests against a
  reference disassembler/oracle; no boot yet.

### M2 — MMU/CP15 and exceptions

- ARMv6 short-descriptor page tables, domains, faults, cache/TLB maintenance,
  exception entry/return.
- Acceptance: synthetic page-table/fault tests; instruction traces match the
  reference where comparable.

### M3 — PB1176 platform + ATAGS boot

- PL011, SP804, GIC, RAM, system controller; ATAGS construction and machine
  type; load kernel/initrd.
- Acceptance: early console output; boot progresses into the kernel.

### M4 — Side-cars and boot to shell

- Clock side-car: SP804 load/control → `deadline_cycles`; WFI fast-forward;
  timer IRQ delivery. Console/loader/trace.
- Acceptance: reaches `~ #`; `uname -a` shows `armv6l`/3.10.29; `sleep 1`
  works under the virtual clock.

### M5 — Output parity and hardening

- Normalize and diff UART boot traces against the reference; run shell tests
  from arm-js; add negative controls; add entropy/storage side-cars only if
  needed.
- Acceptance: first-divergence tooling; timer/IRQ trace matches; documented
  gaps.

## Validation matrix

| Probe | Working criterion |
|---|---|
| Reference PB1176/3.10 armel boot | golden UART + `uname -a` (`armv6l`) |
| Rust boot | normalized UART reaches `~ #` |
| CPU/ISA tests | ARMv6 decode/CP15/MMU traces match oracle |
| Timer | `sleep 1` returns under virtual time; IRQ at expected deadline |
| WFI | halted time advances to the next deadline deterministically |
| Side-cars | unit tests for clock, console, ATAGS, trace |
| Negative controls | perturbing timer/mask/page-table bit is detected |
| Shell workloads | same outputs as reference for selected commands |
| Entropy (later) | replay stream same; independent stream distinct |

## Risks and blockers

- **Reference availability (verified 2026-12-06, QEMU 10.0):** there is no
  PB1176 machine. `realview-eb` is ARM926EJ-S, `realview-eb-mpcore` is
  ARM11MPCore, and `realview-pb-a8`/`realview-pbx-a9` are ARMv7; only
  `raspi0`/`raspi1ap` are ARM1176. M0 needs real PB1176 hardware or the
  documented raspi0 re-scope. This is the top decision risk.
- **ARMv6 MMU/CP15:** different from ARMv7; the main porting effort.
- **ATAGS/board file:** 3.10 RealView has no DT; the boot protocol is a new
  surface compared with arm-js’s DTB.
- **Old toolchain:** 3.10.29 with modern GCC may need an older cross-compiler
  or patches; pin `arm-linux-gnueabi`.
- **Kernel config drift:** “minimal” still includes clockevents, clocksource,
  printk, initramfs; verify the config actually boots and is reproducible.
- **Side-car overreach:** too many services = a second OS; start minimal.
- **Scope:** a second emulator can consume the mainline; timebox and share
  `arm-core`.

## Fallback gate

If PB1176/3.10 has no usable reference or ATAGS path:

1. **3.18.140 + PB1176 DT** (3.19 added `arm-realview-pb1176.dtb`; 3.18 RealView
   still lacks DT) — accepts a kernel-era delta.
2. **BCM2835 / raspi0 + 3.18.140 or 3.19.8** — a real ARMv6Z SoC with DT and a
   plausible QEMU oracle, at the cost of a more complex peripheral model.
3. Re-scope to **ARMv6 + 3.19.8 + PB1176 DT** if DT boot and RealView device
   simplicity matter more than LTS.

Do not silently switch targets; record the decision and its dimensions.

## Non-goals

- Linux 4.19/5.10/7.x, ARMv9, AArch64.
- SMP, TrustZone, virtualization, PCI, USB, MMC, networking, GPU.
- A full desktop userland or a full feature-parity port.
- Bitwise equivalence to arm-js’s ARMv7 kernel; the comparison is at the
  output/behavior level.

## Success criteria

A successful spike yields:

- a reproducible PB1176/3.10 armel reference boot,
- a Rust `no_std` ARMv6 core booting to `~ #`,
- deterministic timer/sleep and WFI behavior under a virtual clock,
- side-car tests and a UART/timer trace that can be diffed,
- a documented list of gaps and a decision on whether to productize.
