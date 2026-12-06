"""Deterministic early-boot instruction trace (B03).

Runs the headless harness with a small ``HEADLESS_STOP_COUNTER`` (300000
instructions, ~0.2 s) and compares two normalized traces against each other and
against ``eval/golden/early-boot.txt``.

Normalization removes the only wall-clock/calibration noise in early boot:
kernel timestamps and the BogoMIPS estimate. Everything else (UART bytes,
instruction count, final PC) is asserted verbatim.

Regenerate the golden file after an intentional emulator change:

    python3 eval/trace_test.py --regen
    # or: ARMJS_REGEN_GOLDEN=1 python3 -m unittest eval.trace_test

Both runs are bounded by ``HEADLESS_MAX_SECONDS`` so a hang fails fast.
"""

import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GOLDEN = Path(__file__).resolve().parent / "golden" / "early-boot.txt"
STOP_COUNTER = 300000
RUN_TIMEOUT = 20  # seconds; the real run is ~0.2 s

TS_RE = re.compile(r"^\[\s*\d+\.\d+\]", re.MULTILINE)
BOGOMIPS_RE = re.compile(r"(\d+\.\d+)\s+BogoMIPS")
METRICS_RE = re.compile(r"N_INSTRUCTIONS=(\d+) PC=0x([0-9a-fA-F]+)")


def run_trace(stop_counter=STOP_COUNTER, extra_env=None):
    """Run one bounded boot and return (stdout, stderr, returncode)."""
    env = os.environ.copy()
    env.pop("HEADLESS_COUNT", None)
    env.pop("HEADLESS_COVERAGE_OUT", None)
    env.pop("HEADLESS_PROBE", None)
    env.update({
        "HEADLESS_STOP_COUNTER": str(stop_counter),
        "HEADLESS_MAX_SECONDS": str(RUN_TIMEOUT),
    })
    env.update(extra_env or {})
    proc = subprocess.run(
        ["node", "misc/headless.js"],
        cwd=str(ROOT),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=RUN_TIMEOUT + 10,
        env=env,
    )
    return (proc.stdout.decode("utf-8", "replace"),
            proc.stderr.decode("utf-8", "replace"),
            proc.returncode)


def normalize(stdout, stderr):
    """Return a stable trace: normalized guest serial + one metrics line."""
    text = stdout.replace("\r\n", "\n").replace("\r", "\n")
    text = TS_RE.sub("[TIME]", text)
    text = BOGOMIPS_RE.sub(r"<BOGOMIPS> BogoMIPS", text)
    lines = [line.rstrip() for line in text.splitlines()]
    while lines and not lines[-1]:
        lines.pop()
    trace = "\n".join(lines)
    if trace:
        trace += "\n"

    match = METRICS_RE.search(stderr)
    if match:
        metrics = "N_INSTRUCTIONS=%s PC=0x%s" % (match.group(1), match.group(2))
    else:
        metrics = "N_INSTRUCTIONS=MISSING"
    return trace + metrics + "\n"


def current_trace():
    stdout, stderr, code = run_trace()
    if code != 0:
        raise AssertionError(
            "trace run exited %d\n--- stderr ---\n%s" % (code, stderr[-4000:]))
    return normalize(stdout, stderr)


class TraceTest(unittest.TestCase):
    def test_trace_reaches_kernel_and_metrics(self):
        trace = current_trace()
        self.assertIn("Linux version 3.10.29", trace)
        self.assertIn("N_INSTRUCTIONS=%d" % STOP_COUNTER, trace)
        self.assertNotIn("N_INSTRUCTIONS=MISSING", trace)
        # The stopper must land after real kernel execution, not at reset.
        self.assertNotIn("PC=0x00008000", trace)

    def test_two_runs_are_identical(self):
        # Single-run cost is ~0.2 s, so determinism is checked directly.
        self.assertEqual(current_trace(), current_trace())

    def test_matches_golden(self):
        trace = current_trace()
        if os.environ.get("ARMJS_REGEN_GOLDEN") == "1":
            GOLDEN.parent.mkdir(parents=True, exist_ok=True)
            GOLDEN.write_text(trace)
            self.skipTest("regenerated %s" % GOLDEN)
        self.assertTrue(GOLDEN.exists(),
                        "missing %s; regenerate with: python3 eval/trace_test.py --regen"
                        % GOLDEN)
        golden = GOLDEN.read_text()
        if trace != golden:
            import difflib
            diff = "".join(difflib.unified_diff(
                golden.splitlines(True), trace.splitlines(True),
                fromfile=str(GOLDEN), tofile="current-trace"))
            self.fail("early-boot trace drifted from golden:\n" + diff)


def _regen():
    trace = current_trace()
    GOLDEN.parent.mkdir(parents=True, exist_ok=True)
    GOLDEN.write_text(trace)
    print("wrote %s (%d bytes)" % (GOLDEN, len(trace)))
    return 0


if __name__ == "__main__":
    if "--regen" in sys.argv:
        sys.exit(_regen())
    unittest.main()
