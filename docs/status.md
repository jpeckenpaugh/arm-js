# Status

As of **2026-12-12**, local work is based on upstream `5afce12` and is
committed on `main` (fork: `jpeckenpaugh/arm-rs-livive-net`). The 2026-12-06
session resolved the long-standing `sleep`/timer blocker (KI-1): it was a
userspace FPA coprocessor trap plus a missing `LDRT` writeback, not a frozen
clocksource.

## Ready / verified

| Capability | Evidence |
|---|---|
| Boot the stock image headlessly to `~ #` | `node misc/headless.js` |
| Interactive UART, clean detach | `Ctrl-]`; `exit` auto-detaches |
| Rust 9P2000.u engine | published `ldlt-arm9p` 0.1.0; `make rust-9p-check` mounts and exercises `/v9fs` |
| Wasm 9P bridge + Node HostFs | `node misc/rust9p-selftest.js` → 15 checks |
| Guest mounts host dir at `/v9fs` | `./run-9p.sh`, `mount` shows `armjs ... type 9p` |
| Guest reads host files (incl. 10 KiB) | `p9_host_large_*` checks |
| Guest writes 2 KiB / 10 KiB / 1 MiB | virtio descriptor-chain fix; host bytes match |
| Guest rename/remove/small append | `p9_*` checks |
| Guest `sleep` / FPA via NWFPE | `sleep 1` returns; `RESULT sleep PASS` |
| Execute host scripts from `/v9fs` | `p9_exec` (mode bits propagated) |
| 9P fuzz / oversized-frame guards | `cargo test` (4 fuzz + 11 protocol tests) |
| ARM payload differential oracle | `python3 eval/payload_diff.py` → 15/15 vs `qemu-arm` |
| UMPIRE guest clients | `umpire-guest-demo.py` (JSONL) and `umpire-play-demo.py` (menu) |
| Browser UMPIRE demo | real ARM ELF on the Rust CPU in wasm32 (`rust/arm-wasm`, `web/`), <https://arm-rs.livive.net/> |
| Browser Linux 3.19 demo | `make linux-wasm-serve`; wasm32 VExpress machine + `lterm`, BusyBox 1.38.0 shell, optional packed host `share/` at `/v9fs` (`web/linux/v9fs.bin`, read-only `ArchiveFs`) with `DemoFs` fallback; `make linux-wasm-check` |
| Two-player referee | `make referee-check` → UMPIRE 2P + Checkers 2P (published `ldlt-checkers` 0.1.0); TCP + shared-folder transport, one `no_std` authority |
| State-conditioned actions | Guest publishes `ActionSet` via OSC; browser shows only valid buttons, raw input hidden behind debug |
| Theseus (1P maze) | published `ldlt-theseus` 0.1.0, `game-core` adapter, manual + Autopilot/Step/Take control, host auto-step, heading glyphs, relay-memory view; 83 core tests |
| Lokarta (1P RPG) | `textcore` vendored, 1 MiB bump allocator, sidecar ASCII art, numbered action menu/player view, dynamic action sets; 174 core tests |
| Chess (1P/2P) | published `ldlt-chess` 0.1.0, piece-first move selection, AI step for 1P, promotion suffixes, 121 core tests at port |
| Minesweeper (1P) | published `ldlt-mines` 0.1.0, cursor board, safe first reveal, flags, masked view; 134 core tests at port |
| Colour Cube (1P) | published `ldlt-color-cube` 0.1.0, 18 face turns, seeded 25-turn scramble, facelet view; 147 core tests |
| Byte-Y-Mice (1P) | published `ldlt-bym` 0.1.0, 15×19 tick-driven maze chase with `+`/`-`/`|` wall runs, crumb/cheese/shield/speed/boots, six creatures, heading arrows, seeded generated boards, life-loss Try-again beat, animated presentation frames, deterministic demo auto-play, repeatable `step`; 181 core tests at port |
| Lokarta: World Maker (1P) | seeded RPG port (`lokarta-world-maker` contract), generated scene/venue/foe tables, town/shop/inn/hall, forest encounters with target selection, spells/boost, inventory, loot, leveling/stat allocation, defeat recovery, snapshot/restore; 184 core tests (suite total) |
| ARM appliance menu | game-first menu then play mode; `make game-app-check` boots UMPIRE 1P/2P, Checkers, Theseus, Lokarta, Chess, Minesweeper, Colour Cube, Byte-Y-Mice, and Lokarta: World Maker (nine games) |
| GPU appliance (B28) | `syscall 400` hypercall serviced by `arm-run`; menu item 10 renders a 128×128 GLES frame with published `ldlt-gles` 0.1.0 through the standalone `ldlt-gpu-device` 0.1.0 crate, prints an ANSI preview and FNV hash. `make gpu-device-test` runs the sibling device crate tests; `make gpu-check` → `0x09bf7db223e17525`; `make gpu-check-negative` rejects a corrupt stream. The wasm browser machine (B28d) services the same hypercall through a static bump allocator, copies the RGBA8 frame into guest RAM, and exports `arm_gpu_fb_*`/`arm_gpu_present_seq`; `make gpu-frame-check` asserts the same hash headlessly. `/gpu.html` shows that guest frame next to the separately labelled `ldlt_gpu_web.wasm` host sidecar spinning Human-in-the-Loop at 320×320 (sequence SHA-256 `82020feb…b496`). |
| Reproducible scenarios | `make check`, `make scenarios`, `make external` |
| UMPIRE RPS-0 | published `ldlt-umpire` 0.1.0; 44 core tests + 28/28 conformance; scenario fixtures remain under `vendor/umpire-livive-net/` |
| Machine-readable eval + forensics + trace + coverage | `./eval.sh --json`, `eval/README.md` |
| Automated eval | `./eval.sh` → 21 tests, 20 passed, 1 skipped; 46/46 guest checks |
| Fast eval | `./eval.sh --fast` |
| SP804 timer clock | free-running from `System.now_ns()`; 1 MHz; `HEADLESS_DETERMINISTIC_TIME=1` mode |
| Reproducible gate | `make ci-local`; `.github/workflows/ci.yml`; `rust-toolchain.toml`; image digest pin; `scripts/check_fork_delta.py` (15 deltas) |
| CPU corpus in the green gate | `make check` → 5/5 subset; CI/push → `make payload-gate` 15/15 vs `qemu-arm` |
| Mutation negative control | `make mutation` → 18/20 killed; survivors are real coverage gaps |
| Determinism envelope + leak control | `make determinism-envelope` (100k–2M identical); `make determinism-negative` (injected leak → red) |
| Rust core | published `ldlt-arm-core` 0.1.2 (ARMv7 ID registers + barrier options); `make arm-core-diff` → 22/22 micro-programs vs the JS CPU oracle |
| Rust loader + boot | `make arm-run-check` validates the DTB and load ranges; `make rust-boot`, `make linux-3.19-check`, and `make linux-4.19-check` boot real kernels to `~ #` |
| **Bare-metal UMPIRE on the Rust core** | `make umpire-core-check` → 8/8 transcripts vs `qemu-arm`; `make umpire-core` plays the game interactively |
| **Linux 3.10 boots on the Rust CPU** | `make rust-boot` → guest `~ #`; `make rust-boot-check` reaches the prompt, echoes a marker, and exits 0 (13,995,356 steps, ~0.4 s, deterministic) |
| **Linux 3.19.8 boots on the Rust CPU** | `make linux-3.19-build` then `make linux-3.19-check`; pinned Debian stretch/GCC 6.3 kernel, musl-static BusyBox 1.38.0 (133 applets incl. `vi`, `less`, `clear`, `top`, `sed`, `awk`, `wget`, `nc`), 64 MiB RAM, gzip initramfs, `/v9fs` share, shell + marker |
| **Linux 4.19.325 boots on the Rust CPU** | `make linux-4.19-build` then `make linux-4.19-check`; same 64 MiB guest/rootfs, 7.82 MB Image at `0x8000`, initramfs at 16 MiB, `/v9fs`, 92.8M native steps |
| **Linux 4.19.325 in the browser** | `/linux/?kernel=4.19` or the header selector; `make linux-4.19-wasm-check` → 94.0M steps, BusyBox/math/9P |
| **Rust virtio-9p + `/v9fs`** | `make rust-9p-check` mounts a host share, reads a host file, writes from the guest, and verifies host sync |
| **Full guest suite on the Rust appliance** | `make rust-eval` → **46/46** `RESULT ... PASS`, `/v9fs` host sync ok (~3 s) |

