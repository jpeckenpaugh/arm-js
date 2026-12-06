"""Crash forensics helpers for the boot/guest eval.

Pure functions only: parsing ``RESULT`` lines, finding crash markers, and
rendering a Markdown failure artifact. ``test_boot.py`` calls these when a
boot/guest session fails; ``test_forensics.py`` exercises them with synthetic
logs (no emulator boot needed).
"""

import os
import re
from datetime import datetime, timezone

RESULT_RE = re.compile(r"RESULT\s+(\S+)\s+(PASS|FAIL)")

# Substrings that mean the guest kernel is gone or corrupted.
CRASH_MARKERS = (
    "Unable to handle kernel",
    "Internal error: Oops",
    "bad magic number",
    "Kernel panic - not syncing: Attempted to kill init",
)

# Host-side crash markers the emulator prints when it cannot decode or execute
# an instruction. Kept separate so callers can report both kinds.
EMULATOR_MARKERS = (
    "Catch an exception",
    "GenerateCoprocessorException",
    "abort_not_impl",
)

ENV_PREFIXES = ("ARMJS_", "HEADLESS_")


def parse_results(text):
    """Return {name: bool} for every ``RESULT <name> PASS|FAIL`` line."""
    return {name: status == "PASS" for name, status in RESULT_RE.findall(text)}


def last_result_lines(text, limit=10):
    """Return the last ``limit`` RESULT lines, stripped, in order."""
    lines = [line.strip() for line in text.splitlines()
             if re.match(r"\s*RESULT\s+\S+\s+(PASS|FAIL)\b", line)]
    return lines[-limit:]


def find_crash_marker(text, markers=CRASH_MARKERS):
    """Return the first crash marker present in *text*, else None."""
    for marker in markers:
        if marker in text:
            return marker
    return None


def find_any_marker(text, groups=(CRASH_MARKERS, EMULATOR_MARKERS)):
    """Return the first marker found across all marker groups."""
    for group in groups:
        marker = find_crash_marker(text, group)
        if marker:
            return marker
    return None


def output_tail(text, max_chars=6000):
    """Return the tail of *text* bounded to max_chars characters."""
    if len(text) <= max_chars:
        return text
    return "... (truncated) ...\n" + text[-max_chars:]


def relevant_env(environ=None):
    """Return the harness-relevant environment variables, sorted."""
    env = os.environ if environ is None else environ
    keys = sorted(k for k in env if k.startswith(ENV_PREFIXES))
    return {k: env[k] for k in keys}


def _utcnow():
    return datetime.now(timezone.utc).isoformat()


def build_failure_report(crash_marker=None, results=None, output="", command=None,
                         env=None, started_at=None, ended_at=None, error=None,
                         generated_at=None):
    """Render a Markdown failure artifact.

    All arguments are optional; the result always has the standard sections so
    downstream tooling can rely on the headings.
    """
    results = results or {}
    command = command or []
    env = env if env is not None else relevant_env()
    started_at = started_at or _utcnow()
    ended_at = ended_at or _utcnow()
    generated_at = generated_at or _utcnow()

    passed = sorted(name for name, ok in results.items() if ok)
    failed = sorted(name for name, ok in results.items() if not ok)

    # Choose a fence that does not collide with the captured output.
    fence = "~~~" if "```" in output else "```"

    lines = [
        "# arm-js eval failure",
        "",
        "- generated_at: %s" % generated_at,
        "- started_at: %s" % started_at,
        "- ended_at: %s" % ended_at,
        "- crash_marker: %s" % (crash_marker or "(none detected)"),
        "- error: %s" % (error or "(none)"),
        "- results: %d total, %d passed, %d failed"
        % (len(results), len(passed), len(failed)),
        "",
        "## Command",
        "",
    ]
    if command:
        lines.append("```sh")
        lines.extend(str(c) for c in command)
        lines.append("```")
    else:
        lines.append("(not recorded)")

    lines += ["", "## Environment", ""]
    if env:
        lines.append("```text")
        for key in sorted(env):
            lines.append("%s=%s" % (key, env[key]))
        lines.append("```")
    else:
        lines.append("(no ARMJS_*/HEADLESS_* variables set)")

    lines += ["", "## Last RESULT lines", ""]
    tail_results = last_result_lines(output)
    if tail_results:
        lines.append("```text")
        lines.extend(tail_results)
        lines.append("```")
    else:
        lines.append("(no RESULT lines captured)")

    if failed:
        lines += ["", "## Failed guest checks", ""]
        lines.extend("- %s" % name for name in failed)

    lines += ["", "## Output tail", "", fence + "text"]
    lines.append(output_tail(output))
    if not output.endswith("\n"):
        lines.append("")
    lines.append(fence)

    return "\n".join(lines) + "\n"


def write_failure_report(path, **kwargs):
    """Render and write the failure artifact to *path*; return the text."""
    text = build_failure_report(**kwargs)
    with open(str(path), "w", encoding="utf-8") as fh:
        fh.write(text)
    return text
