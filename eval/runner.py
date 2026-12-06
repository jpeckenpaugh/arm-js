"""Machine-readable eval runner (B01).

Runs the same checks as ``eval.sh`` and can emit a JSON report:

    python3 eval/runner.py --json /tmp/eval-report.json --mode all
    python3 eval/runner.py --mode fast
    python3 eval/runner.py --mode boot --timeout 120

Exit status is 0 only when every check and test passes (skips are allowed).
Human-readable unittest output goes to stderr; the JSON report is written to
``--json PATH`` (stdout stays clean).

JSON schema ``armjs-eval-report/v1``::

    {
      "schema": "armjs-eval-report/v1",
      "mode": "all" | "boot" | "fast",
      "timeout_s": 180 | null,
      "commit": "<short sha>", "commit_full": "<sha>", "dirty": true,
      "versions": {"node": ..., "rustc": ..., "cargo": ..., "python": ...},
      "started_at": "<iso8601>", "ended_at": "<iso8601>",
      "duration_s": 12.3,
      "checks": [{"name", "command", "status", "returncode",
                  "duration_s", "output_tail"}],
      "tests": [{"id", "name", "status", "duration_s",
                 "skip_reason", "message"}],
      "summary": {"total", "passed", "failed", "skipped", "errors"},
      "guest_results": {"<check>": true|false} | null
    }
"""

import argparse
import json
import os
import platform
import subprocess
import sys
import time
import unittest
from collections import OrderedDict
from datetime import datetime, timezone
from pathlib import Path

EVAL_DIR = Path(__file__).resolve().parent
ROOT = EVAL_DIR.parent
SCHEMA = "armjs-eval-report/v1"
WASM = ROOT / "rust" / "arm9p-wasm" / "target" / "wasm32-unknown-unknown" / "release" / "arm9p_wasm.wasm"

_STATUS_ORDER = {"passed": 0, "skipped": 1, "failed": 2, "error": 3}


def _now():
    return datetime.now(timezone.utc)


def _cmd(args, timeout=None):
    try:
        proc = subprocess.run(
            args, cwd=str(ROOT), stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, timeout=timeout)
        return proc.returncode, proc.stdout
    except (OSError, subprocess.TimeoutExpired) as exc:
        return 127, str(exc)


def _version(args):
    code, out = _cmd(args)
    if code != 0:
        return "unavailable"
    return out.strip().splitlines()[0] if out.strip() else "unknown"


def collect_metadata(mode, timeout):
    code, full = _cmd(["git", "rev-parse", "HEAD"])
    commit_full = full.strip() if code == 0 else "unknown"
    code, short = _cmd(["git", "rev-parse", "--short", "HEAD"])
    commit = short.strip() if code == 0 else commit_full[:7]
    code, status = _cmd(["git", "status", "--porcelain"])
    return {
        "schema": SCHEMA,
        "mode": mode,
        "timeout_s": timeout,
        "commit": commit,
        "commit_full": commit_full,
        "dirty": bool(status.strip()) if code == 0 else None,
        "versions": {
            "node": _version(["node", "--version"]),
            "rustc": _version(["rustc", "--version"]),
            "cargo": _version(["cargo", "--version"]),
            "python": platform.python_version(),
            "platform": platform.platform(),
        },
    }


