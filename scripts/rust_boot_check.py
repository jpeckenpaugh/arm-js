#!/usr/bin/env python3
"""Boot the stock Linux image on the Rust ARM core and prove it reached a shell.

This is the P0 gate for the Rust boot SOW. It runs `rust/arm-run --boot`,
waits for the guest `~ #` prompt, sends a marker command, and requires the
marker back. Any guest trap, panic, or timeout is a failure.

    python3 scripts/rust_boot_check.py [--timeout 240] [--root DIR] [--9p DIR]

The runner must be built with `cargo build --manifest-path rust/arm-run`.
"""

from __future__ import annotations

import argparse
import os
import selectors
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TIMEOUT = 240.0
MARKER = b"RUST_BOOT_OK"


def run(
    timeout: float,
    root: Path,
    share: Path | None,
    verbose: bool,
    image: Path | None = None,
    dtb: Path | None = None,
    initramfs: Path | None = None,
    initramfs_base: int | None = None,
    prompt: bytes = b"~ #",
) -> int:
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
        str(root),
    ]
    if share is not None:
        argv += ["--9p", str(share)]
    if image is not None:
        argv += ["--image", str(image)]
    if dtb is not None:
        argv += ["--dtb", str(dtb)]
    if initramfs is not None:
        argv += ["--initramfs", str(initramfs)]
    if initramfs_base is not None:
        argv += ["--initramfs-base", str(initramfs_base)]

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
    started = time.time()
    sent_marker = False
    saw_prompt = False
    deadline = started + timeout

    def note(data: bytes) -> None:
        if verbose:
            sys.stdout.buffer.write(data)
            sys.stdout.buffer.flush()

    try:
        while time.time() < deadline:
            remaining = max(0.0, deadline - time.time())
            events = sel.select(min(0.25, remaining))
            if not events:
                if proc.poll() is not None:
                    break
                continue
            chunk = os.read(proc.stdout.fileno(), 4096)
            if not chunk:
                break
            buf.extend(chunk)
            note(chunk)

            if not saw_prompt and prompt in buf:
                saw_prompt = True
                proc.stdin.write(b"echo " + MARKER + b"\n")
                proc.stdin.flush()
                sent_marker = True

            if sent_marker and MARKER in buf:
                # Reaching the prompt and echoing a command is the whole P0
                # claim; no need to power the guest down (busybox `poweroff`
                # has no PSCI path here and would cost a needless timeout).
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                print("rust-boot: reached the guest shell and echoed the marker")
                return 0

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
    print("rust-boot: FAILED", file=sys.stderr)
    if not saw_prompt:
        print(f"  did not reach the shell prompt within {timeout:.0f}s", file=sys.stderr)
    elif not sent_marker:
        print("  reached the shell but could not send the marker", file=sys.stderr)
    else:
        print("  marker was not echoed back", file=sys.stderr)
    for line in text.splitlines()[-40:]:
        print("  | " + line, file=sys.stderr)
    return 1


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--timeout", type=float, default=DEFAULT_TIMEOUT)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--9p", dest="share", type=Path, default=None)
    parser.add_argument("--image", type=Path, default=None, help="raw kernel Image")
    parser.add_argument("--dtb", type=Path, default=None, help="device tree blob")
    parser.add_argument(
        "--initramfs", type=Path, default=None, help="initramfs blob"
    )
    parser.add_argument(
        "--initramfs-base",
        type=lambda value: int(value, 0),
        default=None,
        help="initramfs load address (default: arm-run's 0x00800000)",
    )
    parser.add_argument(
        "--prompt",
        default="~ #",
        help="guest shell prompt to wait for (default: '~ #')",
    )
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()
    return run(
        args.timeout,
        args.root,
        args.share,
        args.verbose,
        image=args.image,
        dtb=args.dtb,
        initramfs=args.initramfs,
        initramfs_base=args.initramfs_base,
        prompt=args.prompt.encode(),
    )


if __name__ == "__main__":
    raise SystemExit(main())