Latest durable snapshots:

- [`results/2026-12-12-linux-4.19.md`](results/2026-12-12-linux-4.19.md) — Linux 4.19.325 native + wasm, dual-kernel selector
- [`results/2026-12-12-linux-3.19-wasm.md`](results/2026-12-12-linux-3.19-wasm.md) — initial browser boot (superseded by `-toolbox` and `-wasm-share`)
- [`results/2026-12-12-linux-3.19-wasm-share.md`](results/2026-12-12-linux-3.19-wasm-share.md) — browser console packs host `share/` into `/v9fs`
- [`results/2026-12-12-linux-3.19-toolbox.md`](results/2026-12-12-linux-3.19-toolbox.md) — 64 MiB RAM + 133-applet console/network toolbox
- [`results/2026-12-12-linux-3.19-boot.md`](results/2026-12-12-linux-3.19-boot.md) — Linux 3.19.8 boots to `~ #`
- [`results/2026-12-08-world-maker.md`](results/2026-12-08-world-maker.md) — Lokarta: World Maker appliance port
- [`results/2026-12-08-rust-linux-boot.md`](results/2026-12-08-rust-linux-boot.md) — Rust CPU boots Linux 3.10 to `~ #`
- [`results/2026-12-08-rust-boot-instruction-census.md`](results/2026-12-08-rust-boot-instruction-census.md) — full JS boot census
- [`results/2026-12-05-sprint0-1.md`](results/2026-12-05-sprint0-1.md)
- [`results/2026-12-05-sprint2.md`](results/2026-12-05-sprint2.md)
- [`results/2026-12-05-b05-blocked.md`](results/2026-12-05-b05-blocked.md)
- [`results/2026-12-06-b05-timer-probe.md`](results/2026-12-06-b05-timer-probe.md)
- [`results/2026-12-06-b05-free-running-clock.md`](results/2026-12-06-b05-free-running-clock.md)
- [`results/2026-12-06-ki1-sleep-fixed.md`](results/2026-12-06-ki1-sleep-fixed.md)
- [`results/2026-12-06-b10-payload-corpus.md`](results/2026-12-06-b10-payload-corpus.md)
- [`results/2026-12-06-umpire-guest-client.md`](results/2026-12-06-umpire-guest-client.md)
- [`results/2026-12-06-reproducibility-makefile.md`](results/2026-12-06-reproducibility-makefile.md)
- [`results/2026-12-06-frontier-and-initiative.md`](results/2026-12-06-frontier-and-initiative.md)
- [`results/2026-12-06-sprint4.md`](results/2026-12-06-sprint4.md)
- [`results/2026-12-06-sprint4-5.md`](results/2026-12-06-sprint4-5.md)
- [`results/2026-12-06-b17a-umpire-core.md`](results/2026-12-06-b17a-umpire-core.md)
- [`results/2026-12-06-browser-wasm-umpire.md`](results/2026-12-06-browser-wasm-umpire.md)
- [`results/2026-12-07-two-player-referee-and-menu.md`](results/2026-12-07-two-player-referee-and-menu.md)
- [`results/2026-12-07-action-contract-ui.md`](results/2026-12-07-action-contract-ui.md)
- [`results/2026-12-07-theseus-port.md`](results/2026-12-07-theseus-port.md)
- [`results/2026-12-07-theseus-autopilot.md`](results/2026-12-07-theseus-autopilot.md)
- [`results/2026-12-07-lokarta-port.md`](results/2026-12-07-lokarta-port.md)
- [`results/2026-12-07-remaining-cores-menu.md`](results/2026-12-07-remaining-cores-menu.md)
- [`results/2026-12-07-byte-y-mice.md`](results/2026-12-07-byte-y-mice.md)
- [`results/2026-12-07-lokarta-render.md`](results/2026-12-07-lokarta-render.md)
- [`../HANDOFF.md`](../HANDOFF.md) — last-day manual (ground vs air, traps)

