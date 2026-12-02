"""Local-disk model store: the model in the trainer's own format plus the fitted preprocessing as JSON."""

from __future__ import annotations

from typing import TYPE_CHECKING

from titanic_pipeline.application.records import ModelArtifact
from titanic_pipeline.domain.preprocessing import PreprocessingState

if TYPE_CHECKING:
    from pathlib import Path

    from titanic_pipeline.application.ports import ModelTrainer

STATE_FILE = "preprocessing_state.json"


class LocalModelStore:
    """Stores one artefact in a directory."""

    def __init__(self, directory: Path, trainer: ModelTrainer) -> None:
        """Store under `directory`; `trainer` knows how to load the model format."""
        self._directory = directory
        self._trainer = trainer

    def save(self, artifact: ModelArtifact) -> None:
        """Write the model and the preprocessing state."""
        self._directory.mkdir(parents=True, exist_ok=True)
        artifact.model.save(self._directory)
        (self._directory / STATE_FILE).write_text(artifact.state.to_json(), encoding="utf-8")

    def load(self) -> ModelArtifact:
        """Read the artefact; fails clearly if training has not been run."""
        state_path = self._directory / STATE_FILE
        if not state_path.is_file():
            message = f"no trained model in {self._directory}; run the train entrypoint first"
            raise FileNotFoundError(message)
        state = PreprocessingState.from_json(state_path.read_text(encoding="utf-8"))
        return ModelArtifact(self._trainer.load(self._directory), state)
