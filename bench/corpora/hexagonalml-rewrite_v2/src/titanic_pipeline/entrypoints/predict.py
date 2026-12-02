"""Predict a CSV with the stored model and write the submission."""

from __future__ import annotations

import argparse
from pathlib import Path

from titanic_pipeline.container import DEFAULT_CONFIG, BatchContainer


def main(argv: list[str] | None = None) -> int:
    """Write the predictions; returns the exit code."""
    parser = argparse.ArgumentParser(prog="titanic-pipeline-predict", description=__doc__)
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    parser.add_argument("--data", type=Path, help="CSV to predict (default: the configured test file)")
    parser.add_argument("--output", type=Path, help="where to write (default: the configured submission path)")
    args = parser.parse_args(argv)

    BatchContainer.load(args.config).predict.run(args.data, args.output)
    return 0
