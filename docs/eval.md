# Eval suite

## Commands

```sh
./eval.sh            # cargo tests + wasm selftest + one boot/guest session
./eval.sh --fast     # cargo + wasm selftest only (~2s)
```

Environment knobs:

```sh
ARMJS_BOOT_TIMEOUT=180     # seconds to wait for the guest prompt
ARMJS_SCRIPT_TIMEOUT=240   # seconds to wait for __EVAL_DONE__
ARMJS_KEEP_SHARE=1         # keep the temporary 9P share for inspection
```

## What runs

1. `cargo test --manifest-path rust/arm9p/Cargo.toml` — 11 protocol tests.
2. `node misc/rust9p-selftest.js` — 15 synthetic 9P checks.
3. `python3 -m unittest discover -s eval -p 'test_*.py' -v` — boot suite.

The boot suite (`eval/test_boot.py`) runs once per module:

- creates a temp share,
- writes `host.txt` (sentinel) and `big_host.txt` (10 KiB of `y\n`),
- copies `eval/guest_eval.sh` into the share,
- boots `node misc/headless.js --9p <share>`,
- runs `sh /v9fs/guest_eval.sh`,
- waits for `__EVAL_DONE__`,
- parses `RESULT <name> PASS|FAIL` lines,
- asserts each expected name as a `subTest`,
- checks the host share after the guest removes its files,
- writes the full serial transcript to `eval/last_boot.log`.

The harness fails fast on guest crash markers (`Unable to handle kernel`,
`Internal error: Oops`, `bad magic number`, panic) instead of waiting for the
script timeout.

## Expected result

```text
Ran 6 tests in ~6s
OK (skipped=3)
```

(The ~70s boot happens in `setUpModule`, outside unittest's per-test timer.)

3 tests run:

- `test_boot_reached_prompt`
- `test_guest_checks` (31 guest checks)
- `test_share_synced`

3 tests are skipped for known defects:

- `test_sleep` — KI-1
- `test_2k_9p_write` — KI-2
- `test_large_9p_write` — KI-3

See `known-issues.md`. Do not unskip them in the default suite until fixed;
they destroy the session.

## Guest checks

`eval/guest_eval.sh` covers:

- kernel: `uname`, `/proc/cpuinfo`, `/proc/meminfo`, `free`, `ps`, `pstree`,
  `date`
- pipes/scheduler/signals: `yes | head | wc`, fork + `kill` + `wait`
- ramfs: write, line count, copy, rename, remove, mkdir/rmdir
- 9P: mount, host-file read, small write/read, 10 KiB host→guest read,
  small appends, rename, remove
- shell language: `for`, `case`, `if`
- host sync: guest-created files removed; host sentinel intact

## Adding tests

### Guest-side

1. Add a check to `eval/guest_eval.sh` that prints
   `RESULT <name> PASS` or `RESULT <name> FAIL`.
2. Add `<name>` to `EXPECTED` in `eval/test_boot.py`.

Constraints of this image:

- No `$((...))` arithmetic in the guest shell.
- Avoid `sleep` (KI-1).
- Keep guest writes to `/v9fs` small (KI-2/KI-3).
- 34 busybox applets only; no `grep`, `sed`, `awk`, `dd`, `md5sum`, `seq`.

### Host-side

Add a `unittest.TestCase` in `eval/test_boot.py` or a new `eval/test_*.py`.
`eval.sh` discovers them. For tests that need a boot, reuse/extend the
module-level session rather than booting per test.

## Artifact policy

- `eval/last_boot.log` — transient; gitignored. Full serial transcript from
  the most recent run; useful for debugging failures.
- `eval/` — runnable tests only.
- `docs/results/YYYY-MM-DD-*.md` — durable snapshot of a run: environment,
  commands, pass/fail/skip counts, confirmed known issues.
- `docs/status.md` — canonical current status; update when results change.

## Why `unittest` and not pytest

`pytest` is not installed in this environment. The suite uses the stdlib
`unittest` framework with zero dependencies. The `unittest.TestCase` tests are
also runnable by pytest if it is installed later:

```sh
python3 -m pytest eval -v
```
