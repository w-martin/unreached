"""Stage execution with structured logs, spans and timings."""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING, ParamSpec, TypeVar

if TYPE_CHECKING:
    from collections.abc import Callable

    from titanic_pipeline.application.ports import Clock, Tracer

P = ParamSpec("P")
T = TypeVar("T")

logger = logging.getLogger("titanic_pipeline")


class StageRunner:
    """Runs named stages, recording how long each took."""

    def __init__(self, tracer: Tracer, clock: Clock) -> None:
        """Create a runner that traces with `tracer` and times with `clock`."""
        self._tracer = tracer
        self._clock = clock
        self.timings: dict[str, float] = {}

    def run(self, name: str, function: Callable[P, T], *args: P.args, **kwargs: P.kwargs) -> T:
        """Run `function` as the stage `name`."""
        logger.info("stage_started", extra={"stage": name})
        started = self._clock.monotonic()
        with self._tracer.span(name):
            result = function(*args, **kwargs)
        elapsed = self._clock.monotonic() - started
        self.timings[name] = elapsed
        logger.info("stage_finished", extra={"stage": name, "seconds": round(elapsed, 6)})
        return result
