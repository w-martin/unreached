//! The `unreached` command line, as a library so the executable and the in-process mode share one implementation.

// jemalloc on Linux, where the platform allocator can be slow under many threads (musl's especially), and
// mimalloc on Windows. macOS keeps its own. Keep the `cfg`s in step with `Cargo.toml`; the
// `system-allocator` feature opts out for comparison.
#[cfg(all(
    not(feature = "system-allocator"),
    target_os = "linux",
    any(
        target_arch = "x86_64",
        target_arch = "aarch64",
        target_arch = "powerpc64",
        target_arch = "riscv64"
    )
))]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(all(not(feature = "system-allocator"), target_os = "windows"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod args;
mod context;
mod output;

#[cfg(test)]
mod tests;

pub use context::{Capture, Context};

use args::{Baseline, Check, Cli, Command, Explain};
use clap::Parser;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use unreached_core::{Confidence, Config, Error};

/// Exit status when nothing was found.
const CLEAN: i32 = 0;
/// Exit status when something was found.
const FOUND: i32 = 1;
/// Exit status when the check could not run: bad configuration, stale coverage, an unreadable baseline.
const ERROR: i32 = 2;

/// Run the CLI with `args` (including the program name) and return the exit code.
pub fn run(args: &[OsString], ctx: &mut Context) -> i32 {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code();
            let rendered = error.render().to_string();
            let sink = if code == 0 {
                &mut ctx.out
            } else {
                &mut ctx.err
            };
            let _ = write!(sink, "{rendered}");
            return code;
        }
    };
    let result = match cli.command {
        Command::Check(check) => run_check(&check, ctx),
        Command::Explain(explain) => run_explain(&explain, ctx),
        Command::Baseline(baseline) => run_baseline(&baseline, ctx),
    };
    result.unwrap_or_else(|error| {
        let _ = writeln!(ctx.err, "unreached: {error}");
        ERROR
    })
}

fn config_for(paths: &[PathBuf]) -> Result<(PathBuf, Config), Error> {
    let root = unreached_core::root(paths);
    let config = Config::load(&root)?;
    Ok((root, config))
}

fn run_check(check: &Check, ctx: &mut Context) -> Result<i32, Error> {
    let (_, mut config) = config_for(&check.paths)?;
    if let Some(select) = &check.select {
        config.select.clone_from(select);
    }
    config.ignore.extend(check.ignore.iter().cloned());
    if let Some(coverage) = &check.coverage {
        // Given on the command line, it is relative to where the command runs, not the project root.
        config.coverage = Some(std::path::absolute(coverage).unwrap_or_else(|_| coverage.clone()));
    }
    if let Some(baseline) = &check.baseline {
        config.baseline = Some(std::path::absolute(baseline).unwrap_or_else(|_| baseline.clone()));
    }
    let minimum: Confidence = check
        .min_confidence
        .map(Confidence::from)
        .or(config.min_confidence)
        .unwrap_or(Confidence::High);
    let fail_under = check.coverage_fail_under.or(config.coverage_fail_under);
    let report = unreached_core::check(&check.paths, &config)?;
    let shown: Vec<_> = report
        .findings
        .iter()
        .filter(|finding| finding.confidence >= minimum)
        .collect();
    output::write(&mut ctx.out, check.format, &report, &shown);
    let mut status = if shown.is_empty() { CLEAN } else { FOUND };
    if let Some(required) = fail_under {
        let decided = report.decided_percent();
        let verdict = if decided < required {
            status = FOUND;
            "below"
        } else {
            "meeting"
        };
        let _ = writeln!(
            ctx.err,
            "unreached: decided {decided:.1}% of {} definitions without guessing, {verdict} the required {required}%",
            report.definitions
        );
    }
    Ok(status)
}

fn run_explain(explain: &Explain, ctx: &mut Context) -> Result<i32, Error> {
    let (_, config) = config_for(&explain.paths)?;
    let explanations = unreached_core::explain(&explain.paths, &config, &explain.name)?;
    if explanations.is_empty() {
        let _ = writeln!(
            ctx.err,
            "unreached: nothing named `{}` in the checked files",
            explain.name
        );
        return Ok(FOUND);
    }
    for explanation in &explanations {
        let _ = output::write_explanation(&mut ctx.out, explanation);
    }
    Ok(CLEAN)
}

fn run_baseline(baseline: &Baseline, ctx: &mut Context) -> Result<i32, Error> {
    let (root, mut config) = config_for(&baseline.paths)?;
    let target = baseline
        .output
        .clone()
        .or_else(|| config.baseline.as_ref().map(|path| root.join(path)))
        .unwrap_or_else(|| root.join("unreached-baseline.json"));
    // Recording a baseline starts from every finding, not those an older baseline hides.
    config.baseline = None;
    let report = unreached_core::check(&baseline.paths, &config)?;
    std::fs::write(
        &target,
        unreached_core::baseline(&report.root, &report.findings),
    )
    .map_err(|error| Error(format!("{}: {error}", target.display())))?;
    let _ = writeln!(
        ctx.out,
        "Recorded {} findings in {}. To leave them out, run `unreached check --baseline {}`, or set `baseline` in [tool.unreached].",
        report.findings.len(),
        target.display(),
        target.display()
    );
    Ok(CLEAN)
}

/// Run the command line against the real process's standard output and error.
/// `args` includes the program name. Returns the exit status.
#[must_use]
pub fn main_with(args: &[String]) -> i32 {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    run(&args, &mut Context::from_process())
}

/// Like [`main_with`], but returns the exit status, standard output and standard error instead of writing them.
#[must_use]
pub fn run_captured(args: &[String]) -> (i32, String, String) {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let (mut context, out, err) = Context::captured();
    let status = run(&args, &mut context);
    (status, out.text(), err.text())
}
