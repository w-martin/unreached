"""Train the model and store it."""

from __future__ import annotations

import argparse
from pathlib import Path

from titanic_pipeline.container import DEFAULT_CONFIG, TrainingContainer


def main(argv: list[str] | None = None) -> int:
    """Train using the configuration file; returns the exit code."""
    parser = argparse.ArgumentParser(prog="titanic-pipeline-train", description=__doc__)
    parser.add_argument("--config", type=Path, default=DEFAULT_CONFIG)
    args = parser.parse_args(argv)

    TrainingContainer.load(args.config).train.run()
    return 0
