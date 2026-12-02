"""System clock adapter."""

from __future__ import annotations

import time
from datetime import UTC, datetime


class SystemClock:
    """Real time."""

    def now(self) -> str:
        """Return the current UTC time as an ISO 8601 string."""
        return datetime.now(UTC).isoformat(timespec="seconds")

    def monotonic(self) -> float:
        """Return a monotonic time in seconds."""
        return time.monotonic()
