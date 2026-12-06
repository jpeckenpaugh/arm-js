"""Unit tests for eval/forensics.py (no emulator boot).

Fast (<0.1 s): they exercise the crash-marker detection, RESULT parsing and
Markdown rendering used by test_boot.py when a real boot fails.
"""

import tempfile
import unittest
from pathlib import Path

import forensics

SYNTHETIC_LOG = """\
[    0.000000] Booting Linux on physical CPU 0x0
[    1.234567] Linux version 3.10.29 (synthetic)
RESULT uname PASS
RESULT cpuinfo PASS
RESULT p9_write_read FAIL
bad magic number for tty struct (204:64) in tty_write
Unable to handle kernel NULL pointer dereference at virtual address 00000021
Internal error: Oops: 7 [#1] ARM
"""


class ResultParsingTest(unittest.TestCase):
    def test_parse_results(self):
        self.assertEqual(
            forensics.parse_results(SYNTHETIC_LOG),
            {"uname": True, "cpuinfo": True, "p9_write_read": False},
        )

    def test_last_result_lines_are_bounded_and_ordered(self):
        log = "\n".join("RESULT check%d PASS" % i for i in range(25))
        lines = forensics.last_result_lines(log, limit=3)
        self.assertEqual(
            lines,
            ["RESULT check22 PASS", "RESULT check23 PASS", "RESULT check24 PASS"],
        )

    def test_no_results(self):
        self.assertEqual(forensics.parse_results("no markers here"), {})
        self.assertEqual(forensics.last_result_lines("no markers here"), [])


class CrashMarkerTest(unittest.TestCase):
    def test_finds_first_kernel_marker(self):
        self.assertEqual(
            forensics.find_crash_marker(SYNTHETIC_LOG),
            "Unable to handle kernel",
        )

    def test_finds_emulator_marker(self):
        log = 'Catch an exception(0001d580): GenerateCoprocessorException(cp=1)'
        self.assertEqual(forensics.find_any_marker(log),
                         "Catch an exception")
        self.assertIsNone(forensics.find_crash_marker(log))

    def test_clean_log(self):
        self.assertIsNone(forensics.find_any_marker("Linux version 3.10.29\n~ # "))


class ReportRenderingTest(unittest.TestCase):
    def build(self, **overrides):
        kwargs = dict(
            crash_marker="bad magic number",
            results={"uname": True, "p9_write_read": False},
            output=SYNTHETIC_LOG,
            command=["node misc/headless.js --9p /tmp/share",
                     "sh /v9fs/guest_eval.sh"],
            env={"ARMJS_BOOT_TIMEOUT": "180", "HEADLESS_9P": "/tmp/share"},
            started_at="2026-12-05T00:00:00+00:00",
            ended_at="2026-12-05T00:00:05+00:00",
            generated_at="2026-12-05T00:00:06+00:00",
            error="guest crashed (bad magic number)",
        )
        kwargs.update(overrides)
        return forensics.build_failure_report(**kwargs)

    def test_report_contains_all_sections(self):
        text = self.build()
        for heading in ("# arm-js eval failure", "## Command", "## Environment",
                        "## Last RESULT lines", "## Failed guest checks",
                        "## Output tail"):
            self.assertIn(heading, text)
        self.assertIn("crash_marker: bad magic number", text)
        self.assertIn("results: 2 total, 1 passed, 1 failed", text)
        self.assertIn("sh /v9fs/guest_eval.sh", text)
        self.assertIn("ARMJS_BOOT_TIMEOUT=180", text)
        self.assertIn("RESULT p9_write_read FAIL", text)
        self.assertIn("- p9_write_read", text)
        self.assertIn("Unable to handle kernel", text)

    def test_output_tail_is_bounded(self):
        big = "x" * 10000
        tail = forensics.output_tail(big, max_chars=100)
        self.assertLessEqual(len(tail), 100 + len("... (truncated) ...\n"))
        self.assertTrue(tail.endswith("x" * 100))

    def test_fence_avoids_backtick_collision(self):
        text = self.build(output="```\nRESULT uname PASS\n")
        self.assertIn("~~~text", text)

    def test_write_failure_report(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "last_failure.md"
            text = forensics.write_failure_report(
                path, crash_marker="Internal error: Oops",
                results={"a": True}, output="RESULT a PASS\n",
                command=["node misc/headless.js"],
                env={"ARMJS_SCRIPT_TIMEOUT": "240"},
                started_at="2026-12-05T00:00:00+00:00",
                ended_at="2026-12-05T00:00:01+00:00",
            )
            self.assertEqual(path.read_text(), text)
            self.assertIn("Internal error: Oops", path.read_text())

    def test_relevant_env_filters_prefixes(self):
        env = forensics.relevant_env({
            "ARMJS_BOOT_TIMEOUT": "1",
            "HEADLESS_COUNT": "1",
            "PATH": "/bin",
            "HOME": "/root",
        })
        self.assertEqual(env, {"ARMJS_BOOT_TIMEOUT": "1", "HEADLESS_COUNT": "1"})


if __name__ == "__main__":
    unittest.main()
