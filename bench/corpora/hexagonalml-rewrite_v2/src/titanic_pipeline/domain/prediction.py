"""Turning model scores into labels."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    import numpy as np


def to_labels(scores: np.ndarray, threshold: float, dtype: str) -> np.ndarray:
    """Threshold scores into a flat label vector of the given dtype."""
    return (scores > threshold).astype(dtype).ravel()
