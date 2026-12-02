"""Experiment tracker adapters."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Mapping


class NullTracker:
    """Tracker that records nothing; the run manifest is the record."""

    def log_params(self, params: Mapping[str, object]) -> None:
        """Ignore parameters."""

    def log_metrics(self, metrics: Mapping[str, float]) -> None:
        """Ignore metrics."""


class MlflowTracker:
    """Logs to MLflow; requires the ``mlflow`` extra."""

    def __init__(self) -> None:
        """Import MLflow, failing early with a clear error if it is missing."""
        import mlflow

        self._mlflow = mlflow

    def log_params(self, params: Mapping[str, object]) -> None:
        """Log parameters to the active run."""
        self._mlflow.log_params(dict(params))

    def log_metrics(self, metrics: Mapping[str, float]) -> None:
        """Log metrics to the active run."""
        self._mlflow.log_metrics(dict(metrics))
