"""Golden master: the training side of the pipeline reproduces the notebook's preprocessing.

The test side differs by design: the notebook fitted statistics on the test frame, the pipeline
applies the training statistics (see ``test_preprocessing``).
"""

from __future__ import annotations

from pathlib import Path

import numpy as np

from titanic_pipeline.domain.features import select_features
from titanic_pipeline.domain.preprocessing import fit_transform
from titanic_pipeline.domain.schema import FEATURE_COLUMNS
from titanic_pipeline.infrastructure.config_loader import load_config

from tests.reference import notebook_preprocessing
from tests.synthetic import make_test, make_train

CONFIG = Path(__file__).parents[1] / "config" / "pipeline.toml"


def test_should_match_notebook_on_the_training_frame() -> None:
    """Should match notebook on the training frame."""
    train, test = make_train(80, seed=3), make_test(30, seed=4)
    expected, _ = notebook_preprocessing.run(train.copy(), test.copy())

    actual, _ = fit_transform(select_features(train), load_config(CONFIG).preprocessing)

    np.testing.assert_allclose(
        actual[list(FEATURE_COLUMNS)].to_numpy(float),
        expected[list(FEATURE_COLUMNS)].to_numpy(float),
        rtol=1e-9,
        atol=1e-12,
    )
