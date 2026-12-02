use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use unreached_core::Confidence;

/// Find Python code that nothing reaches.
#[derive(Clone, Debug, Parser)]
#[command(name = "unreached", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Debug, Subcommand)]
pub enum Command {
    /// Report the code under PATHS that nothing reaches. Exits 1 when anything is reported.
    Check(Check),
    /// Show why NAME is used: the path to it from something that runs. Or, when it is not, what refers to it.
    Explain(Explain),
    /// Record the current findings, so `check` reports only new ones.
    Baseline(Baseline),
}

#[derive(Clone, Debug, Args)]
pub struct Check {
    /// Files and directories to check.
    #[arg(default_value = ".")]
    pub paths: Vec<PathBuf>,

    /// How to write the findings.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    pub format: Format,

    /// Report findings at this confidence or above [default: high, or `min-confidence` in [tool.unreached]].
    #[arg(long, value_enum)]
    pub min_confidence: Option<MinConfidence>,

    /// Report only these rules: codes, or prefixes such as UR00. Replaces `select` in [tool.unreached].
    #[arg(long, value_delimiter = ',')]
    pub select: Option<Vec<String>>,

    /// Never report these rules: codes or prefixes, added to `ignore` in [tool.unreached].
    #[arg(long, value_delimiter = ',')]
    pub ignore: Vec<String>,

    /// Leave out the findings this file records (written by `unreached baseline`).
    #[arg(long)]
    pub baseline: Option<PathBuf>,

    /// coverage.py's JSON report (`coverage json`): marks each unused function with whether it ran.
    #[arg(long)]
    pub coverage: Option<PathBuf>,

    /// Fail when less than this percentage of definitions could be decided without guessing: the analysis's
    /// coverage of the project, not test coverage.
    #[arg(long, value_name = "PERCENT")]
    pub coverage_fail_under: Option<f64>,
}

#[derive(Clone, Debug, Args)]
pub struct Explain {
    /// A dotted name (`pkg.module.Class.method`, or `pkg.module:Class.method`), or a bare name to explain
    /// every definition so named.
    pub name: String,

    /// Files and directories making up the project.
    #[arg(default_value = ".")]
    pub paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, Args)]
pub struct Baseline {
    /// Files and directories to check.
    #[arg(default_value = ".")]
    pub paths: Vec<PathBuf>,

    /// Where to write it [default: `baseline` in [tool.unreached], else unreached-baseline.json in the
    /// project root].
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// One line per finding, `path:line:column: CODE message`, then a summary.
    Text,
    /// One JSON document.
    Json,
    /// GitHub Actions annotations, one per finding.
    Github,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum MinConfidence {
    /// Everything, including findings that need a person to confirm them.
    Review,
    /// Only findings the analysis is sure of.
    High,
}

impl From<MinConfidence> for Confidence {
    fn from(value: MinConfidence) -> Self {
        match value {
            MinConfidence::Review => Self::Review,
            MinConfidence::High => Self::High,
        }
    }
}
