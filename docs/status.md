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
| ARM payload differential oracle | `python3 eval/payload_diff.py` → 15/15 vs `qemu-arm` |
| UMPIRE guest clients | `umpire-guest-demo.py` (JSONL) and `umpire-play-demo.py` (menu) |
| Reproducible scenarios | `make check`, `make scenarios`, `make external` |
| UMPIRE RPS-0 (submodule) | implemented; 44 core tests + 28/28 conformance; see `vendor/umpire-livive-net/README.md` |
| Machine-readable eval + forensics + trace + coverage | `./eval.sh --json`, `eval/README.md` |
| Automated eval | `./eval.sh` → 21 tests, 20 passed, 1 skipped; 46/46 guest checks |
| Fast eval | `./eval.sh --fast` |
| SP804 timer clock | free-running from `System.now_ns()`; 1 MHz; `HEADLESS_DETERMINISTIC_TIME=1` mode |

Latest durable snapshots:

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
- [`../HANDOFF.md`](../HANDOFF.md) — last-day manual (ground vs air, traps)

## Blocked / known defects

See [`known-issues.md`](known-issues.md) for repros and hypotheses.

| ID | Issue | Impact | Severity | Status |
|---|---|---|---|---|
| KI-1 | `sleep` never expires / `MCR p1` on sleep path | blocks timers, scheduler, sleep | high | **resolved** |
| KI-8 | large-file `tail`/seek on `/v9fs` oopses | used-ring index now wraps; guarded by `misc/virtio-usedring-test.js` | medium | **resolved** |
| KI-9 | guest memory/`udf` faults killed the emulator | now delivered as `SIGSEGV`/`SIGILL`; guarded by payload 13 | high | **resolved** |
| KI-10 | `MOVT` mangled the high half of constants | silent wrong `movw`/`movt` values | high | **resolved** |
| KI-11 | DSP halfword multiply / `PKH` halted the loop | common compiler patterns stopped the CPU | medium | **resolved** |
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

- Full Rust CPU/MMU/device port (only 9P is ported).
- Async `HostFs` (`Step::Call` / `resume`) or browser Worker + OPFS backend.
- Browser OPFS port of save/restore and 9P.
- Performance benchmarks / JS-vs-Rust differential metrics.
- Non-`alloc` `no_std` variant.

## Completed since handoff

- Free-running SP804 clock + deterministic time mode; the 250 ms debug snapshot
  is disabled in deterministic mode so traces are byte-identical.
- 15-payload `qemu-arm` differential corpus; CPU core bugs fixed (shifts,
  SMULL, ROR, MOVT, DSP halfword multiply, PKH, Number64 borrow).
- UMPIRE JSONL/menu guest clients against the real `umpire-core`.
- Root `Makefile` with `make check` / `make scenarios` / `make external`.

## Recommended next steps (ordered)

1. **B16–B20** — Rust CPU/MMU/devices port, gated by the 15-payload qemu-arm
   differential oracle; grow the corpus as instruction classes land.
2. **B13** — async `HostFs` `Step`/`resume` wrapper.
3. **B14/B15** — OPFS browser backend + save/restore.
4. **UMPIRE** — keep as the Tier-0 authority/adapter reference; guest clients
   already run in arm-js.

See [`backlog.md`](backlog.md) for the 20-turn plan and gates.
