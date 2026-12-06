"""Instruction coverage + unimplemented-instruction report (B04).

Runs a bounded boot with ``HEADLESS_COUNT=1`` and ``HEADLESS_STOP_COUNTER``
(default 1,000,000 instructions, ~0.6 s), validates the JSON coverage artifact,
and asserts the early trace contains no unimplemented/coprocessor aborts.

The marker allowlist is intentionally empty today. If a future workload
legitimately exercises an instruction the emulator reports as unimplemented,
add the *exact* marker substring here with a comment referencing a
``docs/known-issues.md`` entry; do not weaken the assertion otherwise.

Run directly for a human summary / artifact:

    python3 eval/coverage_test.py [--out PATH] [--stop N]
"""

import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STOP_COUNTER = 1_000_000
RUN_TIMEOUT = 30  # seconds; the real run is ~0.6 s

# Host-side signs that the emulator could not execute an instruction. Early
# boot must stay clean; the trace stops before any guest workload.
UNIMPLEMENTED_MARKERS = ("abort_not_impl", "GenerateCoprocessorException")
ALLOWED_MARKERS = ()  # exact substrings; keep empty unless documented

INST_RE = re.compile(r"INST_COUNT (\S+) (\d+)")
METRICS_RE = re.compile(r"N_INSTRUCTIONS=(\d+) PC=0x([0-9a-fA-F]+)")


def run_coverage(stop_counter=STOP_COUNTER, out_path=None):
    """Run a bounded counted boot; return (combined_text, json_report)."""
    with tempfile.TemporaryDirectory(prefix="armjs-coverage-") as tmp:
        path = Path(out_path) if out_path else Path(tmp) / "coverage.json"
        env = os.environ.copy()
        env.pop("HEADLESS_PROBE", None)
        env.update({
            "HEADLESS_COUNT": "1",
            "HEADLESS_STOP_COUNTER": str(stop_counter),
            "HEADLESS_MAX_SECONDS": str(RUN_TIMEOUT),
            "HEADLESS_COVERAGE_OUT": str(path),
        })
        proc = subprocess.run(
            ["node", "misc/headless.js"],
            cwd=str(ROOT),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=RUN_TIMEOUT + 10,
            env=env,
        )
        text = (proc.stdout + proc.stderr).decode("utf-8", "replace")
        if proc.returncode != 0:
            raise AssertionError(
                "coverage run exited %d\n--- output tail ---\n%s"
                % (proc.returncode, text[-4000:]))
        report = None
        if path.exists():
            report = json.loads(path.read_text())
        return text, report


class CoverageTest(unittest.TestCase):
    def test_report_format_and_counts(self):
        text, report = run_coverage()
        self.assertIsNotNone(report, "no coverage JSON was written")
        self.assertEqual(report.get("n_instructions"), STOP_COUNTER)
        self.assertTrue(str(report.get("pc", "")).startswith("0x"))
        counts = report.get("instruction_counts")
        self.assertIsInstance(counts, dict)
        self.assertTrue(counts, "instruction_counts is empty")
        self.assertEqual(report.get("total_counted"), sum(counts.values()))
        # Not every fetched instruction is decoded (invalid/NOP words are not
        # counted), so the total must be positive and bounded by the step count.
        self.assertGreater(report["total_counted"], 0)
        self.assertLessEqual(report["total_counted"], STOP_COUNTER)

        parsed = {name: int(n) for name, n in INST_RE.findall(text)}
        self.assertEqual(parsed, counts,
                         "INST_COUNT stderr lines disagree with the JSON report")

        metrics = METRICS_RE.search(text)
        self.assertIsNotNone(metrics, "missing N_INSTRUCTIONS metrics line")
        self.assertEqual(int(metrics.group(1)), STOP_COUNTER)
        # Sorted, deterministic dump.
        lines = [line for line in text.splitlines() if line.startswith("INST_COUNT ")]
        names = [line.split()[1] for line in lines]
        self.assertEqual(names, sorted(names))

    def test_no_unimplemented_in_early_trace(self):
        text, _ = run_coverage()
        for marker in UNIMPLEMENTED_MARKERS:
            if marker in ALLOWED_MARKERS:
                continue
            self.assertNotIn(
                marker, text,
                "emulator reported %r during early boot\n--- output tail ---\n%s"
                % (marker, text[-4000:]))

    def test_report_is_deterministic(self):
        _, first = run_coverage()
        _, second = run_coverage()
        self.assertEqual(first, second)


def main(argv):
    out = None
    stop = STOP_COUNTER
    i = 0
    while i < len(argv):
        if argv[i] == "--out":
            out = argv[i + 1]
            i += 2
        elif argv[i] == "--stop":
            stop = int(argv[i + 1])
            i += 2
        else:
            i += 1
    text, report = run_coverage(stop, out)
    if report is None:
        print("no report written", file=sys.stderr)
        return 1
    counts = report["instruction_counts"]
    print("n_instructions=%s pc=%s distinct=%d total_counted=%d"
          % (report["n_instructions"], report["pc"], len(counts),
             report["total_counted"]))
    for name in sorted(counts, key=lambda k: (-counts[k], k))[:20]:
        print("  %-24s %d" % (name, counts[name]))
    for marker in UNIMPLEMENTED_MARKERS:
        print("%s: %s" % (marker, "present" if marker in text else "absent"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
