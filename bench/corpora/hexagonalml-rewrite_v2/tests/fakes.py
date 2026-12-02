"""A trainer that needs no ML library, for exercising the wiring."""

from __future__ import annotations

from typing import TYPE_CHECKING

import numpy as np

if TYPE_CHECKING:
    from pathlib import Path

    from titanic_pipeline.domain.model_spec import ModelSpec


class FakeModel:
    """Predicts a constant score."""

    def predict(self, features: np.ndarray) -> np.ndarray:
        """Return 0.9 for every row."""
        return np.full((len(features), 1), 0.9)

    def evaluate(self, features: np.ndarray, target: np.ndarray) -> dict[str, float]:
        """Return fixed metrics."""
        return {"loss": 0.1, "accuracy": float(len(features) == len(target))}

    def save(self, directory: Path) -> None:
        """Write a marker file."""
        (directory / "fake.model").write_text("fake", encoding="utf-8")


class FakeTrainer:
    """Remembers what it was asked to fit."""

    def __init__(self) -> None:
        """Start with nothing seen."""
        self.width = 0
        self.seed = -1
        self.spec: ModelSpec | None = None

    def fit(self, spec: ModelSpec, features: np.ndarray, target: np.ndarray, seed: int) -> FakeModel:
        """Record the specification, input width and seed."""
        assert len(features) == len(target)
        self.spec, self.width, self.seed = spec, features.shape[1], seed
        return FakeModel()

    def load(self, directory: Path) -> FakeModel:
        """Load the marker written by `FakeModel.save`."""
        assert (directory / "fake.model").is_file()
        return FakeModel()
