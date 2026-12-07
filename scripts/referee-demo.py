#!/usr/bin/env python3
"""Drive two real referee-cli clients over a socket and print the match.

This is the "two clients, one server" demo without a networking stack: one
authority, two line clients, a fixed port found at runtime.

    python3 scripts/referee-demo.py --game umpire
    python3 scripts/referee-demo.py --game checkers
"""

import argparse
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "rust/referee-cli/target/debug/referee-cli"

UMPIRE_MOVES = [("R", "S"), ("P", "R"), ("S", "P"), ("R", "R"), ("P", "S")]
CHECKERS_MOVES = [("20 16", "8 12")]


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def connect(port: int, timeout: float = 5.0) -> socket.socket:
    deadline = time.time() + timeout
    while True:
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=timeout)
        except OSError:
            if time.time() >= deadline:
                raise
            time.sleep(0.05)


def send(sock: socket.socket, line: str) -> None:
    sock.sendall((line + "\n").encode("utf-8"))


def read_until(sock: socket.socket, marker: str, timeout: float = 5.0) -> str:
    sock.settimeout(timeout)
    chunks = []
    while True:
        chunk = sock.recv(4096)
        if not chunk:
            break
        chunks.append(chunk)
        text = b"".join(chunks).decode("utf-8", "replace")
        if marker in text:
            return text
    return b"".join(chunks).decode("utf-8", "replace")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--game", choices=["umpire", "checkers"], default="umpire")
    parser.add_argument("--bin", default=str(BIN))
    args = parser.parse_args()

    if not Path(args.bin).exists():
        sys.stderr.write(f"missing {args.bin}; run `make referee-demo`\n")
        return 2

    port = free_port()
    server = subprocess.Popen(
        [args.bin, "--game", args.game, "--listen", f"127.0.0.1:{port}"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        a = connect(port)
        b = connect(port)
        print(read_until(a, "\n").strip())
        print(read_until(b, "\n").strip())

        moves = UMPIRE_MOVES if args.game == "umpire" else CHECKERS_MOVES
        prefix = "MOVE " if args.game == "checkers" else "MOVE "
        for index, (move_a, move_b) in enumerate(moves, start=1):
            send(a, f"SUBMIT {prefix}{move_a}")
            send(b, f"SUBMIT {prefix}{move_b}")
            # Ask each seat for its view; the response includes the broadcast
            # events that were queued before the VIEW.
            send(a, "VIEW")
            send(b, "VIEW")
            view_a = read_until(a, "VIEW_END")
            view_b = read_until(b, "VIEW_END")
            print(f"\n== round {index} ==")
            for line in view_a.splitlines():
                if line.startswith("EVENT ") or line.startswith("ROUND "):
                    print(f"A {line}")
            for line in view_b.splitlines():
                if line.startswith("EVENT ") or line.startswith("ROUND "):
                    print(f"B {line}")
            for line in view_a.splitlines():
                if line.startswith("HASH ") or line.startswith("MATCH_OVER "):
                    print(f"A {line}")

        send(a, "QUIT")
        send(b, "QUIT")
        read_until(a, "BYE")
        read_until(b, "BYE")
        print(f"\nresident referee: {server.pid} (exit {server.wait(timeout=5)})")
        return 0
    finally:
        server.terminate()
        try:
            server.wait(timeout=2)
        except subprocess.TimeoutExpired:
            server.kill()


if __name__ == "__main__":
    sys.exit(main())
