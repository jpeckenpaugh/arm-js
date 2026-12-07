#!/usr/bin/env python3
"""Differential test: bare-metal `arm-run` vs `qemu-arm` on `share/umpire-play`.

Each scenario feeds a scripted key sequence to the freestanding UMPIRE menu
client twice:

  - ``qemu-arm ./share/umpire-play`` inside the payload-builder Docker image
    (the reference Linux syscall environment), and
  - ``arm-run --baremetal share/umpire-play --input <tmp>`` (the Rust core plus
    the flat-RAM ELF loader and syscall shim).

stdout and the exit status must match byte-for-byte.  The Rust run is also
executed twice with the same input to assert determinism.

    python3 scripts/umpire_core_diff.py [--skip-build] [--image IMAGE]

Writes ``eval/umpire_core_diff.json`` and exits nonzero on any diff.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLAY = ROOT / "share" / "umpire-play"
REPORT = ROOT / "eval" / "umpire_core_diff.json"
DEFAULT_IMAGE = "armjs-payload-builder:py312"

# Each scenario is a deterministic stdin script.  `keys` is the printable form.
SCENARIOS = [
    {
        "name": "full_game",
        "keys": "n\\nr\\np\\ns\\nq\\n",
        "input": "n\nr\np\ns\nq\n",
        "note": "new game, three moves, quit",
    },
    {
        "name": "five_rounds",
        "keys": "n\\nr\\np\\ns\\nr\\np\\nq\\n",
        "input": "n\nr\np\ns\nr\np\nq\n",
        "note": "complete five-round match to FINAL + hash",
    },
    {
        "name": "invalid_key",
        "keys": "n\\nz\\nq\\n",
        "input": "n\nz\nq\n",
        "note": "unknown command path",
    },
    {
        "name": "reset",
        "keys": "n\\nr\\nx\\nq\\n",
        "input": "n\nr\nx\nq\n",
        "note": "reset intent after one move",
    },
    {
        "name": "custom_seed",
        "keys": "n 12345\\nr\\np\\nq\\n",
        "input": "n 12345\nr\np\nq\n",
        "note": "decimal seed parsing",
    },
    {
        "name": "immediate_quit",
        "keys": "q\\n",
        "input": "q\n",
        "note": "quit before any new game",
    },
    {
        "name": "no_new_game",
        "keys": "r\\nq\\n",
        "input": "r\nq\n",
        "note": "move with no game -> 'no game -- n new'",
    },
    {
        "name": "empty_input",
        "keys": "(empty)",
        "input": "",
        "note": "EOF before any command",
    },
]


def build_core():
    manifest = ROOT / "rust" / "arm-run" / "Cargo.toml"
    proc = subprocess.run(
        ["cargo", "build", "--quiet", "--manifest-path", str(manifest)],
        cwd=str(ROOT),
        text=True,
        capture_output=True,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout)
        sys.stderr.write(proc.stderr)
        raise SystemExit("umpire-core-diff: cargo build failed")
    target = os.environ.get("CARGO_TARGET_DIR")
    if target:
        return Path(target) / "debug" / "arm-run"
    return ROOT / "rust" / "arm-run" / "target" / "debug" / "arm-run"


def run_qemu(image, data):
    cmd = [
        "docker",
        "run",
        "--rm",
        "-i",
        "-v",
        "%s:/w" % ROOT,
        "-w",
        "/w",
        image,
        "qemu-arm",
        "./share/umpire-play",
    ]
    return subprocess.run(
        cmd,
        input=data,
        capture_output=True,
        text=False,
        timeout=120,
    )


def run_core(binary, data):
    with tempfile.NamedTemporaryFile(prefix="umpire-core-", delete=False) as handle:
        handle.write(data)
        path = handle.name
    try:
        return subprocess.run(
            [str(binary), "--baremetal", str(PLAY), "--input", path],
            cwd=str(ROOT),
            capture_output=True,
            text=False,
            timeout=120,
        )
    finally:
        os.unlink(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-build", action="store_true",
                        help="reuse rust/arm-run/target/debug/arm-run")
    parser.add_argument("--image", default=os.environ.get("ARMJS_PAYLOAD_IMAGE", DEFAULT_IMAGE))
    args = parser.parse_args()

    if not PLAY.exists():
        raise SystemExit(
            "umpire-core-diff: %s is missing; run `make umpire` first" % PLAY
        )
    core = (ROOT / "rust" / "arm-run" / "target" / "debug" / "arm-run"
            if args.skip_build else build_core())
    if not core.exists():
        raise SystemExit("umpire-core-diff: %s missing; build it first" % core)

    try:
        probe = subprocess.run(
            ["docker", "image", "inspect", args.image],
            capture_output=True,
            text=True,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise SystemExit("umpire-core-diff: docker is unavailable: %s" % exc)
    if probe.returncode != 0:
        raise SystemExit(
            "umpire-core-diff: image %s is missing; run `make payload-build`" % args.image
        )

    started = time.monotonic()
    results = []
    failures = 0

    print("==> bare-metal UMPIRE differential: %d scenarios (qemu-arm oracle)"
          % len(SCENARIOS))
    print("%-16s %-22s %-5s %-5s %-7s %-5s %-4s %s"
          % ("SCENARIO", "KEYS", "QEMU", "CORE", "STDOUT", "EXIT", "DET", "RESULT"))
    print("-" * 94)

    for scenario in SCENARIOS:
        data = scenario["input"].encode()
        record = {
            "name": scenario["name"],
            "note": scenario["note"],
            "keys": scenario["keys"],
            "qemu_exit": None,
            "core_exit": None,
            "stdout_match": False,
            "exit_match": False,
            "deterministic": False,
            "status": "FAIL",
            "qemu_stdout": "",
            "core_stdout": "",
        }
        try:
            qemu = run_qemu(args.image, data)
            first = run_core(core, data)
            second = run_core(core, data)
        except Exception as exc:  # noqa: BLE001 - report, do not traceback
            record["status"] = "ERROR"
            record["error"] = str(exc)
            failures += 1
            results.append(record)
            print("%-16s %-22s %-5s %-5s %-7s %-5s %-4s %s"
                  % (scenario["name"], scenario["keys"], "?", "?", "?", "?", "?", "ERROR"))
            print("    " + str(exc).replace("\n", "\n    "))
            continue

        record["qemu_exit"] = qemu.returncode
        record["core_exit"] = first.returncode
        record["stdout_match"] = qemu.stdout == first.stdout
        record["exit_match"] = qemu.returncode == first.returncode
        record["deterministic"] = (
            first.stdout == second.stdout and first.returncode == second.returncode
        )
        record["qemu_stdout"] = qemu.stdout.decode("utf-8", "replace")
        record["core_stdout"] = first.stdout.decode("utf-8", "replace")

        if record["stdout_match"] and record["exit_match"] and record["deterministic"]:
            record["status"] = "PASS"
        else:
            failures += 1

        print("%-16s %-22s %-5d %-5d %-7s %-5s %-4s %s"
              % (
                  scenario["name"],
                  scenario["keys"],
                  record["qemu_exit"],
                  record["core_exit"],
                  "match" if record["stdout_match"] else "DIFF",
                  "match" if record["exit_match"] else "DIFF",
                  "ok" if record["deterministic"] else "DIFF",
                  record["status"],
              ))
        if record["status"] != "PASS":
            if not record["stdout_match"]:
                print("    stdout mismatch (qemu %d bytes, core %d bytes)"
                      % (len(qemu.stdout), len(first.stdout)))
                print("      qemu: %r" % qemu.stdout)
                print("      core: %r" % first.stdout)
            if not record["exit_match"]:
                print("    exit mismatch: qemu %d, core %d"
                      % (qemu.returncode, first.returncode))
            if not record["deterministic"]:
                print("    core runs are not byte-identical")
        results.append(record)

    elapsed = time.monotonic() - started
    passed = len(SCENARIOS) - failures
    print("-" * 94)
    print("%d/%d scenarios match (%.2f s)" % (passed, len(SCENARIOS), elapsed))

    report = {
        "generated": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "runtime_s": round(elapsed, 3),
        "image": args.image,
        "binary": str(PLAY.relative_to(ROOT)),
        "passed": passed,
        "failed": failures,
        "scenarios": results,
    }
    REPORT.parent.mkdir(parents=True, exist_ok=True)
    REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print("report: %s" % REPORT.relative_to(ROOT))

    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
