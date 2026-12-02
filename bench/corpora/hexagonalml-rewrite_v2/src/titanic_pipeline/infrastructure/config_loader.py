"""Load the pipeline configuration from TOML."""

from __future__ import annotations

import tomllib
from pathlib import Path

from titanic_pipeline.application.config import (
    ArtifactConfig,
    DataConfig,
    PipelineConfig,
    PredictionConfig,
    RunConfig,
    ServeConfig,
    SubmissionConfig,
)
from titanic_pipeline.domain.model_spec import LayerSpec, ModelSpec
from titanic_pipeline.domain.preprocessing import StepKind, StepSpec


class ConfigError(ValueError):
    """The configuration file is missing a required value."""


def load_config(path: Path) -> PipelineConfig:
    """Parse `path` into a `PipelineConfig`; relative paths are relative to the working directory."""
    with path.open("rb") as handle:
        raw = tomllib.load(handle)
    try:
        return _build(raw)
    except KeyError as error:
        message = f"{path}: missing required setting {error}"
        raise ConfigError(message) from error


def _build(raw: dict) -> PipelineConfig:
    model = raw["model"]
    return PipelineConfig(
        data=DataConfig(Path(raw["data"]["train_path"]), Path(raw["data"]["test_path"])),
        preprocessing=tuple(_step(step) for step in raw["preprocessing"]["steps"]),
        model=ModelSpec(
            layers=tuple(LayerSpec(layer["units"], layer.get("activation")) for layer in model["layers"]),
            optimizer=model["optimizer"],
            loss=model["loss"],
            metrics=tuple(model["metrics"]),
            epochs=model["epochs"],
            verbose=model["verbose"],
        ),
        prediction=PredictionConfig(raw["prediction"]["threshold"], raw["prediction"]["label_dtype"]),
        submission=SubmissionConfig(Path(raw["submission"]["path"]), raw["submission"]["write_index"]),
        artifacts=ArtifactConfig(Path(raw["artifacts"]["model_dir"])),
        serve=ServeConfig(Path(raw["serve"]["feature_schema"]), raw["serve"]["host"], raw["serve"]["port"]),
        run=RunConfig(raw["run"]["seed"], Path(raw["run"]["run_dir"]), raw["run"]["tracker"]),
    )


def _step(raw: dict) -> StepSpec:
    mapping = tuple(raw.get("mapping", {}).items())
    return StepSpec(StepKind(raw["kind"]), raw["column"], mapping=mapping, value=raw.get("value"))
