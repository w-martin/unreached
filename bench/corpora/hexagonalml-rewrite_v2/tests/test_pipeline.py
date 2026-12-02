"""Train, evaluate and predict end to end through the containers, with a fake trainer."""

from __future__ import annotations

import json
from dataclasses import replace
from pathlib import Path

import pandas as pd
import pytest

from titanic_pipeline.application.config import ArtifactConfig, DataConfig, PipelineConfig, RunConfig, SubmissionConfig
from titanic_pipeline.container import BatchContainer, TrainingContainer
from titanic_pipeline.domain.schema import FEATURE_COLUMNS, SUBMISSION_COLUMNS
from titanic_pipeline.entrypoints import evaluate, predict, train
from titanic_pipeline.infrastructure.config_loader import load_config

from tests.fakes import FakeTrainer
from tests.synthetic import make_test, make_train

CONFIG = Path(__file__).parents[1] / "config" / "pipeline.toml"


@pytest.fixture
def config(tmp_path: Path) -> PipelineConfig:
    """The shipped configuration pointed at synthetic data in `tmp_path`."""
    make_train(40, seed=0).to_csv(tmp_path / "train.csv", index=False)
    make_test(15, seed=1).to_csv(tmp_path / "test.csv", index=False)
    return replace(
        load_config(CONFIG),
        data=DataConfig(tmp_path / "train.csv", tmp_path / "test.csv"),
        submission=SubmissionConfig(tmp_path / "submission.csv", write_index=False),
        artifacts=ArtifactConfig(tmp_path / "model"),
        run=RunConfig(seed=7, run_dir=tmp_path / "runs", tracker="none"),
    )


def test_should_train_store_predict_and_evaluate(config: PipelineConfig, tmp_path: Path) -> None:
    """Should train, store the model, then predict and evaluate from the stored artefact."""
    trainer = FakeTrainer()

    record = TrainingContainer(config, CONFIG, trainer=trainer).train.run()

    assert trainer.width == len(FEATURE_COLUMNS)
    assert trainer.seed == 7
    assert trainer.spec == config.model
    assert {"fit_preprocessing", "train", "store_model", "evaluate_on_train"} <= set(record.timings)
    manifest = json.loads(next((tmp_path / "runs").glob("*/manifest.json")).read_text(encoding="utf-8"))
    assert manifest["seed"] == 7
    assert manifest["metrics"]["loss"] == 0.1
    assert len(manifest["data"]) == 1

    batch = BatchContainer(config, CONFIG, trainer=FakeTrainer())
    batch.predict.run()
    submission = pd.read_csv(tmp_path / "submission.csv")
    assert tuple(submission.columns) == SUBMISSION_COLUMNS
    assert len(submission) == 15
    assert batch.evaluate.run()["loss"] == 0.1


def test_should_fail_clearly_when_predicting_before_training(config: PipelineConfig) -> None:
    """Should fail clearly when predicting before training."""
    with pytest.raises(FileNotFoundError, match="train entrypoint"):
        BatchContainer(config, CONFIG, trainer=FakeTrainer()).predict.run()


def test_should_run_each_entrypoint_through_its_container(
    config: PipelineConfig, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    """Should run each entrypoint through its container."""
    trainer = FakeTrainer()
    for container in (TrainingContainer, BatchContainer):
        monkeypatch.setattr(container, "load", classmethod(lambda cls, path: cls(config, path, trainer=trainer)))

    assert train.main(["--config", str(CONFIG)]) == 0
    assert predict.main(["--config", str(CONFIG), "--output", str(tmp_path / "out.csv")]) == 0
    assert evaluate.main(["--config", str(CONFIG)]) == 0

    assert (tmp_path / "out.csv").is_file()
    assert json.loads(capsys.readouterr().out)["loss"] == 0.1
