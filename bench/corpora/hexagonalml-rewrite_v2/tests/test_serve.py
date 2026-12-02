"""The inference API: validation against the feature schema, predictions, and failure when untrained."""

from __future__ import annotations

import json
from dataclasses import replace
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

from titanic_pipeline.application.config import ArtifactConfig, DataConfig, PipelineConfig
from titanic_pipeline.container import ServingContainer, TrainingContainer
from titanic_pipeline.entrypoints.serve import create_app
from titanic_pipeline.infrastructure.config_loader import load_config

from tests.fakes import FakeTrainer
from tests.synthetic import make_train

CONFIG = Path(__file__).parents[1] / "config" / "pipeline.toml"
SCHEMA = Path(__file__).parents[1] / "schemas" / "features.schema.json"


@pytest.fixture
def config(tmp_path: Path) -> PipelineConfig:
    """The shipped configuration with an empty model directory."""
    make_train(40, seed=0).to_csv(tmp_path / "train.csv", index=False)
    return replace(
        load_config(CONFIG),
        data=DataConfig(tmp_path / "train.csv", tmp_path / "test.csv"),
        artifacts=ArtifactConfig(tmp_path / "model"),
    )


def _value(spec: dict[str, object]) -> object:
    if "enum" in spec:
        return next(value for value in spec["enum"] if value is not None)  # ty: ignore[not-iterable]
    return "a" if "string" in str(spec.get("type")) else 1.0


def _record() -> dict[str, object]:
    schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
    return {name: _value(spec) for name, spec in schema["properties"].items()}


def test_should_serve_the_feature_schema_and_health(config: PipelineConfig) -> None:
    """Should serve the feature schema and health."""
    client = TestClient(create_app(ServingContainer(config, CONFIG)))

    assert client.get("/health").json() == {"status": "ok"}
    assert client.get("/schema").json() == json.loads(SCHEMA.read_text(encoding="utf-8"))


def test_should_predict_after_training(config: PipelineConfig) -> None:
    """Should predict after training."""
    trainer = FakeTrainer()
    TrainingContainer(config, CONFIG, trainer=trainer).train.run()
    client = TestClient(create_app(ServingContainer(config, CONFIG, trainer=trainer)))

    response = client.post("/predict", json={"records": [_record(), _record()]})

    assert response.status_code == 200
    predictions = response.json()["predictions"]
    assert len(predictions) == 2
    assert predictions[0]["score"] == 0.9


def test_should_reject_a_record_the_schema_does_not_allow(config: PipelineConfig) -> None:
    """Should reject a record the schema does not allow."""
    client = TestClient(create_app(ServingContainer(config, CONFIG)))

    assert client.post("/predict", json={"records": [{**_record(), "unexpected": 1}]}).status_code == 422
    assert client.post("/predict", json={"records": []}).status_code == 422


def test_should_answer_503_before_training(config: PipelineConfig) -> None:
    """Should answer 503 before training."""
    client = TestClient(create_app(ServingContainer(config, CONFIG, trainer=FakeTrainer())))

    response = client.post("/predict", json={"records": [_record()]})

    assert response.status_code == 503
    assert "train entrypoint" in response.json()["detail"]


def test_should_reject_a_category_the_preprocessing_cannot_map(config: PipelineConfig) -> None:
    """Should reject a category the preprocessing cannot map."""
    schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
    constrained = next((name for name, spec in schema["properties"].items() if "enum" in spec), None)
    if constrained is None:
        pytest.skip("no feature has an explicit set of allowed values")
    client = TestClient(create_app(ServingContainer(config, CONFIG)))

    response = client.post("/predict", json={"records": [{**_record(), constrained: "not-a-category"}]})

    assert response.status_code == 422
