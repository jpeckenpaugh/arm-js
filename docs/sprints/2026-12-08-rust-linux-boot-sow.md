# SOW — Boot Linux 3.10 on the Rust ARM core (B17b–B20)

**Owner:** Project Manager (agent)
**Status:** proposed, execution-ready
**Base:** `main` @ 2026-12-08 (B17a landed: bare-metal UMPIRE on `arm-core`)
**Supersedes:** [`2026-12-06-rust-boot-sow.md`](2026-12-06-rust-boot-sow.md)
**Horizon:** 4–6 sprints, B19 = first boot, B20 = parity gate

> **Delivered 2026-12-08 (P0 + P1):** Linux 3.10 boots on `arm-core` +
> `arm-devs` + `arm-run` to `~ #`; Rust virtio-9p mounts a host share at
> `/v9fs`; `make rust-eval` passes **46/46** guest checks. Boot-to-prompt is
> 13,995,356 steps (~0.4 s release). See
> [`../results/2026-12-08-rust-linux-boot.md`](../results/2026-12-08-rust-linux-boot.md).
> Remaining: differential/perf parity (P2/P3).

## Objective

Make one Rust binary (`rust/arm-run` + `arm-system` + `arm-devs` + `arm-core`)
load `Image-3.10.29`, the initrd, and the DTB, boot to the guest shell, mount
`/v9fs` through the existing `arm9p` engine, and pass the existing eval suite.
The JS core stays the differential oracle until parity is proven.

**Non-goal:** replacing the browser path. `rust/arm-wasm` is unaffected.

## Where we actually are (audited 2026-12-08)

`rust/arm-core/src/cpu.rs` (~1.7k lines) implements:

- A32 data-processing (imm/reg operands, register shifts, all conditions, flags)
- `MUL`/`MLA`/`MLS`, long multiplies, `SMULxy`/`SMLaxy`, `CLZ`
- extend/bitfield/pack/`REV` family, `MOVW`/`MOVT`
- `B`/`BL`/`BX`/`BLX`, `LDR`/`STR` byte/half/word/signed/double, `LDM`/`STM`,
  `PUSH`/`POP`
- `SVC` → `Trap::Syscall`, unsupported encodings → `Trap::Undefined`

`rust/arm-run` has an ELF32 `PT_LOAD` bare-metal path and validates the Linux
boot blobs, but **refuses to boot** (`main.rs:695`).

Missing for Linux, in dependency order:

1. CPU modes, banked registers, `SPSR`, `MRS`/`MSR`, exception vectors
2. `SWP`, `LDREX`/`STREX`, saturating/DSP and remaining media encodings
3. CP15 register file, MMU translation, TLB, faults (`DFSR`/`DFAR`/`IFSR`/`IFAR`)
4. Devices: PL011, GIC, SP804, VExpress sysregs/sysctl, memory controller
5. `arm-run` integration: stdio UART, IRQ delivery, `--9p`, deterministic time

## Parity contract (frozen)

| Tier | Claim | Gate |
|---|---|---|
| **P0 — Boots** | Decompresses the kernel, console works, reaches `~ #` | `make rust-boot` |
| **P1 — Functional** | Busybox, 46 guest checks, `/v9fs`, `sleep`/timers | `make parity-functional` |
| **P2 — Differential** | 15/15 qemu payloads, 21 unittests, deterministic trace parity, UMPIRE clients | `make parity-differential` |
| **P3 — Release** | boot time, instr/sec, 9P MiB/s, sleep latency within thresholds | `make parity-perf` |

**Arbitration:** behavioral parity on the corpus, not bug-for-bug. Where JS and
qemu disagree, **qemu-arm arbitrates**; fix the wrong side and record it in
`docs/fork-delta.md` (KI-12 is the precedent).

---

## Phase B17b — instruction and execution-model closure

**Goal:** the core executes what the kernel + busybox actually use, and its
architectural state matches the JS oracle at scale.

### Steps

1. **Lockstep full-trace harness.** Extend `rust/arm-cli` / `scripts/armcore_diff.py`
   to run identical words through JS and Rust, comparing R0–R15, CPSR, SPSR,
   mode, and touched memory per step (configurable stride). Add a failure
   taxonomy (decode / operand / flag / memory / mode).
2. **Modes and banking.** USR/SVC/IRQ/FIQ/ABT/UND; banked `SP`/`LR` and
   `SPSR_*`; `CPSR` writes with mode switch; `MRS`/`MSR` (all fields, immediate
   and register); `SUBS PC, LR, #imm` return forms.
