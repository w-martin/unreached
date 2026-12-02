"""Fit-on-train preprocessing: every statistic comes from the training frame only."""

from __future__ import annotations

import json
from dataclasses import dataclass
from enum import StrEnum
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Sequence

    import pandas as pd

UNSEEN_CATEGORY = -1


class StepKind(StrEnum):
    """The kinds of preprocessing step a pipeline can declare."""

    REPLACE = "replace"
    FILL_CONSTANT = "fill_constant"
    FILL_MEAN = "fill_mean"
    LABEL_ENCODE = "label_encode"
    STANDARDISE = "standardise"


@dataclass(frozen=True)
class StepSpec:
    """One declared step: what to do to which column."""

    kind: StepKind
    column: str
    mapping: tuple[tuple[Any, Any], ...] = ()
    value: Any = None


@dataclass(frozen=True)
class FittedStep:
    """A step together with the statistics learned from the training frame."""

    spec: StepSpec
    mean: float | None = None
    std: float | None = None
    categories: tuple[str, ...] = ()


@dataclass(frozen=True)
class PreprocessingState:
    """Everything learned from the training frame, applied unchanged to any other frame."""

    steps: tuple[FittedStep, ...]

    def to_json(self) -> str:
        """Serialise the state so a run can be audited and replayed."""
        steps = [
            {
                "kind": step.spec.kind.value,
                "column": step.spec.column,
                "mapping": [list(pair) for pair in step.spec.mapping],
                "value": step.spec.value,
                "mean": step.mean,
                "std": step.std,
                "categories": list(step.categories),
            }
            for step in self.steps
        ]
        return json.dumps({"steps": steps}, indent=2, sort_keys=True)

    @classmethod
    def from_json(cls, text: str) -> PreprocessingState:
        """Rebuild a state written by `to_json`."""
        steps = tuple(
            FittedStep(
                spec=StepSpec(
                    kind=StepKind(raw["kind"]),
                    column=raw["column"],
                    mapping=tuple((k, v) for k, v in raw["mapping"]),
                    value=raw["value"],
                ),
                mean=raw["mean"],
                std=raw["std"],
                categories=tuple(raw["categories"]),
            )
            for raw in json.loads(text)["steps"]
        )
        return cls(steps)


def fit_transform(train: pd.DataFrame, specs: Sequence[StepSpec]) -> tuple[pd.DataFrame, PreprocessingState]:
    """Fit each step on the training frame, in order, and return the transformed frame and state."""
    frame = train.copy()
    fitted = []
    for spec in specs:
        step = _fit(spec, frame)
        frame = _apply(step, frame)
        fitted.append(step)
    return frame, PreprocessingState(tuple(fitted))


def transform(frame: pd.DataFrame, state: PreprocessingState) -> pd.DataFrame:
    """Apply a fitted state to any frame; the frame's own statistics are never used."""
    out = frame.copy()
    for step in state.steps:
        out = _apply(step, out)
    return out


def _fit(spec: StepSpec, frame: pd.DataFrame) -> FittedStep:
    column = frame[spec.column]
    if spec.kind is StepKind.FILL_MEAN:
        return FittedStep(spec, mean=float(column.mean()))
    if spec.kind is StepKind.LABEL_ENCODE:
        return FittedStep(spec, categories=tuple(sorted(column.dropna().unique())))
    if spec.kind is StepKind.STANDARDISE:
        return FittedStep(spec, mean=float(column.mean()), std=float(column.std()))
    return FittedStep(spec)


def _apply(step: FittedStep, frame: pd.DataFrame) -> pd.DataFrame:
    spec = step.spec
    out = frame.copy()
    column = out[spec.column]
    if spec.kind is StepKind.REPLACE:
        out[spec.column] = column.replace(dict(spec.mapping)).infer_objects()
    elif spec.kind is StepKind.FILL_CONSTANT:
        out[spec.column] = column.fillna(spec.value)
    elif spec.kind is StepKind.FILL_MEAN:
        out[spec.column] = column.fillna(step.mean)
    elif spec.kind is StepKind.LABEL_ENCODE:
        codes = {category: code for code, category in enumerate(step.categories)}
        out[spec.column] = column.map(codes).fillna(UNSEEN_CATEGORY).astype(int)
    elif spec.kind is StepKind.STANDARDISE:
        out[spec.column] = (column - step.mean) / step.std
    return out
