# How it works

## Reachability

Every module and every definition in the project is a node. A reference adds an edge from the code it is
in to what it names: `helper()` inside `main` is an edge from `main` to `helper`; a module's top-level code
is the module's. Imports, re-exports through `__init__.py`, relative imports and `from m import *` are
followed across files, as are attribute chains such as `pkg.sub.func`.

The roots are what runs without the project calling it:

- `[project.scripts]`, `gui-scripts` and entry points, and Poetry's scripts;
- `__main__` modules and `if __name__ == "__main__":` blocks;
- test files, the tests and test classes pytest collects, and fixtures a test asks for;
- Jupyter notebooks;
- what frameworks call: registering decorators, models registered by declaration, files loaded by
  convention (see [Frameworks](#frameworks));
- dotted paths named in config files (YAML, TOML, JSON, INI), such as Hydra's `_target_`;
- `roots` in `[tool.unreached]`;
- in a library, every public module-level name.

What the roots reach is used. Everything else is reported, but only the outermost unused thing: an unused
class, not each of its methods; an unimported module, not each of its functions.

## Following methods

To know which method `obj.load()` calls, the analysis infers what `obj` is, lightly:

- `self` and `cls` are the enclosing class, and its project base classes in method resolution order;
- annotated parameters, variables and class attributes (`Optional`, `Annotated` and `X | None` unwrapped);
- `x = Foo()` and `self.store = store` with `store: Store`;
- what a function or method is annotated to return, and properties' return types, so a dependency-injection
  container's providers resolve; `-> Self` is the class it is called on;
- names reassigned from themselves (`df = df.copy()`), resolved once and memoised.

An override is used when the method it overrides is, and the other way round. A Protocol member and its
implementations, nominal or structural, are linked both ways. Dunders are called by Python.

## Confidence

When a reference cannot be resolved, the analysis does not give up: it falls back to matching by name. An
attribute read from a value it cannot follow (`thing.process()` with `thing` unknown) reaches every method
and module-level definition named `process`. So do strings, decorators it does not know, words in config
files, `getattr` on `self`, and every name in a module read by a computed name (`getattr(module, name)`,
`globals()`, a module `__getattr__`).

These edges are *weak*. Reachability runs twice: through strong edges only, and through weak ones too. Code
the first reaches is used. Code only the second reaches may be used, and is reported as `review`. Code
neither reaches is reported as `high`. The name match therefore only ever keeps code alive; it can never make
code look unused.

The share of definitions that are decided, reached strongly or not at all, is reported, and can be gated on
with `--coverage-fail-under`.

## Frameworks

Frameworks call code the project never calls itself. Catalogues, compiled into the executable, describe
how ([source](https://github.com/w-martin/unreached/tree/main/rust/core/catalogues)). Each applies only in
files that import its framework:

- **Registering decorators**: FastAPI and Starlette routes, middleware, exception handlers and event
  handlers; Flask; click and Typer commands; Celery tasks; pydantic validators, serializers and computed
  fields; pandera checks and parsers; pytest and Kedro hook implementations; pytest-bdd steps; invoke and nox tasks; `atexit.register` and
  `functools.singledispatch` implementations.
- **Models**: pydantic, pandera, SQLModel and SQLAlchemy, typedframes; tables registered by `table=True` or
  `__tablename__`.
- **Methods and nested classes frameworks use on subclasses**: the `Config` of pydantic and pandera models;
  Lightning modules, data modules, callbacks and loggers; PyTorch
  modules, datasets, samplers, autograd functions, optimisers and learning-rate schedulers; scikit-learn
  estimators and mixins; Kedro datasets; and the standard library's logging handlers, formatters, filters and
  adapters, unittest test cases, threads and processes, `json` encoders, `ast` visitors, `http.server` and
  `socketserver` handlers, enums, argparse actions, `HTMLParser` and `cmd`.
- **Conventions**: Alembic's `env.py` and migrations (found by `script.py.mako`), Kedro's settings, pipeline
  registry and pipelines (found by `pipeline_registry.py`), and Sphinx's `conf.py` (found next to
  `index.rst` or `index.md`).

A class deriving from a library class no catalogue knows may have methods and nested classes that library uses,
so they are only ever `review`. Projects add their own frameworks with `[[tool.unreached.catalogues]]`.

## Nested projects

A directory inside the project with its own `pyproject.toml`, `setup.py` or `setup.cfg`, such as a monorepo's
package, is a project of its own: its imports find its own modules first, and another project's only when it has
none of that name. A project template is found the same way, by `pyproject.toml.jinja`. Its `.py.jinja` and
templated config files cannot be parsed until they are rendered, so whatever they name may be used.

## Notebooks

Notebooks are parsed with their magics (`%matplotlib`, `!pip`) and checked like modules, with three
differences: a notebook is a root, since a person runs it; nothing can import it; and its top-level names are
left alone, for the person running it to inspect. Findings are placed by cell.

## Dependencies

`UR013` compares the dependencies `pyproject.toml` declares with the top-level modules every Python file in
the project imports, checked or not, and the first part of every dotted path in its config files. See
[Rules](rules.md#ur013-dependencies).
