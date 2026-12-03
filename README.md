# unreached

Find Python code that nothing reaches.

`unreached` is a static checker, written in Rust and installed from PyPI as a native executable. It
works out what the project's entry points reach (its `[project.scripts]` and entry points, `__main__`
modules, `if __name__ == "__main__":` blocks, Jupyter notebooks, tests and pytest fixtures, and dotted
paths named in config files such as Hydra's `_target_`), following imports and re-exports across files,
and reports what nothing reaches. It knows how common frameworks call code the project never calls itself
(FastAPI and Starlette routes, Flask, click and Typer commands, Celery tasks, invoke and nox tasks,
pytest-bdd steps, pydantic validators, pandera checks, SQLModel tables, Alembic migrations, Kedro's
settings, pipeline registry, pipelines and hooks, Sphinx's `conf.py`, the methods Lightning, PyTorch, scikit-learn and the standard library call
on subclasses): see `rust/core/catalogues/`. It follows methods through `self`, annotations, constructors,
properties, overrides and Protocols. A method or nested class of a class deriving from an unknown library
class might override something that library uses, so it is only ever a `review` finding.

Each finding is `high` confidence, or `review` when the code is only reached by name: through a
decorator it does not know, a string, `getattr`, or an attribute read from a value it cannot follow.
Only `high` findings are shown unless `--min-confidence review` is given.

## How it compares

On nine hand-labelled corpora (a fixture package, the FastAPI full-stack template, two hexagonal ML
projects, lightning-hydra-template and the Kedro spaceflights starter, plus variants with dead code planted
where it is hardest to see), at default settings:

| | unreached | skylos 5.8.0 | code-prune 1.7.0 | vulture 2.16 | unref 0.6.1 |
|---|---|---|---|---|---|
| Dead code found | **54/55** | 29/55 | 36/55 | 28/55 | 25/55 |
| False alarms | **0** | 6 | 145 | 231 | 130 |

