use crate::args::Format;
use serde::Serialize;
use std::io::Write;
use std::path::Path;
use unreached_core::{Confidence, Explanation, Finding, Report, Rule, Status, Step};

/// The JSON document's shape. Paths are written with `/` on every platform, so reports compare across machines.
#[derive(Serialize)]
struct JsonReport<'a> {
    version: &'static str,
    files: usize,
    /// Definitions and modules whose use was decided without guessing, of `definitions`.
    decided: usize,
    definitions: usize,
    baselined: usize,
    findings: Vec<JsonFinding<'a>>,
}

#[derive(Serialize)]
struct JsonFinding<'a> {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cell: Option<usize>,
    line: usize,
    column: usize,
    code: &'static str,
    rule: Rule,
    name: Option<&'a str>,
    message: &'a str,
    confidence: Confidence,
    #[serde(skip_serializing_if = "Option::is_none")]
    ran: Option<bool>,
}

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `path:line:column`, or `path:cell N:line:column` in a notebook, as ruff writes it.
fn location(finding: &Finding) -> String {
    let path = slashed(&finding.path);
    match finding.cell {
        Some(cell) => format!("{path}:cell {cell}:{}:{}", finding.line, finding.column),
        None => format!("{path}:{}:{}", finding.line, finding.column),
    }
}

/// The message, with what coverage data says about it.
fn message(finding: &Finding) -> String {
    match finding.ran {
        Some(true) => format!(
            "{}; but it ran under coverage, so something calls it that the analysis does not see",
            finding.message
        ),
        Some(false) => format!("{}, and it never ran under coverage", finding.message),
        None => finding.message.clone(),
    }
}

/// Write `shown`, the findings of `report` to report, in `format`. A failed write (a closed pipe) is not an
/// error.
pub fn write(sink: &mut dyn Write, format: Format, report: &Report, shown: &[&Finding]) {
    let _ = match format {
        Format::Text => write_text(sink, report, shown),
        Format::Json => write_json(sink, report, shown),
        Format::Github => write_github(sink, shown),
    };
}

fn write_text(sink: &mut dyn Write, report: &Report, shown: &[&Finding]) -> std::io::Result<()> {
    for finding in shown {
        writeln!(
            sink,
            "{}: {} {}",
            location(finding),
            finding.rule.code(),
            message(finding)
        )?;
    }
    let files = report.files;
    let files_word = if files == 1 { "file" } else { "files" };
    let found = match shown.len() {
        0 => "nothing unreached".to_owned(),
        1 => "1 finding".to_owned(),
        count => format!("{count} findings"),
    };
    let baselined = match report.baselined {
        0 => String::new(),
        count => format!(" ({count} in the baseline left out)"),
    };
    writeln!(sink, "Checked {files} {files_word}: {found}{baselined}.")
}

fn write_json(sink: &mut dyn Write, report: &Report, shown: &[&Finding]) -> std::io::Result<()> {
    let document = JsonReport {
        version: env!("CARGO_PKG_VERSION"),
        files: report.files,
        decided: report.decided,
        definitions: report.definitions,
        baselined: report.baselined,
        findings: shown
            .iter()
            .map(|finding| JsonFinding {
                path: slashed(&finding.path),
                cell: finding.cell,
                line: finding.line,
                column: finding.column,
                code: finding.rule.code(),
                rule: finding.rule,
                name: finding.name.as_deref(),
                message: &finding.message,
                confidence: finding.confidence,
                ran: finding.ran,
            })
            .collect(),
    };
    serde_json::to_writer_pretty(&mut *sink, &document).map_err(std::io::Error::other)?;
    writeln!(sink)
}

/// GitHub's workflow commands escape `%`, carriage returns and newlines in messages, and `,` and `:` too in
/// properties.
fn escaped(text: &str, property: bool) -> String {
    let mut out = text
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    if property {
        out = out.replace(',', "%2C").replace(':', "%3A");
    }
    out
}

fn write_github(sink: &mut dyn Write, shown: &[&Finding]) -> std::io::Result<()> {
    for finding in shown {
        let level = match finding.confidence {
            Confidence::High => "error",
            Confidence::Review => "warning",
        };
        // GitHub cannot point into a notebook's cell, so the cell goes in the title.
        let (line, title) = match finding.cell {
            Some(cell) => (
                1,
                format!(
                    "unreached {} (cell {cell}, line {})",
                    finding.rule.code(),
                    finding.line
                ),
            ),
            None => (finding.line, format!("unreached {}", finding.rule.code())),
        };
        writeln!(
            sink,
            "::{level} file={},line={line},col={},title={}::{}",
            escaped(&slashed(&finding.path), true),
            if finding.cell.is_some() {
                1
            } else {
                finding.column
            },
            escaped(&title, true),
            escaped(&message(finding), false)
        )?;
    }
    Ok(())
}

fn place(step: &Step) -> String {
    format!("{}:{}", slashed(&step.path), step.line)
}

/// Write why `explanation`'s target is used, or is not.
pub fn write_explanation(sink: &mut dyn Write, explanation: &Explanation) -> std::io::Result<()> {
    let target = &explanation.target;
    let verdict = match explanation.status {
        Status::Used => "is used",
        Status::Review => {
            "may be unused: it is reached only by name, through a decorator, a string or getattr"
        }
        Status::Unused => "is unused: nothing that runs reaches it",
    };
    writeln!(sink, "`{}` ({}) {verdict}.", target.name, place(target))?;
    if let (Some(first), Some(root)) = (explanation.path.first(), &explanation.root) {
        writeln!(sink, "  {}  {}  [{root}]", place(first), first.name)?;
        for step in &explanation.path[1..] {
            let how = if step.weak { "  (by name)" } else { "" };
            writeln!(sink, "  {}  -> {}{how}", place(step), step.name)?;
        }
    }
    if !explanation.users.is_empty() {
        writeln!(sink, "  Referred to only by:")?;
        for user in &explanation.users {
            let state = match user.status {
                Status::Used => "",
                Status::Review => ", itself only reached by name",
                Status::Unused => ", itself unused",
            };
            let how = if user.weak { " by name" } else { "" };
            writeln!(sink, "  {}  {}{how}{state}", place(user), user.name)?;
        }
    }
    writeln!(sink)
}
