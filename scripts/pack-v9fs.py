#!/usr/bin/env python3
"""Pack a host directory into the read-only archive used by the wasm /v9fs.

The browser machine cannot see the host ``share/`` directory, so
``make linux-wasm`` optionally packs it into ``web/linux/v9fs.bin``.  The
wasm module fetches that file and exposes it through ``ArchiveFs``; without it,
the built-in ``DemoFs`` (README + hello.txt) is used.

Format (little-endian):

    magic   "A9FS"
    version u32 = 1
    count   u32
    entry*  u8 kind (0=file, 1=dir), u16 mode, u32 path_len,
            path bytes, u64 size (files only), data bytes (files only)

Symlinks are dereferenced so the archive is a plain file tree (the 9P host
interface has no readlink operation).
"""

from __future__ import annotations

import argparse
import os
import struct
import sys
from pathlib import Path

MAGIC = b"A9FS"
VERSION = 1
DEFAULT_MAX = 48 * 1024 * 1024
SKIP_NAMES = {".DS_Store"}


def is_within(path: Path, root: Path) -> bool:
    try:
        path.relative_to(root)
        return True
    except ValueError:
        return False


def collect(root: Path) -> list[tuple[bytes, int, int, bytes]]:
    entries: list[tuple[bytes, int, int, bytes]] = []
    root_real = root.resolve()

    def add(rel: str, kind: int, mode: int, data: bytes = b"") -> None:
        if not rel:
            return
        entries.append((rel.encode("utf-8"), kind, mode, data))

    def walk(real: Path, rel: str, stack: tuple[Path, ...]) -> None:
        try:
            children = sorted(os.scandir(real), key=lambda e: e.name)
        except OSError as exc:
            print(f"pack-v9fs: skip {real}: {exc}", file=sys.stderr)
            return
        for child in children:
            if child.name in SKIP_NAMES:
                continue
            child_rel = f"{rel}/{child.name}" if rel else child.name
            try:
                if child.is_symlink():
                    target = Path(os.path.realpath(child.path))
                    if not is_within(target, root_real):
                        print(f"pack-v9fs: skip escaping symlink {child_rel}", file=sys.stderr)
                        continue
                    if target.is_dir():
                        if target in stack:
                            print(f"pack-v9fs: skip symlink cycle {child_rel}", file=sys.stderr)
                            continue
                        add(child_rel, 1, 0o755)
                        walk(target, child_rel, stack + (target,))
                    elif target.is_file():
                        st = target.stat()
                        add(child_rel, 0, st.st_mode & 0o7777, target.read_bytes())
                    else:
                        print(f"pack-v9fs: skip non-file symlink {child_rel}", file=sys.stderr)
                elif child.is_dir(follow_symlinks=False):
                    add(child_rel, 1, 0o755)
                    walk(Path(child.path), child_rel, stack)
                elif child.is_file(follow_symlinks=False):
                    st = child.stat(follow_symlinks=False)
                    add(child_rel, 0, st.st_mode & 0o7777, Path(child.path).read_bytes())
                else:
                    print(f"pack-v9fs: skip special file {child_rel}", file=sys.stderr)
            except OSError as exc:
                print(f"pack-v9fs: skip {child_rel}: {exc}", file=sys.stderr)

    walk(root_real, "", (root_real,))
    return entries


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dir", type=Path, required=True, help="host directory to pack")
    parser.add_argument("--out", type=Path, required=True, help="output archive")
    parser.add_argument(
        "--max",
        type=int,
        default=DEFAULT_MAX,
        help=f"maximum archive size (default {DEFAULT_MAX})",
    )
    args = parser.parse_args()

    if not args.dir.is_dir():
        print(f"pack-v9fs: {args.dir} is not a directory", file=sys.stderr)
        return 1

    entries = collect(args.dir)
    if not entries:
        if args.out.exists():
            args.out.unlink()
        print(f"pack-v9fs: {args.dir} is empty; removed {args.out}")
        return 0

    header = MAGIC + struct.pack("<II", VERSION, len(entries))
    chunks = [header]
    total = len(header)
    for path, kind, mode, data in entries:
        if kind == 0:
            total += 1 + 2 + 4 + len(path) + 8 + len(data)
            chunks.append(
                struct.pack("<BHI", kind, mode, len(path))
                + path
                + struct.pack("<Q", len(data))
                + data
            )
        else:
            total += 1 + 2 + 4 + len(path)
            chunks.append(struct.pack("<BHI", kind, mode, len(path)) + path)
        if total > args.max:
            print(
                f"pack-v9fs: archive exceeds {args.max} bytes; raise SHARE_CAP or trim {args.dir}",
                file=sys.stderr,
            )
            return 1

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(b"".join(chunks))
    print(
        f"pack-v9fs: {len(entries)} entries, {total} bytes -> {args.out}",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
