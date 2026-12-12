# Eval suite

## Commands

```sh
make ci-local             # fork-delta + fast eval (Docker-free CI mirror)
make check                # fast + boot + 5-payload CPU gate (NEEDS Docker)
make fast                 # arm-core tests + ./eval.sh --fast (Docker-free)
make eval                 # full boot/guest run (Docker-free)
make scenarios            # determinism (incl. leak control) + timer + KI-8
make external             # Docker: payloads + UMPIRE clients + bare-metal UMPIRE

make cpu-gate             # 5-payload subset vs qemu-arm (in make check)
make payload-gate         # all 15 payloads vs qemu-arm (required on push)
make mutation             # 20-mutant negative control (expect >=18/20)
make determinism-envelope # measured determinism table
make determinism-negative # injected time leak must turn the check red
make arm-core-diff        # published ldlt-arm-core micro-programs vs the JS oracle
make arm-run-check        # loader seam: DTB magic + image/initrd ranges
make umpire-core          # play UMPIRE bare-metal on the Rust CPU
make umpire-core-check    # bare-metal transcripts vs qemu-arm

./eval.sh                 # cargo + wasm checks, then one boot/guest session
./eval.sh --fast          # cargo + wasm + virtio used-ring checks only
./eval.sh --boot          # boot/guest suite only (skips cargo/node checks)
./eval.sh --json PATH     # full run, write armjs-eval-report/v1 JSON
./eval.sh --timeout N     # boot/script timeout for this run

python3 eval/payload_diff.py --no-build   # 15 payloads vs qemu-arm
python3 misc/umpire-guest-demo.py         # JSONL guest client
python3 misc/umpire-play-demo.py          # menu guest client
```

Environment:

```sh
ARMJS_BOOT_TIMEOUT=180     # seconds to wait for the guest prompt
ARMJS_SCRIPT_TIMEOUT=240   # seconds to wait for __EVAL_DONE__
ARMJS_KEEP_SHARE=1         # keep the temporary 9P share for inspection
HEADLESS_TIMER_DEBUG=1     # SP804 load/control/deadline/read trace
HEADLESS_MMU_DEBUG=1       # guest MMU fault trace
HEADLESS_CPU_DEBUG=1       # fault/register trace ring
HEADLESS_PC_TRACE=LO:HI    # per-instruction PC/register trace (hex range)
HEADLESS_DETERMINISTIC_TIME=1  # instruction-driven guest time
HEADLESS_STOP_COUNTER=N    # stop after N instructions and emit metrics
```

`eval/README.md` documents the Sprint 0 JSON schema, crash artifact, trace, and
coverage tooling in detail.

## What runs

`make fast` runs `./eval.sh --fast` (below).

1. `cargo test --manifest-path ldlt-arm9p/Cargo.toml` — 11 protocol + 4 fuzz
   tests.
2. `node misc/rust9p-selftest.js` — 15 synthetic 9P checks.
3. `node misc/virtio-usedring-test.js` — virtio used-ring wrap/no-overrun test.
4. `python3 -m unittest discover -s eval -p 'test_*.py' -v`:
   - `test_boot.py` — one boot + 46 guest `RESULT` checks
   - `trace_test.py` — deterministic early-boot golden trace (3 tests)
   - `coverage_test.py` — instruction coverage report (3 tests)
   - `test_forensics.py` — crash-report formatting (11 tests)

## Expected result

```text
Ran 21 tests in ~10-15s
OK (skipped=1)
[eval] mode=all checks=3(0 failed) tests=21 passed=20 failed=0 skipped=1 errors=0
```

The boot happens in `setUpModule`, outside unittest's per-test timer.
`--fast` is typically 1-2 s on a warm cargo cache.

Skipped:

- `test_large_9p_seek` — expensive in the boot suite; the used-ring wrap that
  caused it is covered by `misc/virtio-usedring-test.js` in the fast checks.
  KI-8 is fixed; this is a runtime-cost skip, not a defect.

