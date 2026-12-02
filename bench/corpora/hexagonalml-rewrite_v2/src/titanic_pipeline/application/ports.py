"""Ports: what the use case needs from the outside world."""

from __future__ import annotations

from typing import TYPE_CHECKING, Annotated, Protocol

if TYPE_CHECKING:
    from collections.abc import Mapping
    from contextlib import AbstractContextManager
    from pathlib import Path

    import numpy as np
    import pandas as pd

    from titanic_pipeline.application.records import ModelArtifact, RunRecord
    from titanic_pipeline.domain.model_spec import ModelSpec
    from titanic_pipeline.domain.schema import TestRaw, TrainRaw


class DatasetReader(Protocol):
    """Reads the raw inputs."""

    def read_train(self, path: Path) -> Annotated[pd.DataFrame, TrainRaw]:
        """Read the labelled training data."""
        ...

    def read_test(self, path: Path) -> Annotated[pd.DataFrame, TestRaw]:
        """Read the unlabelled data to predict."""
        ...


class SubmissionWriter(Protocol):
    """Writes predictions."""

    def write(self, path: Path, ids: pd.Series, labels: np.ndarray, *, write_index: bool) -> None:
        """Write one row per id."""
        ...


class TrainedModel(Protocol):
    """A fitted model."""

    def predict(self, features: np.ndarray) -> np.ndarray:
        """Return scores for each row."""
        ...

    def evaluate(self, features: np.ndarray, target: np.ndarray) -> Mapping[str, float]:
        """Return named metrics."""
        ...

    def save(self, directory: Path) -> None:
        """Write the model into `directory`."""
        ...


class ModelTrainer(Protocol):
    """Fits a model from a specification."""

    def fit(self, spec: ModelSpec, features: np.ndarray, target: np.ndarray, seed: int) -> TrainedModel:
        """Fit and return the model."""
        ...

    def load(self, directory: Path) -> TrainedModel:
        """Load a model written by `TrainedModel.save`."""
        ...


class ModelStore(Protocol):
    """Where the trained model and its fitted preprocessing live between runs."""

    def save(self, artifact: ModelArtifact) -> None:
        """Persist the artefact."""
        ...

    def load(self) -> ModelArtifact:
        """Load the artefact written by `save`."""
        ...


class RunTracker(Protocol):
    """An experiment tracker."""

    def log_params(self, params: Mapping[str, object]) -> None:
        """Record run parameters."""
        ...

    def log_metrics(self, metrics: Mapping[str, float]) -> None:
        """Record run metrics."""
        ...


class RunRecorder(Protocol):
    """Persists the audit record of a run."""

    def record(self, record: RunRecord) -> None:
        """Write the manifest and fitted state."""
        ...


class Clock(Protocol):
    """Time source."""

    def now(self) -> str:
        """Return the current UTC time as an ISO 8601 string."""
        ...

    def monotonic(self) -> float:
        """Return a monotonic time in seconds."""
        ...


class Tracer(Protocol):
    """Creates spans around stages."""

    def span(self, name: str) -> AbstractContextManager[object]:
        """Open a span."""
        ...