## Sprint 4 — Gated Core (2026-12-06)

The straight-to-B16 plan was revised after the third-party review
(`docs/reviews/`). Four turns first made the gate reproducible and
breakage-sensitive, then landed the first Rust core artifact:

- **B21** — CI workflow, `rust-toolchain.toml`, `.nvmrc`, payload image pinned
  by digest, fork-delta inventory (`docs/fork-delta.md`,
  `scripts/check_fork_delta.py`), `make ci-local`.
- **B22** — payload subset enforced by `make check` (`make cpu-gate`), and a
  mutation negative control (`make mutation`, 18/20 killed).
- **B23** — determinism envelope (`make determinism-envelope`), injected-leak
  negative control (`make determinism-negative`), full-boot deterministic
  replay.
- **B16** — `rust/arm-core` `no_std` skeleton (`Bus`/`Trap`/`Host`/`Cpu`),
  `rust/arm-cli`, a JS-oracle harness, and `make arm-core-diff` (12/12 at
  B16; 22/22 after B17a).

Full sprint record: [`results/2026-12-06-sprint4.md`](results/2026-12-06-sprint4.md).
SOW: [`sprints/2026-12-06-sprint4-sow.md`](sprints/2026-12-06-sprint4-sow.md).

### Sprint 4.5 — preconditions (2026-12-06)

