"""Score dead-code checkers on the corpora in bench/manifest.toml against their hand-checked labels.

Usage:
    python scripts/bench.py fetch                 download the github corpora and build the seeded ones
    python scripts/bench.py score [--compare] [--update]

`score` runs unreached on every corpus and fails if it finds fewer labelled dead items, or reports more
false alarms, than `bench/scores.toml` records; `--update` records the current result instead. `--compare`
also runs the other checkers (through `uvx`, at pinned versions) and prints them side by side.

A finding matches a label in the same file within one line (a decorator line or the `def` line), and with the
same name when both give one; a dead-file label (`UR011`) matches any finding in its file. A notebook label gives
its `cell` (counting every cell), and its line within the cell. Findings matching an
`[[ambiguous]]` label are neither credited nor counted as false alarms. Every other finding is a false alarm.
Standard library only.
"""

from __future__ import annotations

import io
import json
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable

BENCH = Path(__file__).resolve().parents[1] / "bench"
LOCAL = BENCH / "corpora"
FETCHED = BENCH / ".corpora"
RESULTS = BENCH / ".results"
SCORES = BENCH / "scores.toml"
# Pinned so a comparison stays reproducible.
VULTURE = "vulture==2.16"
UNREF = "unref==0.6.1"
SKYLOS = "skylos==5.8.0"
CODE_PRUNE = "code-prune==1.7.0"
SKYLOS_KINDS = ("unused_functions", "unused_imports", "unused_classes", "unused_variables", "unused_parameters")


@dataclass(frozen=True)
class Finding:
    """One reported item, with its path relative to the corpus root."""

    path: str
    line: int
    name: str | None
    cell: int | None = None


@dataclass(frozen=True)
class Label:
    """A hand-checked item: dead code, or code whose deadness is debatable."""

    path: str
    line: int
    name: str | None
    note: str
    cell: int | None = None


@dataclass(frozen=True)
class Score:
    """How a checker did on one corpus."""

    found: int
    dead: int
    false_alarms: list[Finding]


def _manifest() -> list[dict]:
    return tomllib.loads((BENCH / "manifest.toml").read_text())["corpus"]


def _root(corpus: dict) -> Path:
    return LOCAL / corpus["name"] if corpus["source"] == "local" else FETCHED / corpus["name"]


def _render(root: Path, replacements: dict[str, str]) -> None:
    for path in sorted(root.rglob("*"), key=lambda p: len(p.parts), reverse=True):
        name = path.name
        for old, new in replacements.items():
            name = name.replace(old, new)
        if path.is_file():
            try:
                text = path.read_text()
            except UnicodeDecodeError:
                text = None
            if text is not None:
                for old, new in replacements.items():
                    text = text.replace(old, new)
                path.write_text(text)
        if name != path.name:
            path.rename(path.with_name(name))


def _fetch_github(corpus: dict, target: Path) -> None:
    url = f"https://codeload.github.com/{corpus['repo']}/tar.gz/{corpus['sha']}"
    with urllib.request.urlopen(url) as response:
        data = response.read()
    with tempfile.TemporaryDirectory() as scratch, tarfile.open(fileobj=io.BytesIO(data)) as archive:
        archive.extractall(scratch, filter="data")
        (top,) = Path(scratch).iterdir()
        shutil.move(top / corpus.get("subdir", ""), target)
    _render(target, corpus.get("render", {}))


def _build_seeded(corpus: dict, corpora: dict[str, dict], target: Path) -> None:
    shutil.copytree(_root(corpora[corpus["base"]]), target)
    patch = BENCH / "seeds" / f"{corpus['name']}.patch"
    command = ["patch", "--quiet", "-p1", "-d", str(target), "-i", str(patch)]
    subprocess.run(command, check=True)  # noqa: S603 -- the system `patch`, on our own seed files


def fetch() -> None:
    """Download the github corpora at their pinned commits, then build the seeded ones from their bases."""
    corpora = {corpus["name"]: corpus for corpus in _manifest()}
    FETCHED.mkdir(exist_ok=True)
    for kind, build in (("github", _fetch_github), ("seeded", lambda c, t: _build_seeded(c, corpora, t))):
        for corpus in (c for c in corpora.values() if c["source"] == kind):
            target = FETCHED / corpus["name"]
            shutil.rmtree(target, ignore_errors=True)
            build(corpus, target)
            print(f"fetched {corpus['name']}")


