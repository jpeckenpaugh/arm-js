# Status

As of **2026-12-05**, working tree based on upstream `5afce12`.
Local changes are not yet committed.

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
| Machine-readable eval + forensics + trace + coverage | `./eval.sh --json`, `eval/README.md` |
| Automated eval | `./eval.sh` → 22 tests, 20 passed, 2 skipped; 37/37 guest checks |
| Fast eval | `./eval.sh --fast` |
| SP804 timer clock | corrected from 100 kHz to 1 MHz |

Latest durable snapshots:

- [`results/2026-12-05-sprint0-1.md`](results/2026-12-05-sprint0-1.md)
- [`results/2026-12-05-b05-blocked.md`](results/2026-12-05-b05-blocked.md)

## Blocked / known defects

See [`known-issues.md`](known-issues.md) for repros and hypotheses.

| ID | Issue | Impact | Severity | Status |
|---|---|---|---|---|
| KI-1 | `sleep` never expires / `MCR p1` on sleep path | blocks timers, scheduler, sleep | high | **blocked** |
| KI-8 | large-file `tail`/seek on `/v9fs` oopses | blocks large-file seek tests | medium | open |
| KI-4 | Browser 9P/save-restore dead (Chrome File System API removed) | browser parity lost | medium | open |
| KI-5 | Guest `ash` has no `$((...))` math | constrains guest scripts | low | constraint |
| KI-7 | 9P stat mode fixed at 0644 (no exec bit) | blocks running payloads from `/v9fs` | low/medium | open |

Resolved this session: KI-2 (~2 KiB write `EFAULT`) and KI-3 (~10 KiB write
tty corruption/oops). Root cause was the virtio descriptor layout/chain, not
the Rust 9P engine.

The default eval suite skips only `sleep` and large-file seek; both are
documented tests, not hidden failures.

## Deferred

- Full Rust CPU/MMU/device port (only 9P is ported).
- Async `HostFs` (`Step::Call` / `resume`) or browser Worker + OPFS backend.
- Browser OPFS port of save/restore and 9P.
- Executable payloads via 9P (KI-7) → B09.
- Docker-based ARM payload corpus / QEMU differential (B10/B11).
- Performance benchmarks / JS-vs-Rust differential metrics.
- Non-`alloc` `no_std` variant.

## Recommended next steps (ordered)

1. **B08 — 9P fuzz/robustness** (Rust proptest/fuzz; no panics) — unblocked
   and independent of KI-1.
2. **B09 — executable 9P files** (mode bits) — enables B10 payload corpus.
3. **B12 — expand guest workloads** with the now-working 2 KiB–1 MiB writes.
4. **B05 — continue KI-1 investigation** (clockevent/clocksource math,
   `clocksource_cyc2ns`, WFI wakeup). Blocked; do not let it stall B08/B09.
5. **B10/B11** — Docker ARM corpus + QEMU oracle (external tooling).
6. **B13–B15** — async/OPFS, then **B16–B20** Rust core.

See [`backlog.md`](backlog.md) for the 20-turn plan and gates.
