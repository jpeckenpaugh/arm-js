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
- a Rust CPU core (`ldlt-arm-core`) that runs UMPIRE bare-metal and boots
  Linux 3.10, 3.19, and 4.19, with a JS differential oracle,
- a wasm32 browser machine (`rust/arm-wasm`) that runs the real ARM UMPIRE ELF
  on the Rust CPU, plus `rust/arm-linux-wasm` (Linux 3.19/4.19 + `lterm`
  console), published at <https://arm-rs.livive.net/>,
- a two-player referee (`rust/game-core`, `rust/referee-cli`) with UMPIRE 2P
  and Checkers 2P over TCP or a shared folder, plus an ARM appliance menu
  (`rust/game-guest`) that selects a game then mode: UMPIRE, Checkers, Theseus,
  Lokarta, Chess, Minesweeper, Colour Cube, Byte-Y-Mice, and Lokarta: World
  Maker (game 9),
- an automated eval suite, a root `Makefile` of reproducible scenarios, and
  GitHub Actions CI with pinned toolchains and mutation/determinism controls.

Base upstream: `5afce12`. Local work is committed on `main` and pushed to
`origin` (`jpeckenpaugh/arm-rs-livive-net`). Work described here spans
**2026-12-05** through **2026-12-12**.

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
10. `docs/sprints/2026-12-06-rust-boot-sow.md` — the B17–B20 plan (the boot
    milestones are done; parity remains).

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

# Published ldlt-arm-core vs the JS CPU oracle
make arm-core-diff

# Full 15-payload gate (required on push in CI)
make payload-gate

# Rust loader + Linux 3.10/3.19/4.19 boot gates
make arm-run-check
make linux-3.19-check
make linux-4.19-check
make linux-wasm-check
make linux-4.19-wasm-check

# Boot the stock Linux image on the Rust CPU (P0) and its scripted gate
make rust-boot
make rust-boot-check

# Build/boot Linux 3.19.8 in the pinned container (last 3.x kernel)
make linux-3.19-build
make linux-3.19-check

# Full guest suite on the Rust boot over the Rust virtio-9p share (P1)
make rust-9p-check
make rust-eval

# Native 9P host filesystem backend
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
make gpu-frame-check   # same 128x128 frame through the wasm browser machine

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

# Rust 9P engine integration
make rust-9p-check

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
- The stock 3.10 guest busybox `ash` has **no `$((...))` arithmetic**. Guest
  scripts must use applets and `[ ]` numeric tests. The 3.19/4.19 guests use
  BusyBox 1.38.0, which has POSIX `$((...))` and 133 applets.
- 4.19's `v7_invalidate_l1()` uses `DCISW`, which `ldlt-arm-core` does not
  decode; the 4.19 build no-ops that function until the core models it.
  4.19 PAN/branch-hardening/strict-RWX/PSCI are disabled for the first boot.
- B05/`sleep` is resolved (FPA/NWFPE plus `LDRT` writeback). `sleep 1` returns
  and is in the guest eval. The SP804 now has a free-running clock and a
  deterministic mode; see `docs/known-issues.md` and
  `docs/results/2026-12-06-b05-free-running-clock.md`.
- Guest writes to `/v9fs` are fixed up to at least 1 MiB (virtio descriptor
  chain fix). The virtio used-ring index wraps modulo `QueueNum`; without it,
  multi-MiB `/v9fs` reads corrupt adjacent guest memory (KI-8, fixed).
  `misc/virtio-usedring-test.js` guards this.
- A bare `exit` is intercepted host-side and detaches cleanly; without that
  it would kill PID 1 (init is `sh`). Detach manually with `Ctrl-]`.
- Browser save/restore depends on the removed Chrome File System API and is
  still dead. The Rust 3.19 browser console serves a read-only packed
  `web/linux/v9fs.bin` through `ArchiveFs`; the headless Node share remains
  the writable path.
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
misc/linux-3.19/         3.19.8 kernel/BusyBox/DTB/initramfs build + README
misc/linux-4.19/         4.19.325 kernel/DTB build (reuses 3.19 rootfs)
misc/umpire-guest.c      freestanding ARM JSONL client (canonical events)
misc/umpire-play.c       freestanding ARM menu client
misc/game-app.c          freestanding ARM game-appliance menu
misc/build-game-app.sh   build the ARM game-appliance ELF
misc/*-demo.py           guest client demos
misc/*-check.py          deterministic / timer / KI-8 scenario drivers
scripts/pack-v9fs.py         pack a host share into web/linux/v9fs.bin
scripts/check_fork_delta.py  js/ patch -> covering-artifact inventory
scripts/mutation_test.py     CPU mutation negative control
scripts/armcore_diff.py      Rust core micro-programs vs the JS oracle
scripts/umpire_core_diff.py  bare-metal UMPIRE vs qemu-arm
rust/arm9p-native/       std HostFs over a host directory (virtio-9p backing)
rust/arm9p-wasm/         wasm C ABI shim + JS host imports
rust/arm-wasm/           wasm32 machine: ldlt-arm-core + ELF loader + syscall shim
rust/arm-linux-wasm/     wasm32 Linux 3.19/4.19 machine + lterm + ArchiveFs
rust/game-core/          no_std games + contract + two-player referee
rust/referee-cli/        one authority, two clients (TCP / shared folder)
rust/player-cli/         terminal client for the referee
rust/game-guest/         no_std ARM appliance menu staticlib
rust/arm-cli/            micro-program trace driver
rust/arm-run/            ELF loader + bare-metal runner + Linux 3.10/3.19/4.19 --boot
../ldlt-gpu-device/      deterministic GLES device for syscall 400 (B28; standalone crate)
scripts/gpu-check.py     scripted GPU appliance hash gate
scripts/arm-gpu-frame-check.mjs  wasm GPU framebuffer + hash gate
rust/umpire-guest/       no_std UMPIRE staticlib + C ABI shim
eval.sh                  fast + boot eval runner
web/linux/               /linux/ page: wasm console, 3.19/4.19 blobs, v9fs.bin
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
