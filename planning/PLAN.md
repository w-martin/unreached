# Plan: unreached, a dead-code finder for Python, written in Rust

Status: draft for approval. No code has been written.

## 1. Why build it

All numbers come from the bake-off in `bench/` (2026-11-28). Every finding was checked by hand.

| Tool | Planted dead code found (18 items: hexagonal, Lightning, Kedro) | False alarms on unmodified repos |
|---|---|---|
| skylos 5.8.0 | 13/18 | 3 (all from Kedro conventions) |
| code-prune 1.7.0 | 14/18 | like vulture's, plus `__init__.py` re-exports reported as unused imports |
| vulture 2.16 | 16/18 | about 57 (FastAPI template), 26 (hexagonal), 48 (Lightning) |
| unref 0.6.1 | 16/18 | 39, 24, 12 |
| deadcode 2.7.0 | 18/18 | over 100 |
| culler 0.1.1 | 5/9 on hexagonal; crashed on Lightning (`src` package) | wrong even at high confidence |

Skylos is the most precise. All 5 items it missed are **methods on classes that are called indirectly**:
- a Protocol port method, and the adapter method that implements it;
- a DI container's `cached_property` provider;
- methods on LightningModule and LightningDataModule subclasses that are not Lightning hooks.

Skylos also reads any `.coverage` file it finds and treats lines that ran as live. With stale coverage data it found only 2 of 9.
Kedro conventions fool every tool.

Skylos is a Python program that also does security, CI and agent checks. Its repo commits a Go binary, and one person writes nearly all of it.

**Goal:** cover every Python dead-code check skylos has, at its precision or better. On top of that, catch the indirectly-called methods. Ship it like trustedlicenses: a native executable, an in-process PyO3 mode, and free-threaded builds, all from v1.

## 2. Scope: rules

Parity with skylos's Python dead-code rules (U001–U006, UC001/UC002, E002), plus the method-level cases:

| Code | Finding | skylos equivalent |
|---|---|---|
| UR000 | File that cannot be read or parsed, so nothing in it was analysed | analysis errors |
| UR001 | Unused function | SKY-U001 |
| UR002 | Unused class | SKY-U004 |
| UR003 | Unused method, including non-hook methods on framework subclasses | SKY-U001 (methods) |
| UR004 | Unused property, or a DI provider nothing reads | none |
| UR005 | Protocol/ABC member nothing calls, with its implementations | none |
| UR006 | Unused module-level constant, or class attribute | SKY-U003 (module/class) |
| UR007 | Unused local variable | SKY-U003 (local) |
| UR008 | Unused import, honouring `__all__`, re-exports and `TYPE_CHECKING` | SKY-U002 |
| UR009 | Unused parameter: `review` confidence only, hidden by default | SKY-U006 |
| UR010 | Unreachable code: after `return`/`raise`/`break`/`continue`, and constant-false branches | SKY-UC001/UC002 |
| UR011 | Unused module or file that nothing imports and no root reaches | `unused_files` |
| UR012 | Empty file | SKY-E002 |
| UR013 | Declared dependency that nothing imports | SKY-U005 |
| UR014 | Unused schema or model class (typedframes, pydantic, SQLModel) | SKY-U004 |

- UR007, UR008 and UR010 overlap with ruff's F401, F841 and unreachable-code checks. We honour ruff's `# noqa` codes for those rules, so nobody has to suppress the same line twice.
- UR013 maps import names to distributions using installed metadata (`top_level.txt`, `RECORD`), with a built-in table for names that differ, such as `scikit-learn` → `sklearn` and `pyyaml` → `yaml`.
- Out of scope: security, secrets, dependency vulnerabilities, licences, TODO markers and commented-out code.
- There is no autofix in v1.

## 3. Shape: following trustedlicenses

```
maintainablecode/                     # PyPI package "unreached"
├── pyproject.toml                    # maturin, bindings = "bin", data = rust/python-data, includes staged _rust.*
├── rust-toolchain.toml               # pinned toolchain + clippy, rustfmt
├── rust/
│   ├── Cargo.toml                    # workspace: core, cli, python; [profile.release] strip none; [profile.cli] panic abort, strip symbols
│   ├── core/                         # unreached-core: index, resolution, liveness, rules (unsafe_code = forbid);
│   │                                 #   catalogues/ holds the framework catalogues (TOML), compiled in
│   ├── cli/                          # unreached-cli: clap, output, main_with(argv) and run_captured(argv); jemalloc (Linux), mimalloc (Windows), system (macOS)
│   ├── python/                       # unreached_python: PyO3 cdylib `_rust`, abi3-py311; abi3t-py315 built separately
│   ├── python-data/scripts/unreached-py
│   └── tests/fixtures/
├── src/unreached/                    # __init__ (lazy __version__), __main__, _binary (find_binary, UNREACHED_INPROC, run_binary), _rust.pyi
├── scripts/check_wheel.py            # installs the wheel and runs the executable, unreached-py, python -m and in-process mode
├── bench/                            # manifest, labels, seeds, scoring (section 6)
├── tests/                            # pytest: the Python shim and the CLI contract
├── tasks.py                          # build, wheel, check-wheel, format, format-check, lint, lint-fix, floor-check, test, bench, all
├── .github/workflows/ci.yml, publish.yml
├── .pre-commit-config.yaml, .pre-commit-hooks.yaml, action.yml
├── docs/ + mkdocs.yml + .readthedocs.yaml
└── DEVELOPING.md, README.md, LICENSE (MIT), NOTICE
```

