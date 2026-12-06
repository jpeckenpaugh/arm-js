"""Boot-level eval suite.

Run via ./eval.sh (which also runs the fast cargo/node checks), or directly:

    python3 -m unittest discover -s eval -p 'test_*.py' -v

The module boots the emulator once, runs eval/guest_eval.sh inside the guest,
and asserts the RESULT lines it emits.
"""

import os
import shutil
import subprocess
import tempfile
import threading
import time
import unittest
from datetime import datetime, timezone
from pathlib import Path

import forensics

ROOT = Path(__file__).resolve().parent.parent
HEADLESS = ROOT / "misc" / "headless.js"
WASM = ROOT / "rust" / "arm9p-wasm" / "target" / "wasm32-unknown-unknown" / "release" / "arm9p_wasm.wasm"
GUEST_SCRIPT = Path(__file__).resolve().parent / "guest_eval.sh"
FAILURE_REPORT = Path(__file__).resolve().parent / "last_failure.md"

BOOT_TIMEOUT = float(os.environ.get("ARMJS_BOOT_TIMEOUT", "180"))
SCRIPT_TIMEOUT = float(os.environ.get("ARMJS_SCRIPT_TIMEOUT", "240"))

EXPECTED = [
    "uname",
    "cpuinfo",
    "meminfo",
    "free",
    "ps",
    "pstree",
    "date",
    "pipe_wc",
    "pipe_big",
    "busybox_list",
    "dmesg",
    "ulimit",
    "proc_maps",
    "fork_kill",
    "file_write",
    "file_lines",
    "file_copy",
    "file_rename",
    "file_remove",
    "touch",
    "v9fs_to_ramfs_copy",
    "mkdir",
    "rmdir",
    "p9_mount",
    "p9_host_read",
    "p9_exec",
    "p9_write_read",
    "p9_2k_size",
    "p9_2k_lines",
    "p9_10k_size",
    "p9_10k_lines",
    "p9_10k_head",
    "p9_large_cleanup",
    "p9_host_large_size",
    "p9_host_large_lines",
    "p9_host_large_head",
    "p9_append_size",
    "p9_append_head",
    "p9_append_tail",
    "p9_append_cleanup",
    "p9_rename",
    "p9_remove",
    "shell_for",
    "shell_case",
    "shell_if",
]

# Substrings that mean the guest kernel is gone or corrupted. Fail fast
# instead of waiting for the guest script's completion marker.
CRASH_MARKERS = forensics.CRASH_MARKERS


class Emulator:
    def __init__(self, share):
        self.share = share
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
            return bytes(self.buf).decode("utf-8", "replace")

    def wait_for(self, needle, timeout, start=0):
        nb = needle.encode()
        deadline = time.time() + timeout
        with self.cond:
            while True:
                idx = bytes(self.buf).find(nb, start)
                if idx >= 0:
                    return idx
                snapshot = bytes(self.buf).decode("utf-8", "replace")
                for marker in CRASH_MARKERS:
                    if marker in snapshot:
                        raise RuntimeError(
                            "guest crashed (%s)\n--- output tail ---\n%s"
                            % (marker, snapshot[-6000:])
                        )
                if self.closed:
                    raise RuntimeError(
                        "emulator exited while waiting for %r\n--- output tail ---\n%s"
                        % (needle, self.text()[-6000:])
                    )
                left = deadline - time.time()
                if left <= 0:
                    raise TimeoutError(
                        "timed out waiting for %r\n--- output tail ---\n%s"
                        % (needle, self.text()[-6000:])
                    )
                self.cond.wait(left)

    def boot(self):
        self.wait_for("~ # ", BOOT_TIMEOUT)

    def run_script(self, guest_path, timeout):
        with self.cond:
            start = len(self.buf)
        self.proc.stdin.write(("sh %s\r" % guest_path).encode())
        self.proc.stdin.flush()
        self.wait_for("__EVAL_DONE__", timeout, start)
        with self.cond:
            return bytes(self.buf)[start:].decode("utf-8", "replace")

    def close(self):
        if self.proc.poll() is not None:
            return
        try:
            self.proc.stdin.write(b"exit\r")
            self.proc.stdin.flush()
        except Exception:
            pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.kill()


RESULTS = {}
BOOT_LOG = ""
SHARE = None
MACHINE = None
BOOT_ERROR = None
RUN_STARTED = None
RUN_ENDED = None
RUN_COMMAND = []


