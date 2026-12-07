# 0010 — Determinism envelope and a negative control for host-time leaks

**Status:** accepted (2026-12-06)
**Related:** ADR 0007 (guest time model), B23 / Sprint 4 Turn 3

## Context

ADR 0007 makes deterministic time a single instruction-driven `now_ns()` and
`misc/deterministic-check.py` proves two byte-identical runs at one budget
(2,000,000 instructions, mid-boot). That is a useful regression, but it does
not say where the envelope starts or ends, whether a full guest session is
covered, or whether the check would notice a real host-clock leak. A green
determinism check with no sensitivity evidence is a weak claim.

## Decision

1. **Publish a measured envelope.** `misc/determinism-envelope.py` runs two
   (configurable) deterministic boots at each instruction budget in
   `--stops` (default `100000,300000,1000000,2000000`), records stdout/stderr
   identity, byte counts, final `N_INSTRUCTIONS`/`PC`, Node/host/OS, load
   average, and writes a JSON artifact (`eval/determinism_envelope.json`,
   gitignored). `make determinism-envelope` runs the default sweep.
2. **Replay a full boot.** The same script's `--full-boot` mode boots two
   guests to `~ #`, runs
   `echo DET_FULL_BOOT; uname -r; wc -c /proc/cpuinfo; echo DET_FULL_BOOT_DONE; exit`
   (applets only), and compares complete stdout and stderr streams. The stock
   initramfs has no `poweroff` applet, so `exit` triggers the documented PID-1
   panic and the harness auto-detaches. Each phase has an explicit timeout.
3. **Prove sensitivity with an injected leak.** A test-only switch,
   `HEADLESS_INJECT_TIME_LEAK=1` in `js/vexpress.js`, adds a host-clock term to
   deterministic `now_ns()`. `misc/determinism-negative-control.py` requires
   the leak run of `misc/deterministic-check.py` to fail and a clean control
   run to pass. Default (switch unset) behaviour is unchanged and still matches
   the early-boot golden.
4. **Place the gates.** `make determinism-negative` is cheap (about 4 s) and is
   part of `make scenarios`. The full envelope sweep stays out of `scenarios`
   because it is a published measurement, not a per-turn smoke test; CI's
   `boot` job runs both `make determinism-envelope` and
   `make determinism-negative`.

## Measured result (2026-12-06)

Node v26.12.0, macOS 27.0.1 arm64, 10 CPUs; load average 3.9–4.1 at run time.
Two runs per stop were byte-identical:

| stop | stdout B | stderr B | N_INSTRUCTIONS | PC |
|---:|---:|---:|---:|---|
| 100000 | 310 | 197 | 100000 | `0xc00a1470` |
| 300000 | 444 | 197 | 300000 | `0xc00a1de0` |
| 1000000 | 920 | 198 | 1000000 | `0xc0012194` |
| 2000000 | 1813 | 8811 | 2000000 | `0xc00a83f8` |

With four CPU burners active during the 2,000,000 stop, both runs were still
byte-identical (stdout 1813 B, stderr 8811 B, same PC). Full-boot replay was
also identical: stdout 3740 B (`sha256 fa25ac7a…`) and stderr 207 B
(`sha256 2c008cd2…`) for both runs. Full details are in
`results/2026-12-06-sprint4-t3.md`.

## Consequences

- "Deterministic time works" is now a table of exact budgets with host
  context, plus a whole-session replay, not a single mid-boot comparison.
- The negative control makes the gate falsifiable: a deliberate host-time leak
  turns it red. The leak switch is inert unless the environment variable is set.
- The envelope is instruction-budgeted mid-boot up to 2M plus one full-boot
  session; it is not a long-running workload soak or a browser claim.
- Host input timing relative to instruction count is not itself controlled.
  Full-boot output was stable across the measured runs, but this is empirical,
  not a proof that arbitrary input timing can never affect the guest.
- `/proc/uptime` and full-boot wall duration are deliberately not compared;
  deterministic mode makes guest time reproducible, not host duration.
