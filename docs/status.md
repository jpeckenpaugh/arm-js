# Status

As of **2026-12-06**, local work is based on upstream `5afce12` and is
committed on `master` (fork: `jpeckenpaugh/arm-js`). The 2026-12-06 session
resolved the long-standing `sleep`/timer blocker (KI-1): it was a userspace FPA
coprocessor trap plus a missing `LDRT` writeback, not a frozen clocksource.

## Ready / verified

| Capability | Evidence |
|---|---|
| Boot the stock image headlessly to `~ #` | `node misc/headless.js` |
| Interactive UART, clean detach | `Ctrl-]`; `exit` auto-detaches |
| Rust 9P2000.u engine | `cargo test --manifest-path rust/arm9p/Cargo.toml` → 11 passed |
| Wasm 9P bridge + Node HostFs | `node misc/rust9p-selftest.js` → 15 checks |
| Guest mounts host dir at `/v9fs` | `./run-9p.sh`, `mount` shows `armjs ... type 9p` |
| Guest reads host files (incl. 10 KiB) | `p9_host_large_*` checks |
| Guest writes 2 KiB / 10 KiB / 1 MiB | virtio descriptor-chain fix; host bytes match |
| Guest rename/remove/small append | `p9_*` checks |
| Guest `sleep` / FPA via NWFPE | `sleep 1` returns; `RESULT sleep PASS` |
| Execute host scripts from `/v9fs` | `p9_exec` (mode bits propagated) |
| 9P fuzz / oversized-frame guards | `cargo test` (4 fuzz + 11 protocol tests) |
| ARM payload differential oracle | `python3 eval/payload_diff.py` → 12/12 vs `qemu-arm` |
| Machine-readable eval + forensics + trace + coverage | `./eval.sh --json`, `eval/README.md` |
| Automated eval | `./eval.sh` → 21 tests, 20 passed, 1 skipped; 46/46 guest checks |
| Fast eval | `./eval.sh --fast` |
| SP804 timer clock | corrected from 100 kHz to 1 MHz |

Latest durable snapshots:

- [`results/2026-12-05-sprint0-1.md`](results/2026-12-05-sprint0-1.md)
- [`results/2026-12-05-sprint2.md`](results/2026-12-05-sprint2.md)
- [`results/2026-12-05-b05-blocked.md`](results/2026-12-05-b05-blocked.md)
- [`results/2026-12-06-b05-timer-probe.md`](results/2026-12-06-b05-timer-probe.md)
- [`results/2026-12-06-ki1-sleep-fixed.md`](results/2026-12-06-ki1-sleep-fixed.md)
- [`results/2026-12-06-b10-payload-corpus.md`](results/2026-12-06-b10-payload-corpus.md)
- [`results/2026-12-06-frontier-and-initiative.md`](results/2026-12-06-frontier-and-initiative.md)
- [`../HANDOFF.md`](../HANDOFF.md) — last-day manual (ground vs air, traps)

## Blocked / known defects

See [`known-issues.md`](known-issues.md) for repros and hypotheses.

| ID | Issue | Impact | Severity | Status |
|---|---|---|---|---|
| KI-1 | `sleep` never expires / `MCR p1` on sleep path | blocks timers, scheduler, sleep | high | **resolved** |
| KI-8 | large-file `tail`/seek on `/v9fs` oopses | blocks large-file seek tests | medium | open |
| KI-4 | Browser 9P/save-restore dead (Chrome File System API removed) | browser parity lost | medium | open |
| KI-5 | Guest `ash` has no `$((...))` math | constrains guest scripts | low | constraint |
| KI-7 | 9P stat mode fixed at 0644 (no exec bit) | resolved; host scripts execute | — | resolved |

Resolved this session: KI-1 (`sleep`, FPA/NWFPE + `LDRT`), KI-2 (~2 KiB write
`EFAULT`), and KI-3 (~10 KiB write tty corruption/oops). The write bugs were
the virtio descriptor layout/chain, not the Rust 9P engine. The new qemu-arm
payload differential also found and fixed core CPU bugs: register shift counts
>= 32 (`Rs[7:0]`), `SMULL`/`SMLAL` signed high word, and register-form `ROR`
(routed to RRX / unimplemented). Corpus is 12/12 after the fixes.

Known timer-model debt (not a blocker): the SP804 clocksource advances in a
10 ms staircase driven by host `setTimeout` callbacks, so guest time runs
~0.64-0.96x wall and is load-dependent. See
`results/2026-12-06-b05-timer-probe.md`; the deterministic virtual-clock work
(B05's original research direction) remains open.

The default eval suite now skips only large-file seek (KI-8); `sleep` is no
longer skipped. Both are documented tests, not hidden failures.

## Deferred

- Full Rust CPU/MMU/device port (only 9P is ported).
- Async `HostFs` (`Step::Call` / `resume`) or browser Worker + OPFS backend.
- Browser OPFS port of save/restore and 9P.
- Performance benchmarks / JS-vs-Rust differential metrics.
- Non-`alloc` `no_std` variant.

## Recommended next steps (ordered)

1. **Deterministic virtual time** — replace the SP804 `setTimeout`-driven
   staircase with a virtual-cycle clock and deadlines (B05's original
   research direction). Not a `sleep` blocker anymore.
2. **B13** — async `HostFs` `Step`/`resume` wrapper.
3. **B14/B15** — OPFS browser backend + save/restore.
4. **B16–B20** — Rust CPU/MMU/devices port, gated by the 12-payload qemu-arm
   differential oracle and the ever-growing corpus.

See [`backlog.md`](backlog.md) for the 20-turn plan and gates.
