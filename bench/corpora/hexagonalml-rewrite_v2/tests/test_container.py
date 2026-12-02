"""The container builds nothing until asked, and providers can be replaced."""

from __future__ import annotations

from pathlib import Path

import pytest

from titanic_pipeline.container import BatchContainer, ServingContainer, TrainingContainer
from titanic_pipeline.infrastructure.config_loader import load_config

from tests.fakes import FakeTrainer

CONFIG = Path(__file__).parents[1] / "config" / "pipeline.toml"


def test_should_build_nothing_until_a_provider_is_used() -> None:
    """Should build nothing until a provider is used."""
    container = TrainingContainer(load_config(CONFIG), CONFIG)

    assert not {"trainer", "reader", "tracker", "train"} & set(vars(container))

    container.train  # noqa: B018
    assert {"trainer", "reader", "tracker", "train"} <= set(vars(container))


def test_should_build_each_provider_once() -> None:
    """Should build each provider once."""
    container = BatchContainer(load_config(CONFIG), CONFIG)

    assert container.predict is container.predict
    assert container.scorer is container.scorer


def test_should_use_an_override_instead_of_building() -> None:
    """Should use an override instead of building."""
    trainer = FakeTrainer()

    container = ServingContainer(load_config(CONFIG), CONFIG, trainer=trainer)

    assert container.trainer is trainer


def test_should_reject_an_override_that_is_not_a_provider() -> None:
    """Should reject an override that is not a provider."""
    with pytest.raises(TypeError, match="no provider named 'nonsense'"):
        ServingContainer(load_config(CONFIG), CONFIG, nonsense=1)
