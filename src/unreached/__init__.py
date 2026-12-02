"""unreached: find Python code that nothing reaches.

The command line is a Rust program installed alongside this package; `python -m unreached` starts it,
and `unreached-py` runs it inside the Python process. There is no Python API: see the README.
"""

__version__: str
__all__ = ["__version__"]


def __getattr__(name: str) -> str:
    # Read on first use: `importlib.metadata` at import time would slow `python -m unreached` to start,
    # and the command line never needs it.
    if name != "__version__":
        msg = f"module {__name__!r} has no attribute {name!r}"
        raise AttributeError(msg)
    from importlib.metadata import PackageNotFoundError, version  # noqa: PLC0415

    try:
        found = version("unreached")
    except PackageNotFoundError:  # pragma: no cover -- only when run from a source tree that is not installed
        found = "0+unknown"
    globals()["__version__"] = found
    return found
