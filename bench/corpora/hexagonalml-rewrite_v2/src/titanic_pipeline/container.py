"""Composition root: builds every collaborator on first use, so importing or constructing a container is free.

Each provider is a ``cached_property``, so it is created once, only when something asks for it.
Heavy optional libraries (keras, mlflow, opentelemetry) are therefore never imported unless used.
Tests and notebooks replace any provider by passing it as a keyword argument.

Entrypoints use one container each:

* `TrainingContainer`: ``train``
* `BatchContainer`: ``predict`` and ``evaluate``
* `ServingContainer`: the scorer behind the HTTP API
"""

from __future__ import annotations

import logging
from functools import cached_property
from pathlib import Path
from typing import TYPE_CHECKING, Any, Self

from titanic_pipeline.application.use_cases import Evaluate, Predict, Scorer, Train
from titanic_pipeline.infrastructure.clock import SystemClock
from titanic_pipeline.infrastructure.config_loader import load_config
from titanic_pipeline.infrastructure.csv_io import CsvDatasetReader, CsvSubmissionWriter
from titanic_pipeline.infrastructure.keras_trainer import KerasTrainer
from titanic_pipeline.infrastructure.logging import configure_logging
from titanic_pipeline.infrastructure.manifest import ManifestRecorder
from titanic_pipeline.infrastructure.model_store import LocalModelStore
from titanic_pipeline.infrastructure.tracing import make_tracer
from titanic_pipeline.infrastructure.trackers import MlflowTracker, NullTracker

if TYPE_CHECKING:
    from titanic_pipeline.application.config import PipelineConfig
    from titanic_pipeline.application.ports import (
        Clock,
        DatasetReader,
        ModelStore,
        ModelTrainer,
        RunRecorder,
        RunTracker,
        SubmissionWriter,
        Tracer,
    )

DEFAULT_CONFIG = Path("config/pipeline.toml")


class BaseContainer:
    """Providers shared by every use case."""

    def __init__(self, config: PipelineConfig, config_path: Path = DEFAULT_CONFIG, **overrides: Any) -> None:
        """Create a container; each keyword replaces the provider of the same name."""
        self.config = config
        self.config_path = config_path
        for name in overrides:
            if not isinstance(getattr(type(self), name, None), cached_property):
                message = f"{type(self).__name__} has no provider named {name!r}"
                raise TypeError(message)
        self.__dict__.update(overrides)

    @classmethod
    def load(cls, config_path: Path = DEFAULT_CONFIG, **overrides: Any) -> Self:
        """Read the configuration file and set up logging."""
        configure_logging(logging.INFO)
        return cls(load_config(config_path), config_path, **overrides)

    @cached_property
    def clock(self) -> Clock:
        """Time source."""
        return SystemClock()

    @cached_property
    def tracer(self) -> Tracer:
        """Stage spans."""
        return make_tracer()

    @cached_property
    def tracker(self) -> RunTracker:
        """Experiment tracker."""
        return MlflowTracker() if self.config.run.tracker == "mlflow" else NullTracker()

    @cached_property
    def trainer(self) -> ModelTrainer:
        """Model library adapter."""
        return KerasTrainer()

    @cached_property
    def model_store(self) -> ModelStore:
        """Where the trained model lives."""
        return LocalModelStore(self.config.artifacts.model_dir, self.trainer)

    @cached_property
    def scorer(self) -> Scorer:
        """Scores raw feature rows with the stored model."""
        return Scorer(self.config, self.model_store)


class TrainingContainer(BaseContainer):
    """Everything needed to train."""

    @cached_property
    def reader(self) -> DatasetReader:
        """Raw data reader."""
        return CsvDatasetReader()

    @cached_property
    def recorder(self) -> RunRecorder:
        """Run manifest writer."""
        return ManifestRecorder(self.config.run.run_dir, self.config_path, (self.config.data.train_path,))

    @cached_property
    def train(self) -> Train:
        """The training use case."""
        return Train(
            self.config,
            self.reader,
            self.trainer,
            self.model_store,
            self.tracker,
            self.recorder,
            self.tracer,
            self.clock,
        )


class BatchContainer(BaseContainer):
    """Everything needed to predict or evaluate in batch."""

    @cached_property
    def reader(self) -> DatasetReader:
        """Raw data reader."""
        return CsvDatasetReader()

    @cached_property
    def writer(self) -> SubmissionWriter:
        """Submission writer."""
        return CsvSubmissionWriter()

    @cached_property
    def predict(self) -> Predict:
        """The batch prediction use case."""
        return Predict(self.config, self.reader, self.scorer, self.writer)

    @cached_property
    def evaluate(self) -> Evaluate:
        """The evaluation use case."""
        return Evaluate(self.config, self.reader, self.scorer, self.tracker)


class ServingContainer(BaseContainer):
    """Everything the inference API needs: the scorer and nothing that trains."""
