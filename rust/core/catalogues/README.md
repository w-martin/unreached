# Framework catalogues

What each framework does with code that nothing in the project calls: which decorators register a function,
which base classes make a class a model or schema, and which files the framework loads by itself. Each
catalogue applies in files that import one of its `modules` (`conventions` apply project-wide). They are
compiled into the executable.

| Key | Meaning |
|---|---|
| `modules` | Top-level packages whose import turns the catalogue on in that file. |
| `registers` | Decorators, by their last name, that register what they decorate with the framework: it is used. |
| `models` | Base classes, by their last name, whose subclasses are models or schemas (reported as `UR014`). |
| `registering_keywords` | Class keywords that register the class when `True`, e.g. `table` in `class Hero(SQLModel, table=True)`. |
| `registering_attributes` | Class attributes that register the class, e.g. `__tablename__`. |
| `[[bases]]` | Base classes (`names`) whose subclasses' methods and nested classes the framework uses (`hooks`, `*` matching any characters), optionally provided by other `modules` than the catalogue's. A subclass's other methods are checked like any method. |
| `[[conventions]]` | A directory the framework loads by itself, found by its `marker` file: the `modules` globs under it are run, and the module-level `names` in them, defined or imported there, are used (`*` matches any characters). |
