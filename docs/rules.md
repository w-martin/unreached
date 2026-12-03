# Rules

Each finding is `high` confidence, or `review` when the code is reached only by name (see
[How it works](how-it-works.md#confidence)). Code inside something unused is not reported separately: the
unused function, class or module is the finding.

| Code | Rule | Meaning |
|---|---|---|
| `UR000` | `unparsable-file` | The file could not be read or parsed, so nothing in it was analysed. |
| `UR001` | `unused-function` | A function nothing that runs calls, or only unused code calls. |
| `UR002` | `unused-class` | A class nothing uses. |
| `UR003` | `unused-method` | A method nothing calls. |
| `UR004` | `unused-property` | A property, or a dependency-injection provider (`cached_property`), nothing reads. |
| `UR005` | `unused-protocol-member` | A Protocol member nothing calls, and the methods implementing it. |
| `UR006` | `unused-variable` | A module-level name nothing reads. |
| `UR007` | `unused-local` | A local variable assigned and never read. |
| `UR008` | `unused-import` | An import nothing uses, here or through a re-export. |
| `UR009` | `unused-parameter` | A parameter the function never reads (`review` only). |
| `UR010` | `unreachable-code` | Code after `return`, `raise`, `break` or `continue`, or under `if False:`. |
| `UR011` | `unreached-module` | A module nothing that runs imports. |
| `UR012` | `empty-file` | A module with no code. |
| `UR013` | `unused-dependency` | A declared dependency nothing imports. |
| `UR014` | `unused-model` | A model or schema class (pydantic, pandera, SQLModel, typedframes) nothing uses. |

## UR001 to UR003: functions, classes and methods

A function is used when something reached calls it, refers to it, or registers it: a framework decorator
(`@app.get`, `@click.command`, `@pytest.fixture`, ...), a name in a config file, an entry point. A chain of
functions only one another call is unused as a whole; the message says which ones are used only by unused
code.

A method is used when something calls it through an instance or the class (`self.load()`, `repo.load()`
with `repo: Repository`, `Repository().load()`), when it overrides a method that is used, when Python calls it
(dunders), or when the framework its class derives from calls it (Lightning's `training_step`, unittest's
`setUp`, `logging.Handler.emit`, ...). A nested class is used in the same ways, such as the `Config` pandera and
pydantic read. A method or nested class of a class deriving from a library class the catalogues do not know is
only ever `review`: it may override something that library uses.

## UR004: properties and providers

A property, `cached_property` included, is used when something reads it. On a dependency-injection
container, an unread provider is a dead dependency:

```python
class Container:
    @cached_property
    def repository(self) -> Repository: ...

    @cached_property
    def legacy_client(self) -> Client: ...  # UR004: nothing reads it
```

## UR005: Protocol members

A Protocol member is used only when something calls it through the Protocol or through a class implementing
it, whether the class derives from the Protocol or just has all of its members. An unused member is reported
together with its implementations, since removing one means removing them all:

```python
class Store(Protocol):
    def load(self) -> Frame: ...
    def archive(self) -> None: ...  # UR005, and ParquetStore.archive with it


class ParquetStore:
    def load(self) -> Frame: ...
    def archive(self) -> None: ...
```

## UR006 to UR009: names

- `UR006`: a module-level name nothing reads, here or through an import. A notebook's top-level names are
  left alone, for the person running it to inspect.
- `UR007`: in an unpacking (`a, b = pair`), unused names are `review` when another is used, and `high` when
  none is.
- `UR008`: an import used by nothing in the file and not re-exported. Imports in a package's `__init__.py`
  are `review`, since importers may use them; `import x as x`, `from m import x as x` and `__all__` mark a
  re-export.
- `UR009` is `review` only: a signature is often fixed by a caller, a framework or a Protocol. Skipped are
  `self` and `cls`, names starting with `_`, dunder methods, functions decorated `@overload`,
  `@abstractmethod` or `@override`, and stubs whose body is only `...`, `pass` or a docstring, as Protocol
  members usually are.

## UR010: unreachable code

Statements after `return`, `raise`, `break` or `continue` in the same block, or after an `if` whose every
branch, `else` included, ends in one; and the body of an `if False:` or `if 0:`.

## UR011 and UR012: modules and files

A module nothing that runs imports is reported once, on its first line, not for everything in it. It is
`review` if something imports a module by a computed name, or if its name appears in a string or config file.
An empty `__init__.py` is neither: it only marks a directory as a package.

## UR013: dependencies

A dependency in `[project] dependencies`, or Poetry's `[tool.poetry.dependencies]`, that no file in the
project imports and no config file names. The names a distribution is imported by come from its installed
metadata (`top_level.txt`, `RECORD`) in the project's `.venv`, `venv` or the active virtual environment.
The finding is `high` only then, and only for a distribution with no entry points, which might be a program
or a plugin. Without metadata the import name is guessed (`PyYAML` as `yaml`, `scikit-learn` as `sklearn`),
and drivers, engines, servers and the Jupyter stack (`pyarrow`, `openpyxl`, `psycopg2`, `uvicorn`,
`jupyterlab`, ...), which other libraries load by name, are always `review`. Extras and development groups
are not checked.

## UR014: models

A subclass of a model base (pydantic `BaseModel`, pandera `DataFrameModel`, SQLModel, typedframes `BaseSchema`, ...) nothing uses.
A class the framework registers by how it is declared, such as `class Hero(SQLModel, table=True)` or one with
a `__tablename__`, is used.
