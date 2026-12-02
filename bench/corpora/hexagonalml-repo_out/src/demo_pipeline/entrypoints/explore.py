"""Run the original `scripts/explore.py` unchanged; it has not been restructured yet."""

from __future__ import annotations

import runpy
import sys
from pathlib import Path

LEGACY = Path(__file__).parents[1] / "legacy"


def main() -> int:
    """Run the carried-over script; returns the exit code."""
    script = LEGACY / "scripts/explore.py"
    sys.path[:0] = [str(LEGACY), str(script.parent)]
    runpy.run_path(str(script), run_name="__main__")
    return 0