class RecordingResult(unittest.TextTestResult):
    """TextTestResult that records per-test status and duration."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.records = OrderedDict()
        self._started = {}

    def _record(self, test):
        test_id = test.id()
        if test_id not in self.records:
            self.records[test_id] = {
                "id": test_id,
                "name": test_id.split(".")[-1],
                "status": "passed",
                "duration_s": 0.0,
                "skip_reason": None,
                "message": None,
            }
        return self.records[test_id]

    def _mark(self, test, status, message=None, skip_reason=None):
        rec = self._record(test)
        if _STATUS_ORDER[status] > _STATUS_ORDER[rec["status"]]:
            rec["status"] = status
        if message:
            text = str(message)
            if len(text) > 8000:
                text = text[:8000] + "\n... (truncated)"
            rec["message"] = text
        if skip_reason is not None:
            rec["skip_reason"] = skip_reason

    def startTest(self, test):
        self._started[test.id()] = time.monotonic()
        super().startTest(test)

    def stopTest(self, test):
        started = self._started.pop(test.id(), None)
        if started is not None:
            self._record(test)["duration_s"] = round(
                time.monotonic() - started, 6)
        super().stopTest(test)

    def addSuccess(self, test):
        self._record(test)["status"] = "passed"
        super().addSuccess(test)

    def addFailure(self, test, err):
        self._mark(test, "failed", self._exc_info_to_string(err, test))
        super().addFailure(test, err)

    def addError(self, test, err):
        self._mark(test, "error", self._exc_info_to_string(err, test))
        super().addError(test, err)

    def addSkip(self, test, reason):
        self._mark(test, "skipped", skip_reason=reason)
        super().addSkip(test, reason)

    def addExpectedFailure(self, test, err):
        self._mark(test, "skipped", skip_reason="expected failure")
        super().addExpectedFailure(test, err)

    def addUnexpectedSuccess(self, test):
        self._mark(test, "failed", "unexpected success")
        super().addUnexpectedSuccess(test)

    def addSubTest(self, test, subtest, err):
        if err is not None:
            message = "%s: %s" % (subtest, self._exc_info_to_string(err, test))
            self._mark(test, "failed", message)
        super().addSubTest(test, subtest, err)


def run_checks(log):
    """Run the non-unittest checks; return their JSON records."""
    checks = []
    if not WASM.exists():
        checks.append(_run_check(
            "wasm_build",
            ["cargo", "build", "--manifest-path",
             "rust/arm9p-wasm/Cargo.toml", "--release",
             "--target", "wasm32-unknown-unknown"], log))
    checks.append(_run_check(
        "rust_protocol",
        ["cargo", "test", "--manifest-path", "rust/arm9p/Cargo.toml"], log))
    checks.append(_run_check(
        "wasm_9p_selftest", ["node", "misc/rust9p-selftest.js"], log))
    checks.append(_run_check(
        "virtio_usedring_wrap", ["node", "misc/virtio-usedring-test.js"], log))
    return checks


def _run_check(name, command, log, timeout=None):
    log.write("[eval] check: %s\n" % name)
    started = time.monotonic()
    code, out = _cmd(command, timeout=timeout)
    duration = round(time.monotonic() - started, 3)
    if out:
        log.write(out)
        if not out.endswith("\n"):
            log.write("\n")
    status = "passed" if code == 0 else "failed"
    log.write("[eval] check %s: %s (%.2fs)\n" % (name, status, duration))
    return {
        "name": name,
        "command": " ".join(command),
        "status": status,
        "returncode": code,
        "duration_s": duration,
        "output_tail": out[-4000:] if out else "",
    }


def run_tests(log, pattern="test_*.py"):
    loader = unittest.TestLoader()
    suite = loader.discover(str(EVAL_DIR), pattern=pattern)
    runner = unittest.TextTestRunner(
        stream=log, verbosity=2, resultclass=RecordingResult)
    result = runner.run(suite)
    return result


def _guest_results():
    """Return the guest RESULT map from the in-process boot module or log."""
    module = sys.modules.get("test_boot")
    if module is not None:
        results = getattr(module, "RESULTS", None)
        if results:
            return dict(results)
    log_path = EVAL_DIR / "last_boot.log"
    if log_path.exists():
        import re
        text = log_path.read_text(encoding="utf-8", errors="replace")
        found = re.findall(r"RESULT\s+(\S+)\s+(PASS|FAIL)", text)
        if found:
            return {name: status == "PASS" for name, status in found}
    return None


def build_report(mode, timeout, run_checks_enabled, run_tests_enabled, log):
    meta = collect_metadata(mode, timeout)
    started = _now()
    t0 = time.monotonic()

    checks = []
    if run_checks_enabled:
        checks = run_checks(log)

    tests = []
    if run_tests_enabled:
        result = run_tests(log)
        tests = list(result.records.values())

    ended = _now()
    summary = {"total": len(tests), "passed": 0, "failed": 0,
               "skipped": 0, "errors": 0}
    for rec in tests:
        status = rec["status"]
        if status == "passed":
            summary["passed"] += 1
        elif status == "skipped":
            summary["skipped"] += 1
        elif status == "error":
            summary["errors"] += 1
        else:
            summary["failed"] += 1

    report = dict(meta)
    report.update({
        "started_at": started.isoformat(),
        "ended_at": ended.isoformat(),
        "duration_s": round(time.monotonic() - t0, 3),
        "checks": checks,
        "tests": tests,
        "summary": summary,
        "guest_results": _guest_results() if run_tests_enabled else None,
    })
    return report


def _ok(report):
    if any(c["status"] != "passed" for c in report["checks"]):
        return False
    return not any(t["status"] in ("failed", "error") for t in report["tests"])


def main(argv=None):
    parser = argparse.ArgumentParser(description="arm-js eval runner")
    parser.add_argument("--json", metavar="PATH",
                        help="write the JSON report to PATH")
    parser.add_argument("--mode", choices=("all", "boot", "fast"),
                        default="all", help="which parts of the suite to run")
    parser.add_argument("--timeout", type=float, default=None,
                        help="boot/script timeout in seconds")
    parser.add_argument("--pattern", default="test_*.py",
                        help="unittest discovery pattern")
    args = parser.parse_args(argv)

    if args.timeout is not None:
        os.environ["ARMJS_BOOT_TIMEOUT"] = str(args.timeout)
        os.environ["ARMJS_SCRIPT_TIMEOUT"] = str(args.timeout)
    timeout = args.timeout
    if timeout is None:
        timeout = float(os.environ.get("ARMJS_BOOT_TIMEOUT", "180"))

    log = sys.stderr
    mode = args.mode
    report = build_report(
        mode, timeout,
        run_checks_enabled=(mode in ("all", "fast")),
        run_tests_enabled=(mode in ("all", "boot")),
        log=log)

    summary = report["summary"]
    failed_checks = [c["name"] for c in report["checks"]
                     if c["status"] != "passed"]
    log.write(
        "[eval] mode=%s checks=%d(%d failed) tests=%d "
        "passed=%d failed=%d skipped=%d errors=%d in %.2fs\n"
        % (mode, len(report["checks"]), len(failed_checks),
           summary["total"], summary["passed"], summary["failed"],
           summary["skipped"], summary["errors"], report["duration_s"]))
    if failed_checks:
        log.write("[eval] failed checks: %s\n" % ", ".join(failed_checks))

    if args.json:
        path = Path(args.json)
        if path.parent and not path.parent.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(report, indent=2) + "\n")
        log.write("[eval] JSON report: %s\n" % path)

    return 0 if _ok(report) else 1


if __name__ == "__main__":
    sys.exit(main())
