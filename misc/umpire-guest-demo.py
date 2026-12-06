#!/usr/bin/env python3
"""Boot the arm-js guest and run the UMPIRE ARM client against a scenario.

    python3 misc/umpire-guest-demo.py

Assumes `misc/build-umpire-guest.sh` has been run. Copies the client and the
`basic` scenario into a temporary 9P share, runs

    cat /v9fs/basic.jsonl | /v9fs/umpire-guest > /v9fs/out.events

inside the guest, then diffs the canonical JSONL against
`vendor/umpire-livive-net/expected/basic.events`.

Exit status: 0 on exact match, 1 otherwise.
"""

import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CLIENT = ROOT / "rust" / "umpire-guest" / "target" / "umpire-guest.arm"
SCENARIO = ROOT / "vendor" / "umpire-livive-net" / "scenarios" / "basic.jsonl"
EXPECTED = ROOT / "vendor" / "umpire-livive-net" / "expected" / "basic.events"
HEADLESS = ROOT / "misc" / "headless.js"


def main() -> int:
    for path in (CLIENT, SCENARIO, EXPECTED, HEADLESS):
        if not path.exists():
            print(f"missing {path}", file=sys.stderr)
            if path == CLIENT:
                print("run: sh misc/build-umpire-guest.sh", file=sys.stderr)
            return 1

    share = Path(tempfile.mkdtemp(prefix="armjs-umpire-"))
    shutil.copy(CLIENT, share / "umpire-guest")
    (share / "umpire-guest").chmod(0o755)
    shutil.copy(SCENARIO, share / "basic.jsonl")

    proc = subprocess.Popen(
        ["node", str(HEADLESS), "--9p", str(share)],
        cwd=str(ROOT),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        bufsize=0,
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
        if not wait_for("~ # ", 150):
            print("guest did not reach a prompt", file=sys.stderr)
            print(bytes(buf).decode("utf-8", "replace")[-4000:], file=sys.stderr)
            return 1

        proc.stdin.write(
            b"cat /v9fs/basic.jsonl | /v9fs/umpire-guest > /v9fs/out.events; "
            b"echo UMPIRE_DONE\r")
        proc.stdin.flush()
        if not wait_for("UMPIRE_DONE", 60):
            print("client did not finish", file=sys.stderr)
            print(bytes(buf).decode("utf-8", "replace")[-4000:], file=sys.stderr)
            return 1

        actual_path = share / "out.events"
        if not actual_path.exists():
            print("guest did not write out.events", file=sys.stderr)
            return 1
        actual = actual_path.read_text()
        expected = EXPECTED.read_text()
        if actual == expected:
            print("PASS: guest client matches expected/basic.events")
            print(actual, end="")
            return 0

        print("FAIL: guest output differs from expected/basic.events",
              file=sys.stderr)
        import difflib
        sys.stderr.writelines(difflib.unified_diff(
            expected.splitlines(True), actual.splitlines(True),
            fromfile="expected", tofile="guest"))
        return 1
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
