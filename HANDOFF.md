# HANDOFF — 2026-12-06

> **Update (2026-12-12): Linux 3.19.8 and the browser console.**
> `make linux-3.19-build` / `linux-3.19-check` boot Linux 3.19.8 to `~ #`
> with 64 MiB RAM and a 133-applet musl BusyBox 1.38.0. `rust/arm-linux-wasm`
> runs the same image on wasm32 with `lterm` on `ttyAMA0`; `/linux/` is live,
> and `make linux-wasm` packs the host `share/` into `web/linux/v9fs.bin` for
> a read-only `ArchiveFs` (with a two-file `DemoFs` fallback). The native 9P
> paths are unchanged; browser save/restore (KI-4) is still the open lane.
> See `docs/results/2026-12-12-linux-3.19-toolbox.md` and
> `docs/results/2026-12-12-linux-3.19-wasm-share.md`.

> **Update (2026-12-08, wrap-up): the Rust CPU boots Linux 3.10 and the
> appliance now has nine games.** Linux 3.10 reaches `~ #` on
> `arm-core` + `arm-devs` + `arm-run`; Rust virtio-9p mounts `/v9fs`; the full
> guest suite passes **46/46**. Lokarta: World Maker is game **9**
> (`lokarta-world-maker`), with generated data, a Python rules oracle and
> `make world-maker-check`. Everything is committed and pushed on `main`
> (arm-js `b7ab708`; lokarta `1b9c69c`). Next: Rust P2 differential parity,
> then P3 + WFI/WFE idle. Read
> [`docs/journal/2026-12-08-wrap.md`](docs/journal/2026-12-08-wrap.md) for the
> full state, verification table, commands and gotchas.

> **Update (2026-12-06, later session): B05/KI-1 and the SP804 time model are
> resolved.** `sleep` was FPA/NWFPE plus a missing `LDRT` writeback, not a
> frozen clocksource. The SP804 now derives a free-running counter from
> `System.now_ns()` and supports `HEADLESS_DETERMINISTIC_TIME=1`. B10/B11 are
> done (15-payload corpus + `qemu-arm` differential), and UMPIRE has
> JSONL/menu guest clients. Use the root `Makefile` (`make help`) for the
> reproducible scenarios. See `docs/results/2026-12-06-ki1-sleep-fixed.md`,
> `docs/results/2026-12-06-b05-free-running-clock.md`,
> `docs/results/2026-12-06-reproducibility-makefile.md`, and `docs/status.md`.

> **Update (2026-12-06, Sprint 4 / 4.5 / B17a): the gate is reproducible and
> the Rust CPU runs a real application.** The third-party review drove a
> "gated core" sprint: CI on every push, pinned toolchain/Node/image digest, a
> fork-delta inventory, the CPU corpus in the gate, a mutation negative
> control, and a measured determinism envelope. The JS oracle bug KI-12
> (`MULS`/`MLAS` Z) is fixed. `rust/arm-core` now executes the freestanding
> UMPIRE menu client bare-metal (no Linux/MMU/devices):
> `make umpire-core`. See `docs/results/2026-12-06-sprint4.md`,
> `docs/results/2026-12-06-sprint4-5.md`,
> `docs/results/2026-12-06-b17a-umpire-core.md`, and
> `docs/sprints/2026-12-06-rust-boot-sow.md`.

This is the “last day on the job” manual. The chat is disposable; this file and
`docs/` are the durable memory. If you only have ten minutes, read this and
`docs/frontier/README.md`.

## If you remember only three things

1. **Ground truth lives in the repo, not in the conversation.** Run the tests,
   read `docs/status.md`, `docs/backlog.md`, `docs/known-issues.md`, and
   `git log`. Research notes are probes, not claims.
2. **B05/KI-1 is resolved, and Linux 3.10 and 3.19 both boot on the Rust
   CPU** (`make rust-boot`, `make linux-3.19-boot`; the browser console is
   `/linux/`). Remaining work is P2/P3 parity, WFI/WFE idle, virtio-rng, and
   the browser save/restore lane — not another emulator. Use `make check`
   (needs Docker), `make ci-local` (Docker-free), `make scenarios`, and
   `make external`.
