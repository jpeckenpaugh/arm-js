#!/usr/bin/env python3
"""B10/B11: differential runner for the static ARM payload corpus.

Runs every payload twice:

  * oracle  : ``qemu-arm`` (user mode) inside the cached Docker toolchain image
  * guest   : the real arm-js Linux guest, executing the binary from ``/v9fs``
              over 9P via ``node misc/headless.js --9p <tmp share>``

Compares stdout + exit status against ``eval/payloads/manifest.json`` and
against each other, prints a PASS/FAIL table, writes a JSON report, and exits
nonzero on any diff.

Usage:
    python3 eval/payload_diff.py --build        # build image + payloads, then diff
    python3 eval/payload_diff.py --no-build     # reuse build/ artifacts
    python3 eval/payload_diff.py                # auto: build if artifacts missing
    python3 eval/payload_diff.py --only 01,02   # run a subset (ids/prefixes)

The emulator session is restarted if a payload crashes the CPU (the harness
prints ``[state] ... running=false``) or times out, and the remaining payloads
continue. Divergences are recorded as evidence; this script never edits js/.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

EVAL_DIR = Path(__file__).resolve().parent
ROOT = EVAL_DIR.parent
PAYLOADS = EVAL_DIR / "payloads"
HEADLESS = ROOT / "misc" / "headless.js"
WASM = ROOT / "rust" / "arm9p-wasm" / "target" / "wasm32-unknown-unknown" / "release" / "arm9p_wasm.wasm"
DEFAULT_IMAGE = os.environ.get("ARMJS_PAYLOAD_IMAGE", "armjs-payload-builder:py312")
DEFAULT_MANIFEST = PAYLOADS / "manifest.json"
DEFAULT_REPORT = PAYLOADS / "last_diff.json"

sys.path.insert(0, str(EVAL_DIR))
import forensics  # noqa: E402  (crash-marker lists live there)

CRASH_MARKERS = tuple(
    m.encode() for m in forensics.CRASH_MARKERS + forensics.EMULATOR_MARKERS
) + (b"running=false",)


class SetupError(RuntimeError):
    pass


class EmulatorExited(RuntimeError):
    pass


class EmulatorCrash(RuntimeError):
    def __init__(self, marker, tail):
        super().__init__("emulator/guest crash marker: %r" % marker)
        self.marker = marker
        self.tail = tail


class PayloadTimeout(RuntimeError):
    def __init__(self, tail):
        super().__init__("payload timed out")
        self.tail = tail


def utcnow():
    return datetime.now(timezone.utc).isoformat()


def find_marker(data, start):
    chunk = data[start:]
    for marker in CRASH_MARKERS:
        if marker in chunk:
            return marker.decode("utf-8", "replace")
    return None


def tail_text(data, limit=4000):
    return data[-limit:].decode("utf-8", "replace")


# `wait4` status low byte is signal | 0x80 (core dumped).  The core-dump bit
# is set by the host kernel/qemu build, so qemu-arm on a Linux x86 runner can
# print 0x8b where the macOS-captured manifest has 0x0b.  The signal number is
# the meaningful assertion; mask the host-dependent bit so the oracle gate is
# portable.
_WAIT_STATUS_RE = re.compile(r"^((?:segv|ill)_status) ([0-9a-fA-F]{8})$",
                             re.MULTILINE)


def norm_stdout(text):
    """Normalize tty line endings and the host-dependent wait core-dump bit."""
    if not text:
        return ""
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    return _WAIT_STATUS_RE.sub(
        lambda m: "%s %08x" % (m.group(1), int(m.group(2), 16) & 0x7f), text)


class EmulatorSession:
    """One arm-js boot with stdin/stdout attached to UART0."""

    def __init__(self, share, boot_timeout):
        self.share = share
        self.boot_timeout = boot_timeout
        self.buf = bytearray()
        self.cond = threading.Condition()
        self.closed = False
        self.proc = subprocess.Popen(
            ["node", str(HEADLESS), "--9p", str(share)],
            cwd=str(ROOT),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            bufsize=0,
        )
        self.thread = threading.Thread(target=self._reader, daemon=True)
        self.thread.start()

    def _reader(self):
        while True:
            chunk = self.proc.stdout.read(4096)
            with self.cond:
                if not chunk:
                    self.closed = True
                    self.cond.notify_all()
                    return
                self.buf.extend(chunk)
                self.cond.notify_all()

    def text(self):
        with self.cond:
            return bytes(self.buf)

    def mark(self):
        with self.cond:
            return len(self.buf)

    def send(self, line):
        self.proc.stdin.write((line + "\n").encode())
        self.proc.stdin.flush()

    def wait_regex(self, pattern, timeout, start, what):
        """Return the regex match, or raise on crash/timeout/exit."""
        rx = re.compile(pattern)
        deadline = time.time() + timeout
        with self.cond:
            while True:
                data = bytes(self.buf)[start:]
                match = rx.search(data)
                if match:
                    return match
                marker = find_marker(data, 0)
                if marker:
                    raise EmulatorCrash(marker, tail_text(data))
                if self.closed:
                    raise EmulatorExited(
                        "emulator exited while waiting for %s\n%s"
                        % (what, tail_text(data))
                    )
                left = deadline - time.time()
                if left <= 0:
                    raise PayloadTimeout(tail_text(data))
                self.cond.wait(min(left, 0.25))

    def boot(self):
        start = self.mark()
        try:
            self.wait_regex(rb"~ # ", self.boot_timeout, start, "boot prompt")
        except (PayloadTimeout, EmulatorCrash, EmulatorExited) as exc:
            raise SetupError("boot failed: %s" % exc)

    def close(self):
        if self.proc.poll() is None:
            try:
                self.proc.stdin.write(b"exit\r")
                self.proc.stdin.flush()
            except Exception:
                pass
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.terminate()
                try:
                    self.proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    self.proc.kill()
        try:
            self.proc.stdout.close()
        except Exception:
            pass


def clean_guest_stdout(region):
    """Drop tty echoes/prompts from the region between BEGIN and EXIT markers."""
    text = region.decode("utf-8", "replace")
    lines = norm_stdout(text).split("\n")
    keep = []
    for line in lines:
        if "__B10_" in line:
            continue
        if line.startswith("/v9fs/") or line.startswith("~ #"):
            continue
        keep.append(line)
    while keep and keep[0] == "":
        keep.pop(0)
    while keep and keep[-1] == "":
        keep.pop()
    if not keep:
        return ""
    return "\n".join(keep) + "\n"


def run_payload(session, name, timeout):
    """Run one binary in the guest; return (stdout, exit_code, transcript)."""
    begin_marker = "__B10_BEGIN__ " + name
    exit_marker = "__B10_EXIT__ " + name
    end_marker = "__B10_END__ " + name

    # 1. begin marker
    start = session.mark()
    session.send("echo " + begin_marker)
    m = session.wait_regex(
        rb"\r\n" + re.escape(begin_marker.encode()) + rb"\r\n",
        timeout, start, "begin marker for " + name)
    body_start = start + m.end()

    # 2. run the payload and print its exit status on one line
    session.send("/v9fs/%s.bin; echo %s $?" % (name, exit_marker))
    rx = rb"\r\n" + re.escape(exit_marker.encode()) + rb" (\d+)\r\n"
    m2 = session.wait_regex(rx, timeout, body_start, "exit marker for " + name)
    body = session.text()[body_start:body_start + m2.start()]
    exit_code = int(m2.group(1))

    # 3. end marker proves the shell survived and is ready for the next payload
    end_start = body_start + m2.end()
    session.send("echo " + end_marker)
    alive = True
    try:
        session.wait_regex(
            rb"\r\n" + re.escape(end_marker.encode()) + rb"\r\n",
            min(timeout, 5.0), end_start, "end marker for " + name)
    except (PayloadTimeout, EmulatorExited, EmulatorCrash):
        # Result is already complete; main() restarts the session before the
        # next payload so a dead/slow shell cannot cascade.
        alive = False

    return clean_guest_stdout(body), exit_code, tail_text(body, 2000), alive


def oracle_run(name, image, timeout):
    cmd = [
        "docker", "run", "--rm", "--network", "none",
        "-v", "%s:/work" % PAYLOADS,
        "-w", "/work",
        image,
        "qemu-arm", "build/%s.bin" % name,
    ]
    try:
        proc = subprocess.run(
            cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            timeout=timeout)
    except FileNotFoundError:
        raise SetupError("docker not found; install Docker or use --no-build?")
    except subprocess.TimeoutExpired:
        raise SetupError("qemu-arm oracle timed out for %s" % name)
    if proc.returncode == 125:  # docker-level failure
        raise SetupError(
            "docker run failed (image %s missing? run --build)\n%s"
            % (image, proc.stderr.decode("utf-8", "replace")[-2000:]))
    return proc.returncode, proc.stdout.decode("utf-8", "replace"), \
        proc.stderr.decode("utf-8", "replace")


def line_diff(expected, actual):
    """Small line-oriented diff for the report."""
    e = norm_stdout(expected).splitlines()
    a = norm_stdout(actual).splitlines()
    diffs = []
    for i in range(max(len(e), len(a))):
        ev = e[i] if i < len(e) else None
        av = a[i] if i < len(a) else None
        if ev != av:
            diffs.append({"line": i + 1, "expected": ev, "actual": av})
    return diffs


def load_manifest(path):
    try:
        data = json.loads(Path(path).read_text())
    except FileNotFoundError:
        raise SetupError("manifest not found: %s" % path)
    if data.get("schema") != "armjs-payload-manifest/v1":
        raise SetupError("unexpected manifest schema: %r" % data.get("schema"))
    return data


def select_payloads(payloads, only):
    """Filter payloads by comma-separated ids/prefixes ("01,02,15").

    A token matches a payload when it equals the payload name or is a prefix
    of it, so "01" selects "01-alu-cond". Unknown tokens are a setup error
    (exit 2) rather than a silently smaller run.
    """
    if not only:
        return payloads
    tokens = [t.strip() for t in only.split(",") if t.strip()]
    if not tokens:
        raise SetupError("--only was given without any ids")
    selected = []
    seen = set()
    unknown = []
    for token in tokens:
        matches = [p for p in payloads
                   if p["name"] == token or p["name"].startswith(token)]
        if not matches:
            unknown.append(token)
        for p in matches:
            if p["name"] not in seen:
                seen.add(p["name"])
                selected.append(p)
    if unknown:
        raise SetupError(
            "unknown payload id(s): %s; choose from: %s"
            % (", ".join(unknown), ", ".join(p["name"] for p in payloads)))
    return selected


def build_image_and_payloads(image):
    script = PAYLOADS / "build.sh"
    print("==> building image + payloads (%s)" % script)
    env = dict(os.environ, ARMJS_PAYLOAD_IMAGE=image)
    proc = subprocess.run(["sh", str(script)], cwd=str(ROOT), env=env)
    if proc.returncode != 0:
        raise SetupError("payload build failed (exit %d)" % proc.returncode)


def artifact_info():
    info = {}
    for name in ("toolchain.txt", "artifacts.txt"):
        path = PAYLOADS / "build" / name
        if path.exists():
            info[name.split(".")[0]] = path.read_text().strip().splitlines()
    if (ROOT / ".git").exists():
        try:
            info["commit"] = subprocess.run(
                ["git", "rev-parse", "--short", "HEAD"], cwd=str(ROOT),
                capture_output=True, text=True, check=True).stdout.strip()
            info["dirty"] = bool(subprocess.run(
                ["git", "status", "--porcelain"], cwd=str(ROOT),
                capture_output=True, text=True).stdout.strip())
        except Exception:
            pass
    return info


def main(argv=None):
    try:
        sys.stdout.reconfigure(line_buffering=True)
    except Exception:
        pass
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--build", action="store_true",
                      help="run the Docker image + payload build first")
    mode.add_argument("--no-build", action="store_true",
                      help="reuse eval/payloads/build artifacts and the cached image")
    ap.add_argument("--image", default=DEFAULT_IMAGE,
                    help="builder/oracle image tag (default %s)" % DEFAULT_IMAGE)
    ap.add_argument("--only", default=None,
                    help="comma-separated payload ids/prefixes to run "
                         "(e.g. 01,02,15); default: all payloads")
    ap.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    ap.add_argument("--report", default=str(DEFAULT_REPORT),
                    help="JSON report path (default %s)" % DEFAULT_REPORT)
    ap.add_argument("--timeout", type=float, default=20.0,
                    help="per-payload guest timeout in seconds (default 20)")
    ap.add_argument("--boot-timeout", type=float, default=180.0,
                    help="boot timeout in seconds (default 180)")
    ap.add_argument("--max-boots", type=int, default=12,
                    help="maximum emulator boots if sessions crash (default 12)")
    ap.add_argument("--keep-share", action="store_true",
                    help="keep the temporary 9P share for debugging")
    args = ap.parse_args(argv)

    started = utcnow()
    manifest = load_manifest(args.manifest)
    payloads = manifest["payloads"]
    payloads = select_payloads(payloads, args.only)
    names = [p["name"] for p in payloads]

    if not WASM.exists():
        raise SetupError(
            "missing %s; build it first:\n"
            "  cargo build --manifest-path rust/arm9p-wasm/Cargo.toml "
            "--release --target wasm32-unknown-unknown" % WASM)

    need_build = args.build or not args.no_build
    if args.no_build:
        need_build = False
    if need_build:
        missing = [n for n in names
                   if not (PAYLOADS / "build" / (n + ".bin")).exists()]
        if args.build or missing:
            build_image_and_payloads(args.image)

    missing = [n for n in names if not (PAYLOADS / "build" / (n + ".bin")).exists()]
    if missing:
        raise SetupError(
            "missing build artifacts for %s; run: sh eval/payloads/build.sh"
            % ", ".join(missing))

    # --- oracle ----------------------------------------------------------
    print("==> qemu-arm oracle (%s)" % args.image)
    oracle = {}
    for p in payloads:
        code, out, err = oracle_run(p["name"], args.image, args.timeout)
        oracle[p["name"]] = {
            "exit": code,
            "stdout": norm_stdout(out),
            "stderr": err.strip(),
        }
        print("    %-18s exit=%-4d stdout=%d bytes"
              % (p["name"], code, len(out)))

    # --- guest sessions --------------------------------------------------
    share = Path(tempfile.mkdtemp(prefix="armjs-b10-"))
    for name in names:
        src = PAYLOADS / "build" / (name + ".bin")
        dst = share / (name + ".bin")
        shutil.copy(str(src), str(dst))
        dst.chmod(0o755)
    print("==> arm-js guest (%d payloads, 9P share %s)" % (len(names), share))

    guest = {}
    pending = list(payloads)
    session = None
    boots = 0
    boot_failures = []
    try:
        while pending:
            p = pending[0]
            name = p["name"]
            if session is None:
                if boots >= args.max_boots:
                    for rest in pending:
                        guest[rest["name"]] = {
                            "status": "SKIP", "note": "boot limit reached"}
                    break
                boots += 1
                try:
                    session = EmulatorSession(share, args.boot_timeout)
                    session.boot()
                except SetupError as exc:
                    boot_failures.append({"attempt": boots, "error": str(exc),
                                          "tail": exc.args[0][-3000:]})
                    if session is not None:
                        session.close()
                        session = None
                    for rest in pending:
                        guest[rest["name"]] = {
                            "status": "SKIP",
                            "note": "emulator boot failed (see boot_failures)",
                        }
                    break
                print("    boot %d ready" % boots)

            try:
                out, code, transcript, alive = run_payload(
                    session, name, args.timeout)
                guest[name] = {
                    "status": "RAN",
                    "exit": code,
                    "stdout": out,
                    "transcript_tail": transcript,
                }
                print("    %-18s exit=%-4d stdout=%d bytes"
                      % (name, code, len(out)))
                if not alive:
                    print("    %-18s session lost after result; restarting"
                          % name)
                    session.close()
                    session = None
            except EmulatorCrash as exc:
                guest[name] = {
                    "status": "CRASH",
                    "note": str(exc),
                    "crash_marker": exc.marker,
                    "evidence_tail": exc.tail,
                }
                print("    %-18s CRASH: %s" % (name, exc.marker))
                session.close()
                session = None
            except PayloadTimeout as exc:
                guest[name] = {
                    "status": "TIMEOUT",
                    "note": "no exit marker within %.1fs" % args.timeout,
                    "evidence_tail": exc.tail,
                }
                print("    %-18s TIMEOUT" % name)
                session.close()
                session = None
            except EmulatorExited as exc:
                guest[name] = {
                    "status": "CRASH",
                    "note": str(exc),
                    "crash_marker": "emulator exited",
                    "evidence_tail": str(exc),
                }
                print("    %-18s emulator exited" % name)
                session.close()
                session = None
            pending.pop(0)
    finally:
        if session is not None:
            session.close()
        if not args.keep_share:
            shutil.rmtree(str(share), ignore_errors=True)

    # --- compare ---------------------------------------------------------
    records = []
    counts = {"PASS": 0, "FAIL": 0, "CRASH": 0, "TIMEOUT": 0, "SKIP": 0}
    for p in payloads:
        name = p["name"]
        o = oracle[name]
        g = guest.get(name, {"status": "SKIP", "note": "not run"})
        expected_stdout = norm_stdout(p["stdout"])
        expected_exit = int(p["exit"])
        oracle_ok = (o["exit"] == expected_exit
                     and o["stdout"] == expected_stdout)
        record = {
            "name": name,
            "description": p.get("description", ""),
            "exercises": p.get("exercises", []),
            "expected": {"exit": expected_exit, "stdout": expected_stdout},
            "oracle": {"exit": o["exit"], "stdout": o["stdout"]},
            "oracle_matches_manifest": oracle_ok,
        }
        if g["status"] == "RAN":
            exit_ok = g["exit"] == expected_exit
            stdout_ok = g["stdout"] == expected_stdout
            status = "PASS" if (exit_ok and stdout_ok and oracle_ok) else "FAIL"
            record.update({
                "status": status,
                "emulator": {"exit": g["exit"], "stdout": g["stdout"]},
                "checks": {
                    "exit_matches_manifest": exit_ok,
                    "stdout_matches_manifest": stdout_ok,
                    "matches_oracle": (g["exit"] == o["exit"]
                                       and g["stdout"] == o["stdout"]),
                },
                "stdout_diff": line_diff(expected_stdout, g["stdout"]),
            })
        else:
            status = g["status"]
            record.update({
                "status": status,
                "emulator": None,
                "note": g.get("note"),
                "crash_marker": g.get("crash_marker"),
                "evidence_tail": g.get("evidence_tail"),
            })
        counts[status] = counts.get(status, 0) + 1
        records.append(record)

    # --- table -----------------------------------------------------------
    print()
    header = "%-18s %6s %6s %8s %-7s %s" % (
        "PAYLOAD", "QEMU", "ARMJS", "STDOUT", "STATUS", "NOTE")
    print(header)
    print("-" * len(header))
    for r in records:
        emu_exit = "-"
        if r.get("emulator"):
            emu_exit = str(r["emulator"]["exit"])
        if r.get("emulator") is not None:
            stdout = "match" if r["checks"]["stdout_matches_manifest"] else "DIFF"
        else:
            stdout = "-"
        note = ""
        if r["status"] == "CRASH":
            note = r.get("crash_marker") or r.get("note") or ""
        elif r["status"] == "TIMEOUT":
            note = r.get("note") or ""
        elif r["status"] == "FAIL":
            bits = []
            if not r["checks"]["exit_matches_manifest"]:
                bits.append("exit %s != %s"
                            % (r["emulator"]["exit"], r["expected"]["exit"]))
            if not r["checks"]["stdout_matches_manifest"]:
                bits.append("%d stdout line(s) differ"
                            % len(r["stdout_diff"]))
            note = "; ".join(bits)
        print("%-18s %6d %6s %8s %-7s %s" % (
            r["name"], r["oracle"]["exit"], emu_exit, stdout,
            r["status"], note))
    print("-" * len(header))
    print("summary: %d total, %d passed, %d failed, %d crashed, %d timeout, %d skipped"
          % (len(records), counts["PASS"], counts["FAIL"], counts["CRASH"],
             counts["TIMEOUT"], counts["SKIP"]))

    report = {
        "schema": "armjs-payload-diff/v1",
        "started_at": started,
        "ended_at": utcnow(),
        "image": args.image,
        "manifest": str(args.manifest),
        "only": args.only,
        "selected": names,
        "commit": artifact_info().get("commit"),
        "artifacts": artifact_info(),
        "summary": {
            "total": len(records),
            "passed": counts["PASS"],
            "failed": counts["FAIL"],
            "crashed": counts["CRASH"],
            "timeout": counts["TIMEOUT"],
            "skipped": counts["SKIP"],
        },
        "boots": boots,
        "boot_failures": boot_failures,
        "payloads": records,
    }
    report_path = Path(args.report)
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print("report: %s" % report_path)

    ok = (counts["FAIL"] == 0 and counts["CRASH"] == 0
          and counts["TIMEOUT"] == 0 and counts["SKIP"] == 0
          and all(r["oracle_matches_manifest"] for r in records))
    return 0 if ok else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except SetupError as exc:
        print("setup error: %s" % exc, file=sys.stderr)
        sys.exit(2)
    except KeyboardInterrupt:
        sys.exit(130)
