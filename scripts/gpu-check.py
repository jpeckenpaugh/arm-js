#!/usr/bin/env python3
"""Verify the arm-rs GPU appliance demo end to end.

Positive mode builds nothing itself: the caller (`make gpu-check`) depends on
`game-app`, then this script runs the real ARM appliance ELF on `arm-run`
with the scripted menu input `9`, Enter, `q`, strips ANSI/OSC, and requires the
pinned 128x128 frame hash. Negative mode runs the host corrupt-stream control
and requires a non-zero exit.
"""
import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_HASH = "0x09bf7db223e17525"
EXPECT_BYTES = 65536
DEFAULT_INPUT = "10\n\nq\n"
# Same ANSI/OSC stripper as scripts/game-app-check.mjs.
ANSI = re.compile(r"\x1b\][^\x07]*(?:\x07|\x1b\\)|\x1b\[[0-9;?]*[A-Za-z]")


def run(command, stdin=None):
    return subprocess.run(
        command,
        cwd=ROOT,
        input=stdin,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=120,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--elf", default="share/game-appliance")
    parser.add_argument("--hash", default=DEFAULT_HASH)
    parser.add_argument("--input", default=DEFAULT_INPUT)
    parser.add_argument("--manifest", default="rust/arm-run/Cargo.toml")
    parser.add_argument("--max-steps", type=int, default=50_000_000)
    parser.add_argument(
        "--negative",
        action="store_true",
        help="run the host corrupt-stream control and require a non-zero exit",
    )
    args = parser.parse_args()

    if args.negative:
        command = [
            "cargo", "run", "--quiet", "--manifest-path", args.manifest,
            "--", "--gpu-selftest-negative",
        ]
        result = run(command)
        sys.stdout.write(result.stdout)
        if result.returncode == 0:
            sys.stderr.write("gpu-check: FAIL negative control unexpectedly passed\n")
            return 1
        print(f"gpu-check: PASS negative control (exit {result.returncode})")
        return 0

    elf = Path(args.elf)
    if not elf.is_absolute():
        elf = ROOT / elf
    if not elf.is_file():
        sys.stderr.write(f"gpu-check: missing appliance ELF: {elf}\n")
        return 1

    command = [
        "cargo", "run", "--quiet", "--manifest-path", args.manifest,
        "--", "--baremetal", str(elf), "--max-steps", str(args.max_steps),
    ]
    result = run(command, stdin=args.input)
    clean = ANSI.sub("", result.stdout)
    sys.stdout.write(clean)

    expected = f"GPU bytes={EXPECT_BYTES} frame hash {args.hash}"
    failures = []
    if result.returncode != 0:
        failures.append(f"arm-run exited {result.returncode}")
    if "GPU OK" not in clean:
        failures.append("missing 'GPU OK'")
    if expected not in clean:
        observed = re.search(r"GPU bytes=\d+ frame hash 0x[0-9a-f]+", clean)
        failures.append(
            "expected '{}', observed '{}'".format(
                expected, observed.group(0) if observed else "<none>"
            )
        )

    if failures:
        for failure in failures:
            sys.stderr.write(f"gpu-check: {failure}\n")
        return 1
    print("gpu-check: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
