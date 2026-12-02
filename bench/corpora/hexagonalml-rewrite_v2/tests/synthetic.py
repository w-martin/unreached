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
        "PassengerId": np.arange(1, rows + 1) + offset,
        "Name": [f"Name-{i}" for i in range(rows)],
        "Cabin": [f"Cabin-{i}" for i in range(rows)],
        "Ticket": [f"Ticket-{i}" for i in range(rows)],
        "Sex": rng.choice(["male", "female"], size=rows),
        "Embarked": _with_gaps(rng.choice(["a", "b", "c"], size=rows), rng),
        "Age": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
        "SibSp": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
        "Parch": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
        "Fare": _with_gaps(rng.normal(30.0, 10.0, size=rows), rng),
        "Pclass": rng.normal(30.0, 10.0, size=rows),
    }
    frame = pd.DataFrame(data)
    if labelled:
        frame.insert(1, "Survived", rng.integers(0, 2, size=rows))
    return frame


def make_train(rows: int, seed: int) -> pd.DataFrame:
    """Return a labelled frame with every raw column."""
    return _frame(rows, seed, offset=0, labelled=True)


def make_test(rows: int, seed: int) -> pd.DataFrame:
    """Return an unlabelled frame with every raw column."""
    return _frame(rows, seed, offset=10_000, labelled=False)
