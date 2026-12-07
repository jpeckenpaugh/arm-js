#!/usr/bin/env python3
"""Measure the deterministic-time envelope and optionally replay a full boot.

Two modes share one artifact:

* Envelope sweep (default): run N deterministic boots at each instruction
  budget in ``--stops`` and require stdout + stderr to be byte-identical.
  This turns "deterministic time works" into a table with the exact budgets,
  host/Node version, load condition, and final instruction/PC.

* ``--full-boot``: additionally boot two guests to the shell prompt, run a
  fixed applet-only script, and compare the complete stdout and stderr
  streams.  The script uses ``exit`` rather than ``poweroff`` because the
  stock initramfs busybox has no ``poweroff`` applet (PID 1 panics by design
  and the harness auto-detaches; see docs/eval.md).

Examples:

    python3 misc/determinism-envelope.py
    python3 misc/determinism-envelope.py --runs 3 --stops 100000,2000000
    python3 misc/determinism-envelope.py --full-boot
    python3 misc/determinism-envelope.py --load

The JSON artifact defaults to ``eval/determinism_envelope.json`` (gitignored).
Exit status is 0 only when every compared stop and the full boot are
byte-identical and every emulator run exited cleanly.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEADLESS = ROOT / "misc" / "headless.js"
DEFAULT_OUT = ROOT / "eval" / "determinism_envelope.json"
METRICS_RE = re.compile(r"N_INSTRUCTIONS=(\d+) PC=0x([0-9a-fA-F]+)")

FULL_BOOT_SCRIPT = (
    "echo DET_FULL_BOOT; uname -r; wc -c /proc/cpuinfo; "
    "echo DET_FULL_BOOT_DONE; exit"
)


def parse_stops(value):
    stops = []
    for part in value.split(","):
        part = part.strip()
        if not part:
            continue
        try:
            n = int(part)
        except ValueError:
            raise argparse.ArgumentTypeError("not an integer: %r" % part)
        if n <= 0:
            raise argparse.ArgumentTypeError("stop must be positive: %d" % n)
        stops.append(n)
    if not stops:
        raise argparse.ArgumentTypeError("no stops supplied")
    return stops


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def host_info():
    node = subprocess.run(["node", "--version"], cwd=str(ROOT),
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, timeout=30)
    try:
        loadavg = list(os.getloadavg())
    except (AttributeError, OSError):
        loadavg = None
    return {
        "node": node.stdout.strip(),
        "uname": platform.platform(),
        "system": platform.system(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "cpu_count": os.cpu_count(),
        "loadavg": loadavg,
    }


def deterministic_env(extra=None):
    env = os.environ.copy()
    # A caller's stop/count/probe settings must not leak into these runs.
    for key in ("HEADLESS_COUNT", "HEADLESS_COVERAGE_OUT", "HEADLESS_PROBE",
                "HEADLESS_MAX_SECONDS", "HEADLESS_INJECT_TIME_LEAK"):
        env.pop(key, None)
    env.update({
        "HEADLESS_DETERMINISTIC_TIME": "1",
        "HEADLESS_TIMER_DEBUG": "1",
    })
    env.update(extra or {})
    return env


def parse_metrics(stderr):
    matches = METRICS_RE.findall(stderr.decode("utf-8", "replace"))
    if not matches:
        return None, None
    n, pc = matches[-1]
    return int(n), "0x" + pc.lower()


def run_bounded(stop, extra_env=None, timeout=240):
    env = deterministic_env(extra_env)
    env["HEADLESS_STOP_COUNTER"] = str(stop)
    started = time.monotonic()
    proc = subprocess.run(
        ["node", str(HEADLESS)], cwd=str(ROOT), env=env,
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, timeout=timeout,
    )
    elapsed = time.monotonic() - started
    n, pc = parse_metrics(proc.stderr)
    return {
        "returncode": proc.returncode,
        "stdout": proc.stdout,
        "stderr": proc.stderr,
        "stdout_bytes": len(proc.stdout),
        "stderr_bytes": len(proc.stderr),
        "n_instructions": n,
        "pc": pc,
        "duration_s": round(elapsed, 3),
    }


def start_burners(count):
    code = "while True:\n    pass"
    burners = []
    for _ in range(count):
        burners.append(subprocess.Popen(
            [sys.executable, "-c", code],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        ))
    return burners


def stop_burners(burners):
    for proc in burners:
        if proc.poll() is None:
            proc.terminate()
    for proc in burners:
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def sweep(args):
    results = []
    for index, stop in enumerate(args.stops):
        # Burn CPU during the final (usually largest) stop only: that is the
        # claim we want to test, not every row.
        under_load = bool(args.load and index == len(args.stops) - 1)
        burners = start_burners(max(1, min(4, os.cpu_count() or 1))) \
            if under_load else []
        try:
            runs = [run_bounded(stop, timeout=args.timeout)
                    for _ in range(args.runs)]
        finally:
            stop_burners(burners)

        first = runs[0]
        identical = all(
            r["returncode"] == first["returncode"] and
            r["stdout"] == first["stdout"] and
            r["stderr"] == first["stderr"]
            for r in runs[1:]
        )
        results.append({
            "stop": stop,
            "runs": [{
                "returncode": r["returncode"],
                "stdout_bytes": r["stdout_bytes"],
                "stderr_bytes": r["stderr_bytes"],
                "stdout_sha256": sha256(r["stdout"]),
                "stderr_sha256": sha256(r["stderr"]),
                "n_instructions": r["n_instructions"],
                "pc": r["pc"],
                "duration_s": r["duration_s"],
            } for r in runs],
            "identical": identical,
            "load": under_load,
            "stdout_bytes": first["stdout_bytes"],
            "stderr_bytes": first["stderr_bytes"],
            "n_instructions": first["n_instructions"],
            "pc": first["pc"],
        })
    return results


def stop_table(stops):
    lines = [
        "| stop | runs | stdout B | stderr B | identical | N_INSTRUCTIONS | PC | max run (s) | load |",
        "|---:|---:|---:|---:|:---:|---:|---|---:|---|",
    ]
    for row in stops:
        durations = [r["duration_s"] for r in row["runs"]]
        lines.append("| %d | %d | %d | %d | %s | %s | %s | %.3f | %s |" % (
            row["stop"], len(row["runs"]), row["stdout_bytes"],
            row["stderr_bytes"], "yes" if row["identical"] else "NO",
            row["n_instructions"], row["pc"], max(durations),
            "yes" if row["load"] else "no",
        ))
    return lines


class FullBootRun:
    """Boot one guest to a prompt, run the script, capture both streams."""

    def __init__(self):
        self.env = deterministic_env()
        # Full boot compares guest serial output and host lifecycle lines.
        # The SP804 debug trace is useful for the instruction-budget sweep but
        # is far too chatty (and read-timing sensitive) for a full boot.
        self.env.pop("HEADLESS_TIMER_DEBUG", None)
        self.proc = subprocess.Popen(
            ["node", str(HEADLESS)], cwd=str(ROOT), env=self.env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, bufsize=0,
        )
        self.cond = threading.Condition()
        self.bufs = {"stdout": bytearray(), "stderr": bytearray()}
        self.closed = {"stdout": False, "stderr": False}
        self.threads = [
            threading.Thread(target=self._reader, args=(name,), daemon=True)
            for name in ("stdout", "stderr")
        ]
        for thread in self.threads:
            thread.start()
        self.started = time.monotonic()

    def _reader(self, name):
        stream = self.proc.stdout if name == "stdout" else self.proc.stderr
        while True:
            chunk = stream.read(4096)
            with self.cond:
                if not chunk:
                    self.closed[name] = True
                    self.cond.notify_all()
                    return
                self.bufs[name].extend(chunk)
                self.cond.notify_all()

    def snapshot(self, name):
        with self.cond:
            return bytes(self.bufs[name])

    def wait_for(self, name, needle, timeout):
        target = needle.encode() if isinstance(needle, str) else needle
        deadline = time.monotonic() + timeout
        with self.cond:
            while True:
                if target in self.bufs[name]:
                    return True
                if self.closed[name]:
                    return False
                left = deadline - time.monotonic()
                if left <= 0:
                    return False
                self.cond.wait(left)

    def run(self, prompt_timeout, script_timeout, exit_timeout):
        prompt = False
        done = False
        try:
            prompt = self.wait_for("stdout", "~ # ", prompt_timeout)
            if prompt:
                self.proc.stdin.write((FULL_BOOT_SCRIPT + "\r").encode())
                self.proc.stdin.flush()
                done = self.wait_for("stdout", "DET_FULL_BOOT_DONE",
                                     script_timeout)
        finally:
            try:
                self.proc.wait(timeout=exit_timeout)
            except subprocess.TimeoutExpired:
                self.proc.terminate()
                try:
                    self.proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.proc.kill()
                    self.proc.wait()
            for thread in self.threads:
                thread.join(timeout=5)
        return {
            "prompt": prompt,
            "script_done": done,
            "returncode": self.proc.returncode,
            "stdout": self.snapshot("stdout"),
            "stderr": self.snapshot("stderr"),
            "duration_s": round(time.monotonic() - self.started, 3),
        }


def full_boot(args):
    runs = [
        FullBootRun().run(args.prompt_timeout, args.script_timeout,
                          args.exit_timeout)
        for _ in range(args.runs)
    ]
    first = runs[0]
    identical = all(
        r["returncode"] == first["returncode"] and
        r["stdout"] == first["stdout"] and
        r["stderr"] == first["stderr"]
        for r in runs[1:]
    )
    return {
        "runs": [{
            "prompt": r["prompt"],
            "script_done": r["script_done"],
            "returncode": r["returncode"],
            "stdout_bytes": len(r["stdout"]),
            "stderr_bytes": len(r["stderr"]),
            "stdout_sha256": sha256(r["stdout"]),
            "stderr_sha256": sha256(r["stderr"]),
            "duration_s": r["duration_s"],
        } for r in runs],
        "identical": identical,
        "script": FULL_BOOT_SCRIPT,
        "stdout_bytes": len(first["stdout"]),
        "stderr_bytes": len(first["stderr"]),
        "stdout_sha256": sha256(first["stdout"]),
        "stderr_sha256": sha256(first["stderr"]),
    }


def full_boot_table(result):
    lines = [
        "| run | prompt | script done | rc | stdout B | stderr B | stdout sha256 | stderr sha256 | duration (s) |",
        "|---:|:---:|:---:|---:|---:|---:|---|---|---:|",
    ]
    for index, run in enumerate(result["runs"], 1):
        lines.append("| %d | %s | %s | %d | %d | %d | %s | %s | %.3f |" % (
            index, "yes" if run["prompt"] else "NO",
            "yes" if run["script_done"] else "NO", run["returncode"],
            run["stdout_bytes"], run["stderr_bytes"],
            run["stdout_sha256"][:16], run["stderr_sha256"][:16],
            run["duration_s"],
        ))
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=2,
                        help="runs per stop (default: 2)")
    parser.add_argument("--stops", type=parse_stops,
                        default=parse_stops("100000,300000,1000000,2000000"),
                        help="comma-separated instruction budgets")
    parser.add_argument("--load", action="store_true",
                        help="burn CPU during the final stop")
    parser.add_argument("--full-boot", action="store_true",
                        help="also replay a complete boot and guest script")
    parser.add_argument("--out", default=str(DEFAULT_OUT),
                        help="JSON artifact path (default: %(default)s)")
    parser.add_argument("--timeout", type=float, default=240,
                        help="per bounded boot timeout in seconds")
    parser.add_argument("--prompt-timeout", type=float, default=180)
    parser.add_argument("--script-timeout", type=float, default=120)
    parser.add_argument("--exit-timeout", type=float, default=30)
    args = parser.parse_args()

    if args.runs < 2:
        parser.error("--runs must be at least 2 to compare independent runs")
    if not HEADLESS.exists():
        print("missing %s" % HEADLESS, file=sys.stderr)
        return 1

    host = host_info()
    stops = sweep(args)
    full = full_boot(args) if args.full_boot else None

    stops_ok = all(row["identical"] and
                   all(r["returncode"] == 0 for r in row["runs"])
                   for row in stops)
    full_ok = (full is None or
               (full["identical"] and
                all(r["returncode"] == 0 and r["prompt"] and
                    r["script_done"] for r in full["runs"])))
    verdict = "pass" if stops_ok and full_ok else "fail"

    print("# Determinism envelope")
    print()
    print("- Node: `%s`" % host["node"])
    print("- Host: `%s` (%s/%s), CPU count %s" % (
        host["uname"], host["system"], host["machine"], host["cpu_count"]))
    print("- Load average: %s" % (
        ", ".join("%.2f" % x for x in host["loadavg"])
        if host["loadavg"] else "unavailable"))
    print("- Runs per stop: %d; load burner: %s" % (
        args.runs, "on (final stop)" if args.load else "off"))
    print()
    print("\n".join(stop_table(stops)))
    if full is not None:
        print()
        print("## Full-boot replay")
        print()
        print("Script (applets only; `poweroff` is absent in this image, so "
              "`exit` triggers the documented PID-1 panic and auto-detach):")
        print()
        print("```sh\n%s\n```" % full["script"])
        print()
        print("\n".join(full_boot_table(full)))
        print()
        print("Full-boot stdout+stderr: %s" % (
            "identical" if full["identical"] else "DIFFER"))
    print()
    print("Verdict: %s" % verdict)

    artifact = Path(args.out)
    if not artifact.is_absolute():
        artifact = ROOT / artifact
    artifact.parent.mkdir(parents=True, exist_ok=True)
    artifact.write_text(json.dumps({
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "host": host,
        "runs_per_stop": args.runs,
        "load": args.load,
        "stops": [{
            "stop": row["stop"],
            "identical": row["identical"],
            "load": row["load"],
            "stdout_bytes": row["stdout_bytes"],
            "stderr_bytes": row["stderr_bytes"],
            "n_instructions": row["n_instructions"],
            "pc": row["pc"],
            "runs": row["runs"],
        } for row in stops],
        "full_boot": full,
        "verdict": verdict,
    }, indent=2) + "\n")
    print("Wrote %s" % artifact)

    return 0 if verdict == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
