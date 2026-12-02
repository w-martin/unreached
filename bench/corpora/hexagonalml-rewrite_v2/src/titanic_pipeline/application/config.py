"""Typed pipeline configuration. Every former magic value in the notebook lives here."""

from __future__ import annotations

from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

    from titanic_pipeline.domain.model_spec import ModelSpec
    from titanic_pipeline.domain.preprocessing import StepSpec


@dataclass(frozen=True)
class DataConfig:
    """Where the raw inputs are."""

    train_path: Path
    test_path: Path


@dataclass(frozen=True)
class PredictionConfig:
    """How scores become labels."""

    threshold: float
    label_dtype: str


@dataclass(frozen=True)
class SubmissionConfig:
    """Where predictions are written."""

    path: Path
    write_index: bool


@dataclass(frozen=True)
class ArtifactConfig:
    """Where the trained model is written and read."""

    model_dir: Path


@dataclass(frozen=True)
class ServeConfig:
    """The inference API."""

    feature_schema: Path
    host: str
    port: int


@dataclass(frozen=True)
class RunConfig:
    """Reproducibility and observability settings."""

    seed: int
    run_dir: Path
    tracker: str


@dataclass(frozen=True)
class PipelineConfig:
    """The whole pipeline configuration."""

    data: DataConfig
    preprocessing: tuple[StepSpec, ...]
    model: ModelSpec
    prediction: PredictionConfig
    submission: SubmissionConfig
    artifacts: ArtifactConfig
    serve: ServeConfig
    run: RunConfig
