# unreached

`unreached` finds the Python code that nothing reaches: functions, classes, methods, properties, Protocol
members, variables, imports, parameters, modules and dependencies that no entry point uses, and code that
can never run.

```shell
uv add --dev unreached
unreached check
```

It works out what runs (your `[project.scripts]`, `__main__` modules, script blocks, tests, notebooks, the
code frameworks call for you, and dotted paths named in config files), follows every reference from there
across files, and reports what is left over. Where it cannot be sure, because code is reached only by
name, through a string, `getattr` or a decorator it does not know, it says so: those findings are kept for
review and hidden by default.

```text
src/pkg/core.py:11:5: UR001 function `dead_public` is never used
src/pkg/core.py:27:9: UR003 method `unused_method` is never used
notebooks/explore.ipynb:cell 3:5:5: UR001 function `old_plot` is never used
Checked 9 files: 3 findings.
```

Ask why something is used, or not:

```text
$ unreached explain pkg.reporting.summarise
`pkg.reporting.summarise` (src/pkg/reporting.py:1) is used.
  notebooks/explore.ipynb:1  explore.ipynb  [a notebook is run by a person]
  src/pkg/reporting.py:1  -> pkg.reporting.summarise
```

Where to go next:

- [Usage](usage.md): commands, options, configuration, suppressions, CI and pre-commit.
- [Rules](rules.md): what each finding means.
- [How it works](how-it-works.md): roots, references, confidence, frameworks.
- [Comparison](comparison.md): the benchmark against vulture, skylos, code-prune and unref.
- [Performance](performance.md).
