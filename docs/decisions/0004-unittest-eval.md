# 0004 — stdlib `unittest` for the eval suite

**Status:** accepted (2026-12-05)

## Context

The eval suite needs to boot the emulator, run guest checks, and report
pass/fail. `pytest` is not installed in this environment; adding a dependency
(or a venv bootstrap) would make `./eval.sh` fragile.

## Decision

Use Python's stdlib `unittest`:

- `eval/test_boot.py` with a module-level `setUpModule` that boots once.
- Guest checks are `RESULT <name> PASS|FAIL` lines parsed into `subTest`s.
- `eval.sh` runs `cargo test`, the wasm selftest, then
  `python3 -m unittest discover`.

## Consequences

- Zero dependencies; `./eval.sh` works out of the box.
- No pytest fixtures/parametrization, but `subTest` gives per-check failures.
- `unittest.TestCase` tests are still collectable by pytest if it is
  installed later (`python3 -m pytest eval -v`).
- The boot session is shared; destructive/known-bad checks are skipped rather
  than run in the same session.
