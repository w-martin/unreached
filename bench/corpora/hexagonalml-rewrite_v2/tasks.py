"""Invoke tasks for development."""

from invoke import Context, task


@task
def test(ctx: Context) -> None:
    """Run the tests with coverage."""
    ctx.run("pytest --cov --cov-report=term-missing")


@task
def lint(ctx: Context) -> None:
    """Run every linter without changing files."""
    ctx.run("ruff format --check .")
    ctx.run("ruff check --no-fix .")
    ctx.run("ty check src tests")
    ctx.run("typedframes check --strict src")


@task
def format_code(ctx: Context) -> None:
    """Format the sources."""
    ctx.run("ruff format .")


@task(pre=[lint, test], name="all")
def check_all(_ctx: Context) -> None:
    """Run the full check suite."""