3. **The ARMv6/3.10 initiative is a proposal, not a project.** The M0 oracle
   gate comes first; QEMU likely has no PB1176. Read
   `docs/initiatives/2026-12-06-armv6-linux310-rust.md` and
   `docs/research/2026-12-06-armv6-review-synthesis.md` before touching it.

## What is close to the ground (verified)

- **Repo/fork:** `origin` = `git@github.com:jpeckenpaugh/arm-rs-livive-net.git`;
  `upstream` = `git@github.com:ozaki-r/arm-js.git`; branch `main`.
- **Checkpoint:** tag `checkpoint-2026-12-06` marks the pre-handoff snapshot;
  this file is committed on top (see `git log -1`).
- **Eval state:** `./eval.sh` → 21 unittest tests (20 pass, 1 skipped),
  15 Rust tests (11 protocol + 4 fuzz), 15 wasm 9P checks, 46/46 guest checks.
- **Green gate:** `make check` = fast + boot + 5-payload CPU gate (**needs
  Docker**). `make ci-local` is the Docker-free mirror; `make payload-gate`
  runs all 15 payloads and is required on push in CI.
- **Rust core:** `make arm-core-test` (28 tests), `make arm-core-diff`
  (22/22 vs the JS oracle), `make arm-run-check` (loader seam),
  `make umpire-core` / `make umpire-core-check` (bare-metal UMPIRE vs
  qemu-arm).
- **Working fixes:**
  - virtio descriptor-chain fix: 2 KiB, 10 KiB, and 1 MiB guest writes are
    byte-correct (`js/virtio.js`);
  - virtio used-ring index wraps modulo `QueueNum`; multi-MiB reads/`tail` no
    longer corrupt the guest tty (`misc/virtio-usedring-test.js`);
  - executable mode bits through 9P (`p9_exec`);
  - 9P fuzz/msize/name guards (`rust/arm9p`);
  - SP804 `TIMCLK` corrected to 1 MHz (`js/vexpress.js`);
  - free-running SP804 clock + deterministic time mode; host-timed debug
    snapshots disabled in deterministic mode (byte-identical traces);
  - root `Makefile`: `make check` (Docker) / `make ci-local` / `make scenarios`
    / `make external` / `make mutation` / `make determinism-envelope`;
  - CI (`.github/workflows/ci.yml`) runs fast + boot + required payload gate +
    determinism + bare-metal UMPIRE on push;
  - fork-delta inventory (`docs/fork-delta.md`) maps every `js/` patch to a
    covering test; `make fork-delta`;
  - `rust/arm-core` executes the UMPIRE menu client bare-metal with a flat ELF
    loader and a three-syscall shim;
  - CP1/FPA→UND, `LDRT` writeback, guest MMU/`udf` aborts, `MOVT`, DSP halfword
    multiply, `PKH`, and `Number64` borrow fixes (CPU core);
  - UMPIRE guest clients: freestanding ARM binaries running `umpire-core`
    (`misc/build-umpire-guest.sh`; JSONL `umpire-guest`, menu `umpire-play`;
    demos `misc/umpire-guest-demo.py`, `misc/umpire-play-demo.py`);
  - browser demo: the real `umpire-play` ARM ELF runs on the Rust CPU compiled
    to wasm32 (`rust/arm-wasm` + `web/hypervisor.js`), published at
    <https://arm-rs.livive.net/>; `make web-check` is the headless gate.
  - two-player referee: `rust/game-core` + `rust/referee-cli` host UMPIRE 2P
    and Checkers 2P over TCP or a shared folder; `make referee-check`;
  - ARM appliance menu: `rust/game-guest` + `misc/game-app.c` boot one ARM ELF
    into a game-first menu (UMPIRE 1P/2P, Checkers 1P/2P, Theseus, Lokarta,
    Chess, Minesweeper, Colour Cube, Byte-Y-Mice); `make game-app`,
    `make game-app-check`; `web/game-appliance.elf` is the browser asset.
  - action contract UI: `game-core` publishes `ActionSet`; the guest emits a
    hidden OSC manifest and the browser shows only valid buttons; raw input is
    behind `⌨ debug`.
  - Theseus 1P port: vendored `theseus-sm`, `game-core` adapter; manual +
    Autopilot/auto-step/Take control with relay-memory view and heading glyphs;
    see `docs/results/2026-12-07-theseus-port.md` and
    `docs/results/2026-12-07-theseus-autopilot.md`.
  - Lokarta 1P port: vendored `textcore`, 1 MiB bump allocator, dynamic action
    sets; see `docs/results/2026-12-07-lokarta-port.md`.
  - Byte-Y-Mice 1P port: vendored `bym-core` (`vendor/bym-livive-net`), 15×19
    maze chase with crumb/cheese/shield/speed/boots power-ups and six creature
    behaviors; see `docs/results/2026-12-07-byte-y-mice-port.md`.
