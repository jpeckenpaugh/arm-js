# 0012 — `arm-core` skeleton: interface, subset, and JS-oracle differential

**Status:** accepted (2026-12-06)
**Turn:** Sprint 4 / B16
**Related:** ADR 0008 (CPU payload corpus), ADR 0011 (CPU gate + mutation),
`docs/reviews/2026-12-06-arm-js-review-synthesis.md`

## Context

The review synthesis said to make the existing evidence reproducible and
breakage-sensitive before committing to a multi-turn Rust CPU port, then land
the first Rust core artifact. T1–T3 built the gate, the CPU subset, and the
determinism envelope. B16 starts the Rust core without attempting the full
port.

Three constraints shaped this slice:

- **No root Cargo workspace.** `rust/arm9p` and `rust/arm9p-wasm` are
  standalone manifests. The new crates follow that pattern instead of
  introducing workspace-level policy in the same turn.
- **The JS core is the oracle, but not an untouched one.** `docs/fork-delta.md`
  records intentional `js/` patches. The differential harness must load the
  same scripts `misc/headless.js` loads, without editing them, so it measures
  the current fork rather than a remembered upstream.
- **B17–B20 will change almost everything below the interface.** B16 therefore
  optimises for a small, stable seam (`Bus`/`Trap`/`Host`/`Cpu::step`) and a
  tight instruction subset, not for coverage.

## Decision

### 1. Two standalone crates

- `rust/arm-core` — `#![no_std]`, `#![forbid(unsafe_code)]`, no dependencies.
  It owns CPU state, decode/execute, the step loop, and a flat `Memory<N>`
  helper. It has no I/O, clock, allocation, or global state.
- `rust/arm-cli` — a std-only development binary with a path dependency on
  `arm-core`. It reads a JSON micro-program, runs it, and prints a JSON trace.

`arm-core` builds for `wasm32-unknown-unknown` as well as the host; the core
contains nothing host-specific.

### 2. The boundary is three traits and one value type

```text
Bus   read_u8/write_u8 + default little-endian read_u32/write_u32
Trap  Undefined | PrefetchAbort | DataAbort | Breakpoint | Unaligned
Host  now_ns() + optional instruction_retired(pc) hook
```

The CPU never touches a device or a clock directly. `Bus` is fallible, so a
bad address becomes `Trap::DataAbort` (or `PrefetchAbort` for a failed fetch)
instead of a panic. `Host` is intentionally tiny; B19 can extend it with
timers/devices without changing `Cpu`.

`Memory<const N: usize>` is a test/loader convenience, not the machine's
memory model. Real systems will supply their own `Bus`.

### 3. CPU state and PC convention

- `regs: [u32; 16]`, `cpsr` as named N/Z/C/V/I/F/T/mode fields with
  `to_u32`/`from_u32`.
- During execution `regs[15]` is the address of the current instruction.
  Reading r15 returns `regs[15] + 8`, matching the JS core's `get_pc()`.
  `step()` commits a branch target or `pc + 4` at the end.
- `step()` returns `StepInfo { inst, op }`; on a trap the PC and all other
  architectural state are left at the faulting instruction.

### 4. The B16 instruction subset

Implemented: all 16 conditions; `MOV`/`MOVW`/`MOVT` immediate; `ADD`/`SUB`/
`CMP` immediate and register with immediate shifts; `B`/`BL`; `LDR`/`STR`
immediate word (pre/post index, add/subtract, writeback); `MUL`. Flags follow
ARM ARM semantics (`add_with_carry`, rotate-carry for immediates, `RRX`/`ROR`
split as in the JS core).

Everything else returns `Trap::Undefined`. There is no fallback that silently
skips an unknown word. The one deliberate compatibility exception is that
`0x00000000` and `0xe1a00000` are treated as no-ops because the JS core's
`is_valid()` does exactly that before decoding; the differential harness
would otherwise disagree on zero-filled memory.

### 5. JS oracle harness

`scripts/armcore_oracle.js`:

- loads `symbols`, `logger`, `tracer`, `utils`, `bitops`, `number64`, `option`,
  `parameter`, `armv7-mmu`, `armv7-cp15`, `armv7-cpu` with
  `vm.runInThisContext`, in the same order as `misc/headless.js`;
- supplies the same browser shims plus a flat fake memory controller;
- drives one instruction with the same order as `System.loop`: fetch, decode,
  condition check, execute, then commit `branch_to` or `pc + 4`.

It does not modify `js/`. It emits the same JSON trace shape as `arm-cli`
(per step: instruction word, JS op name, 16 registers, CPSR, PC, and every
byte written).

### 6. Differential runner

`scripts/armcore_diff.py` defines 12 micro-programs covering the subset and
the flag edge cases (carry, borrow, signed overflow, rotation carry, Z from
`MOVS`, zero/negative multiply, taken/not-taken conditional branches, `BL`
link, pre/post-index load/store). It:

- builds/runs `arm-cli` and `armcore_oracle.js` on the same JSON;
- compares `inst`, all 16 registers, CPSR, PC, and the written-byte map at
  every step;
- checks the JS op sequence against an expected class list, so a mistyped hex
  word cannot pass just because both cores agree on it;
- includes a comparator negative control: it flips one bit in a real passing
  oracle trace and requires the comparator to reject it;
- writes `eval/armcore_diff.json` and exits nonzero on any diff.

### 7. Gate wiring

- `make arm-core-test` — `cargo test` for `rust/arm-core` (14 tests, ~0.4 s).
- `make arm-core-diff` — the differential runner (~0.8 s warm).
- `arm-core-test` is a prerequisite of `make fast`, `make ci-local`, and
  `make check` (measured ~0.4 s, under the 2 s fast-gate budget).
  `arm-core-diff` is intentionally separate: the fast gate must stay
  Docker-free and under five seconds, and the differential is diagnostic.
- No `js/` patch was added, so `docs/fork-delta.md` is unchanged.

## Consequences

- **A pass is a parity statement, not an ISA statement.** 12 hand-derived
  micro-programs match the JS core for the B16 subset. They do not exercise
  Thumb, MMU translation, CP15, exceptions, load/store multiple, byte/halfword
  access, or devices.
- **One oracle defect found and left alone.** ARMv7 `MULS` sets Z on a zero
  product. The JS `mul` implementation compares a `Number64` object to `0`, so
  its Z bit is always 0. The Rust core is ARM-correct and has a unit test for
  the zero-product case; the differential corpus deliberately uses non-zero
  products so the run stays green. Fixing `js/armv7-cpu.js` is outside B16 and
  would need a fork-delta entry and its own covering test.
- **Traps are reported, not delivered.** B16 does not implement exception
  entry (VBAR + offset, SPSR, banked registers). `Trap::Undefined` leaves the
  PC at the faulting instruction; guest-visible vector delivery is B18/B19.
- **Unaligned word accesses currently pass through the byte bus.** The
  `Trap::Unaligned` variant exists for B17's alignment policy; `Memory` does
  not enforce alignment yet.
- **The loader's `Memory<N>` is not the eventual machine.** It exists so unit
  tests and `arm-cli` can run without devices. B19 will supply a vexpress-like
  `Bus` with MMIO.
- **Next:** B17 ports the wider data-processing/branch/load-store classes and
  adds randomized encodings on top of this harness; the existing
  `eval/payload_diff.py` qemu corpus remains the independent acceptance gate.