def _labels(name: str) -> tuple[list[Label], list[Label]]:
    data = tomllib.loads((BENCH / "labels" / f"{name}.toml").read_text())

    def read(entries: list[dict], note: str) -> list[Label]:
        return [Label(e["path"], e["line"], e.get("name"), e.get(note, ""), e.get("cell")) for e in entries]

    return read(data.get("dead", []), "rule"), read(data.get("ambiguous", []), "reason")


def _check_labels(root: Path, labels: list[Label]) -> list[str]:
    """Labels whose name is not on, or one line after, the labelled line: the corpus moved under them."""
    stale = []
    for label in labels:
        text = (root / label.path).read_text()
        if label.cell is not None:
            source = json.loads(text)["cells"][label.cell - 1]["source"]
            text = source if isinstance(source, str) else "".join(source)
        lines = text.splitlines()
        window = " ".join(lines[label.line - 1 : label.line + 1])
        if label.name is not None and not re.search(rf"\b{re.escape(label.name)}\b", window):
            stale.append(f"{label.path}:{label.line} does not mention {label.name}")
    return stale


def _matches(finding: Finding, label: Label) -> bool:
    if label.note == "UR011":
        # A whole file is dead: reporting the module, or anything in it, finds it.
        return finding.path == label.path
    if finding.path != label.path or finding.cell != label.cell or abs(finding.line - label.line) > 1:
        return False
    return finding.name is None or label.name is None or finding.name == label.name


def score(findings: list[Finding], dead: list[Label], ambiguous: list[Label]) -> Score:
    """Credit each dead label at most once; findings matching nothing labelled are false alarms."""
    credited: set[Label] = set()
    false_alarms = []
    for finding in findings:
        hit = next((label for label in dead if _matches(finding, label)), None)
        if hit is not None:
            credited.add(hit)
        elif not any(_matches(finding, label) for label in ambiguous):
            false_alarms.append(finding)
    return Score(found=len(credited), dead=len(dead), false_alarms=false_alarms)


def _relative(root: Path, path: str) -> str:
    candidate = Path(path)
    if candidate.is_absolute():
        candidate = candidate.resolve().relative_to(root.resolve())
    return candidate.as_posix()


def _run(command: list[str], cwd: Path) -> str:
    # The checkers named in CHECKERS, found on PATH: unreached in this environment, the others through uvx.
    return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False).stdout  # noqa: S603


def _unreached(root: Path, paths: list[str]) -> list[Finding]:
    out = _run(["unreached", "check", "--format", "json", *paths], root)
    return [
        Finding(_relative(root, f["path"]), f["line"], f.get("name"), f.get("cell"))
        for f in json.loads(out)["findings"]
    ]


def _by_line(pattern: str, out: str, root: Path) -> list[Finding]:
    found = []
    for line in out.splitlines():
        match = re.match(pattern, line)
        if match:
            found.append(Finding(_relative(root, match["path"]), int(match["line"]), match["name"]))
    return found


def _vulture(root: Path, paths: list[str]) -> list[Finding]:
    out = _run(["uvx", VULTURE, *paths], root)
    return _by_line(r"(?P<path>.+?):(?P<line>\d+): (?:.*?'(?P<name>[^']+)'|unreachable code.*)", out, root)


def _unref(root: Path, paths: list[str]) -> list[Finding]:
    out = _run(["uvx", UNREF, *paths], root)
    return _by_line(r"(?P<path>.+?):(?P<line>\d+):\d+: [\w-]+ '(?P<name>[^']+)'", out, root)


def _skylos(root: Path, _paths: list[str]) -> list[Finding]:
    report = json.loads(_run(["uvx", SKYLOS, ".", "--json"], root) or "{}")
    return [
        Finding(_relative(root, item["file"]), item["line"], str(item["name"]).rsplit(".", 1)[-1])
        for kind in SKYLOS_KINDS
        for item in report.get(kind, [])
    ]


def _code_prune(root: Path, paths: list[str]) -> list[Finding]:
    out = root / ".code-prune"
    command = ["uvx", "--python", "3.14", CODE_PRUNE, ";".join(paths), "--categories", "unused,unreachable"]
    _run([*command, "--format", "json", "--output-dir", str(out), "--output", "report"], root)
    report = json.loads((out / "report.json").read_text())
    return [Finding(_relative(root, f["file"]), f["line"], f.get("name") or None) for f in report["findings"]]


