"""Selecting the model's feature matrix and target from raw frames."""

from __future__ import annotations

from typing import TYPE_CHECKING

from titanic_pipeline.domain.schema import FEATURE_COLUMNS, TARGET_COLUMN

if TYPE_CHECKING:
    import pandas as pd


def select_features(raw: pd.DataFrame) -> pd.DataFrame:
    """Return the feature columns, in the order the model was built for."""
    return raw[list(FEATURE_COLUMNS)].copy()


def split_target(raw: pd.DataFrame) -> tuple[pd.DataFrame, pd.Series]:
    """Return the features and the target of a labelled frame."""
    return select_features(raw), raw[TARGET_COLUMN]
