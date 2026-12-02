"""Install a built wheel into a clean virtual environment and run every way of starting the command line.

Loading is what fails when an extension module is linked or stripped wrongly, not the file being absent,
so this runs the executable, `unreached-py`, `python -m unreached` and the in-process mode,
not merely listing the wheel's contents. Standard library only, so any CI runner can run it.

Usage: python scripts/check_wheel.py [DIST_DIR [PYTHON ...]]

Each PYTHON gets a clean virtual environment of its own; without any, the interpreter running this does.
"""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from zipfile import ZipFile

IN_PROCESS = "UNREACHED_INPROC"
EXTENSION_SUFFIXES = (".so", ".pyd")


def _fail(message: str) -> None:
    print(f"check_wheel: {message}")
    sys.exit(1)


def _run(command: list[str], *, env: dict[str, str] | None = None, expect: int = 0) -> str:
    result = subprocess.run(command, capture_output=True, text=True, check=False, env=env)  # noqa: S603
    print(f"$ {' '.join(command)}  ->  exit {result.returncode}")
    if result.returncode != expect:
        _fail(f"{command} failed:\n{result.stdout}\n{result.stderr}")
    return result.stdout


def _check_contents(wheel: Path) -> None:
    names = ZipFile(wheel).namelist()
    scripts = {Path(name).name for name in names if ".data/scripts/" in name}
    stem = {Path(name).stem if name.endswith(".exe") else Path(name).name for name in scripts}
    if "unreached" not in stem:
        _fail(f"the wheel has no unreached executable (scripts: {sorted(scripts)})")
    if "unreached-py" not in stem:
        _fail(f"the wheel has no unreached-py script (scripts: {sorted(scripts)})")
    if not any(name.startswith("unreached/_rust.") and name.endswith(EXTENSION_SUFFIXES) for name in names):
        _fail("the wheel has no unreached._rust extension module")
    # Free-threaded 3.15+ loads only this build; Windows names it like the abi3 one, so it has abi3 alone.
    # maturin 1.16+ adds the platform for a 3.15+ stable ABI (`_rust.abi3t-x86_64-linux-gnu.so`).
    abi3t = re.compile(r"unreached/_rust\.abi3t(-[\w-]+)?\.so")
    if "-win" not in wheel.name and not any(abi3t.fullmatch(name) for name in names):
        _fail("the wheel has no abi3t extension module, which free-threaded Python needs")


def _fixture_project(root: Path) -> tuple[Path, Path]:
    """Two tiny projects: one the checker passes, and one with a file it cannot parse, which it reports."""
    clean = root / "clean"
    clean.mkdir()
    (clean / "module.py").write_text("def used():\n    return 1\n\n\nused()\n")
    broken = root / "broken"
    broken.mkdir()
    (broken / "module.py").write_text("def broken(:\n")
    return clean, broken


def _check_under(wheel: Path, version: str, interpreter: str) -> None:
    """Install `wheel` into a clean virtual environment of `interpreter` and start it every way."""
    with tempfile.TemporaryDirectory(prefix="check-wheel-") as scratch:
        root = Path(scratch)
        _run([interpreter, "-m", "venv", str(root / "venv")])
        bin_dir = root / "venv" / ("Scripts" if sys.platform == "win32" else "bin")
        exe = ".exe" if sys.platform == "win32" else ""
        python = bin_dir / f"python{exe}"
        _run([str(python), "-m", "pip", "install", "--quiet", str(wheel)])

        clean, broken = _fixture_project(root)
        base = {key: value for key, value in os.environ.items() if key != IN_PROCESS}
        in_process = {**base, IN_PROCESS: "1"}
        entry_points = {
            "executable": ([str(bin_dir / f"unreached{exe}")], base),
            "python -m": ([str(python), "-m", "unreached"], base),
            "python -m, in process": ([str(python), "-m", "unreached"], in_process),
        }
        # pip makes a launcher for entry points but copies a wheel's data scripts as they are, so on
        # Windows `unreached-py` has no executable to start by name; `python -m` covers that path.
        if sys.platform != "win32":
            entry_points["unreached-py"] = ([str(bin_dir / "unreached-py")], base)
        for label, (command, env) in entry_points.items():
            if version not in _run([*command, "--version"], env=env):
                _fail(f"{label}: --version does not report {version}")
            if "Checked 1 file: nothing unreached." not in _run([*command, "check", str(clean)], env=env):
                _fail(f"{label}: the clean fixture was not passed")
            if "UR000" not in _run([*command, "check", str(broken)], env=env, expect=1):
                _fail(f"{label}: the unparsable fixture was not reported")


def main(dist: Path, interpreters: list[str]) -> None:
    """Check the wheel in `dist` under each of `interpreters`."""
    wheels = sorted(dist.glob("*.whl"))
    if len(wheels) != 1:
        _fail(f"expected exactly one wheel in {dist}, found {[wheel.name for wheel in wheels]}")
    wheel = wheels[0]
    version = wheel.name.split("-")[1]
    _check_contents(wheel)
    for interpreter in interpreters:
        _check_under(wheel, version, interpreter)
    print(f"check_wheel: {wheel.name} OK")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path("dist"), sys.argv[2:] or [sys.executable])