## Guest checks

`eval/guest_eval.sh` covers:

- kernel: `uname`, `/proc/cpuinfo`, `/proc/meminfo`, `free`, `ps`, `pstree`,
  `date`
- pipes/scheduler/signals: `yes | head | wc`, fork + `kill` + `wait`
- ramfs: write, line count, copy, rename, remove, mkdir/rmdir
- 9P: mount, host-file read, small write/read
- 9P guest writes: **2 KiB**, **10 KiB**, content/line checks
- 9P executable host script (`p9_exec`), 10 KiB host→guest read
- 9P small appends, rename, remove, cleanup
- workloads: 200 KB pipe, `busybox --list`, `dmesg`, `ulimit`, `/proc/self/maps`,
  `touch`, 9P→ramfs copy
- shell language: `for`, `case`, `if`
- host sync: guest-created files removed; host sentinel intact

## Differential corpus and guest clients

These need Docker (`armjs-payload-builder:py312`) and are not in the default
`./eval.sh` path:

```sh
make payloads        # build + diff 15 payloads vs qemu-arm
make payload-diff    # reuse eval/payloads/build
make umpire          # build the JSONL/menu guest clients
make umpire-demo     # canonical JSONL vs expected/basic.events
make umpire-play     # menu transcript + golden hash
```

`eval/payload_diff.py` writes `eval/payloads/last_diff.json`. The guest client
demos boot once each and check the golden hash `0x48f2082f6ae60e09`.

## Reproducible boot scenarios

`make scenarios` runs, without Docker:

- `misc/deterministic-check.py` — two instruction-budgeted
  `HEADLESS_DETERMINISTIC_TIME=1` runs; stdout and host trace must match
  byte-for-byte.
- `misc/timer-probe.py` — runs `eval/timer_probe.sh` in the guest; checks
  `/proc/uptime` advances and the SP804 trace is present.
- `misc/ki8-check.py` — 1 MiB and 4 MiB `/v9fs` reads plus `tail`; no oops.

Logs are `eval/last_timer_probe.log` and `eval/last_ki8.log` (gitignored).

## Adding tests

### Guest-side

1. Add a check to `eval/guest_eval.sh` that prints
   `RESULT <name> PASS` or `RESULT <name> FAIL`.
2. Add `<name>` to `EXPECTED` in `eval/test_boot.py`.

Constraints of the **stock 3.10** image:

- No `$((...))` arithmetic in the guest shell.
- `sleep` works; keep timing tests bounded.
- 34 busybox applets only; no `grep`, `sed`, `awk`, `dd`, `md5sum`, `seq`.

The **3.19.8** guest uses BusyBox 1.38.0 with 133 applets (including `sed`,
`awk`, `find`, `tar`, `vi`, `less`) and POSIX `$((...))`; keep checks portable
if they must run on both images.
- Large `/v9fs` reads/`tail` work (KI-8 fixed), but keep the expensive seek
  scenario out of the default suite. Use the fast used-ring test for the
  ring-wrap regression.

### Host/protocol-side

Add a `unittest.TestCase` in `eval/test_*.py`; `eval.sh` discovers them. For
tests that need a boot, reuse the module-level session rather than booting per
test.

## Artifact policy

- `eval/last_boot.log` — transient full serial transcript; gitignored.
- `eval/last_failure.md` — transient crash forensics; gitignored.
- `eval/golden/` — committed golden traces.
- `docs/results/YYYY-MM-DD-*.md` — durable snapshots: environment, commands,
  pass/fail/skip counts, confirmed known issues.
- `docs/status.md` — canonical current status.

## Why `unittest` and not pytest

`pytest` is not installed in this environment. The suite uses the stdlib
`unittest` framework with zero dependencies. The `unittest.TestCase` tests are
also runnable by pytest if it is installed:

```sh
python3 -m pytest eval -v
```
