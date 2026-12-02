# Usage

## Install

```shell
uv add --dev unreached      # or: pip install unreached
```

Wheels carry a native executable for Linux (x86-64 and ARM), macOS (Intel and Apple silicon) and Windows
(x86-64), with no Python dependencies. Static Linux executables (musl, x86-64 and ARM) for containers and
hosts without Python are attached to each GitHub release. On other platforms pip builds from source, which
needs Rust 1.98 or later.

## Commands

```shell
unreached check [PATHS]...            # report what nothing reaches
unreached explain NAME [PATHS]...     # why NAME is used, or what refers to it
unreached baseline [PATHS]...         # record today's findings, to report only new ones
```

`PATHS` defaults to the current directory. The project root is the nearest directory above the first path
with a `pyproject.toml`, `setup.py` or `setup.cfg`; settings, entry points and config files are read from
there. Directories are walked honouring `.gitignore`, skipping virtual environments, caches and build output.

### `check`

| Option | Meaning |
|---|---|
| `--format text\|json\|github` | One line per finding and a summary (the default), one JSON document, or GitHub Actions annotations. |
| `--min-confidence review\|high` | Report findings at this confidence or above (default `high`). |
| `--select CODES` / `--ignore CODES` | Report only these rules, or never these: codes or prefixes such as `UR00`, comma-separated. |
| `--baseline FILE` | Leave out the findings `unreached baseline` recorded in FILE. |
| `--coverage FILE` | coverage.py's JSON report, to mark each unused function with whether it ran. |
| `--coverage-fail-under PERCENT` | Fail when less than PERCENT of definitions could be decided without guessing. |

Exit status: 0 when nothing is reported, 1 when something is (or the decided share is too low), 2 on a
usage error, invalid settings, stale coverage data or an unreadable baseline.

A finding is `path:line:column: CODE message`; in a notebook, `path:cell N:line:column`, counting every
cell as Jupyter does. JSON output adds each finding's rule name, the name it is about, its confidence, and,
with coverage, whether it ran; and the report's `decided` and `definitions` counts.

### `explain`

`NAME` is a dotted name (`pkg.module.Class.method`, or `pkg.module:Class.method`), or a bare name, which
explains every definition so named. For used code it prints the chain of references from something that
runs, and why that is a root; for unused code, what refers to it and whether that is itself unused.

### `baseline`

Writes `unreached-baseline.json` in the project root (or `--output FILE`, or the configured `baseline`).
Findings are recorded by file, rule and name, not by line, so editing elsewhere in a file does not bring
them back; repeats are counted. Then:

```shell
unreached check --baseline unreached-baseline.json
```

or set `baseline` in the configuration. Findings it leaves out are counted in the summary.

## Configuration

Settings live in `pyproject.toml` under `[tool.unreached]`. An unknown key is an error.

```toml
[tool.unreached]
select = ["UR"]                    # rules or prefixes to report (default: all)
ignore = ["UR009"]                 # rules or prefixes never to report
exclude = ["src/app/generated/"]   # files not analysed at all (.gitignore syntax, from the project root)
mode = "auto"                      # "app", "library", or "auto"
roots = ["app.jobs:nightly"]       # code run in ways the analysis cannot see
min-confidence = "high"            # or "review"
baseline = "unreached-baseline.json"
coverage = "coverage.json"
coverage-fail-under = 95

[tool.unreached.per-file-ignores]
"tests/**" = ["UR007"]

[[tool.unreached.catalogues]]
name = "Our scheduler"
modules = ["scheduler"]
registers = ["every"]
```

- **`mode`**: an application is used only through its roots. A library's public module-level names are
  used by its importers. `auto` treats a project with no roots at all (no scripts, entry points,
  `__main__`, tests or notebooks) as a library.
- **`roots`**: `module:attribute` or dotted names. A class named here, or as an entry point, is used with its
  public methods, since whoever loads it calls them.
- **`exclude`** leaves files out entirely: their references do not count. To keep a file's references but
  not report anything in it, use `per-file-ignores`.
- **`catalogues`**: how a framework of your own calls code, in the format of the
  [built-in catalogues](https://github.com/w-martin/unreached/tree/main/rust/core/catalogues): registering
  decorators, model base classes, base classes whose methods it calls (`[[bases]]`), and files it loads by
  convention.

## Suppressing a finding

A comment on the finding's line suppresses it: `# unreached: ignore[UR003]`, optionally followed by a
reason, or `# unreached: ignore` for every rule. ruff's `# noqa` suppresses every rule on the line, and the
ruff code for the same check works too: `F401` for `UR008`, `F841` for `UR007`, `PLW0101` for `UR010`, and
`ARG001`–`ARG005` for `UR009`. A dependency is suppressed by the same comment on its line in
`pyproject.toml`.

## Coverage

```shell
coverage run -m pytest && coverage json
unreached check --coverage coverage.json
```

Coverage is supporting evidence only; it never makes code used. An unused function or method that never ran
says so. One that ran is moved to `review`, because something calls it that the analysis does not see.
Coverage data older than any source file it measured is refused, naming the file: its line numbers no longer
describe the code, and stale data would silently hide findings.

## The decided share

Some code is reached only by name: an attribute of a value the analysis cannot follow, a string, `getattr`,
an unknown decorator. Whether it is used cannot be decided, so findings there are for review. JSON output
reports `decided` of `definitions` (modules, classes, functions, methods and variables), and
`--coverage-fail-under` (or `coverage-fail-under`) fails the check below a share. The coverage it means is
the analysis's own coverage of the project, not test coverage; `--coverage` is unrelated. Code that grows more dynamic
then fails CI rather than quietly going unchecked.

## In CI

The GitHub Action installs unreached and annotates findings on the pull request:

```yaml
- uses: w-martin/unreached@v0.1.0
  with:
    args: check --format github
```

`version` pins the release installed from PyPI; by default the latest.

## pre-commit

```yaml
repos:
  - repo: https://github.com/w-martin/unreached
    rev: v0.1.0
    hooks:
      - id: unreached
```

The hook checks the whole project, since whether code is used depends on every file, and runs when a Python
file or notebook changes. It runs the `unreached` installed in your environment (`language: system`), so add
it to your development dependencies.

## Running it inside Python

`python -m unreached` starts the executable. Where a Python interpreter may run but other executables may
not, the same command line runs inside the Python process: `unreached-py`, or set `UNREACHED_INPROC=1`.
This uses an extension module built for the stable ABI (Python 3.11+) and, on Linux and macOS, for
free-threaded Python 3.15+.
