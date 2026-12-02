"""Evaluate the stored model on labelled data."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from titanic_pipeline.container import DEFAULT_CONFIG, BatchContainer


def main(argv: list[str] | None = None) -> int:
    """Print the metrics as JSON; returns the exit code."""
    parser = argparse.ArgumentParser(prog="titanic-pipeline-evaluate", description=__doc__)
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    parser.add_argument("--data", type=Path, help="labelled CSV (default: the training file, which is not a hold-out)")
    args = parser.parse_args(argv)

    metrics = BatchContainer.load(args.config).evaluate.run(args.data)
    print(json.dumps(metrics, indent=2, sort_keys=True))  # noqa: T201
    return 0