3. **Exceptions.** SVC, UND, prefetch abort, data abort, IRQ, FIQ vector entry:
   correct `LR` offsets, `SPSR` save, `CPSR` bank, `VBAR`/high-vector handling.
4. **Remaining integer encodings.** `SWP`/`SWPB`, `LDREX`/`STREX` family
   (single-core semantics), saturating `QADD`/`QSUB`/`QDADD`/`QDSUB`,
   `SSAT`/`USAT`, `SMLAD`/`SMLSD`/`SMLALD`/`SMLSLD`, `SEL`, `RBIT`, `PLD`,
   `BKPT` (trap), and any census gaps found below.
5. **Instruction census.** Run the kernel + busybox static images (and a boot
   trace) through a decoder census in the JS core; every encoding class the
   guest executes must be implemented or explicitly trap-listed. Publish the
   list in `docs/results/`.
6. **Coprocessor trap taxonomy.** `MCR`/`MRC` route to CP15 (B18), CP14 debug
   no-op where the kernel expects it, and `Trap::Coprocessor` for VFP/NEON
   (out of scope). Never panic, never silently ignore.

### Acceptance

- `make arm-core-diff-full` — 1,000,000 randomized valid encodings, 0
  unexplained diffs; every diff triaged to JS, Rust, or qemu.
- All 15 qemu payloads run bare-metal through `arm-run` (no Linux needed).
- No `Trap::Undefined` for a covered kernel/busybox census class.

**Risks:** encoding coverage is open-ended. Bound it with the census + random
generation; a documented trap list is acceptable, a silent wrong answer is not.

---

## Phase B18 — MMU, CP15, exceptions wiring

**Goal:** translation, permissions, faults, and exceptions match ARM (and JS
where JS is correct).

### Steps

1. **CP15 register file.** `MIDR`/`CTR`, `SCTLR`, `TTBR0`/`TTBR1`, `TTBCR`,
   `DACR`, `DFSR`/`DFAR`/`IFSR`/`IFAR`, `VBAR`, `CONTEXTIDR`, cache/TLB
   maintenance operations (invalidate = correct; no real cache), PMU no-ops.
2. **Address translation.** Sections, supersections, coarse pages, fine pages;
   subpage AP; domains; `XN`/`AP`/cache-bits; TTBCR split; small direct-mapped
   TLB with correct invalidation on CP15 ops and ASID/context changes.
3. **Faults.** Section/page/domain/permission/alignment; correct `DFSR`/`IFSR`
   status, `DFAR`/`IFAR`, and abort vector delivery; user faults surface as
   guest `SIGSEGV`/`SIGILL`, not host death.
4. **Exception round-trip.** IRQ/FIQ entry and exit through banked state; nested
   IRQ masking; `CPSR.I`/`F`; `SUBS PC, LR` correctness under abort.
5. **Synthetic MMU corpus.** Hand-built page tables + fault traces diffed
   against the JS core, plus qemu where feasible.

### Acceptance

- `make arm-core-mmu-diff` green on the synthetic corpus.
- The Rust core executes the kernel through MMU enable with matching
  translation/fault traces at checkpoints.
- No permission bug papered over to reach the prompt.

**Risks:** the long pole. Land translation + faults before devices; split B18
into B18a (CP15 + translation) and B18b (faults + exceptions) if a sprint
overruns.

---

## Phase B19 — devices and first boot

**Goal:** the stock image reaches `~ #` on the Rust appliance.

### Steps

1. **`rust/arm-devs`** (`no_std`):
   - PL011 UART: TX/RX, FIFO flags, interrupts, baud regs.
   - GIC-400: distributor + CPU interface, enable/priority/ack/EOI, IRQ/FIQ.
   - SP804 dual timer using the ADR 0007 single time source (`now_ns()`),
     free-running + deterministic modes; no wall-clock guest source.
   - VExpress sysregs (`SYS_CFG`, `SYS_FLAGS`, `SYS_MISC`), sysctl
     (oscillator/LED/reboot), memory controller, RTC if the kernel reads it.
2. **`rust/arm-system`:** VersatileExpress memory map, device wiring, image/DTB
   placement, boot protocol (`r0=0`, machine id, `r2=0x100`).
3. **`rust/arm-run`:** UART to stdio, `Ctrl-]` detach, panic/poweroff markers,
   `--9p DIR` through `arm9p` + a native `HostFs`, `HEADLESS_DETERMINISTIC_TIME`.