- **KI-12 fixed** in the JS oracle: `MULS`/`MLAS` now derive Z from the low 32
  bits (long multiplies keep the 64-bit zero test). The B16 differential grew
  to 15/15 including a low-word-zero case.
- **Full payload lane promoted**: `make payload-gate` runs all 15 payloads and
  is required on push in CI; `make cpu-gate` stays the 5-payload local subset.
- **`rust/arm-run` loader seam**: `make arm-run-check` validates the DTB magic
  and the image/initrd load ranges; `--boot` then runs 3.10 or 3.19 to the
  guest shell.

Record: [`results/2026-12-06-sprint4-5.md`](results/2026-12-06-sprint4-5.md).
Sprint 5+ plan: [`sprints/2026-12-06-rust-boot-sow.md`](sprints/2026-12-06-rust-boot-sow.md).

### B17a — bare-metal UMPIRE (2026-12-06)

The freestanding ARM menu client `share/umpire-play` now runs on `arm-core`
with a flat-RAM ELF loader and a three-syscall shim (`read`/`write`/
`exit_group`) — no Linux, MMU, GIC, timers, or PL011. `make umpire-core` plays
interactively; `make umpire-core-check` diffs 8 scripted transcripts against
`qemu-arm`, including a full five-round game ending in hash
`0x48f2082f6ae60e09`. This is the first real application on the Rust CPU and a
forcing function for B17.

Record: [`results/2026-12-06-b17a-umpire-core.md`](results/2026-12-06-b17a-umpire-core.md).
ADR: [`decisions/0014-baremetal-umpire.md`](decisions/0014-baremetal-umpire.md).

## Blocked / known defects

See [`known-issues.md`](known-issues.md) for repros and hypotheses.

| ID | Issue | Impact | Severity | Status |
|---|---|---|---|---|
| KI-1 | `sleep` never expires / `MCR p1` on sleep path | blocks timers, scheduler, sleep | high | **resolved** |
| KI-8 | large-file `tail`/seek on `/v9fs` oopses | used-ring index now wraps; guarded by `misc/virtio-usedring-test.js` | medium | **resolved** |
| KI-9 | guest memory/`udf` faults killed the emulator | now delivered as `SIGSEGV`/`SIGILL`; guarded by payload 13 | high | **resolved** |
| KI-10 | `MOVT` mangled the high half of constants | silent wrong `movw`/`movt` values | high | **resolved** |
| KI-11 | DSP halfword multiply / `PKH` halted the loop | common compiler patterns stopped the CPU | medium | **resolved** |
| KI-12 | JS `MULS`/`MLAS` never set Z for a zero result | oracle bug caught by the Rust differential; fixed to use the low 32 bits | low | **resolved** |
| KI-4 | Browser 9P/save-restore dead (Chrome File System API removed) | browser parity lost | medium | open |
| KI-5 | Guest `ash` has no `$((...))` math | constrains guest scripts | low | constraint |
| KI-7 | 9P stat mode fixed at 0644 (no exec bit) | resolved; host scripts execute | — | resolved |

Resolved this session: KI-1 (`sleep`, FPA/NWFPE + `LDRT`), KI-2 (~2 KiB write
`EFAULT`), KI-3 (~10 KiB write tty corruption/oops), and KI-8 (large-file
`tail`/read oops). The write bugs were the virtio descriptor layout/chain; KI-8
was the virtio **used-ring index not wrapping modulo `QueueNum`**, which walked
past the ring and eventually overwrote the console `tty_struct`. It was not a
seek/`readpage`/Rread-scatter bug: Rread replies always fit and host bytes were
always correct. Guarded by the fast `misc/virtio-usedring-test.js` check (also
run by `eval/runner.py`). The new qemu-arm payload differential also found and
fixed core CPU bugs: register shift counts >= 32 (`Rs[7:0]`), `SMULL`/`SMLAL`
signed high word, register-form `ROR` (routed to RRX / unimplemented), `MOVT`
bit-range (silently corrupted every `movw`/`movt` constant), the DSP halfword
multiply family, `PKHBT`/`PKHTB`, and a `Number64.sub` borrow bug used by
`MLS`-based 64-bit division. Corpus is 15/15. The UMPIRE guest client
(`docs/results/2026-12-06-umpire-guest-client.md`) is the end-to-end proof: a
freestanding ARM binary running real `umpire-core` in the guest, matching the
canonical hash. Static armel glibc still cannot run: the stock kernel has
`CONFIG_KUSER_HELPERS=n`, a kernel-build constraint, not an emulator bug.

