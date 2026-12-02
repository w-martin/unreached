"""Deterministic synthetic data shaped like the notebook's inputs.

No real data is needed to run the tests; the raw frames include the columns the notebook
dropped, because the reference implementation still has to drop them.
"""

from __future__ import annotations

import numpy as np
import pandas as pd

GAP_RATE = 0.1


def _with_gaps(values: np.ndarray, rng: np.random.Generator) -> pd.Series:
    series = pd.Series(values)
    series[rng.random(len(series)) < GAP_RATE] = np.nan
    return series


def _frame(rows: int, seed: int, *, offset: int, labelled: bool) -> pd.DataFrame:
    rng = np.random.default_rng(seed)
    data = {
        "uid": np.arange(1, rows + 1) + offset,
        "junk": [f"junk-{i}" for i in range(rows)],
        "kind": rng.choice(["a", "b"], size=rows),
        "x1": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
        "x2": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
    }
    frame = pd.DataFrame(data)
    if labelled:
        frame.insert(1, "label", rng.integers(0, 2, size=rows))
    return frame


def make_train(rows: int, seed: int) -> pd.DataFrame:
    """Return a labelled frame with every raw column."""
    return _frame(rows, seed, offset=0, labelled=True)


def make_test(rows: int, seed: int) -> pd.DataFrame:
    """Return an unlabelled frame with every raw column."""
    return _frame(rows, seed, offset=10_000, labelled=False)