4. **Interrupt plumbing:** device IRQ lines → GIC → CPU `IRQ` exception; timer
   tick drives the scheduler; verify no lost/duplicated EOI.
5. **Boot differential:** normalized UART diff against the JS golden boot, with
   checkpointed PC/register/memory comparison.

### Acceptance

- `make rust-boot` reaches `~ #`.
- `make rust-boot-diff` green (normalized UART; first divergence identified).
- `/v9fs` mounts and `sleep 1` returns.
- `poweroff`/reboot markers auto-detach cleanly.

**Risks:** IRQ ordering and timer semantics. Reuse the deterministic time model;
do not reintroduce host time into guest paths.

---

## Phase B20 — functional, differential, performance parity

**Goal:** the Rust appliance passes the suite and has published numbers.

### Steps

1. **Harness selector** so `eval/test_boot.py` / `eval/guest_eval.sh` run
   against `arm-run` without forking the tests.
2. **All gates on Rust:** 46 guest checks, 21 unittests, 15/15 qemu payloads,
   deterministic full-boot trace parity, UMPIRE guest clients.
3. **Benchmarks:** boot time, instructions/sec, 9P MiB/s, sleep latency;
   thresholds + `docs/results/` report.
4. **`make parity`** aggregate gate and CI lane; ADR for the parity gate.
5. **Demote JS** to regression reference only.

### Acceptance

- P0–P3 scorecard published in `docs/status.md`.
- `make parity` green in CI.
- No required lane still depends on the JS CPU path.

---

## Method (applies to every phase)

1. **Lockstep differential first.** Every class lands with same-word JS/Rust
   comparison; B16 caught KI-12 this way.
2. **Checkpoint boot diff.** Boot both cores deterministically; compare UART,
   PC, registers, and memory every N instructions; the first divergence is the
   bug.
3. **qemu arbitrates.** Fix the wrong side; record the delta.
4. **No silent skips.** Unsupported input returns a `Trap` or is on a
   documented allowlist; never hang.
5. **Per-turn protocol.** Update tests, `docs/results/`, `docs/status.md`, and
   the backlog row; blocked items get a `-blocked.md` artifact.

## Milestones

| Milestone | Exit criteria | Est. |
|---|---|---|
| **M1 — Exec model** | B17b: modes, exceptions, census, 1M diff | 1 sprint |
| **M2 — MMU** | B18a: CP15 + translation + TLB | 1–1.5 sprints |
| **M3 — Faults** | B18b: faults + exception round-trip | 0.5–1 sprint |
| **M4 — First boot** | B19: `~ #` | 1 sprint |
| **M5 — Parity** | B20: P0–P3 green | 1 sprint |

Expect **5–6 sprints** including spill. B24/B25 (host-seam hardening, rot
vectors) can run between M3 and M4.

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| Latent JS oracle bugs | qemu payload gate + mutation; fix oracle first |
| MMU/permissions overrun | split B18; translation before devices; trace diff |
| Device/IRQ ordering | deterministic time; lockstep checkpoints |
| Performance regression | baseline now; thresholds at B20 |
| Scope creep into VFP/NEON, large pages | documented non-goals; trap, do not emulate |
| Parity definition drift | frozen P0–P3 scorecard |

**Out of scope:** browser OPFS/save-restore, ARMv6 initiative, UMPIRE signing,
VFP/NEON, static armel glibc (`CONFIG_KUSER_HELPERS=n`).

## Deliverables checklist

- [x] `arm-core`: modes/banking, exceptions, remaining integer + DSP, CP15,
      MMU/TLB, faults (boot subset; P2 gaps tracked in the census)
- [x] `arm-devs` + `arm-run` boot path (VExpress `Machine`; `--boot`)
- [x] `make rust-boot`, `make rust-boot-check`, `make arm-devs-test`
- [x] `make rust-boot` with `--9p` (Rust virtio-9p + native `HostFs`)
- [x] `make rust-9p-check`, `make rust-eval` (46/46 guest checks)
- [ ] `make arm-core-diff-full`, `arm-core-mmu-diff`, `rust-boot-diff`,
      `parity-differential`, `parity-perf`
- [ ] ADRs for the port, MMU model, device model, parity gate
- [x] `docs/results/` snapshots for the boot and census
- [ ] CI lanes for differential and parity gates (Rust boot gate added to CI)
- [ ] P0–P3 scorecard in `docs/status.md`
