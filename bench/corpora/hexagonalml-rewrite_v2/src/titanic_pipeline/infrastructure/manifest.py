"""Run manifest: the audit record of a run."""

from __future__ import annotations

import hashlib
import json
import platform
from importlib import metadata
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

    from titanic_pipeline.application.records import RunRecord

TRACKED_LIBRARIES = ("numpy", "pandas", "keras", "typedframes", "titanic-pipeline")


def _sha256(path: Path) -> dict[str, str | int]:
    data = path.read_bytes()
    return {"path": str(path), "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}


def _versions() -> dict[str, str]:
    found = {}
    for name in TRACKED_LIBRARIES:
        try:
            found[name] = metadata.version(name)
        except metadata.PackageNotFoundError:
            continue
    return found


class ManifestRecorder:
    """Writes ``manifest.json`` and ``preprocessing_state.json`` for each run."""

    def __init__(self, run_dir: Path, config_path: Path, data_paths: tuple[Path, ...]) -> None:
        """Record runs under `run_dir`, fingerprinting the config and data files."""
        self._run_dir = run_dir
        self._config_path = config_path
        self._data_paths = data_paths

    def record(self, record: RunRecord) -> None:
        """Write the manifest for `record`."""
        directory = self._run_dir / record.started_at.replace(":", "-")
        directory.mkdir(parents=True, exist_ok=True)
        state_path = directory / "preprocessing_state.json"
        state_path.write_text(record.state.to_json(), encoding="utf-8")
        manifest = {
            "started_at": record.started_at,
            "seed": record.seed,
            "config": _sha256(self._config_path),
            "data": [_sha256(path) for path in self._data_paths],
            "rows": {"train": record.train_rows},
            "libraries": _versions(),
            "python": platform.python_version(),
            "platform": platform.platform(),
            "timings_seconds": dict(record.timings),
            "metrics": dict(record.metrics),
            "preprocessing_state": state_path.name,
            "model_dir": str(record.model_dir),
        }
        (directory / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True), encoding="utf-8")
