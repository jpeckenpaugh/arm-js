# SOW — Rust appliance boots Linux at arm-js parity (Sprint 5+)

**Owner:** Project Manager (agent)
**Base:** `main` after Sprint 4.5 (B16 skeleton + KI-12 fixed)
**Horizon:** Sprints 5–8 (B17–B20), ~4 sprints, with B19 the first
user-visible boot and B20 the parity gate.
**Companion:** [`2026-12-06-sprint4-sow.md`](2026-12-06-sprint4-sow.md)

## Objective

Replace the JavaScript CPU/MMU/device path with `rust/arm-core` well enough
that one Rust binary loads `Image-3.10.29`, the initrd, and the DTB, boots to
the guest shell, serves `/v9fs` through the existing Rust 9P engine, and passes
the existing eval suite. The JS core remains the differential oracle until
parity is proven, then becomes a regression reference only.

**End state:** `rust/arm-run` reaches `~ #`; `arm-core` + an `arm-devs` crate
are `no_std`; `make parity` runs the same suite against the Rust appliance.

---

## Parity contract (frozen)

Parity is tiered so "it boots" cannot be confused with "it is correct".

| Tier | Claim | Required gate |
|---|---|---|
| **P0 — Boots** | Decompresses the kernel, PL011 console works, reaches `~ #` | `make rust-boot` |
| **P1 — Functional** | Busybox shell, 46 guest checks, `/v9fs` over Rust 9P, `sleep`/timers | `make parity-functional` |
| **P2 — Differential** | 15/15 qemu-arm payloads, 21 unittests, deterministic trace parity vs JS, UMPIRE guest clients | `make parity-differential` |
| **P3 — Release** | boot time, instructions/sec, 9P MiB/s, sleep latency within published thresholds | `make parity-perf` |

**Arbitration rule.** Parity is behavioral on the corpus, not bug-for-bug with
JS. Where JS and ARM/qemu disagree, **qemu-arm arbitrates**; the delta is fixed
in JS (with a fork-delta entry and test) or in Rust, and recorded in
`docs/fork-delta.md`. KI-12 is the precedent.

---

## Target architecture

```text
rust/arm-run        std CLI/appliance: loader, stdio UART, --9p share, Ctrl-] detach
  ├─ rust/arm-system   VersatileExpress memory map, device wiring, boot protocol
  ├─ rust/arm-devs     UART(PL011), GIC, SP804 dual timer, sysregs, sysctl, memctlr
  ├─ rust/arm-core     CPU, CPSR/modes/banked regs, exceptions, MMU/CP15, TLB
  └─ rust/arm9p        existing 9P2000.u engine (native host; no wasm needed)
```

Boot protocol (already validated by `arm-run --check`): `Image-3.10.29` at
`0x8000`, initrd at `0x800000`, DTB at `0x100`, `r0=0`, `r1` machine id,
`r2=0x100`.

---

## Sprint 5 — B17: instruction coverage

> **Delivered ahead of plan (B17a, 2026-12-06):** `share/umpire-play` already
> runs bare-metal on `arm-core` (ELF loader + `read`/`write`/`exit_group`
> shim), with 8/8 scripted transcripts matching `qemu-arm`. See
> [`../results/2026-12-06-b17a-umpire-core.md`](../results/2026-12-06-b17a-umpire-core.md).
> This is the subset of B17 the client exercises; the remaining classes and
> the 1M-encoding differential are still Sprint 5 scope.

**Goal:** the Rust core executes the instruction classes the kernel and
busybox actually use, with a differential harness at scale.

Deliverables:

- Full A32 data-processing: immediate and register operands, register-specified
  shifts, all 16 condition codes, flag semantics.
- Multiplies: `MUL`/`MLA`/`MLS`, `UMULL`/`SMULL`/`UMLAL`/`SMLAL`, DSP halfword
  family, saturating forms.
- Moves: `MOVW`/`MOVT`, `MVN`, `PKHBT`/`PKHTB`, bitfield
  `BFI`/`BFX`/`UBFX`/`SBFX`, `REV`/`REV16`/`ROR`/`RRX`.
- Branches: `B`/`BL`/`BX`/`BLX`, PC semantics (`PC+8` reads, `PC+4` writes).
- Load/store: `LDR`/`STR` B/H/W, immediate and register, pre/post, writeback,
  `LDM`/`STM` all addressing modes, `PUSH`/`POP`, `LDRD`/`STRD`, unaligned
  policy, exclusive stubs (`LDREX`/`STREX` family).
- **Lockstep differential harness**: identical words through JS and Rust,
  comparing R0–R15/CPSR/memory per step (or every N), with a failure
  taxonomy.
- Extend the qemu payload lane with a bare-metal runner so payloads can
  execute without Linux.

**Acceptance:** `make arm-core-diff-full` — 1,000,000 randomized valid
encodings, 0 unexplained diffs; 15/15 qemu payloads; no covered class
diverges.

**Risks:** encoding coverage is open-ended; use the corpus + randomized
generation to bound it. Document any trap-only classes explicitly.

