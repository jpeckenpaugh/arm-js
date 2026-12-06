#!/usr/bin/env python3
"""Boot the arm-js guest and exercise the UMPIRE menu client.

    python3 misc/umpire-play-demo.py

Feeds a deterministic five-move session to `/v9fs/umpire-play` and checks the
compact output and final hash. Assumes `misc/build-umpire-guest.sh` was run.

Exit status: 0 on the expected transcript, 1 otherwise.
"""

import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CLIENT = ROOT / "rust" / "umpire-guest" / "target" / "umpire-play.arm"
HEADLESS = ROOT / "misc" / "headless.js"

SCRIPT = "n\\nr\\np\\ns\\nr\\np\\nq\\n"
EXPECTED_HASH = "0x48f2082f6ae60e09"
EXPECTED_ROUNDS = [
    "R1 you R ai P -> LOSS",
    "R2 you P ai R -> WIN",
    "R3 you S ai S -> DRAW",
    "R4 you R ai P -> LOSS",
    "R5 you P ai P -> DRAW",
]


def main() -> int:
    if not CLIENT.exists():
        print(f"missing {CLIENT}; run: sh misc/build-umpire-guest.sh",
              file=sys.stderr)
        return 1

    share = Path(tempfile.mkdtemp(prefix="armjs-play-"))
    shutil.copy(CLIENT, share / "umpire-play")
    (share / "umpire-play").chmod(0o755)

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

        start = len(buf)
        proc.stdin.write(
            ("printf '" + SCRIPT + "' | /v9fs/umpire-play; echo PLAY_DONE\r")
            .encode())
        proc.stdin.flush()
        # Wait for the client's final line, not the echoed command (which also
        # contains PLAY_DONE).
        if not wait_for(f"FINAL score 1-2-2  hash {EXPECTED_HASH}", 90):
            print("menu client did not finish", file=sys.stderr)
            print(bytes(buf).decode("utf-8", "replace")[-4000:], file=sys.stderr)
            return 1
        time.sleep(0.5)

        text = bytes(buf)[start:].decode("utf-8", "replace")
        text = re.sub(r"\r", "", text)
        print(text)

        problems = []
        for line in EXPECTED_ROUNDS:
            if line not in text:
                problems.append(f"missing: {line}")
        if f"FINAL score 1-2-2  hash {EXPECTED_HASH}" not in text:
            problems.append("wrong final line/hash")
        if "UMPIRE RPS-0" not in text:
            problems.append("missing banner")
        if problems:
            print("FAIL:", file=sys.stderr)
            for problem in problems:
                print("  " + problem, file=sys.stderr)
            return 1

        print("PASS: menu client transcript and hash match")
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
