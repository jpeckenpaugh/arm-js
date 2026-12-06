#!/usr/bin/env python3
"""Deterministic-time regression check.

Runs two instruction-budgeted boots with HEADLESS_DETERMINISTIC_TIME=1 and
asserts that guest stdout and the full host trace (including the terminal PC)
are byte-identical.

    python3 misc/deterministic-check.py [--stop N]

This is the reproducible form of the ad-hoc check that found the CLOCK_24MHZ
wall-clock leak. Exit 0 on identical, 1 otherwise.
"""

import argparse
import difflib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEADLESS = ROOT / "misc" / "headless.js"


def run(stop: int, tag: str, workdir: Path):
    env = dict(os.environ)
    env.update({
        "HEADLESS_DETERMINISTIC_TIME": "1",
        "HEADLESS_TIMER_DEBUG": "1",
        "HEADLESS_STOP_COUNTER": str(stop),
    })
    out = workdir / f"{tag}.out"
    err = workdir / f"{tag}.err"
    with open(out, "wb") as fo, open(err, "wb") as fe:
        proc = subprocess.run(
            ["node", str(HEADLESS)],
            cwd=str(ROOT), env=env, stdout=fo, stderr=fe, timeout=240,
        )
    return out, err, proc.returncode


def compare(label: str, a: Path, b: Path) -> bool:
    left = a.read_bytes()
    right = b.read_bytes()
    if left == right:
        print(f"PASS: {label} identical ({len(left)} bytes)")
        return True
    print(f"FAIL: {label} differs", file=sys.stderr)
    if label == "stdout":
        text_a = left.decode("utf-8", "replace").splitlines(True)
        text_b = right.decode("utf-8", "replace").splitlines(True)
        sys.stderr.writelines(difflib.unified_diff(
            text_a, text_b, fromfile=str(a), tofile=str(b)))
    else:
        sys.stderr.writelines(difflib.unified_diff(
            left.decode("utf-8", "replace").splitlines(True),
            right.decode("utf-8", "replace").splitlines(True),
            fromfile=str(a), tofile=str(b)))
    return False


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stop", type=int, default=2_000_000,
                        help="instruction budget (default: 2000000)")
    args = parser.parse_args()

    if not HEADLESS.exists():
        print(f"missing {HEADLESS}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="armjs-det-") as tmp:
        work = Path(tmp)
        a_out, a_err, rc_a = run(args.stop, "a", work)
        b_out, b_err, rc_b = run(args.stop, "b", work)
        if rc_a != 0 or rc_b != 0:
            print(f"FAIL: emulator exited {rc_a}/{rc_b}", file=sys.stderr)
            return 1
        ok_out = compare("stdout", a_out, b_out)
        ok_err = compare("stderr", a_err, b_err)
        marker = [
            line for line in a_err.read_text().splitlines()
            if line.startswith("N_INSTRUCTIONS=")
        ]
        if marker:
            print(marker[-1])
        if not (ok_out and ok_err):
            return 1

    print("PASS: deterministic boot output and trace are byte-identical")
    return 0


if __name__ == "__main__":
    sys.exit(main())
