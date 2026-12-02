"""Stage spans: OpenTelemetry when installed, otherwise a no-op."""

from __future__ import annotations

from contextlib import AbstractContextManager, nullcontext
from importlib.util import find_spec


class NoopTracer:
    """Tracer used when OpenTelemetry is not installed."""

    def span(self, name: str) -> AbstractContextManager[object]:
        """Return a context manager that does nothing."""
        del name
        return nullcontext()


class OpenTelemetryTracer:
    """Opens an OpenTelemetry span per stage."""

    def __init__(self) -> None:
        """Get the tracer for this package from the global provider."""
        from opentelemetry import trace

        self._tracer = trace.get_tracer("titanic_pipeline")

    def span(self, name: str) -> AbstractContextManager[object]:
        """Open a span named `name`."""
        return self._tracer.start_as_current_span(name)


def make_tracer() -> NoopTracer | OpenTelemetryTracer:
    """Return an OpenTelemetry tracer if the API is installed, else a no-op one."""
    if find_spec("opentelemetry") is None:
        return NoopTracer()
    return OpenTelemetryTracer()