---

## Sprint 6 — B18: MMU, CP15, exceptions

**Goal:** address translation, faults, and exception delivery match the JS
model (and ARM where JS is wrong).

Deliverables:

- Translation: sections, supersections, coarse/fine pages, subpages; AP
  permissions, domains; TLB/cache behavior as specified; `SCTLR` control.
- Faults: data/prefetch abort, `DFSR`/`DFAR`/`IFSR`/`IFAR`, alignment,
  permission, translation, domain.
- Exceptions: vector entry, `SPSR`, banked `SP`/`LR`, mode changes,
  IRQ/FIQ entry and return, `SUBS PC, LR`.
- CP15 register file and operations; documented no-ops where the JS core
  no-ops.
- Synthetic page-table corpus and fault-trace diff.

**Acceptance:** `make arm-core-mmu-diff` green; the Rust core executes the
kernel through MMU enable with matching translation/fault traces.

**Risks:** this is the long pole. Land translation and faults before devices;
do not paper over permission bugs to reach the prompt.

---

## Sprint 7 — B19: devices and first boot

**Goal:** the Rust core boots the stock image to `~ #`.

Deliverables:

- PL011 UART (TX/RX, IRQ), GIC distributor + CPU interface, SP804 dual timer
  (free-running and deterministic), system registers/controller, memory
  controller.
- `rust/arm-system`: memory map, device wiring, loader, boot protocol.
- `rust/arm-run`: stdio UART, `--9p` share through `arm9p`, `Ctrl-]` detach,
  crash markers and auto-detach.
- Normalized UART diff against the JS golden boot.

**Acceptance:** `make rust-boot` reaches `~ #`; `make rust-boot-diff` green;
`--9p` mounts; `sleep 1` returns.

**Risks:** IRQ ordering and timer semantics. Reuse the deterministic time model
from ADR 0007; do not reintroduce a wall-clock guest source.

---

## Sprint 8 — B20: functional, differential, performance parity

**Goal:** the Rust appliance passes the suite and has published numbers.

Deliverables:

- Run `eval/test_boot.py` / `eval/guest_eval.sh` against `arm-run` (harness
  selector, not a fork of the tests).
- 15/15 qemu payloads on the Rust appliance; 21 unittests.
- Deterministic full-boot trace parity vs JS (normalized, with a stated
  envelope).
- Benchmarks: boot time, instr/sec, 9P MiB/s, sleep latency; thresholds and
  `docs/results/` report.
- `make parity` gate and a CI lane; ADR for the parity gate.

**Acceptance:** P0–P3 scorecard published; `make parity` green; JS core
demoted to reference-only.

---

## Method

1. **Lockstep differential first.** Every class lands with same-word JS/Rust
   comparison; B16 already caught KI-12 this way.
2. **Checkpoint boot diff.** Boot both cores in deterministic mode; compare
   UART, PC, and register/memory checkpoints every N instructions; first
   divergence is the bug.
3. **qemu arbitrates.** Fix the wrong side; record the delta.
4. **No silent skips.** Unsupported encodings/devices return a `Trap` or are
   in a documented allowlist; never hang.
5. **Per-turn protocol.** Tests, `docs/results/`, `docs/status.md`, and the
   backlog row updated; blocked items get a `-blocked.md` artifact.

---

## Risks and mitigations

| Risk | Mitigation |
|---|---|
| More latent JS oracle bugs | qemu payload gate + mutation; fix oracle before widening |
| MMU/permissions take longer than a sprint | split B18 if needed; translation before devices; trace diff |
| Device/IRQ ordering | deterministic time model; lockstep checkpoints |
| Performance regression | baseline now; thresholds by B20 |
| Scope creep into VFP/NEON, large pages, `SCTLR.A` | documented non-goals; trap, do not emulate |
| Parity definition drift | frozen P0–P3 scorecard above |

**Out of scope:** browser OPFS/save-restore, ARMv6 initiative, UMPIRE signing,
VFP/NEON, static armel glibc (kernel `CONFIG_KUSER_HELPERS=n`).

---

## Effort and shape

Four sprints × four turns; B17/B18/B19 are each “L”. Expect **5–6 sprints**
including spill. First user-visible boot at the end of Sprint 7; full parity at
Sprint 8. B24/B25 (host-seam hardening, rot vectors) can run in parallel or
between B18 and B19.

---

## Deliverables checklist

- [ ] `rust/arm-core` full A32 + MMU/CP15/exceptions
- [ ] `rust/arm-devs` + `rust/arm-system` + `rust/arm-run` boot path
- [ ] `make arm-core-diff-full`, `arm-core-mmu-diff`, `rust-boot`,
      `rust-boot-diff`, `parity-functional`, `parity-differential`,
      `parity-perf`
- [ ] ADRs for the port, MMU model, device model, and parity gate
- [ ] `docs/results/` snapshots per sprint
- [ ] CI lanes for the differential and parity gates
- [ ] P0–P3 scorecard in `docs/status.md`
