#!/usr/bin/env python3
"""Run eval/timer_probe.sh inside the guest and check SP804 behavior.

    python3 misc/timer-probe.py

Boots with HEADLESS_TIMER_DEBUG=1, runs the guest probe, and asserts that:
  - /proc/uptime advances across a busy window;
  - the serial trace contains SP804 register activity.

Writes the full log to eval/last_timer_probe.log (gitignored).
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEADLESS = ROOT / "misc" / "headless.js"
PROBE = ROOT / "eval" / "timer_probe.sh"
LOG = ROOT / "eval" / "last_timer_probe.log"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=float, default=120.0)
    args = parser.parse_args()

    for path in (HEADLESS, PROBE):
        if not path.exists():
            print(f"missing {path}", file=sys.stderr)
            return 1

    share = Path(tempfile.mkdtemp(prefix="armjs-timer-"))
    shutil.copy(PROBE, share / "probe.sh")

    env = dict(os.environ)
    env["HEADLESS_TIMER_DEBUG"] = "1"
    proc = subprocess.Popen(
        ["node", str(HEADLESS), "--9p", str(share)],
        cwd=str(ROOT), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, bufsize=0, env=env,
    )
    outbuf = bytearray()
    errbuf = bytearray()

    def pump(pipe, sink):
        while True:
            chunk = pipe.read(4096)
            if not chunk:
                return
            sink.extend(chunk)

    threading.Thread(target=pump, args=(proc.stdout, outbuf), daemon=True).start()
    threading.Thread(target=pump, args=(proc.stderr, errbuf), daemon=True).start()

    def wait_for(needle: str, timeout: float) -> bool:
        end = time.time() + timeout
        while time.time() < end:
            if needle.encode() in bytes(outbuf):
                return True
            if proc.poll() is not None:
                return False
            time.sleep(0.1)
        return False

    try:
        if not wait_for("~ # ", 180):
            print("guest did not reach a prompt", file=sys.stderr)
            return 1
        start = len(outbuf)
        proc.stdin.write(b"sh /v9fs/probe.sh; echo PROBE_DONE\r")
        proc.stdin.flush()
        if not wait_for("__PROBE_DONE__", args.timeout):
            print("timer probe did not finish", file=sys.stderr)
            print(bytes(outbuf).decode("utf-8", "replace")[-4000:],
                  file=sys.stderr)
            return 1
        time.sleep(0.3)

        text = bytes(outbuf)[start:].decode("utf-8", "replace")
        trace = bytes(errbuf).decode("utf-8", "replace")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        LOG.write_text(text + "\n--- host trace ---\n" + trace)
        print(text)

        a = re.search(r"PROBE_UPTIME_A ([0-9.]+)", text)
        b = re.search(r"PROBE_UPTIME_B ([0-9.]+)", text)
        if not a or not b:
            print("FAIL: missing PROBE_UPTIME lines", file=sys.stderr)
            return 1
        uptime_a, uptime_b = float(a.group(1)), float(b.group(1))
        if uptime_b <= uptime_a:
            print(f"FAIL: guest uptime did not advance ({uptime_a} -> {uptime_b})",
                  file=sys.stderr)
            return 1
        if "[sp804]" not in trace:
            print("FAIL: no [sp804] trace (HEADLESS_TIMER_DEBUG not active?)",
                  file=sys.stderr)
            return 1
        print(f"PASS: guest uptime {uptime_a:.2f} -> {uptime_b:.2f}s; "
              f"SP804 trace present")
        return 0
    finally:
        try:
            proc.stdin.write(b"exit\r")
            proc.stdin.flush()
        except Exception:
            pass
        try:
            proc.wait(timeout=10)
        except Exception:
            proc.terminate()
        shutil.rmtree(share, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
