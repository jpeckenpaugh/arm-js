# Eval suite

## Commands

```sh
./eval.sh                 # cargo + wasm checks, then one boot/guest session
./eval.sh --fast          # cargo + wasm checks only (<1 s)
./eval.sh --boot          # boot/guest suite only (skips cargo/node checks)
./eval.sh --json PATH     # full run, write armjs-eval-report/v1 JSON
./eval.sh --timeout N     # boot/script timeout for this run
```

Environment:

```sh
ARMJS_BOOT_TIMEOUT=180     # seconds to wait for the guest prompt
ARMJS_SCRIPT_TIMEOUT=240   # seconds to wait for __EVAL_DONE__
ARMJS_KEEP_SHARE=1         # keep the temporary 9P share for inspection
```

`eval/README.md` documents the Sprint 0 JSON schema, crash artifact, trace, and
coverage tooling in detail.

## What runs

1. `cargo test --manifest-path rust/arm9p/Cargo.toml` — **11 protocol tests**.
2. `node misc/rust9p-selftest.js` — **15 synthetic 9P checks**.
3. `node misc/virtio-usedring-test.js` — virtio used-ring wrap/no-overrun test.
4. `python3 -m unittest discover -s eval -p 'test_*.py' -v`:
   - `test_boot.py` — one boot + 46 guest `RESULT` checks
   - `trace_test.py` — deterministic early-boot golden trace (3 tests)
   - `coverage_test.py` — instruction coverage report (3 tests)
   - `test_forensics.py` — crash-report formatting (11 tests)

## Expected result

```text
Ran 21 tests in ~7.5s
OK (skipped=1)
[eval] mode=all checks=3(0 failed) tests=21 passed=20 failed=0 skipped=1 errors=0
```

The ~70 s boot happens in `setUpModule`, outside unittest's per-test timer.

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

## Adding tests

### Guest-side

1. Add a check to `eval/guest_eval.sh` that prints
   `RESULT <name> PASS` or `RESULT <name> FAIL`.
2. Add `<name>` to `EXPECTED` in `eval/test_boot.py`.

Constraints of this image:

- No `$((...))` arithmetic in the guest shell.
- `sleep` works; keep timing tests bounded.
- 34 busybox applets only; no `grep`, `sed`, `awk`, `dd`, `md5sum`, `seq`.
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
