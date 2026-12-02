"""Structured JSON logging."""

from __future__ import annotations

import json
import logging
import sys

_STANDARD = set(logging.LogRecord("", 0, "", 0, "", None, None).__dict__) | {"message", "asctime"}


class JsonFormatter(logging.Formatter):
    """One JSON object per log line, including any ``extra`` fields."""

    def format(self, record: logging.LogRecord) -> str:
        """Render `record` as JSON."""
        payload = {"level": record.levelname, "logger": record.name, "event": record.getMessage()}
        payload.update({k: v for k, v in record.__dict__.items() if k not in _STANDARD})
        return json.dumps(payload, sort_keys=True, default=str)


def configure_logging(level: int = logging.INFO) -> None:
    """Send structured logs to stderr."""
    handler = logging.StreamHandler(sys.stderr)
    handler.setFormatter(JsonFormatter())
    root = logging.getLogger("titanic_pipeline")
    root.handlers[:] = [handler]
    root.setLevel(level)
    root.propagate = False