On pandas (1,440 files, 710,000 lines) it takes 0.37 s, against 4.9 s for vulture and 182 s for skylos.
The corpora, labels and harness are in `bench/`; see the
[comparison](https://unreached.readthedocs.io/en/latest/comparison/) for what each tool misses, and how the
benchmark could favour its author.

Documentation: <https://unreached.readthedocs.io>.

## Install

```shell
pip install unreached
```

## Use

```shell
unreached check [PATHS]...            # report what nothing reaches
unreached explain NAME [PATHS]...     # why NAME is used, or what refers to it
unreached baseline [PATHS]...         # record today's findings, to report only new ones
```

| `check` option | Meaning |
|---|---|
| `--format text\|json\|github` | One line per finding and a summary (the default), one JSON document, or GitHub Actions annotations (`high` findings as errors, `review` as warnings). |
| `--min-confidence review\|high` | Report findings at this confidence or above (default `high`). |
| `--select CODES` / `--ignore CODES` | Report only these rules, or never these; codes or prefixes such as `UR00`, comma-separated. |
| `--baseline FILE` | Leave out the findings `unreached baseline` recorded in FILE. |
| `--coverage FILE` | coverage.py's JSON report, to mark each unused function with whether it ran (see below). |
| `--coverage-fail-under PERCENT` | Fail when less than PERCENT of the project's definitions could be decided without guessing. |

`check` exits 0 when nothing is reported, 1 when something is (or the decided share is too low), and 2 on a
usage error, invalid settings, stale coverage data or an unreadable baseline.

`explain` takes a dotted name (`pkg.module.Class.method`, or `pkg.module:Class.method`) or a bare name, and
prints the chain of references from something that runs to it, and why that is a root:

```text
`pkg.reporting.summarise` (src/pkg/reporting.py:1) is used.
  notebooks/explore.ipynb:1  explore.ipynb  [a notebook is run by a person]
  src/pkg/reporting.py:1  -> pkg.reporting.summarise
```

For unused code it lists what refers to it, and whether that is itself unused.

`baseline` writes `unreached-baseline.json` in the project root (or `--output FILE`). Findings are recorded
by file, rule and name, not line, so edits elsewhere do not bring them back. Use it with `check --baseline`,
or set `baseline` in `[tool.unreached]`.

### Configuration

Settings live in `pyproject.toml`; an unknown key is an error.

```toml
[tool.unreached]
select = ["UR"]                # rules or prefixes to report (default: all)
ignore = ["UR009"]             # rules or prefixes never to report
exclude = ["src/app/generated/"]   # files not analysed at all (.gitignore syntax, from the project root)
mode = "auto"                  # "app", "library", or "auto": a library when nothing declares a root
roots = ["app.jobs:nightly"]   # code run in ways the analysis cannot see
min-confidence = "high"
baseline = "unreached-baseline.json"
coverage = "coverage.json"
coverage-fail-under = 95

[tool.unreached.per-file-ignores]
"tests/**" = ["UR007"]

# A framework of your own, in the format of rust/core/catalogues/.
[[tool.unreached.catalogues]]
name = "Our scheduler"
modules = ["scheduler"]
registers = ["every"]
```

In library mode every public module-level name is used by the library's importers. A class named in
`roots` or an entry point is used with its public methods.

### How sure it is

Some code is reached only by name: through an unknown decorator, a string, `getattr` or an attribute of a
value the analysis cannot follow. Its use cannot be decided, so a finding there is only for review. `check
--format json` reports `decided` of `definitions` (modules, classes, functions, methods and variables), and
`--coverage-fail-under` turns that share into a gate (the analysis's coverage of the project, not test
coverage): code that grows more dynamic fails it rather than going
quietly unchecked.

### Coverage

`--coverage coverage.json` (from `coverage json`) is supporting evidence only: it never makes code used. An
unused function or method that never ran says so. One that ran is moved to `review`, since something calls
it that the analysis does not see. Coverage data older than any source file it measured is refused, naming
the file, because its line numbers no longer describe the code.

A directory is walked honouring `.gitignore`, skipping virtual environments, caches and build
output (`.venv`, `venv`, `site-packages`, `__pycache__`, `build`, `dist`, `target`, ...). A file
named on the command line is always checked.

Jupyter notebooks (`.ipynb`) are checked too, magics and all. A notebook is run by a person, so what it
imports is used, and its top-level names are left alone for them to inspect; its imports and functions are
checked like any others. A finding in a notebook is placed as ruff places it, `path:cell N:line:column`,
counting every cell, and JSON output gives the `cell`.

### Running it inside Python

`python -m unreached` starts the executable. For environments that may run the Python
interpreter but not start other executables, the same command line runs inside the Python
process: run `unreached-py`, or set `UNREACHED_INPROC=1`. This uses an extension module built for
the stable ABI (Python 3.11+) and, on Linux and macOS, for free-threaded Python 3.15+.

### In CI and pre-commit

The GitHub Action installs unreached and annotates findings on the pull request:

```yaml
- uses: w-martin/unreached@v0.1.1
  with:
    args: check --format github
```

The pre-commit hook checks the whole project when a Python file or notebook changes, using the `unreached`
installed in your environment:

```yaml
- repo: https://github.com/w-martin/unreached
  rev: v0.1.1
  hooks:
    - id: unreached
```

## Rules

| Code | Rule | Meaning |
|---|---|---|
| `UR000` | `unparsable-file` | The file could not be read or parsed, so nothing in it was analysed. |
| `UR001` | `unused-function` | A function nothing that runs calls, or only unused code calls. |
| `UR002` | `unused-class` | A class nothing uses. |
| `UR003` | `unused-method` | A method nothing calls: not through an instance or the class, not as an override of a used method, not as a hook its framework calls. |
| `UR004` | `unused-property` | A property, or a dependency-injection provider (`cached_property`), nothing reads. |
| `UR005` | `unused-protocol-member` | A Protocol member nothing calls through the Protocol or any class implementing it, and those implementations. |
| `UR006` | `unused-variable` | A module-level name nothing reads. |
| `UR007` | `unused-local` | A local variable assigned and never read. |
| `UR008` | `unused-import` | An import nothing uses, here or through a re-export. |
| `UR009` | `unused-parameter` | A parameter the function never reads (`review` only). |
| `UR010` | `unreachable-code` | Code after `return`, `raise`, `break` or `continue`, or under `if False:`. |
| `UR011` | `unreached-module` | A module nothing that runs imports. Reported once, not for everything in it. |
| `UR012` | `empty-file` | A module with no code. An empty `__init__.py` is not reported. |
| `UR013` | `unused-dependency` | A dependency `pyproject.toml` declares (`[project] dependencies`, or Poetry's) that nothing in the project imports and no config file names. |
| `UR014` | `unused-model` | A model or schema class (pydantic, pandera, SQLModel, typedframes) nothing uses. |

Code inside something unused is not reported separately: the unused function, class or module is the
finding.

`UR013` reads the names a distribution is imported by from its installed metadata, in the project's `.venv`
or `venv` or the active virtual environment. It is `high` only then, and only for a distribution with no
entry points, which might be a program or a plugin. Without metadata the import name is guessed (`PyYAML`
as `yaml`), and drivers, engines, servers and the Jupyter stack, which other libraries load by name, are
always `review`. Extras and development groups are not checked: they hold tools and optional parts. A
`# unreached: ignore[UR013]` comment on the dependency's line suppresses it.

### Suppressing a finding

A comment on the finding's line suppresses it: `# unreached: ignore[UR008]`, optionally followed by a reason,
or ruff's own `# noqa`
(every rule on the line) or `# noqa: F401` for the equivalent ruff check (`F401` for `UR008`, `F841` for
`UR007`, `PLW0101` for `UR010`, `ARG001`-`ARG005` for `UR009`).

## License

MIT. See `LICENSE` and `NOTICE`.
