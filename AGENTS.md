# AGENTS.md

Entry point for coding agents working in this checkout. Read this first, then
`docs/README.md`. Keep this file short; put details in `docs/`.

## What this is

Upstream **arm-js** (a browser JavaScript ARMv7 emulator) plus local work:

- a headless Node terminal harness,
- a Rust `no_std` 9P2000.u protocol engine,
- a wasm bridge that exports a host directory to the guest as `/v9fs`,
- a CPU differential corpus (static ARM payloads vs `qemu-arm`),
- a deterministic guest-time mode and a free-running SP804 clock,
- UMPIRE JSONL/menu guest clients,
- a Rust CPU core (`rust/arm-core`) that runs UMPIRE bare-metal, with a JS
  differential oracle and a Linux-boot plan (B17–B20),
- a wasm32 browser machine (`rust/arm-wasm`) that runs the real ARM UMPIRE ELF
  on the Rust CPU, published at <https://arm-rs.livive.net/>,
- a two-player referee (`rust/game-core`, `rust/referee-cli`) with UMPIRE 2P
  and Checkers 2P over TCP or a shared folder, plus an ARM appliance menu
  (`rust/game-guest`) that selects a game then mode: UMPIRE, Checkers, Theseus,
  Lokarta, Chess, Minesweeper, Colour Cube, Byte-Y-Mice, and Lokarta: World
  Maker (game 9),
- an automated eval suite, a root `Makefile` of reproducible scenarios, and
  GitHub Actions CI with pinned toolchains and mutation/determinism controls.

Base upstream: `5afce12`. Local work is committed on `main` and pushed to
`origin` (`jpeckenpaugh/arm-rs-livive-net`). Work described here spans
**2026-12-05** and **2026-12-06**.

## Read first

1. `HANDOFF.md` — last-day manual: ground vs air, traps, first hour.
2. `docs/README.md` — index of durable docs.
3. `docs/frontier/README.md` — cross-project map of time, determinism, entropy,
   output parity, and dimensional reduction.
4. `docs/backlog.md` — 20-turn plan, sprint gates, autonomy/blocker policy.
5. `docs/status.md` — what is ready / blocked / deferred.
6. `docs/known-issues.md` — known defects and exact repros.
7. `docs/architecture.md` — components and data flow.
8. `docs/eval.md` — how the test suite works.
9. `docs/reviews/2026-12-06-arm-js-review-synthesis.md` — third-party review
   that shaped the current gate-first order.
10. `docs/sprints/2026-12-06-rust-boot-sow.md` — the B17–B20 parity plan.

## Quick commands

```sh
# List reproducible scenario targets
make help

# Green gate: fast checks + full boot eval + 5-payload CPU gate (needs Docker)
make check

# Local CI mirror: fork-delta + fast eval (no Docker)
make ci-local

# CPU corpus subset / mutation negative control
make cpu-gate
make mutation

# Rust core skeleton vs the JS CPU oracle
make arm-core-test
make arm-core-diff

# Full 15-payload gate (required on push in CI)
make payload-gate

# Rust boot loader seam (refuses to fake a boot until B19)
make arm-run-check

# Boot the stock Linux image on the Rust CPU (P0) and its scripted gate
make rust-boot
make rust-boot-check

# Full guest suite on the Rust boot over the Rust virtio-9p share (P1)
make rust-9p-check
make rust-eval

# Rust VExpress device models and native 9P host filesystem
make arm-devs-test
make arm9p-native-test

# Play UMPIRE on the Rust CPU (bare-metal) and diff vs qemu-arm
make umpire-core
make umpire-core-check

# Build/check the wasm32 browser machine (Rust CPU in the browser)
make web
make web-check

# Two-player referee: one no_std authority, two text clients
make referee-check
make referee-demo

# ARM appliance menu (UMPIRE 1P/2P + eight more games) and its wasm transcript
make game-app
make game-app-check

# World Maker data drift + Python reference oracle (needs ../lokarta)
make world-maker-check
make world-maker-check WORLD_MAKER_REF=/path/to/lokarta

# GPU appliance (syscall 400 + vendored lodolite GLES): menu item 10
make gpu-app
make gpu-check
make gpu-check-negative

# Boot headless, no host filesystem (baseline)
node misc/headless.js

# Boot with ./share exported to the guest as /v9fs
make run9p
./run-9p.sh --share /tmp/myshare

# Fast checks (cargo + wasm + virtio used-ring), ~2s
./eval.sh --fast

# Full eval (boots once)
./eval.sh

# Deterministic / timer / KI-8 boot checks
make scenarios

# Docker-dependent CPU corpus + UMPIRE guest clients
make external

# Rust 9P engine only
cargo test --manifest-path rust/arm9p/Cargo.toml

# Rebuild the wasm bridge
cargo build --manifest-path rust/arm9p-wasm/Cargo.toml \
    --release --target wasm32-unknown-unknown
```

## Hard constraints / gotchas

- `--9p DIR` (or `HEADLESS_9P=DIR`) is required for `/v9fs`. Plain
  `node misc/headless.js` deliberately leaves virtio-9p disabled, so
  `9pnet_virtio: no channels available` is expected there.
- `make check` now needs Docker (5-payload CPU gate). Use `make fast`,
  `make eval`, or `make ci-local` for Docker-free checks.
- The JS core is not "unchanged": intentional patches are enumerated in
  `docs/fork-delta.md` and guarded by `make fork-delta`.
