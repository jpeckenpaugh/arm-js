# Documentation

Durable artifacts for future sessions. Start with `../AGENTS.md` for commands
and constraints, then use this index.

| Document | Purpose |
|---|---|
| [`../HANDOFF.md`](../HANDOFF.md) | Last-day manual: ground vs air, traps, first hour |
| [`frontier/README.md`](frontier/README.md) | Cross-project map: time, determinism, entropy, output parity, dimensional reduction |
| [`initiatives/2026-12-06-armv6-linux310-rust.md`](initiatives/2026-12-06-armv6-linux310-rust.md) | Proposed ARMv6Z + Linux 3.10 armel Rust/no_std + side-car initiative |
| [`initiatives/2026-12-06-umpire-rps.md`](initiatives/2026-12-06-umpire-rps.md) | UMPIRE: deterministic RPS authority (RPS-0 implemented) |
| [`initiatives/2026-12-12-linux-4.19-autopilot.md`](initiatives/2026-12-12-linux-4.19-autopilot.md) | Autopilot plan: Linux 4.19 native + wasm, alongside 3.19 |
| [`architecture.md`](architecture.md) | Components, data flow, host seams, 9P engine design |
| [`backlog.md`](backlog.md) | 20-turn backlog plus Sprint 4.5/4.6/5+ additions, gates, autonomy policy |
| [`status.md`](status.md) | Ready / blocked / deferred, with next steps |
| [`known-issues.md`](known-issues.md) | Reproducible defects and investigation notes |
| [`eval.md`](eval.md) | How to run and extend the eval suite; artifact policy |
| [`decisions/`](decisions/) | Architecture Decision Records (ADRs 0001–0015) |
| [`reviews/2026-12-06-arm-js-review-synthesis.md`](reviews/2026-12-06-arm-js-review-synthesis.md) | Third-party review synthesis (traditional + academic lenses) |
| [`sprints/2026-12-06-sprint4-sow.md`](sprints/2026-12-06-sprint4-sow.md) | Sprint 4 "Gated Core" SOW (B21–B23, B16) |
| [`sprints/2026-12-06-rust-boot-sow.md`](sprints/2026-12-06-rust-boot-sow.md) | Sprint 5+ plan: Rust boot to Linux at arm-js parity (superseded) |
| [`results/2026-12-08-rust-boot-instruction-census.md`](results/2026-12-08-rust-boot-instruction-census.md) | Full JS boot decode census + Rust gap analysis |
| [`results/2026-12-08-rust-linux-boot.md`](results/2026-12-08-rust-linux-boot.md) | **Rust core + devices boot Linux 3.10 to `~ #`** |
| [`results/2026-12-12-linux-3.19-boot.md`](results/2026-12-12-linux-3.19-boot.md) | Linux 3.19.8 boots on the Rust CPU (superseded by `-toolbox`) |
| [`results/2026-12-12-linux-3.19-wasm.md`](results/2026-12-12-linux-3.19-wasm.md) | Initial 3.19 browser boot (superseded by `-toolbox` and `-wasm-share`) |
| [`results/2026-12-12-linux-3.19-toolbox.md`](results/2026-12-12-linux-3.19-toolbox.md) | 3.19 guest: 64 MiB RAM + console/network BusyBox toolbox |
| [`results/2026-12-12-linux-3.19-wasm-share.md`](results/2026-12-12-linux-3.19-wasm-share.md) | Browser console packs the host `share/` into `/v9fs` |
| [`results/2026-12-12-linux-4.19.md`](results/2026-12-12-linux-4.19.md) | Linux 4.19.325 native + wasm; dual-kernel selector |
| [`results/2026-12-08-world-maker-triage.md`](results/2026-12-08-world-maker-triage.md) | World Maker intake: scope, data packs, and first-release plan |
| [`results/2026-12-08-world-maker.md`](results/2026-12-08-world-maker.md) | Lokarta: World Maker port record and verification |
| [`sprints/2026-12-08-rust-linux-boot-sow.md`](sprints/2026-12-08-rust-linux-boot-sow.md) | Execution-ready SOW: B17b–B20 boot Linux on the Rust core |
| [`journal/2026-12-05-headless-9p-eval.md`](journal/2026-12-05-headless-9p-eval.md) | Session provenance and discoveries |
| [`journal/2026-12-05-virtio-chain-fix.md`](journal/2026-12-05-virtio-chain-fix.md) | Root cause and fix for 9P write failures |
| [`journal/2026-12-06-ki8-used-ring-wrap.md`](journal/2026-12-06-ki8-used-ring-wrap.md) | KI-8: used-ring index wrap caused the large-file tty oops |
| [`journal/2026-12-06-movt-and-cpu-diff.md`](journal/2026-12-06-movt-and-cpu-diff.md) | MOVT bug found via qemu PC-range register comparison |
| [`results/2026-12-05-eval.md`](results/2026-12-05-eval.md) | Initial eval snapshot |
| [`results/2026-12-05-sprint0-1.md`](results/2026-12-05-sprint0-1.md) | Sprint 0 + 9P write fix snapshot |
| [`results/2026-12-05-b05-blocked.md`](results/2026-12-05-b05-blocked.md) | B05 `sleep` blocker evidence |
| [`results/2026-12-05-sprint2.md`](results/2026-12-05-sprint2.md) | B08/B09/B12 snapshot (fuzz, exec, workloads) |
| [`results/2026-12-06-frontier-and-initiative.md`](results/2026-12-06-frontier-and-initiative.md) | Frontier docs, submodules, and ARMv6 initiative handoff |
| [`results/2026-12-06-b05-timer-probe.md`](results/2026-12-06-b05-timer-probe.md) | SP804 clocksource probe (KI-1 reframing) |
| [`results/2026-12-06-ki1-sleep-fixed.md`](results/2026-12-06-ki1-sleep-fixed.md) | `sleep` fix: CP1/FPA + `LDRT` writeback |
| [`results/2026-12-06-b05-free-running-clock.md`](results/2026-12-06-b05-free-running-clock.md) | Free-running SP804 clock + deterministic time mode |
| [`results/2026-12-06-b10-payload-corpus.md`](results/2026-12-06-b10-payload-corpus.md) | qemu-arm differential corpus (15 payloads) |
| [`results/2026-12-06-umpire-guest-client.md`](results/2026-12-06-umpire-guest-client.md) | Freestanding ARM UMPIRE client in the guest |
| [`results/2026-12-06-reproducibility-makefile.md`](results/2026-12-06-reproducibility-makefile.md) | Root Makefile + deterministic/timer/KI-8 scenario checks |
| [`results/2026-12-06-browser-wasm-umpire.md`](results/2026-12-06-browser-wasm-umpire.md) | Browser UMPIRE on the Rust CPU via wasm32 (arm-rs.livive.net) |
| [`results/2026-12-07-two-player-referee-and-menu.md`](results/2026-12-07-two-player-referee-and-menu.md) | Two-player referee (UMPIRE/Checkers) + ARM appliance menu |
| [`results/2026-12-07-action-contract-ui.md`](results/2026-12-07-action-contract-ui.md) | Action contracts + state-conditioned browser buttons |
| [`sprints/2026-12-07-two-player-referee-and-menu-sow.md`](sprints/2026-12-07-two-player-referee-and-menu-sow.md) | Sprint SOW: two-player referee and appliance menu |
| [`results/2026-12-07-theseus-port.md`](results/2026-12-07-theseus-port.md) | Theseus 1P maze port (GAP/1 reference) |
| [`results/2026-12-07-theseus-autopilot.md`](results/2026-12-07-theseus-autopilot.md) | Theseus autopilot + relay-memory view |
| [`results/2026-12-07-lokarta-port.md`](results/2026-12-07-lokarta-port.md) | Lokarta / textcore 1P RPG port |
| [`results/2026-12-07-remaining-cores-menu.md`](results/2026-12-07-remaining-cores-menu.md) | Chess/Minesweeper/Colour Cube ports + game-first menu |
| [`results/2026-12-07-byte-y-mice-port.md`](results/2026-12-07-byte-y-mice-port.md) | Byte-Y-Mice maze chase port |
| [`results/2026-12-08-gpu-appliance.md`](results/2026-12-08-gpu-appliance.md) | GPU appliance (B28): syscall 400, vendored GLES device, menu item 10 |
| [`protocols/gap-1.md`](protocols/gap-1.md) | Game Authority Protocol v1 |
| [`sprints/game-port-template.md`](sprints/game-port-template.md) | Reusable port SOW/checklist |
| [`sprints/2026-12-07-action-contract-ui.md`](sprints/2026-12-07-action-contract-ui.md) | Sprint SOW: action contracts and dynamic UI |
| [`sprints/2026-12-08-gpu-appliance-sow.md`](sprints/2026-12-08-gpu-appliance-sow.md) | Sprint SOW: GPU hypercall + deterministic GLES device in the appliance |
| [`results/2026-12-06-sprint4.md`](results/2026-12-06-sprint4.md) | Sprint 4 "Gated Core" record (turn records `-t1`..`-t4`) |
| [`results/2026-12-06-sprint4-5.md`](results/2026-12-06-sprint4-5.md) | Sprint 4.5 preconditions: KI-12, required payload gate, `arm-run` loader |
| [`results/2026-12-06-b17a-umpire-core.md`](results/2026-12-06-b17a-umpire-core.md) | Bare-metal UMPIRE on `arm-core` vs qemu-arm |
| [`research/2026-12-08-appliance-application-scan.md`](research/2026-12-08-appliance-application-scan.md) | Scan of `~/git` for appliance candidates: TINY, LodaLiteWeb, Lodolite, OCR, Lokarta |
| [`research/2026-12-06-wasm-fb-time-model.md`](research/2026-12-06-wasm-fb-time-model.md) | wasm-fb deterministic time model: lessons for B05 |
| [`research/2026-12-06-entangled-time-random.md`](research/2026-12-06-entangled-time-random.md) | Start/tick/entropy model for entangled vs diverging randomness |
| [`research/2026-12-06-llm-determinism.md`](research/2026-12-06-llm-determinism.md) | Problem-space probe and diagnostic protocol for local LLM determinism |
| [`research/2026-12-06-tiny-rs-dimensional-reduction.md`](research/2026-12-06-tiny-rs-dimensional-reduction.md) | tiny-rs as a Tier-0 reduced fixture for LLM determinism |
| [`research/2026-12-06-output-parity-python-rust.md`](research/2026-12-06-output-parity-python-rust.md) | Output-based Python→Rust port validation (PTY/pyte/diffs) |
| [`research/2026-12-06-armv6-review-synthesis.md`](research/2026-12-06-armv6-review-synthesis.md) | Conservative + theorist review synthesis of the ARMv6 initiative |

## Conventions

- `docs/` is canonical. `eval/last_boot.log` is a transient debug artifact.
- Reproducible scenarios live in the root `Makefile` (`make help`); prefer it
  over ad-hoc `/tmp` drivers.
- Dated journals/results are immutable snapshots; update `status.md` instead of
  rewriting history.
- Decisions go in `decisions/NNNN-title.md`; keep them short
  (Context / Decision / Consequences).
- Link to source paths with repo-relative backticks, e.g.
  `rust/arm9p/src/machine.rs`.
