"""Discovery shim for the instruction-coverage test.

The implementation lives in ``eval/coverage_test.py`` (per the backlog naming).
unittest discovery here only globs ``test_*.py``, so this module imports the
canonical TestCase. Run the implementation directly for a coverage summary.
"""

from coverage_test import CoverageTest  # noqa: F401