Timer model (B05 follow-up, **resolved**): the SP804 is now a free-running
counter derived from a single `System.now_ns()` time source, with deadlines
computed from `Load`/`Control`. Guest time tracks wall at **~1.00x**
(measured 1.0010-1.0021x) and `Value2` no longer repeats between ticks.
`HEADLESS_DETERMINISTIC_TIME=1` switches to instruction-derived virtual time
with byte-identical traces across runs. See
`results/2026-12-06-b05-free-running-clock.md`.

The default eval suite no longer needs the large-file seek skip for its own
sake; the placeholder remains documented rather than hidden.

## Deferred

- Rust P2/P3: the 15-payload qemu corpus has not been run on the Rust
  appliance, normalized JS-vs-Rust trace parity has not been published, and
  performance numbers are not formalized. The JS core remains the oracle.
- WFI/WFE idle halt + fast-forward so a native interactive Rust boot does not
  burn host instructions while the guest is idle. The wasm console throttles
  idle slices in JavaScript.
- Virtio-net (the 3.19 BusyBox has network applets but no NIC) and virtio-rng.
- Browser save/restore + writable host filesystem; the 3.19 console currently
  ships a read-only packed `ArchiveFs`.
- 4.19 first-boot features are off: PAN/domain, branch-predictor hardening,
  strict RWX, and PSCI. Re-enable one at a time after modeling.
- `ldlt-arm-core` does not model `DCISW`/`DCCSW`/`DCCISW`; the 4.19 build
  no-ops `v7_invalidate_l1` (KI-14).
- Rust CPU/MMU/device port: B16/B17a are done, Linux 3.10, 3.19, and 4.19 boot
  on the Rust CPU, and the guest suite passes over Rust 9P; remaining work is
  B20 parity.
- Async `HostFs` (`Step::Call` / `resume`) or browser Worker + OPFS backend.
- Browser OPFS port of save/restore and 9P.
- Performance benchmarks / JS-vs-Rust differential metrics.
- Non-`alloc` `no_std` variant.

## Completed since handoff

- Reproducible gate: CI, pinned toolchains/image digest, fork-delta inventory,
  CPU corpus in `make check`, mutation + determinism negative controls.
- Rust CPU core: `arm-core` skeleton, JS micro-oracle differential (22/22), and
  bare-metal UMPIRE (8/8 vs qemu-arm, hash `0x48f2082f6ae60e09`).
- Free-running SP804 clock + deterministic time mode; the 250 ms debug snapshot
  is disabled in deterministic mode so traces are byte-identical.
- 15-payload `qemu-arm` differential corpus; CPU core bugs fixed (shifts,
  SMULL, ROR, MOVT, DSP halfword multiply, PKH, Number64 borrow).
- UMPIRE JSONL/menu guest clients against the real `umpire-core`.
- Root `Makefile` with `make check` / `make scenarios` / `make external`.
- GPU appliance (B28): `syscall 400` hypercall, published `ldlt-gles` device
  wrapped by the standalone `ldlt-gpu-device` 0.1.0 crate (consumed via the
  `gpu-device` package alias), host/guest reference-scene hash
  `0x09bf7db223e17525`, and `make gpu-app` / `make gpu-check`.
- Browser GPU path (B28d): `arm-wasm` has an 8 MiB static bump allocator,
  services syscall 400 with native validation/errno semantics, copies the
  rendered frame into guest RAM, and exports framebuffer metadata plus a
  present counter. `make gpu-frame-check` pins `0x09bf7db223e17525` on wasm.

## Recommended next steps (ordered)

1. **Rust P2** — run the 15-payload qemu corpus on the Rust appliance, publish
   normalized JS-vs-Rust boot-trace parity, and close any remaining census
   gaps. Plan:
   [`sprints/2026-12-08-rust-linux-boot-sow.md`](sprints/2026-12-08-rust-linux-boot-sow.md).
2. **Rust P3 + idle** — WFI/WFE halt fast-forward, then boot time,
   instructions/sec, 9P MiB/s, and sleep-latency benchmarks (`make parity`).
3. **B24** — host-seam hardening (`realpath` containment, bounded `ShareFs`
   I/O, wasm malformed-input tests), from the review.
4. **B25** — close rot vectors (generated guest-check list, time-boxed skip,
   blob provenance).
5. **B13–B15** — async `HostFs` + OPFS browser lane.
6. **UMPIRE** — keep as the Tier-0 authority/adapter reference; guest clients
   already run in arm-js.

See [`backlog.md`](backlog.md) for the 20-turn plan and gates, and
[`reviews/2026-12-06-arm-js-review-synthesis.md`](reviews/2026-12-06-arm-js-review-synthesis.md)
for the third-party review that shaped this order.
