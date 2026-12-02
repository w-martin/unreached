"""Keras adapter: the only module that imports keras."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

import numpy as np

if TYPE_CHECKING:
    from collections.abc import Mapping
    from pathlib import Path

    from titanic_pipeline.domain.model_spec import ModelSpec


MODEL_FILE = "model.keras"


class KerasModel:
    """A fitted Keras model."""

    def __init__(self, model: Any) -> None:
        """Wrap a fitted ``keras.Model``."""
        self._model = model

    def predict(self, features: np.ndarray) -> np.ndarray:
        """Return model scores."""
        return np.asarray(self._model.predict(features, verbose=0))

    def evaluate(self, features: np.ndarray, target: np.ndarray) -> Mapping[str, float]:
        """Return loss and compiled metrics by name."""
        return dict(self._model.evaluate(features, target, verbose=0, return_dict=True))

    def save(self, directory: Path) -> None:
        """Write the model to `directory`."""
        self._model.save(directory / MODEL_FILE)


class KerasTrainer:
    """Builds and fits a Sequential network from a `ModelSpec`."""

    def fit(self, spec: ModelSpec, features: np.ndarray, target: np.ndarray, seed: int) -> KerasModel:
        """Fit the network; the input width is taken from `features`."""
        import keras

        keras.utils.set_random_seed(seed)
        model = keras.Sequential([keras.Input(shape=(features.shape[1],))])
        for layer in spec.layers:
            model.add(keras.layers.Dense(layer.units, activation=layer.activation))
        model.compile(optimizer=spec.optimizer, loss=spec.loss, metrics=list(spec.metrics))
        model.fit(features, target, epochs=spec.epochs, verbose=spec.verbose)
        return KerasModel(model)

    def load(self, directory: Path) -> KerasModel:
        """Load a model written by `KerasModel.save`."""
        import keras

        return KerasModel(keras.saving.load_model(directory / MODEL_FILE))