- **Known blockers:** browser save/restore is dead (Chrome FS API); the Rust
  3.19 browser console has a read-only `ArchiveFs` share but no host
  filesystem backend. The stock 3.10 guest `ash` lacks `$((...))`; 3.19
  BusyBox 1.38.0 has POSIX math and 133 applets. PB1176 has no virtio-9P;
  QEMU has no PB1176.
  (KI-8 large-file read/`tail` is fixed; `sleep`/B05 is resolved; SP804 has a
  free-running clock and a deterministic mode.)
- **Submodules:** pinned in `.gitmodules` and `.git/` gitlinks. A fresh clone
  needs `git submodule update --init --recursive`.

## What is up in the air (proposal, analogy, experiment)

- **ARMv6 + Linux 3.10 armel + Rust `no_std` + side-cars:** proposal only. The
  claimed reduction is real along CPU/MMU, but it also changes board, boot
  protocol, ABI, toolchain, and possibly the oracle. Do not claim it isolates
  only the ISA.
- **PB1176/QEMU (verified 2026-12-06, QEMU 10.0):** there is no PB1176 machine.
  `realview-eb` is ARM926EJ-S, `realview-eb-mpcore` is ARM11MPCore, and
  `realview-pb-a8`/`realview-pbx-a9` are ARMv7; only `raspi0`/`raspi1ap` are
  ARM1176. M0 therefore needs real PB1176 hardware or the documented raspi0
  re-scope before any ARMv6 core work.
- **Side-car architecture:** clock/console/loader/trace are plausible; the
  interfaces (`advance(n) ≡ n·step`, WFI stutter equivalence, IRQ sampling,
  ownership of time/SP804/GIC, mailbox trace) are not yet specified.
- **LLM determinism / entangled randomness:** conceptual probes. Useful as a
  vocabulary and a test-design template, not as proof about Gemma/Mac Mini.
- **Dimensional reduction / frontier map:** a coordinate system, not a truth
  claim. Use it to ask “which axis?” and then delete or revise what evidence
  contradicts.
- **Performance/productization/timelines:** not established. Treat estimates as
  guesses.

## What the human is trying to do

- Build durable, agent-readable artifacts; prefer local git commits and push to
  the fork; keep the tree clean.
- Move quickly and autonomously; unblock what is possible, defer what is not,
  and document blockers.
- Explore dimensional reduction across emulators, LLMs, deterministic
  appliances, and ports; do not confuse a surrogate with a reduced copy.
- Keep time and randomness explicit; treat outputs as the oracle.
- The human will do manual testing after implementation turns; do not leave the
  tree in a red or half-committed state.

## First hour

1. `git status -sb`; `git remote -v`; `git log --oneline -10`.
2. Read `HANDOFF.md`, `docs/frontier/README.md`, `docs/status.md`,
   `docs/backlog.md`, `docs/known-issues.md`.
