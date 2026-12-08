#!/usr/bin/env python3
"""P1 gate: mount a host directory on the Rust boot and exercise /v9fs.

Boots the stock Linux image on the pure-Rust CPU/device stack with
`arm-run --boot --9p DIR`, waits for the guest shell, then:
  - lists the share,
  - reads a host file,
  - creates a directory and writes a file from the guest,
  - reads the file back and echoes a marker.

Finally it verifies the guest-created file on the host side. Any failure,
trap, panic, or timeout exits non-zero with the tail of the console.
"""

from __future__ import annotations

import argparse
import os
import selectors
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HELLO = b"RUST_9P_HELLO"
WRITE = b"RUST_9P_WRITE"
MARKER = b"RUST_9P_OK"

COMMANDS = [
    b"ls /v9fs\n",
    b"cat /v9fs/hello.txt\n",
    b"mkdir /v9fs/sub\n",
    b"echo RUST_9P_WRITE > /v9fs/sub/out.txt\n",
    b"cat /v9fs/sub/out.txt\n",
    b"echo " + MARKER + b"\n",
]


def run(timeout: float, verbose: bool) -> int:
    with tempfile.TemporaryDirectory(prefix="armjs-rust9p-") as share:
        share_path = Path(share)
        (share_path / "hello.txt").write_bytes(HELLO)

        argv = [
            "cargo",
            "run",
            "--release",
            "--quiet",
            "--manifest-path",
            str(ROOT / "rust" / "arm-run" / "Cargo.toml"),
            "--",
            "--boot",
            "--root",
            str(ROOT),
            "--9p",
            str(share_path),
        ]
        env = dict(os.environ)
        env.setdefault("HEADLESS_DETERMINISTIC_TIME", "1")
        proc = subprocess.Popen(
            argv,
            cwd=str(ROOT),
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            bufsize=0,
        )
        assert proc.stdout is not None and proc.stdin is not None

        sel = selectors.DefaultSelector()
        sel.register(proc.stdout, selectors.EVENT_READ)
        buf = bytearray()
        deadline = time.time() + timeout
        sent = False
        deadline_cmd = None

        def note(data: bytes) -> None:
            if verbose:
                sys.stdout.buffer.write(data)
                sys.stdout.buffer.flush()

        try:
            while time.time() < deadline:
                events = sel.select(0.25)
                if not events:
                    if proc.poll() is not None:
                        break
                    continue
                chunk = os.read(proc.stdout.fileno(), 4096)
                if not chunk:
                    break
                buf.extend(chunk)
                note(chunk)

                if not sent and b"~ #" in buf:
                    sent = True
                    for command in COMMANDS:
                        proc.stdin.write(command)
                    proc.stdin.flush()
                    deadline_cmd = time.time() + timeout

                if (
                    sent
                    and MARKER in buf
                    and HELLO in buf
                    and WRITE in buf
                ):
                    proc.terminate()
                    try:
                        proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                    host_file = share_path / "sub" / "out.txt"
                    if not host_file.exists():
                        print("rust-9p: guest write did not reach the host", file=sys.stderr)
                        return 1
                    if host_file.read_bytes().strip() != b"RUST_9P_WRITE":
                        print("rust-9p: guest write content mismatch", file=sys.stderr)
                        return 1
                    print("rust-9p: mounted /v9fs, read a host file, and wrote back")
                    return 0

                if b"arm-run: guest trap" in buf or b"panicked at" in buf:
                    break
                if deadline_cmd is not None and time.time() > deadline_cmd:
                    break
        finally:
            sel.close()

        try:
            proc.terminate()
            proc.wait(timeout=5)
        except Exception:
            proc.kill()

        text = bytes(buf).decode("utf-8", "replace")
        print("rust-9p: FAILED", file=sys.stderr)
        if not sent:
            print("  did not reach the guest shell", file=sys.stderr)
        else:
            print("  did not complete the /v9fs read/write sequence", file=sys.stderr)
        for line in text.splitlines()[-40:]:
            print("  | " + line, file=sys.stderr)
        return 1


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--timeout", type=float, default=240.0)
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()
    return run(args.timeout, args.verbose)


if __name__ == "__main__":
    raise SystemExit(main())
