#!/usr/bin/env python3
"""P1 gate: run the full guest eval suite on the Rust Linux boot over /v9fs.

Boots the stock image with `arm-run --boot --9p <temp share>`, runs
`eval/guest_eval.sh` inside the guest, requires every `RESULT <name> PASS`
line (the same set the JS boot suite expects), and checks host/share
synchronisation. Any trap, panic, missing result, or timeout fails.
"""

from __future__ import annotations

import selectors
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EVAL_DIR = ROOT / "eval"
GUEST_SCRIPT = EVAL_DIR / "guest_eval.sh"

sys.path.insert(0, str(EVAL_DIR))
from test_boot import EXPECTED  # noqa: E402  (same expectations as the JS suite)

DONE = b"__EVAL_DONE__"
DONE_TEXT = DONE.decode()
REMOVED_BY_GUEST = ("guest.txt", "guest2.txt", "app.txt", "med.txt", "big.txt")


def run(timeout: float, verbose: bool) -> int:
    share = Path(tempfile.mkdtemp(prefix="armjs-rust-eval-"))
    (share / "host.txt").write_text("armjs-host-sentinel\n")
    (share / "big_host.txt").write_text("y\n" * 5000)
    exec_sh = share / "exec.sh"
    exec_sh.write_text("#!/bin/sh\necho EXEC_OK\n")
    exec_sh.chmod(0o755)
    shutil.copy(str(GUEST_SCRIPT), str(share / "guest_eval.sh"))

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
        str(share),
    ]
    proc = subprocess.Popen(
        argv,
        cwd=str(ROOT),
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        bufsize=0,
    )
    assert proc.stdout is not None and proc.stdin is not None

    sel = selectors.DefaultSelector()
    sel.register(proc.stdout, selectors.EVENT_READ)
    buf = bytearray()
    started = time.time()
    sent = False
    try:
        while time.time() - started < timeout:
            events = sel.select(0.25)
            if not events:
                if proc.poll() is not None:
                    break
                continue
            chunk = proc.stdout.read(4096)
            if not chunk:
                break
            buf.extend(chunk)
            if verbose:
                sys.stdout.buffer.write(chunk)
                sys.stdout.buffer.flush()
            if not sent and b"~ #" in buf:
                proc.stdin.write(b"sh /v9fs/guest_eval.sh\n")
                proc.stdin.flush()
                sent = True
            if DONE in buf:
                break
            if b"arm-run: guest trap" in buf or b"panicked at" in buf:
                break
    finally:
        sel.close()
        try:
            proc.terminate()
            proc.wait(timeout=5)
        except Exception:
            proc.kill()

    text = bytes(buf).decode("utf-8", "replace")
    results = {}
    for line in text.splitlines():
        if line.startswith("RESULT "):
            parts = line.split()
            if len(parts) == 3:
                results[parts[1]] = parts[2]

    failures = sorted(name for name, status in results.items() if status != "PASS")
    missing = sorted(set(EXPECTED) - set(results))
    extra = sorted(set(results) - set(EXPECTED))
    ok = not failures and not missing and DONE_TEXT in text

    host_ok = all((share / name).exists() for name in ("host.txt", "big_host.txt", "exec.sh"))
    if not host_ok:
        ok = False
    for name in REMOVED_BY_GUEST:
        if (share / name).exists():
            ok = False

    if ok and not extra:
        print(
            f"rust-eval: {len(results)}/{len(EXPECTED)} guest checks passed, "
            f"/v9fs host sync ok ({time.time() - started:.1f}s)"
        )
        return 0

    print("rust-eval: FAILED", file=sys.stderr)
    if not sent:
        print("  did not reach the guest shell", file=sys.stderr)
    if failures:
        print("  failed: " + " ".join(failures), file=sys.stderr)
    if missing:
        print("  missing: " + " ".join(missing), file=sys.stderr)
    if extra:
        print("  unexpected: " + " ".join(extra), file=sys.stderr)
    if not host_ok:
        print("  host share lost a sentinel file", file=sys.stderr)
    if DONE_TEXT not in text:
        print("  guest suite did not print __EVAL_DONE__", file=sys.stderr)
    for line in text.splitlines()[-60:]:
        print("  | " + line, file=sys.stderr)
    return 1


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--timeout", type=float, default=240.0)
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()
    return run(args.timeout, args.verbose)


if __name__ == "__main__":
    raise SystemExit(main())
