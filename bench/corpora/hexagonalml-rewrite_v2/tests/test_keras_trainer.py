"""The Keras adapter, when keras is installed."""

from __future__ import annotations

import numpy as np
import pytest

from titanic_pipeline.domain.model_spec import LayerSpec, ModelSpec


def test_should_fit_predict_and_evaluate() -> None:
    """Should fit predict and evaluate."""
    pytest.importorskip("keras")
    from titanic_pipeline.infrastructure.keras_trainer import KerasTrainer

    layers = (LayerSpec(4, "relu"), LayerSpec(1, "sigmoid"))
    spec = ModelSpec(layers, "rmsprop", "binary_crossentropy", ("accuracy",), 1, 0)
    rng = np.random.default_rng(0)
    features, target = rng.normal(size=(20, 3)), rng.integers(0, 2, size=20)

    model = KerasTrainer().fit(spec, features, target, seed=0)

    assert model.predict(features).shape == (20, 1)
    assert "loss" in model.evaluate(features, target)
