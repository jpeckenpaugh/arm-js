#!/usr/bin/env python3
"""KI-8 regression check: multi-MiB /v9fs reads and tail.

    python3 misc/ki8-check.py

Exports 1 MiB and 4 MiB host files, performs two full reads plus `tail -n 1`
on each, and asserts the guest does not oops (the virtio used-ring wrap bug
corrupted the tty struct after ~256 completions). Writes the log to
eval/last_ki8.log (gitignored).
"""

import argparse
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HEADLESS = ROOT / "misc" / "headless.js"
LOG = ROOT / "eval" / "last_ki8.log"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=float, default=120.0)
    args = parser.parse_args()

    if not HEADLESS.exists():
        print(f"missing {HEADLESS}", file=sys.stderr)
        return 1

    share = Path(tempfile.mkdtemp(prefix="armjs-ki8-"))
    (share / "huge.txt").write_text("y\n" * 500_000)      # 1 MiB
    (share / "huge4.txt").write_text("y\n" * 2_000_000)  # 4 MiB

    proc = subprocess.Popen(
        ["node", str(HEADLESS), "--9p", str(share)],
        cwd=str(ROOT), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, bufsize=0,
    )
    buf = bytearray()

    def reader():
        while True:
            chunk = proc.stdout.read(4096)
            if not chunk:
                return
            buf.extend(chunk)

    threading.Thread(target=reader, daemon=True).start()

    def wait_for(needle: str, timeout: float) -> bool:
        end = time.time() + timeout
        while time.time() < end:
            if needle.encode() in bytes(buf):
                return True
            if proc.poll() is not None:
                return False
            time.sleep(0.1)
        return False

    try:
        if not wait_for("~ # ", 180):
            print("guest did not reach a prompt", file=sys.stderr)
            return 1
        start = len(buf)
        proc.stdin.write(
            b"wc -c /v9fs/huge.txt; wc -c /v9fs/huge.txt; "
            b"tail -n 1 /v9fs/huge.txt; echo KI8_1M_OK; "
            b"wc -c /v9fs/huge4.txt; tail -n 1 /v9fs/huge4.txt; "
            b"echo KI8_4M_OK\r")
        proc.stdin.flush()
        ok_1m = wait_for("KI8_1M_OK", args.timeout)
        ok_4m = wait_for("KI8_4M_OK", args.timeout)
        time.sleep(0.3)

        text = bytes(buf)[start:].decode("utf-8", "replace")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        LOG.write_text(text)
        print(text[-2000:])

        low = text.lower()
        oops = any(marker in low for marker in (
            "oops", "bad magic", "unable to handle kernel",
            "kernel panic", "internal error",
        ))
        alive = proc.poll() is None
        if not (ok_1m and ok_4m):
            print("FAIL: markers missing", file=sys.stderr)
            return 1
        if oops:
            print("FAIL: guest oops/corruption detected", file=sys.stderr)
            return 1
        if not alive:
            print("FAIL: emulator stopped", file=sys.stderr)
            return 1
        print("PASS: 1 MiB and 4 MiB reads/tail completed without oops")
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
