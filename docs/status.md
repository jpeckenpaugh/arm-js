# Status

As of **2026-12-05**, working tree based on upstream commit `5afce12`.
Local changes are not yet committed.

## Ready / verified

| Capability | Evidence |
|---|---|
| Boot the stock image headlessly to `~ #` | `node misc/headless.js` |
| Interactive UART, clean detach | `Ctrl-]`; `exit` auto-detaches |
| Rust 9P2000.u engine | `cargo test --manifest-path rust/arm9p/Cargo.toml` → 11 passed |
| Wasm 9P bridge + Node HostFs | `node misc/rust9p-selftest.js` → 15 checks |
| Guest mounts host dir at `/v9fs` | `./run-9p.sh`, then `mount` in guest |
| Guest reads host files, small writes, rename/remove | `./run-9p.sh`; host share syncs |
| Host→guest large read (~10 KiB) | `p9_host_large_*` checks in eval |
| Automated eval | `./eval.sh` → 3 ok, 3 skipped; 31 guest checks pass |
| Fast eval | `./eval.sh --fast` |

Latest durable snapshot: [`results/2026-12-05-eval.md`](results/2026-12-05-eval.md).

## Blocked / known defects

See [`known-issues.md`](known-issues.md) for repros and hypotheses.

| ID | Issue | Impact | Severity |
|---|---|---|---|
| KI-1 | `sleep 1` hits `MCR p1`, emulator stops | blocks timer/scheduler evals and any sleep-based tool | high |
| KI-2 | ~2 KiB guest write to `/v9fs` returns `EFAULT` | blocks moderate/large guest→host writes | high |
| KI-3 | ~10 KiB guest write corrupts guest tty and oopses | memory corruption; blocks stress/benchmarks | critical |
| KI-4 | Browser 9P/save-restore dead (Chrome File System API removed) | browser feature parity lost | medium |
| KI-5 | Guest `ash` has no `$((...))` math | constrains guest test scripts (not an emulator bug) | low |

The default eval suite **skips** KI-1/KI-2/KI-3 so it stays green and useful;
they are documented tests, not hidden failures.

## Deferred

- Full Rust CPU/MMU/device port (only 9P is ported).
- Async `HostFs` (`Step::Call` / `resume`) or browser Worker + OPFS backend.
- Browser OPFS port of save/restore and 9P.
- Instruction-level CPU tests; executable payloads via 9P need mode bits in
  `HostFs`/`build_stat`, or an initramfs rebuild.
- QEMU differential oracle and golden boot traces.
- Harness `HEADLESS_COUNT` / `HEADLESS_TRACE` for instruction coverage and
  unimplemented-instruction detection.
- Performance benchmarks / JS-vs-Rust differential metrics.
- Non-`alloc` `no_std` variant (if embedded targets matter).

## Next steps

Execution order lives in [`backlog.md`](backlog.md). Current sprint is
**Sprint 0 — Instrument (B01–B04)**:

1. **B01** — machine-readable eval reports and CLI modes.
2. **B02** — crash forensics / fail-fast artifact.
3. **B03** — deterministic golden boot/instruction trace.
4. **B04** — instruction coverage report.

Then **Sprint 1 — Unblock (B05–B07, P0)**:

5. **B05** — fix KI-1 (`sleep` / `MCR p1`).
6. **B06** — fix KI-2 (~2 KiB `/v9fs` write `EFAULT`).
7. **B07** — fix KI-3 (~10 KiB `/v9fs` write/oops).

After that: capability tests (B09–B12), browser/async OPFS (B13–B15), then the
Rust CPU/MMU/devices port (B16–B20). See the backlog for gates and the
autonomy/blocker policy.
