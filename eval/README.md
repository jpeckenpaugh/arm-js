# Eval harness (Sprint 0 instrumentation)

Fast, machine-readable evaluation. Entry point is `./eval.sh`; everything here
is stdlib-only Python 3 plus Node.

> **Beyond Sprint 0.** This file documents the original eval/forensics/trace
> tooling. Later sprints added the reproducible gate (`make ci-local`), the
> CPU/mutation/determinism gates, `arm-core` differentials, and bare-metal
> UMPIRE. See `docs/eval.md` and `make help` for the current command set.
> `make check` now needs Docker for the 5-payload CPU gate; `make ci-local` is
> the Docker-free mirror.

## CLI

```sh
./eval.sh                      # cargo + wasm 9P checks, then one boot/guest session
./eval.sh --fast               # cargo + wasm 9P checks only (<1 s)
./eval.sh --boot               # boot/guest suite only
./eval.sh --json PATH          # full run; write JSON report to PATH
./eval.sh --fast --json PATH   # fast checks only; write JSON report
./eval.sh --boot --json PATH   # boot suite only; write JSON report
./eval.sh --timeout SECONDS    # boot/script timeout for this run
```

`--fast` and `--boot` are mutually exclusive. Plain `./eval.sh` keeps the
historical behavior and exit code (0 on success, nonzero on any failure).
`--timeout` sets both `ARMJS_BOOT_TIMEOUT` and `ARMJS_SCRIPT_TIMEOUT`.

## JSON report (`armjs-eval-report/v1`)

Written by `eval/runner.py` when `--json` is used. Top-level keys:

| key | meaning |
|---|---|
| `schema` | `armjs-eval-report/v1` |
| `mode` | `all`, `boot`, or `fast` |
| `timeout_s` | effective boot/script timeout |
| `commit`, `commit_full`, `dirty` | git revision at run time |
| `versions` | `node`, `rustc`, `cargo`, `python`, `platform` |
| `started_at`, `ended_at`, `duration_s` | ISO-8601 UTC window |
| `checks` | external checks: `name`, `command`, `status`, `returncode`, `duration_s`, `output_tail` |
| `tests` | unittest records: `id`, `name`, `status`, `duration_s`, `skip_reason`, `message` |
| `summary` | `total`, `passed`, `failed`, `skipped`, `errors` |
| `guest_results` | `{"<check>": true|false}` parsed from guest `RESULT` lines, or `null` |

`status` is one of `passed`, `failed`, `skipped`, `error`. Skips do not fail the
run. Durations for `test_boot.py` tests are near zero because the one boot
happens in `setUpModule`; `duration_s` at the top level includes it.

## Crash artifact (`last_failure.md`)

If `setUpModule` in `eval/test_boot.py` fails (boot timeout, guest crash, guest
script timeout), the harness writes `eval/last_failure.md` and fails fast. It
contains the detected crash marker, the last `RESULT` lines, the last 6000
characters of serial output, the executed commands, relevant
`ARMJS_*`/`HEADLESS_*` environment variables, and start/end timestamps.
`last_boot.log` still holds the full transcript. Both are gitignored.

The formatting/parsing lives in `eval/forensics.py` and is unit-tested with
synthetic logs in `eval/test_forensics.py` (no emulator boot).

Reproduce the artifact quickly with a deliberately short boot timeout:

```sh
ARMJS_BOOT_TIMEOUT=0.5 python3 -m unittest discover -s eval -p 'test_boot.py'
ls eval/last_failure.md
```

## Deterministic early-boot trace

`misc/headless.js` supports:

```sh
HEADLESS_STOP_COUNTER=300000 node misc/headless.js   # stop at N instructions
```

On stop it prints `N_INSTRUCTIONS=<n> PC=0x<8 hex digits>` to stderr and exits
0. `eval/trace_test.py` runs two 300000-instruction traces (~0.12 s each),
normalizes kernel timestamps and BogoMIPS, and compares them to each other and
to `eval/golden/early-boot.txt`.

Regenerate the golden file after an intentional emulator change:

```sh
python3 eval/trace_test.py --regen
```

Run it directly:

```sh
python3 -m unittest discover -s eval -p 'trace_test.py' -v
```

## Instruction coverage

```sh
HEADLESS_COUNT=1 HEADLESS_STOP_COUNTER=1000000 \
HEADLESS_COVERAGE_OUT=/tmp/coverage.json node misc/headless.js
```

`HEADLESS_COUNT=1` enables `options.enable_instruction_counting`. On shutdown
the harness prints sorted `INST_COUNT <instruction> <count>` lines to stderr
and, when `HEADLESS_COVERAGE_OUT` is set, writes a JSON report (`*.json`) or a
Markdown table (any other extension) with `n_instructions`, `pc`,
`stop_counter`, `total_counted`, and `instruction_counts`.

`eval/coverage_test.py` validates the report format, determinism, and that the
early trace contains no `abort_not_impl` / `GenerateCoprocessorException`.
Documented marker allowlist lives in `ALLOWED_MARKERS`; it is empty today.

```sh
python3 eval/coverage_test.py --stop 1000000 --out /tmp/coverage.json
```

## Discovery

`./eval.sh` discovers `eval/test_*.py`. The canonical implementations of the
trace and coverage tests are `eval/trace_test.py` and
`eval/coverage_test.py`; the small `eval/test_trace.py` and
`eval/test_coverage.py` modules import their `TestCase`s so they run in the
default suite without duplicating them.

## Artifact policy

- `eval/last_boot.log` — transient serial transcript (gitignored).
- `eval/last_failure.md` — transient failure report (gitignored).
- `eval/golden/early-boot.txt` — committed golden trace.
- JSON reports are written wherever `--json` points.
