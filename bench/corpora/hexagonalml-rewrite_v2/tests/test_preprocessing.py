"""Properties of fit-on-train preprocessing."""

from __future__ import annotations

from pathlib import Path
from typing import TYPE_CHECKING

import numpy as np
import pytest

from titanic_pipeline.domain.features import select_features
from titanic_pipeline.domain.preprocessing import PreprocessingState, StepKind, fit_transform, transform
from titanic_pipeline.infrastructure.config_loader import load_config

from tests.synthetic import make_test, make_train

if TYPE_CHECKING:
    import pandas as pd

    from titanic_pipeline.domain.preprocessing import StepSpec

CONFIG = Path(__file__).parents[1] / "config" / "pipeline.toml"


def _fitted() -> tuple[tuple[StepSpec, ...], pd.DataFrame, PreprocessingState]:
    specs = load_config(CONFIG).preprocessing
    train_out, state = fit_transform(select_features(make_train(60, seed=0)), specs)
    return specs, train_out, state


def test_should_not_use_test_statistics() -> None:
    """Should not use test statistics."""
    _, _, state = _fitted()
    test = select_features(make_test(25, seed=1))

    whole = transform(test, state)
    first_row = transform(test.iloc[:1], state)

    np.testing.assert_allclose(first_row.to_numpy(float), whole.iloc[:1].to_numpy(float))


def test_should_round_trip_state_through_json() -> None:
    """Should round trip state through json."""
    _, _, state = _fitted()

    assert PreprocessingState.from_json(state.to_json()) == state


def test_should_standardise_training_columns() -> None:
    """Should standardise training columns."""
    specs, train_out, _ = _fitted()

    columns = [s.column for s in specs if s.kind is StepKind.STANDARDISE]
    for column in columns:
        assert train_out[column].mean() == pytest.approx(0.0, abs=1e-9)
        assert train_out[column].std() == pytest.approx(1.0)


def test_should_encode_unseen_categories_as_minus_one() -> None:
    """Should encode unseen categories as minus one."""
    _, _, state = _fitted()
    position = next((i for i, step in enumerate(state.steps) if step.spec.kind is StepKind.LABEL_ENCODE), None)
    if position is None:
        pytest.skip("pipeline has no label-encoded column")
    column = state.steps[position].spec.column
    test = select_features(make_test(5, seed=2))
    test[column] = "never-seen-in-training"

    # Stop at the encoder: later steps (e.g. standardisation) would rescale the code.
    out = transform(test, PreprocessingState(state.steps[: position + 1]))

    assert (out[column] == -1).all()