def _write_failure(error):
    """Write eval/last_failure.md from whatever the session captured."""
    global RUN_ENDED
    if RUN_STARTED is None:
        ended = RUN_ENDED = datetime.now(timezone.utc)
        started = ended.isoformat()
        ended = ended.isoformat()
    else:
        started = RUN_STARTED.isoformat()
        ended = RUN_ENDED or datetime.now(timezone.utc)
        RUN_ENDED = ended
        ended = ended.isoformat()
    try:
        forensics.write_failure_report(
            FAILURE_REPORT,
            crash_marker=forensics.find_any_marker(BOOT_LOG),
            results=RESULTS,
            output=BOOT_LOG,
            command=RUN_COMMAND,
            env=forensics.relevant_env(),
            started_at=started,
            ended_at=ended,
            error=error,
        )
    except Exception as exc:  # forensics must never mask the real failure
        print("[eval] could not write %s: %s" % (FAILURE_REPORT, exc))


def setUpModule():
    global RESULTS, BOOT_LOG, SHARE, MACHINE, BOOT_ERROR, RUN_STARTED, RUN_COMMAND
    global RUN_ENDED
    RUN_STARTED = datetime.now(timezone.utc)
    try:
        if not WASM.exists():
            raise RuntimeError(
                "missing %s; run ./eval.sh (it builds the wasm) or:\n"
                "cargo build --manifest-path rust/arm9p-wasm/Cargo.toml "
                "--release --target wasm32-unknown-unknown" % WASM
            )
        SHARE = Path(tempfile.mkdtemp(prefix="armjs-eval-"))
        (SHARE / "host.txt").write_text("armjs-host-sentinel\n")
        (SHARE / "big_host.txt").write_text("y\n" * 5000)
        exec_sh = SHARE / "exec.sh"
        exec_sh.write_text("#!/bin/sh\necho EXEC_OK\n")
        exec_sh.chmod(0o755)
        shutil.copy(str(GUEST_SCRIPT), str(SHARE / "guest_eval.sh"))
        RUN_COMMAND = [
            "node misc/headless.js --9p %s" % SHARE,
            "sh /v9fs/guest_eval.sh",
        ]

        MACHINE = Emulator(SHARE)
        MACHINE.boot()
        out = MACHINE.run_script("/v9fs/guest_eval.sh", SCRIPT_TIMEOUT)
        RESULTS = forensics.parse_results(out)
        BOOT_LOG = MACHINE.text()
        (Path(__file__).resolve().parent / "last_boot.log").write_text(BOOT_LOG)
    except Exception as exc:
        BOOT_ERROR = str(exc)
        if MACHINE is not None:
            BOOT_LOG = MACHINE.text()
            (Path(__file__).resolve().parent / "last_boot.log").write_text(BOOT_LOG)
        _write_failure(BOOT_ERROR)
    finally:
        if MACHINE is not None:
            MACHINE.close()
        RUN_ENDED = datetime.now(timezone.utc)


def tearDownModule():
    if SHARE is not None and not os.environ.get("ARMJS_KEEP_SHARE"):
        shutil.rmtree(str(SHARE), ignore_errors=True)


class TestBoot(unittest.TestCase):
    def test_boot_reached_prompt(self):
        if BOOT_ERROR:
            self.fail(BOOT_ERROR)
        self.assertIn("Linux version 3.10.29", BOOT_LOG)
        self.assertIn("~ #", BOOT_LOG)

    def test_guest_checks(self):
        if BOOT_ERROR:
            self.fail(BOOT_ERROR)
        for name in EXPECTED:
            with self.subTest(check=name):
                self.assertIn(name, RESULTS, "guest check did not report: %s" % name)
                self.assertTrue(
                    RESULTS[name],
                    "guest check failed: %s\n--- output tail ---\n%s"
                    % (name, BOOT_LOG[-5000:]),
                )

    def test_share_synced(self):
        if BOOT_ERROR:
            self.fail(BOOT_ERROR)
        self.assertTrue((SHARE / "host.txt").exists(), "host sentinel disappeared")
        self.assertTrue((SHARE / "big_host.txt").exists(), "host file disappeared")
        self.assertTrue((SHARE / "exec.sh").exists(), "exec script disappeared")
        for name in ("guest.txt", "guest2.txt", "app.txt", "med.txt", "big.txt"):
            self.assertFalse(
                (SHARE / name).exists(),
                "guest should have removed %s from the share" % name,
            )

    @unittest.skip("known limitation: sleep 1 hits MCR p1 and stops the emulator")
    def test_sleep(self):
        pass

    @unittest.skip(
        "known limitation: seeking/large reads (tail on a 1 MiB /v9fs file) "
        "oops the guest; sequential writes and reads now pass"
    )
    def test_large_9p_seek(self):
        pass
