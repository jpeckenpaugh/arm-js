#!/usr/bin/env python3
"""Determinism negative control: the check must fail when host time leaks.

Run ``misc/deterministic-check.py`` twice:

1. with ``HEADLESS_INJECT_TIME_LEAK=1``, which adds a host-clock term to the
   guest-visible time path even in deterministic mode.  The check MUST fail
   (exit nonzero), otherwise the gate is not sensitive to a real leak.
2. without the switch.  The same check MUST pass, otherwise the negative
   control's clean case would be a false positive.

    python3 misc/determinism-negative-control.py [--stop N]

Exit 0 only when the leak is detected and the clean run passes.
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CHECK = ROOT / "misc" / "deterministic-check.py"


def run_check(stop, leak):
    env = os.environ.copy()
    env.pop("HEADLESS_INJECT_TIME_LEAK", None)
    if leak:
        env["HEADLESS_INJECT_TIME_LEAK"] = "1"
    proc = subprocess.run(
        [sys.executable, str(CHECK), "--stop", str(stop)],
        cwd=str(ROOT), env=env, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, text=True, timeout=300,
    )
    return proc.returncode, proc.stdout


def show(label, rc, output, max_lines=None):
    print("--- %s (exit %d) ---" % (label, rc))
    lines = output.rstrip().splitlines()
    if max_lines is not None and len(lines) > max_lines:
        head = max_lines * 2 // 3
        tail = max_lines - head
        print("\n".join(lines[:head]))
        print("... (%d diff lines omitted) ..." % (len(lines) - max_lines))
        print("\n".join(lines[-tail:]))
    else:
        print("\n".join(lines))
    print("--- end %s ---" % label)
    print()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stop", type=int, default=2000000,
                        help="instruction budget for each check (default: 2000000)")
    args = parser.parse_args()

    if not CHECK.exists():
        print("missing %s" % CHECK, file=sys.stderr)
        return 1

    leak_rc, leak_out = run_check(args.stop, leak=True)
    show("leak injected", leak_rc, leak_out, max_lines=24)
    leak_detected = leak_rc != 0

    clean_rc, clean_out = run_check(args.stop, leak=False)
    show("clean control", clean_rc, clean_out)
    clean_ok = clean_rc == 0

    if leak_detected and clean_ok:
        print("PASS: injected time leak turned the determinism check red; "
              "clean control stayed green")
        return 0

    if not leak_detected:
        print("FAIL: injected time leak was NOT detected (check stayed green); "
              "the determinism gate is not sensitive", file=sys.stderr)
    if not clean_ok:
        print("FAIL: clean control run failed (false positive); "
              "determinism check is red without the leak", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