Copied from trustedlicenses:
- **Three ways to run it:**
  - the native `unreached` executable;
  - `python -m unreached`, which replaces itself with the executable;
  - in-process mode, either via `unreached-py` or `UNREACHED_INPROC=1`, or automatically when the executable is missing. In-process mode runs `main_with` and `run_captured` inside `py.detach`, so the interpreter keeps running meanwhile.
- **Extensions:** `abi3-py311` for interpreters with a GIL, and `abi3t-py315` for free-threaded 3.15+ (PEP 803) on Linux and macOS. Windows gets abi3 only, because both builds would be named `_rust.pyd`. Clear error messages are copied from `_binary.py`.
- **Publishing:**
  - wheels for five targets, each built with the extension first and then the executable on the `cli` profile;
  - `check_wheel.py` on the targets the runner can execute, plus free-threaded 3.15;
  - static musl binaries via `cargo zigbuild`, with build-provenance attestation;
  - a check that the sdist holds everything a source build needs;
  - a check that the version tag matches `pyproject.toml`.
- **Python side:** ruff `ALL` with the same ignores, ty and pyrefly, `floor-check` at 3.11, and the same pre-commit hooks (ruff, floor-check, cargo fmt, clippy).
- **Rust side:** clippy `all = deny` and `unwrap_used = warn` in every crate. `unsafe_code = forbid` everywhere except the PyO3 glue crate.
- **Parsing:** `ruff_python_parser`, `ruff_python_ast` and `ruff_notebook`, pinned to one ruff git tag, the same tag typedframes uses. This is the one dependency trustedlicenses doesn't have; NOTICE credits it.

## 4. Analysis model

1. **Index.**
   - Packages: src and flat layouts, including a top-level package named `src`.
   - Imports: relative imports and re-exports through `__init__`.
   - `TYPE_CHECKING` blocks, `__all__`, notebooks and `pyproject.toml`.
   - A `sys.path` insert is recorded so that `import utils` resolves. If it can't resolve, the code is marked unverifiable, never dead.
2. **Resolution with light type inference.**
   - Scopes, plus `self`/`cls` through the class's base classes (MRO).
   - Annotated parameters, attributes and return types, including `Annotated[...]`.
   - Constructor calls, and the return types of properties and `cached_property`.
   - If the receiver of an attribute can't be resolved, the tool falls back to matching by name. That fallback only ever keeps things alive, and it lowers the finding's confidence.
3. **Liveness is reachability from roots, so code only reachable from dead code is dead too.** The roots are:
   - `[project.scripts]`, `gui-scripts` and entry points; `__main__` and `if __name__ == "__main__"` blocks;
   - pytest tests and fixtures;
   - `__all__` (in library mode);
   - framework registrations;
   - symbols referenced from config files (Hydra `_target_` and the Kedro conventions).
4. **Methods called through dispatch.**
   - An override of a live base method is live.
   - A Protocol or ABC member is live only if live code calls it on a receiver of that type. Its implementations are then live too, whether they implement it structurally, subclass it, or are assigned where the Protocol type is expected.
   - On a framework subclass, a method in the catalogue is a hook and therefore live. **A method that is not in the catalogue and has no reference is dead, with high confidence.**
   - A DI provider is live only if something reads it from a resolved instance.
5. **Framework catalogues (data):**
   - pytest, FastAPI/Starlette, click/typer, pydantic, dataclasses;
   - SQLModel/SQLAlchemy, Alembic, `logging`, `torch.nn.Module`, Lightning, sklearn;
   - Kedro, Hydra, typedframes `BaseSchema`;
   - catalogues users add themselves in `[tool.unreached]`.
6. **Confidence and blind spots.**
   - Each finding is `high` or `review`.
   - Dynamic escapes are `getattr` with a computed name, `importlib`, `globals()` and module-level `__getattr__`. They mark their scope as unverifiable.
   - `--coverage-fail-under=N` gates on the share of symbols whose liveness could be decided statically.
7. **Coverage only as supporting evidence** (`--coverage`).
   - The tool refuses coverage data if any source file is newer than it, and names the file.
   - Coverage never makes a symbol live on its own; it only adds a "dead statically and never executed" tier.

## 5. Interface

