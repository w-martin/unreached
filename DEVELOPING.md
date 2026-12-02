# Developing unreached

## Prerequisites

- Python 3.11 or higher
- [uv](https://github.com/astral-sh/uv) - Python package manager
- Rust toolchain (the command line itself is a Rust program); `rust-toolchain.toml` pins the version

> **macOS note:** If you installed Rust via `brew install rustup` and `rustc`/`cargo`
> are not found even after `rustup toolchain install stable`, it's because Homebrew's
> `rustup` formula is keg-only and only symlinks the `rustup` binary itself into your
> PATH. Add its directory to your shell profile:
>
> ```shell
> echo 'export PATH="'"$(brew --prefix rustup)"'/bin:$PATH"' >> ~/.zshrc
> source ~/.zshrc
> ```

## Setup

```shell
uv sync
uv run inv build
```

`inv build` builds the `unreached` executable and the extension modules and installs them into
the environment, so `uv run unreached` runs your working tree.

## Task Commands

All development tasks are managed via [Invoke](https://www.pyinvoke.org/). Run
`uv run inv --list` to see available tasks.

- `uv run inv build` -- build the executable and extension modules (`maturin develop`) if their
  source has changed since the last build
- `uv run inv wheel` -- build a release wheel into `dist/`: the executable on the `cli` profile
  plus both extension modules, exactly as the publish workflow does
- `uv run inv check-wheel` -- install the wheel in `dist/` into a clean virtual environment and run
  every way of starting the command line (the executable, `unreached-py`, `python -m unreached`,
  and the in-process mode)
- `uv run inv format` -- run `ruff format`
- `uv run inv lint` -- run `ruff check`, `ty check`, `pyrefly check`, `cargo fmt --check`, and
  `cargo clippy`, then `floor-check`
- `uv run inv floor-check` -- run `ty` and `pyrefly` at the minimum supported Python (3.11)
- `uv run inv lint-fix` -- auto-fix with `ruff check --fix` and `ruff format`
- `uv run inv test` -- build if needed, then run pytest (with branch coverage) and `cargo test`
- `uv run inv bench-fetch` -- download the third-party benchmark corpora (see below)
- `uv run inv bench` -- score the checker on every benchmark corpus; `--compare` adds other tools
- `uv run inv all` -- format, lint, then test, in order

## Layout

The Rust workspace is in `rust/`:

| Crate | Role |
|---|---|
| `core` | Finding the Python files, parsing them, and the analysis. No Python. |
| `cli` | The command line, as a library (`run`, `main_with`, `run_captured`) and the `unreached` executable. |
| `python` | The `unreached._rust` extension module, which runs the command line inside the Python process. Kept apart because PyO3's macros expand to `unsafe`, which the other crates forbid. |

The wheel is built with `bindings = "bin"`, which cannot build the extension modules, so they are
built on their own and staged into `src/unreached/` (`inv build` and `inv wheel` do this; the
publish workflow does the same). Two are staged: abi3 for interpreters with a GIL (3.11+), and
abi3t for free-threaded 3.15+ (PEP 803), which loads nothing else. Windows names both `_rust.pyd`,
so it ships abi3 alone. The `cli` profile builds the executable with `panic = "abort"`; the
extension keeps unwinding so a panic becomes a Python exception.

Two things to know when changing the build:

- **`cargo test` excludes the extension crate** (`--exclude unreached_python`): it enables PyO3's
  `extension-module` feature, which would otherwise unify into the other crates' test builds and
  leave them unable to link.
- **The extension is not stripped.** On macOS the system `strip` leaves a shared library that
  `dlopen` refuses ("mis-aligned LINKEDIT string pool"). `inv check-wheel` *loads* the extension,
  not just checks that it is present, to catch this class of failure.

Allocators: jemalloc on Linux (including the static musl executables), mimalloc on Windows, the
platform's on macOS. Build with `--features system-allocator` to compare.

## Benchmark

`bench/` scores the checker against hand-checked labels of what is dead and what only looks dead.

- `bench/manifest.toml` pins each third-party corpus by repository and commit; `inv bench-fetch`
  downloads them into the gitignored `bench/.corpora/` and applies `bench/seeds/<corpus>.patch`,
  which plants known dead code in a copy.
- Corpora that are this project's own (`bench/corpora/`) are committed.
- Each corpus has `bench/labels/<corpus>.toml`.