3. Run `./eval.sh --fast`; run `./eval.sh` if changing behavior.
4. If touching the emulator: both 3.10 and 3.19 boot; continue broader A32
   coverage and P2/P3 parity, then WFI/WFE idle. The browser/OPFS lane
   (B13–B15) is separate and lower priority.
5. If touching ARMv6: do **M0 only** — establish a reference PB1176/3.10 armel
   boot or explicitly re-scope. Do not write the Rust core before M0 passes.

## Traps

- Don’t treat research notes, analogies, or reviews as facts; they are scaffolds.
- Don’t use `setTimeout`/`Date.now()` as guest time; model time as
  `Start + ticks` and deadlines.
- Don’t start a second emulator as a detour; B05 is resolved.
- Don’t delete the remaining expensive skip (`test_large_9p_seek`); KI-8 is
  fixed and covered by `misc/virtio-usedring-test.js`.
- Don’t revert the virtio chain fix, the 9P mode bits, or port 8181 in
  `misc/simple-http-server.rb` without a reason.
- Don’t claim determinism from `no_std`, a seed, or temperature 0.
- Don’t assume QEMU PB1176, 9P on PB1176, or that “same kernel” means same
  binary.
- Don’t add side-cars before a requirement exists; each one is another system
  to debug.

## Where truth lives

| Question | Artifact |
|---|---|
| What is the current state? | `docs/status.md` |
| What is next / what is blocked? | `docs/backlog.md` |
| What is broken and how? | `docs/known-issues.md` |
| How do I run/interpret tests? | `docs/eval.md`, `eval/README.md` |
| How does the emulator/9P/eval work? | `docs/architecture.md` |
| What is the cross-project map? | `docs/frontier/README.md` |
| Why did we choose this? | `docs/decisions/` |
| What happened on a date? | `docs/journal/`, `docs/results/` |
| How do I reproduce a scenario? | `Makefile` (`make help`) |
| What did the reviewers say? | `docs/reviews/` |
| What is the current sprint plan? | `docs/sprints/` |
| What is the ARMv6 proposal? | `docs/initiatives/`, `docs/research/*armv6*` |
| What is the Python→Rust parity method? | `docs/research/2026-12-06-output-parity-python-rust.md` |
| What is the UMPIRE RPS status? | `vendor/umpire-livive-net/README.md`, `docs/initiatives/2026-12-06-umpire-rps.md` |

## What is actually next

1. **A32 coverage + P2/P3 parity** — broader instruction coverage and the
   remaining qemu-arm/trace parity (B20).
2. **Device/idle follow-ups** — virtio-rng, WFI/WFE idle fast-forward for
   native interactive boots, and the browser save/restore lane. The boot and
   device milestones (B18/B19) are done for both 3.10 and 3.19.
3. **B24/B25** — host-seam hardening and rot-vector cleanup (review follow-up).
4. **B13–B15** — async `HostFs` + OPFS browser lane (separate, lower priority).
5. **UMPIRE RPS-0** — implemented in `vendor/umpire-livive-net` (44 core tests,
   28/28 conformance, ABI v2 journal). The arm-js guest clients run in the
   Linux guest; the menu client also runs bare-metal on `arm-core`.
6. **Two-player referee + appliance menu** — v0 shipped; see
   `docs/results/2026-12-07-two-player-referee-and-menu.md`. Next: commit/reveal
   hardening, more games, and a wasm/browser referee if needed.

Reproduce: `make ci-local` (Docker-free), `make check` (green gate, needs
Docker), `make scenarios` (determinism/timer/KI-8), `make umpire-core`
(bare-metal UMPIRE), `make referee-check` (two-player UMPIRE/Checkers),
`make game-app` (ARM appliance menu), `make external` (payload corpus + guest
clients).

The ground is smaller than it looks, but it is real: a pushed fork, a green eval
suite, a fixed 9P write path, and a deterministic timer. Keep those. Everything
else is allowed to change.
