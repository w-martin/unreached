"""The use cases: what the pipeline can do. Each is built by the container and run by an entrypoint."""

from __future__ import annotations

import logging
from functools import cached_property
from typing import TYPE_CHECKING, Annotated

from demo_pipeline.application.observability import StageRunner
from demo_pipeline.application.records import ModelArtifact, RunRecord
from demo_pipeline.domain.features import select_features, split_target
from demo_pipeline.domain.prediction import to_labels
from demo_pipeline.domain.preprocessing import fit_transform, transform
from demo_pipeline.domain.schema import ID_COLUMN

if TYPE_CHECKING:
    from pathlib import Path

    import numpy as np
    import pandas as pd

    from demo_pipeline.application.config import PipelineConfig
    from demo_pipeline.application.ports import (
        Clock,
        DatasetReader,
        ModelStore,
        ModelTrainer,
        RunRecorder,
        RunTracker,
        SubmissionWriter,
        Tracer,
    )
    from demo_pipeline.domain.schema import FeatureRows

logger = logging.getLogger("demo_pipeline")


class Scorer:
    """Turns raw feature rows into scores and labels; loads the stored model on first use."""

    def __init__(self, config: PipelineConfig, store: ModelStore) -> None:
        """Create a scorer that reads the model from `store`."""
        self._config = config
        self._store = store

    @cached_property
    def artifact(self) -> ModelArtifact:
        """The stored model and preprocessing, loaded once."""
        return self._store.load()

    def score(self, raw: pd.DataFrame) -> tuple[np.ndarray, np.ndarray]:
        """Return the model scores and thresholded labels for raw rows holding the feature columns."""
        features: Annotated[pd.DataFrame, FeatureRows] = transform(select_features(raw), self.artifact.state)
        scores = self.artifact.model.predict(features.to_numpy())
        prediction = self._config.prediction
        return scores, to_labels(scores, prediction.threshold, prediction.label_dtype)


class Train:
    """Fit the preprocessing and the model on the training data and store both."""

    def __init__(  # noqa: PLR0913, PLR0917
        self,
        config: PipelineConfig,
        reader: DatasetReader,
        trainer: ModelTrainer,
        store: ModelStore,
        tracker: RunTracker,
        recorder: RunRecorder,
        tracer: Tracer,
        clock: Clock,
    ) -> None:
        """Create the use case from its configuration and ports."""
        self._config = config
        self._reader = reader
        self._trainer = trainer
        self._store = store
        self._tracker = tracker
        self._recorder = recorder
        self._tracer = tracer
        self._clock = clock

    def run(self) -> RunRecord:
        """Train, store the model and return the audit record."""
        config = self._config
        runner = StageRunner(self._tracer, self._clock)
        started_at = self._clock.now()
        self._tracker.log_params({"seed": config.run.seed, "epochs": config.model.epochs})

        train_raw = runner.run("load_train", self._reader.read_train, config.data.train_path)
        features, target = runner.run("select_train_features", split_target, train_raw)
        train_x, state = runner.run("fit_preprocessing", fit_transform, features, config.preprocessing)
        model = runner.run(
            "train", self._trainer.fit, config.model, train_x.to_numpy(), target.to_numpy(), config.run.seed
        )
        runner.run("store_model", self._store.save, ModelArtifact(model, state))
        metrics = dict(runner.run("evaluate_on_train", model.evaluate, train_x.to_numpy(), target.to_numpy()))

        self._tracker.log_metrics(metrics)
        record = RunRecord(
            started_at=started_at,
            seed=config.run.seed,
            train_rows=len(train_raw),
            metrics=metrics,
            timings=dict(runner.timings),
            state=state,
            model_dir=config.artifacts.model_dir,
        )
        self._recorder.record(record)
        return record


class Predict:
    """Score unlabelled data with the stored model and write the submission."""

    def __init__(self, config: PipelineConfig, reader: DatasetReader, scorer: Scorer, writer: SubmissionWriter) -> None:
        """Create the use case from its configuration and ports."""
        self._config = config
        self._reader = reader
        self._scorer = scorer
        self._writer = writer

    def run(self, data: Path | None = None, output: Path | None = None) -> Path:
        """Predict `data` (default: the configured test file) and return the path written."""
        raw = self._reader.read_test(data or self._config.data.test_path)
        _, labels = self._scorer.score(raw)
        submission = self._config.submission
        path = output or submission.path
        self._writer.write(path, raw[ID_COLUMN], labels, write_index=submission.write_index)
        return path


class Evaluate:
    """Measure the stored model on labelled data."""

    def __init__(self, config: PipelineConfig, reader: DatasetReader, scorer: Scorer, tracker: RunTracker) -> None:
        """Create the use case from its configuration and ports."""
        self._config = config
        self._reader = reader
        self._scorer = scorer
        self._tracker = tracker

    def run(self, data: Path | None = None) -> dict[str, float]:
        """Evaluate on `data` (default: the training file, which is not a hold-out) and return the metrics."""
        path = data or self._config.data.train_path
        if path == self._config.data.train_path:
            logger.warning("evaluating_on_training_data", extra={"path": str(path)})
        features, target = split_target(self._reader.read_train(path))
        x: Annotated[pd.DataFrame, FeatureRows] = transform(features, self._scorer.artifact.state)
        metrics = dict(self._scorer.artifact.model.evaluate(x.to_numpy(), target.to_numpy()))
        self._tracker.log_metrics(metrics)
        return metrics
