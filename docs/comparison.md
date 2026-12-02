# Comparison

## The benchmark

`bench/` in the repository holds the benchmark: nine corpora, each with hand-checked labels. Every finding
any tool made on them was read against the code, and labelled dead, ambiguous (scored neither way) or not
dead.

- a fixture package with one of each kind of dead code, and live code that commonly looks dead: framework
  registrations, entry points, `getattr` dispatch, code used only from a notebook;
- the backend of `fastapi/full-stack-fastapi-template`;
- two hexagonal-architecture ML projects, with Protocol ports, adapters and a dependency-injection container;
- `ashleve/lightning-hydra-template`: Lightning hooks and Hydra `_target_` config;
- the Kedro spaceflights starter: settings, pipeline registry and pipelines loaded by convention;
- planted variants of these, with dead code added where it is hardest to see.

The third-party corpora are fetched at pinned commits. `uv run inv bench --compare` reproduces the table,
running each tool at a pinned version on a copy of each corpus. unreached runs at its default confidence;
a finding counts if it is in the labelled file within one line, with the same name.

| Corpus | unreached | skylos 5.8.0 | code-prune 1.7.0 | vulture 2.16 | unref 0.6.1 |
|---|---|---|---|---|---|
| fixture | 12/12 +0 | 9/12 +0 | 8/12 +6 | 9/12 +8 | 7/12 +3 |
| fastapi-template | 5/6 +0 | 5/6 +0 | 5/6 +33 | 1/6 +57 | 0/6 +39 |
| hexagonal (rewrite) | 2/2 +0 | 0/2 +0 | 2/2 +26 | 0/2 +26 | 0/2 +24 |
| hexagonal (repo) | 3/3 +0 | 0/3 +0 | 3/3 +10 | 0/3 +10 | 0/3 +10 |
| hexagonal, planted | 11/11 +0 | 6/11 +0 | 9/11 +26 | 8/11 +26 | 8/11 +24 |
| lightning-hydra | 2/2 +0 | 1/2 +0 | 1/2 +18 | 1/2 +49 | 1/2 +12 |
| lightning-hydra, planted | 8/8 +0 | 5/8 +0 | 6/8 +18 | 7/8 +49 | 7/8 +12 |
| kedro-spaceflights | 4/4 +0 | 0/4 +3 | 0/4 +4 | 0/4 +3 | 0/4 +3 |
| kedro-spaceflights, planted | 7/7 +0 | 3/7 +3 | 2/7 +4 | 2/7 +3 | 2/7 +3 |
| **Total** | **54/55 +0** | 29/55 +6 | 36/55 +145 | 28/55 +231 | 25/55 +130 |

*Found/labelled dead, then false alarms.* The one item unreached misses is a value assigned and overwritten
before it is read, which needs flow-sensitive analysis.

The corpora are small and chosen to exercise frameworks; a benchmark built by the tool's author favours the
cases the author thought of. The labels, corpora and harness are in the repository so they can be checked
and extended.

## The tools

**vulture** matches names: a definition is unused if its name appears nowhere else. That makes it fast and
simple, and noisy on framework code: Lightning hooks, Hydra config attributes and schema column attributes
are all names nothing in the project repeats. It gives each finding a confidence percentage and supports
whitelists.

**skylos** is the most precise of the others here. It found little in the hexagonal and Lightning corpora
because it does not follow methods called through dispatch: Protocol ports and their adapters, providers on
a dependency-injection container, and methods of framework subclasses. It also reads a `.coverage` file if
one is present and treats lines that ran as used. In an earlier run with a stale `.coverage` file, it found
2 of 9 planted items instead of 6. unreached refuses coverage data older than the code.

**code-prune** matches names using tree-sitter, needs Python 3.14 or later, and reports re-exports in
`__init__.py` as unused imports.

**unref** matches names, with fewer false alarms than vulture on these corpora.

**deadcode** and **culler** were tried on the first corpora and left out of the harness. deadcode found
every planted item there with the most false alarms of any tool. culler stopped on the `src` layout of
lightning-hydra-template.

**Linters and type checkers** check one file at a time: ruff's `F401` and `F841` report unused imports
and locals, and pyright's `reportUnusedFunction` covers private functions in a file. None follows a project's
entry points to find public code nothing uses. unreached honours their `# noqa` codes for the checks they
share, so a line is not suppressed twice.

**deptry** checks dependency hygiene more broadly than `UR013`: missing, transitive and misplaced
development dependencies as well as unused ones.
