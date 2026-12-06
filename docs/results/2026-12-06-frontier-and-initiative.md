# 2026-12-06 — frontier docs, submodules, ARMv6 initiative

> **Superseded (later 2026-12-06):** B05/KI-1, KI-8, and B10/B11 are now
> resolved. Current eval: **21 unittest tests (20 pass, 1 skipped), 46/46
> guest checks, 3 external checks**. UMPIRE RPS-0 is implemented in the
> submodule (44 core tests, 28/28 conformance). The CPU corpus is 15/15. See
> `docs/status.md` and the B05/KI-1 results. This file is a historical snapshot.

**Purpose:** durable handoff snapshot for the documentation/research work added
on 2026-12-06. This session was docs/submodules only; no emulator code changed.

## What was captured

- `docs/frontier/README.md` — cross-project map of time, determinism, entropy,
  output parity, and dimensional reduction.
- `docs/research/2026-12-06-wasm-fb-time-model.md` — host-injected time,
  trajectory virtual time, and what to avoid inheriting.
- `docs/research/2026-12-06-entangled-time-random.md` — Start + ticks +
  stream-keyed entropy; replay vs independent.
- `docs/research/2026-12-06-llm-determinism.md` — problem-space probe for LLM
  run-to-run reproducibility (R0–R4, manifest, bisection).
- `docs/research/2026-12-06-tiny-rs-dimensional-reduction.md` — TINY 2.1 as a
  Tier-0 model organism and differential oracle.
- `docs/research/2026-12-06-output-parity-python-rust.md` — PTY/pyte capture
  and layered diff method for the Python→Rust port.
- `docs/initiatives/2026-12-06-armv6-linux310-rust.md` — proposed ARMv6Z +
  Linux 3.10 armel Rust `no_std` + side-car initiative.
- Local change committed: `misc/simple-http-server.rb` serves on port 8181.

## Submodule inventory

| Path | Commit | Role |
|---|---|---|
| `vendor/wasm-fb-livive-net` | `f9bdfa3` | host-injected time; deterministic appliance |
| `vendor/lodolite-livive-net` | `273399f` | virtual-cycle NPU; `step()` = tick |
| `vendor/tiny-rs-livive-net` | `29f259a` | TINY 2.1 model organism; DOS vs Rust A/B |
| `vendor/jpeckenpaugh.github.io` | `1b676e5` | Python TUI → Rust output-parity method |
| `js/simpleterm` | `a60b96c` | terminal front-end submodule |

## Current project state

- Code state at capture: **22 unittest tests (20 pass, 2 skipped), 15 Rust
  tests, 45/45 guest checks**. This is historical; current is 21/20/1 and
  46/46.
- At capture, **B05 (`sleep`/timer) was still blocked**; it was resolved later.
- **B06/B07/B08/B09/B12 are done** (9P write fix, fuzz guards, executable mode
  bits, workload expansion).
- At capture, **B10/B11 were blocked-external**; both were completed later
  (13-payload corpus + `qemu-arm` differential).
- The ARMv6/3.10 initiative is a **proposal**, not started. Both the
  conservative and theorist reviews recommend an M0 oracle gate before code.

## For the next agent

1. Read `docs/frontier/README.md` for the coordinate system.
2. Read `docs/status.md` and `docs/backlog.md` for execution state.
3. Read the ARMv6 initiative before acting on it; verify the PB1176 oracle
   question first.
4. Do not treat the research notes as claims of truth; they are probes and
   scaffolds.

## Git

- Fork remote: `git@github.com:jpeckenpaugh/arm-js.git`
- Upstream remote: `git@github.com:ozaki-r/arm-js.git`
- Branch: `master`
- Base upstream: `5afce12`
- This snapshot is the commit that adds this file (see `git log -1`).
