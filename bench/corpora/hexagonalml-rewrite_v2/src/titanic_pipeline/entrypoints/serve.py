"""Serve the model over HTTP. Needs the ``serve`` extra: ``pip install 'titanic-pipeline[serve]'``.

The request body is validated against the JSON Schema of the model features
(``schemas/features.schema.json``); edit that file to tighten what the API accepts.
"""

import argparse
import json
import operator
import os
import re
from functools import reduce
from pathlib import Path
from typing import Annotated, Any, Literal

import numpy as np
import pandas as pd
import uvicorn
from fastapi import FastAPI, HTTPException
from pydantic import BaseModel, ConfigDict, Field, create_model

from titanic_pipeline.container import DEFAULT_CONFIG, ServingContainer
from titanic_pipeline.domain.schema import FEATURE_COLUMNS, FeatureRows

CONFIG_ENV = "PIPELINE_CONFIG"
_TYPES: dict[str, Any] = {"string": str, "number": float, "integer": int, "boolean": bool}


class Prediction(BaseModel):
    """The model's output for one record."""

    score: float
    label: float


class PredictResponse(BaseModel):
    """One prediction per submitted record, in order."""

    predictions: list[Prediction]


def _feature_model(schema: dict[str, Any]) -> type[BaseModel]:
    """Build the pydantic model of one record from the JSON Schema of the features."""
    required = set(schema.get("required", []))
    fields: dict[str, Any] = {}
    for name, spec in schema["properties"].items():
        kinds = spec.get("type", [])
        kinds = [kinds] if isinstance(kinds, str) else kinds
        concrete = [_TYPES[kind] for kind in kinds if kind != "null"]
        annotation = reduce(operator.or_, concrete) if concrete else Any
        if "enum" in spec:
            annotation = Literal[tuple(v for v in spec["enum"] if v is not None)]  # ty: ignore[invalid-type-form]
        if "null" in kinds or name not in required:
            annotation |= None
        default = ... if name in required else None
        limits = {"ge": spec.get("minimum"), "le": spec.get("maximum")}
        ident = re.sub(r"\W", "_", name)
        if not ident.isidentifier() or ident.startswith("_"):
            ident = f"f_{ident.lstrip('_')}"
        fields[ident] = (annotation, Field(default, alias=name, **{k: v for k, v in limits.items() if v is not None}))
    config = ConfigDict(extra="forbid" if schema.get("additionalProperties") is False else "ignore")
    return create_model("Features", __config__=config, **fields)


def create_app(container: ServingContainer | None = None) -> FastAPI:
    """Build the API; pass a container to override providers, e.g. in tests."""
    container = container or ServingContainer.load(Path(os.environ.get(CONFIG_ENV, str(DEFAULT_CONFIG))))
    schema = json.loads(container.config.serve.feature_schema.read_text(encoding="utf-8"))
    features = _feature_model(schema)
    batch = create_model("PredictRequest", records=(list[features], Field(min_length=1)))  # ty: ignore[invalid-type-form]
    app = FastAPI(title="titanic-pipeline", description="Inference API for the trained model.")

    @app.get("/health")
    def health() -> dict[str, str]:
        return {"status": "ok"}

    @app.get("/schema")
    def feature_schema() -> dict[str, Any]:
        return schema

    @app.post("/predict")
    def predict(request: batch) -> PredictResponse:  # ty: ignore[invalid-type-form]
        frame: Annotated[pd.DataFrame, FeatureRows] = pd.DataFrame(
            [record.model_dump(by_alias=True) for record in request.records],
            columns=list(FEATURE_COLUMNS),
        )
        frame = frame.replace({None: np.nan})
        try:
            scores, labels = container.scorer.score(frame)
        except FileNotFoundError as error:
            raise HTTPException(status_code=503, detail=str(error)) from error
        return PredictResponse(
            predictions=[
                Prediction(score=float(s), label=float(label)) for s, label in zip(scores.ravel(), labels, strict=True)
            ]
        )

    return app


def main(argv: list[str] | None = None) -> int:
    """Run the API with uvicorn; returns the exit code."""
    parser = argparse.ArgumentParser(prog="titanic-pipeline-serve", description=__doc__)
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    parser.add_argument("--host")
    parser.add_argument("--port", type=int)
    args = parser.parse_args(argv)

    container = ServingContainer.load(args.config)
    serve = container.config.serve
    uvicorn.run(create_app(container), host=args.host or serve.host, port=args.port or serve.port)
    return 0