CHECKERS: dict[str, Callable[[Path, list[str]], list[Finding]]] = {
    "unreached": _unreached,
    "skylos": _skylos,
    "code-prune": _code_prune,
    "vulture": _vulture,
    "unref": _unref,
}


def _run_checker(checker: str, corpus: dict) -> list[Finding]:
    """Run on a copy, because some checkers write caches and logs into what they check."""
    with tempfile.TemporaryDirectory() as scratch:
        copy = Path(scratch) / corpus["name"]
        shutil.copytree(_root(corpus), copy)
        return CHECKERS[checker](copy, corpus["paths"])


def _score_all(checkers: list[str]) -> dict[str, dict[str, Score]]:
    results: dict[str, dict[str, Score]] = {checker: {} for checker in checkers}
    for corpus in _manifest():
        root = _root(corpus)
        if not root.is_dir():
            sys.exit(f"bench: {corpus['name']} is missing; run `uv run inv bench-fetch` first")
        dead, ambiguous = _labels(corpus["name"])
        stale = _check_labels(root, dead + ambiguous)
        if stale:
            sys.exit(f"bench: stale labels in {corpus['name']}:\n  " + "\n  ".join(stale))
        for checker in checkers:
            results[checker][corpus["name"]] = score(_run_checker(checker, corpus), dead, ambiguous)
    return results


def _table(results: dict[str, dict[str, Score]]) -> str:
    corpora = list(next(iter(results.values())))
    width = max(map(len, corpora)) + 2
    rows = ["corpus".ljust(width) + "".join(f"{checker:>16}" for checker in results)]
    for name in [*corpora, "total"]:
        cells = []
        for scores in results.values():
            picked = scores.values() if name == "total" else [scores[name]]
            found, dead = sum(s.found for s in picked), sum(s.dead for s in picked)
            alarms = sum(len(s.false_alarms) for s in picked)
            cells.append(f"{f'{found}/{dead} +{alarms}':>16}")
        rows.append(name.ljust(width) + "".join(cells))
    return "\n".join([*rows, "", "found/labelled dead  +false alarms"])


def _write_results(results: dict[str, dict[str, Score]]) -> None:
    RESULTS.mkdir(exist_ok=True)
    for checker, scores in results.items():
        detail = {
            name: {"found": s.found, "dead": s.dead, "false_alarms": [vars(f) for f in s.false_alarms]}
            for name, s in scores.items()
        }
        (RESULTS / f"{checker}.json").write_text(json.dumps(detail, indent=2) + "\n")


def _gate(scores: dict[str, Score], *, update: bool) -> int:
    if update:
        lines = [
            "# unreached's recorded benchmark result: `inv bench` fails if it finds less or reports more false alarms.",
            "",
        ]
        for name, s in scores.items():
            lines += [f'["{name}"]', f"found = {s.found}", f"false_alarms = {len(s.false_alarms)}", ""]
        SCORES.write_text("\n".join(lines))
        print(f"bench: recorded in {SCORES.relative_to(BENCH.parent)}")
        return 0
    recorded = tomllib.loads(SCORES.read_text()) if SCORES.exists() else {}
    worse = [
        f"{name}: found {s.found} (recorded {recorded[name]['found']}), "
        f"false alarms {len(s.false_alarms)} (recorded {recorded[name]['false_alarms']})"
        for name, s in scores.items()
        if name in recorded
        and (s.found < recorded[name]["found"] or len(s.false_alarms) > recorded[name]["false_alarms"])
    ]
    missing = [name for name in scores if name not in recorded]
    for problem in worse + [f"{name}: no recorded score; run with --update" for name in missing]:
        print(f"bench: regression: {problem}")
    return 1 if worse or missing else 0


def main(argv: list[str]) -> int:
    """Run the `fetch` or `score` command."""
    if argv[:1] == ["fetch"]:
        fetch()
        return 0
    if argv[:1] != ["score"]:
        sys.exit(__doc__)
    checkers = list(CHECKERS) if "--compare" in argv else ["unreached"]
    results = _score_all(checkers)
    _write_results(results)
    print(_table(results))
    return _gate(results["unreached"], update="--update" in argv)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
