"""CSV adapters.

`usecols` repeats the schema's columns as literals so typedframes can verify every column
access downstream; columns the notebook dropped unused are never read.
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Annotated

import pandas as pd

if TYPE_CHECKING:
    from pathlib import Path

    import numpy as np

from titanic_pipeline.domain.schema import TestRaw, TrainRaw


class CsvDatasetReader:
    """Reads the raw inputs from CSV."""

    def read_train(self, path: Path) -> Annotated[pd.DataFrame, TrainRaw]:
        """Read the labelled training data."""
        frame: Annotated[pd.DataFrame, TrainRaw] = pd.read_csv(
            path,
            usecols=[
                "PassengerId",
                "Survived",
                "Pclass",
                "Sex",
                "Age",
                "SibSp",
                "Parch",
                "Fare",
                "Embarked",
            ],
        )
        return frame

    def read_test(self, path: Path) -> Annotated[pd.DataFrame, TestRaw]:
        """Read the data to predict."""
        frame: Annotated[pd.DataFrame, TestRaw] = pd.read_csv(
            path,
            usecols=[
                "PassengerId",
                "Pclass",
                "Sex",
                "Age",
                "SibSp",
                "Parch",
                "Fare",
                "Embarked",
            ],
        )
        return frame


class CsvSubmissionWriter:
    """Writes predictions to CSV."""

    def write(self, path: Path, ids: pd.Series, labels: np.ndarray, *, write_index: bool) -> None:
        """Write one row per id."""
        path.parent.mkdir(parents=True, exist_ok=True)
        frame = pd.DataFrame({"PassengerId": ids.to_numpy(), "Survived": labels})
        frame.to_csv(path, index=write_index)
