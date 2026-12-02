"""What model to build, independent of the library that builds it."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class LayerSpec:
    """A dense layer."""

    units: int
    activation: str | None = None


@dataclass(frozen=True)
class ModelSpec:
    """A feed-forward network and how to train it."""

    layers: tuple[LayerSpec, ...]
    optimizer: str
    loss: str
    metrics: tuple[str, ...]
    epochs: int
    verbose: int
