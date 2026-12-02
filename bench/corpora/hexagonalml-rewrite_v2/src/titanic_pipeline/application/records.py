"""What a run produces: the audit record and the reusable model artefact."""

from __future__ import annotations

from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Mapping
    from pathlib import Path

    from titanic_pipeline.application.ports import TrainedModel
    from titanic_pipeline.domain.preprocessing import PreprocessingState


@dataclass(frozen=True)
class RunRecord:
    """What a training run did, enough to audit and replay it."""

    started_at: str
    seed: int
    train_rows: int
    metrics: Mapping[str, float]
    timings: Mapping[str, float]
    state: PreprocessingState
    model_dir: Path


@dataclass(frozen=True)
class ModelArtifact:
    """A trained model together with the preprocessing fitted on its training data."""

    model: TrainedModel
    state: PreprocessingState
