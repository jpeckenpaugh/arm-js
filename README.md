# arm-rs-livive-net

**The arm-js fork, continued: an ARMv7-A Versatile Express emulator, a Rust
`no_std` CPU port, and a deterministic UMPIRE authority.**

This repository was formerly `jpeckenpaugh/arm-js`; the upstream project
remains [ozaki-r/arm-js](https://github.com/ozaki-r/arm-js).

This repository is a fork of [ozaki-r/arm-js](https://github.com/ozaki-r/arm-js),
the original browser-based ARM emulator by Ryota Ozaki. The upstream project is
preserved here; this fork adds a headless terminal harness, a Rust `no_std` 9P
engine compiled to wasm, a host-directory share at `/v9fs`, an automated eval
suite, and a set of research notes about time, determinism, and dimensional
reduction.

The goal is to recognize the heritage without being mistaken for it: the
upstream browser emulator is the historical foundation, and the local work is a
separate research/porting layer on top.

## Heritage

The original **arm-js** is a JavaScript ARMv7-A emulator for a subset of the
ARM Versatile Express board. It boots Linux 3.10.29 and runs busybox processes.
Its historical features included suspend/resume, persistent storage through the
browser File System API, virtio-9p, and debugging views. The original browser
demo was tested on Chrome 33 beta and Firefox 27.

That browser-only path is best treated as **historical**: the persistent-storage
and browser 9P features depend on the Chrome File System API, which modern
browsers have removed. The upstream JavaScript core under `js/` remains the
reference for the CPU, MMU, CP15, and devices.

Upstream links:

- Repository: <https://github.com/ozaki-r/arm-js>
- Wiki: <https://github.com/ozaki-r/arm-js/wiki>
- Base commit for this fork: `5afce12`

## What this fork adds

- **Headless terminal harness:** boots the same kernel/initrd/DTB in Node and
  attaches UART0 to stdin/stdout (`misc/headless.js`).
- **Rust `no_std` 9P engine:** a portable 9P2000.u protocol engine
  (`rust/arm9p`) with a wasm bridge (`rust/arm9p-wasm`) and a Node host
  filesystem (`misc/rust9p.js`).
- **`/v9fs` share:** exports a host directory to the guest over virtio-9p
  (`run-9p.sh`).
- **Eval suite:** fast protocol checks plus a boot/guest session
  (`eval.sh`, `eval/`), with a root `Makefile` of reproducible scenarios.
- **CPU differential corpus:** static ARM payloads compared against
  `qemu-arm` (`eval/payloads/`, `eval/payload_diff.py`).
- **Deterministic guest time:** free-running SP804 plus
  `HEADLESS_DETERMINISTIC_TIME=1`.
- **UMPIRE guest clients:** freestanding ARM JSONL and menu clients running
  `umpire-core` in the guest (`misc/umpire-*.c`, `rust/umpire-guest/`).
- **Two-player referee + game appliance:** a `no_std` authority/referee and a
  single ARM appliance ELF with a game-first menu (UMPIRE, Checkers, Theseus,
  Lokarta, Chess, Minesweeper, Colour Cube, Byte-Y-Mice) over TCP or shared
  folder (`rust/game-core/`, `rust/referee-cli/`, `rust/game-guest/`).
- **Rust CPU core (in progress):** `rust/arm-core` (`no_std`) executes the
  freestanding UMPIRE menu client bare-metal via `rust/arm-run` — no Linux,
  MMU, or devices yet (`make umpire-core`, `make umpire-core-check`).
- **Reproducible gate:** GitHub Actions CI, pinned Rust/Node toolchains and a
  payload-image digest, a fork-delta inventory, CPU mutation and determinism
  negative controls (`make ci-local`, `make mutation`,
  `make determinism-envelope`).
- **Research and handoff docs:** the frontier map, time/entropy notes, the
  Python→Rust output-parity method, and the proposed ARMv6/3.10 initiative
  (`docs/`).

## At a glance

| Path | State |
|---|---|
| Headless boot to `~ #` | Works |
| Rust 9P engine + wasm bridge | Works; 2 KiB/10 KiB/1 MiB guest writes verified |
| Host `/v9fs` share | Works in the headless harness |
| Automated eval | Works; last recorded: 21 unittest tests (20 pass, 1 skipped), 46/46 guest checks |
| CPU differential corpus | Works; 15/15 payloads match `qemu-arm` (5 in `make check`, all 15 in CI) |
| Deterministic guest time | Works (`HEADLESS_DETERMINISTIC_TIME=1`); measured envelope + leak control |
| Rust CPU core | Runs UMPIRE bare-metal (`make umpire-core`); Linux boot is B19 |
| Browser UMPIRE demo | <https://arm-rs.livive.net/> — real ARM ELF on the Rust CPU in wasm32 |
| Two-player referee | Works; UMPIRE 2P + Checkers 2P, one `no_std` authority, TCP or shared folder (`make referee-check`) |
| State-conditioned actions | Guest publishes valid actions; browser shows only valid buttons, raw input behind debug |
| ARM game appliance | Works; one ARM ELF, game-first menu (`make game-app-check`): UMPIRE (1P/2P), Checkers (1P/2P), Theseus (1P), Lokarta (1P), Chess (1P/2P), Minesweeper (1P), Colour Cube (1P), Byte-Y-Mice (1P) |
| Reproducible gate | CI on push; `make ci-local`; 18/20 mutation kill |
| UMPIRE guest clients | Works; JSONL and menu clients match the golden hash |
| Legacy browser demo | Historical; browser 9P/save-restore depend on the removed Chrome File System API |
| ARMv6 + Linux 3.10 Rust initiative | Proposal only; M0 oracle gate not passed |

For current readiness, blockers, and test state, see
[`docs/status.md`](docs/status.md). The research notes are exploratory probes,
not claims of truth.

## Quick start

### Reproducible scenarios

```sh
make help                    # list targets
make ci-local                # fork-delta + fast eval (no Docker)
make check                   # fast + boot + 5-payload CPU gate (needs Docker)
make scenarios               # determinism (incl. leak control) + SP804 + KI-8
make umpire-core             # play UMPIRE bare-metal on the Rust CPU
make external                # Docker: payloads + UMPIRE clients + bare-metal diff
```

### Headless terminal

```sh
node misc/headless.js
```

Wait for `~ #`. `Ctrl-]` detaches; `exit` panics PID 1 and the harness
auto-detaches. `--9p DIR` (or `HEADLESS_9P=DIR`) enables the host share.

### Host directory at `/v9fs`

```sh
./run-9p.sh                 # exports ./share
./run-9p.sh --share /tmp/my-share
```

Inside the guest:

```sh
mount
ls -l /v9fs
```

### Evaluation

```sh
./eval.sh --fast            # cargo + wasm checks only
./eval.sh                   # one boot/guest session
./eval.sh --json /tmp/eval.json
```

### Legacy browser demo (historical)

```sh
ruby misc/simple-http-server.rb   # serves on http://localhost:8181/
# open http://localhost:8181/arm-js.html
```

The browser path depends on the original JavaScript emulator and the removed
Chrome File System API for persistence/9P. Use the headless path for the
maintained local experience.

## Build requirements

- **Node** for the headless harness and eval driver.
- **Rust** plus the `wasm32-unknown-unknown` target for the 9P bridge.
- **Python 3** for the eval suite.
- **Docker** with the cached `armjs-payload-builder:py312` image for the CPU
  corpus and guest clients (`sh eval/payloads/build.sh` builds it once).
- **Rust `armv7-unknown-linux-gnueabi` target** for the guest clients
  (`rustup target add armv7-unknown-linux-gnueabi`; the build script checks).
- **Ruby** only for the legacy browser server.

Submodules are required for the original terminal widget and the research
checkouts:

```sh
git submodule update --init --recursive
```

## Repository map

```text
js/                      upstream JavaScript emulator core
arm-js.html              upstream browser entry point
misc/headless.js         Node headless harness
misc/rust9p.js           Node HostFs + Rust9p adapter
misc/umpire-*.c          freestanding ARM UMPIRE clients
misc/game-app.c          freestanding ARM game-appliance menu
misc/build-game-app.sh   build the ARM game appliance
rust/arm9p/              Rust no_std 9P engine
rust/arm9p-wasm/         wasm C ABI bridge
rust/arm-core/           no_std A32 CPU core
rust/arm-wasm/           wasm32 machine: CPU + ELF loader + syscall shim
rust/arm-run/            ELF loader + bare-metal runner
rust/game-core/          no_std games + contract + two-player referee
rust/referee-cli/        one authority, two clients (TCP / shared folder)
rust/player-cli/         terminal client for the referee
rust/game-guest/         no_std ARM appliance menu staticlib
rust/umpire-guest/       no_std UMPIRE staticlib + C ABI shim
web/                     browser hypervisor + Pages site (arm-rs.livive.net)
eval.sh, eval/           automated eval suite
eval/payloads/           static ARM payload corpus + Docker toolchain
eval/payload_diff.py     qemu-arm differential runner
Makefile                 reproducible scenario targets
run-9p.sh                boot with ./share exported to /v9fs
.github/workflows/       CI and Pages deploy
vendor/                  research submodules (umpire, llw, wasm-fb, ...)
docs/                    architecture, status, backlog, research, decisions
HANDOFF.md               "last day" handoff for the next agent
AGENTS.md                agent entrypoint and working constraints
```

## Documentation

Start here depending on what you need:

- **Current state / what is next:** [`docs/status.md`](docs/status.md),
  [`docs/backlog.md`](docs/backlog.md)
- **Known defects:** [`docs/known-issues.md`](docs/known-issues.md)
- **Emulator/9P architecture:** [`docs/architecture.md`](docs/architecture.md)
- **How to run and extend tests:** [`docs/eval.md`](docs/eval.md)
- **Cross-project map:** [`docs/frontier/README.md`](docs/frontier/README.md)
- **Why decisions were made:** [`docs/decisions/`](docs/decisions/)
- **Research notes:** [`docs/research/`](docs/research/)
- **Proposed ARMv6/3.10 initiative:**
  [`docs/initiatives/2026-12-06-armv6-linux310-rust.md`](docs/initiatives/2026-12-06-armv6-linux310-rust.md)
- **Next-agent handoff:** [`HANDOFF.md`](HANDOFF.md)

## Heritage and license

The upstream emulator is Copyright 2012, Ryota Ozaki, dual licensed under the
MIT or GPL Version 2 licenses. This fork preserves that notice. Local Rust and
documentation work follows the same dual-license spirit; see the individual
crates and `LICENSE` terms.

Upstream project: <https://github.com/ozaki-r/arm-js>
Fork maintained at: <https://github.com/jpeckenpaugh/arm-rs-livive-net>