- `unreached check [PATH]`: exits 1 on findings at or above `--min-confidence` (default `high`). `--select`/`--ignore` choose rules.
- `unreached explain <qualname>`: shows the path from a root that makes a symbol live, or why it is dead.
- `unreached baseline`: lets an existing project adopt the tool and fail only on new findings.
- Output formats: concise text, JSON, GitHub annotations.
- Configuration lives in `[tool.unreached]`: `mode = "app" | "library"`, roots, catalogues, exclusions, per-path settings.
- Suppression: `# unreached: ignore[UR003] reason`, plus ruff's noqa codes for UR007, UR008 and UR010.

## 6. Benchmark and regression set

- **Corpora:** the fixture package, the FastAPI template backend, the hexagonalml outputs, lightning-hydra-template and the Kedro spaceflights starter, plus planted variants of these.
- **Third-party corpora are fetched, not committed.** `bench/manifest.toml` pins each by repository and commit SHA. `inv bench-fetch` downloads them into the gitignored `bench/.corpora/`. The planted code lives in `bench/seeds/<corpus>.patch`.
- The fixture package and the hexagonalml outputs are committed, because they are ours. The fixture is recreated from the session record, since the scratchpad copy was lost.
- Each corpus has a `labels.toml` listing what is dead and what is a trap. All labels were checked by hand.
- `inv bench` scores TP/FP/FN per rule and per corpus, and fails on any regression.
- `inv bench --compare` also runs skylos, code-prune, vulture and unref for a comparison table. It is not part of `inv all`.
- **v1 acceptance targets:**
  - 18/18 planted items, and 0 false alarms on the unmodified corpora;
  - for every rule skylos also has, at least as many true positives as skylos on every corpus, and no more false alarms;
  - the fixture's 10/10 dead items.

## 7. Milestones

- [x] **M0 Scaffold (the trustedlicenses shape).** Done 2026-11-28.
  - Workspace, CLI skeleton, PyO3 crate with abi3 and abi3t, `_binary.py`, `unreached-py`, `check_wheel.py`, `tasks.py` with `inv all`, ci.yml and publish.yml, pre-commit.
  - Turn `bench/` into manifest, labels and seeds, and record baseline scores for every tool.
  - Gate: `inv all` passes, and `inv wheel` + `inv check-wheel` start the CLI all four ways.
- [x] **M1 Core.** Done 2026-11-28. Index, resolution, reachability. UR001, UR002, UR006, UR011, UR012.
  - Gate: fixture and FastAPI, framework traps excluded.
- [x] **M2 Per-file rules.** Done 2026-11-28. UR007, UR008, UR009, UR010, with ruff noqa interop.
  - Gate: matches skylos on these rules on every corpus.
- [x] **M3 Catalogues I.** Done 2026-11-28. Logging and dataclasses moved to M4, where methods and fields are checked; Flask, Celery and `functools`/`atexit` registration were added. pytest, FastAPI, pydantic, click/typer, dataclasses, Alembic, logging, typedframes, SQLModel; UR014.
  - Gate: 0 false alarms on FastAPI and the unmodified hexagonalml outputs.
- [x] **M4 Dispatch.** Done 2026-11-29. Also: `-> Self` call results, attributes of call results, memoised resolution (pandas: 1,481 files in under 2 s). Base classes and overrides, Protocol linking, DI providers, torch/Lightning/sklearn catalogues; UR003, UR004, UR005.
  - Gate: all hexagonal and Lightning planted items, 0 false alarms on hooks.
- [x] **M5 Config roots and dependencies.** Done 2026-11-30. Hydra `_target_`, Kedro conventions, notebooks; UR013. Also: Kedro hooks and datasets, Sphinx `conf.py`, invoke and nox tasks; convention names may be patterns and re-exports.
  - Gate: Kedro with 0 false alarms and 3/3 planted.
- [x] **M6 Trust.** Done 2026-11-30. Confidence tiers, unverifiable-scope gate (`--coverage-fail-under`), coverage with the freshness check (from `coverage json`), `explain`, baseline, suppressions. Also: `[tool.unreached]` settings (select, ignore, exclude, per-file-ignores, mode, roots, catalogues) and GitHub annotations.
- [ ] **M7 Ship.** README with the benchmark table, docs, `action.yml`, pre-commit hook for users, first PyPI release (tag message approved first).
  - Done 2026-12-01: README benchmark and performance, MkDocs site (`docs/`, Read the Docs config), `action.yml`, `.pre-commit-hooks.yaml`, `rust-version = "1.98"`, sdist verified to build. Parsing and indexing fused per file (pandas peak memory 589 → 416 MB).
  - Left: the GitHub repository, PyPI trusted publishing, the Read the Docs project, the first commit and the `v0.1.0` tag.

## 8. Risks

- **Light type inference may not resolve enough** in real repos. Mitigation: the name-match fallback only ever keeps code alive, and the unverifiable share is reported and can be gated.
- **Catalogues go stale** as frameworks add hooks. Mitigation: catalogues are versioned data, and an unknown hook makes a finding `review`, not `high`.
- **UR013 (unused dependency) depends on the environment:** without installed metadata it falls back to the name table. Mitigation: report `review` when a mapping is guessed.
- **The bench corpora are small.** Mitigation: add one or two larger real repos (labelled by sampling) after M4.