- The guest busybox `ash` has **no `$((...))` arithmetic**. Guest scripts must
  use applets and `[ ]` numeric tests.
- B05/`sleep` is resolved (FPA/NWFPE plus `LDRT` writeback). `sleep 1` returns
  and is in the guest eval. The SP804 now has a free-running clock and a
  deterministic mode; see `docs/known-issues.md` and
  `docs/results/2026-12-06-b05-free-running-clock.md`.
- Guest writes to `/v9fs` are fixed up to at least 1 MiB (virtio descriptor
  chain fix). The virtio used-ring index wraps modulo `QueueNum`; without it,
  multi-MiB `/v9fs` reads corrupt adjacent guest memory (KI-8, fixed).
  `misc/virtio-usedring-test.js` guards this.
- `exit` in the guest panics PID 1 by design (init is `sh`); the harness
  auto-detaches after detecting the panic. Detach manually with `Ctrl-]`.
- The browser save/restore and 9P paths depend on the removed Chrome File
  System API and do not work in modern browsers. Only the headless Node share
  works today.
- `misc/simple-http-server.rb` has a pre-existing local change (port 8181).
  Do not revert it unless asked.
- `js/virtio.js` intentionally contains the scatter/gather reply and used-ring
  wrap fixes; do not revert them. `js/armv7-cpu.js` intentionally contains the
  CP1/FPA→UND path, `LDRT` writeback, `MOVT` bit-range fix, DSP halfword
  multiply, `PKHBT`/`PKHTB`, and guest-abort delivery; do not revert them.
  `js/vexpress.js` contains the free-running clock/`now_ns()` model.
- The root `Makefile` is the reproducible entry point (`make help`); prefer it
  over ad-hoc `/tmp` drivers. `eval/last_*.log` and `last_diff.json` are
  generated artifacts.

## Map

```text
js/                      upstream emulator core (ES5 global scripts)
misc/headless.js         Node harness; shims browser edges, attaches UART0
misc/rust9p.js           Node HostFs + Rust9p adapter for Virtio9P
misc/rust9p-selftest.js  synthetic 9P client over the wasm engine
misc/umpire-guest.c      freestanding ARM JSONL client (canonical events)
misc/umpire-play.c       freestanding ARM menu client
misc/game-app.c          freestanding ARM game-appliance menu
misc/build-game-app.sh   build the ARM game-appliance ELF
misc/*-demo.py           guest client demos
misc/*-check.py          deterministic / timer / KI-8 scenario drivers
scripts/check_fork_delta.py  js/ patch -> covering-artifact inventory
scripts/mutation_test.py     CPU mutation negative control
scripts/armcore_diff.py      Rust core micro-programs vs the JS oracle
scripts/umpire_core_diff.py  bare-metal UMPIRE vs qemu-arm
rust/arm9p/              no_std 9P2000.u protocol engine (11 protocol tests)
rust/arm9p-native/       std HostFs over a host directory (virtio-9p backing)
rust/arm9p-wasm/         wasm C ABI shim + JS host imports
rust/arm-core/           no_std A32 CPU/Bus/Trap/Host + CP15/MMU (mmu.rs)
rust/arm-devs/           no_std VExpress devices: PL011, GIC, SP804, sysregs, virtio-9p, Machine
rust/arm-wasm/           wasm32 machine: arm-core + ELF loader + syscall shim
rust/game-core/          no_std games + contract + two-player referee
rust/referee-cli/        one authority, two clients (TCP / shared folder)
rust/player-cli/         terminal client for the referee
rust/game-guest/         no_std ARM appliance menu staticlib
rust/arm-cli/            micro-program trace driver
rust/arm-run/            ELF loader + bare-metal runner (UMPIRE now; Linux B19)
rust/gpu-protocol/       no_std GPU hypercall ABI, writer and parser (B28)
rust/gpu-device/         deterministic lodolite GLES device for syscall 400 (B28)
rust/lodolite-gles/      vendored renderer source at lodolite f64a596
scripts/gpu-check.py     scripted GPU appliance hash gate
rust/umpire-guest/       no_std UMPIRE staticlib + C ABI shim
eval.sh                  fast + boot eval runner
eval/test_boot.py        unittest boot/eval suite
eval/guest_eval.sh       guest-side checks (RESULT lines)
eval/payloads/           static ARM corpus + Docker toolchain
eval/payload_diff.py     qemu-arm differential runner
Makefile                 reproducible scenario targets (make help)
run-9p.sh                boot with ./share exported as /v9fs
web/                     browser hypervisor + Pages site (arm-rs.livive.net)
.github/workflows/ci.yml fast + boot + external CI lanes
.github/workflows/pages.yml  build/test/deploy the wasm site
vendor/                  research submodules (umpire, llw, wasm-fb, ...)
docs/                    durable architecture/status/issues/decisions/results
  reviews/               third-party review set + synthesis
  sprints/               sprint SOWs (Gated Core, Rust boot)
  decisions/             ADRs 0001–0014
```

## Change protocol

- Pick the next `ready` item from `docs/backlog.md`; mark it in progress.
- Update `docs/status.md` when readiness/blockers change.
- Add a dated `docs/results/YYYY-MM-DD-*.md` snapshot after eval runs.
- Record architectural choices as `docs/decisions/NNNN-*.md`.
- Add a `docs/journal/YYYY-MM-DD-*.md` entry for non-obvious investigations.
- Keep `AGENTS.md` as a map, not a diary.
- `eval/last_boot.log` is transient and gitignored. Do not commit it.
