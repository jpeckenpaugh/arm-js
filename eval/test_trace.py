"""Discovery shim for the deterministic trace test.

The implementation lives in ``eval/trace_test.py`` (per the backlog naming).
unittest discovery here only globs ``test_*.py``, so this module imports the
canonical TestCase. Run the implementation directly for ``--regen``.
"""

from trace_test import TraceTest  # noqa: F401
