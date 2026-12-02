//! coverage.py's record of what ran, as supporting evidence: it never makes code used, but a function the
//! analysis finds unused that ran shows the analysis missed a caller, and one that never ran is confirmed.

use crate::config::Error;
use crate::finding::{Confidence, Finding, Rule};
use crate::index::FileIndex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Deserialize)]
struct Report {
    files: HashMap<String, Measured>,
}

#[derive(Deserialize)]
struct Measured {
    executed_lines: Vec<usize>,
}

/// The lines that ran, by file.
#[derive(Debug, Default)]
pub struct Coverage {
    executed: HashMap<PathBuf, HashSet<usize>>,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

impl Coverage {
    /// Read `coverage json` output at `path`. Relative file names resolve against the report's directory,
    /// then `root`.
    ///
    /// # Errors
    /// When the report cannot be read, or a measured source file changed after the run it records: its lines
    /// no longer say what ran.
    pub fn load(path: &Path, root: &Path) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| Error(format!("coverage data {}: {error}", path.display())))?;
        let report: Report = serde_json::from_str(&text).map_err(|error| {
            Error(format!(
                "coverage data {}: not a `coverage json` report: {error}",
                path.display()
            ))
        })?;
        let directory = path.parent().unwrap_or(Path::new("."));
        // The data file is written when the run ends; the JSON report may be made from it later.
        let measured_at = [Some(path.to_path_buf()), Some(directory.join(".coverage"))]
            .into_iter()
            .flatten()
            .filter_map(|candidate| modified(&candidate))
            .min();
        let mut executed = HashMap::new();
        let mut stale = Vec::new();
        for (name, measured) in report.files {
            let named = Path::new(&name);
            let Some(source) = [directory.join(named), root.join(named)]
                .into_iter()
                .find_map(|candidate| std::fs::canonicalize(candidate).ok())
            else {
                continue;
            };
            if let (Some(measured_at), Some(changed)) = (measured_at, modified(&source)) {
                if changed > measured_at {
                    stale.push(source.clone());
                }
            }
            executed.insert(source, measured.executed_lines.into_iter().collect());
        }
        stale.sort();
        if let Some(first) = stale.first() {
            return Err(Error(format!(
                "coverage data {} is older than {}{}: run the tests again, or leave out --coverage",
                path.display(),
                first.display(),
                if stale.len() > 1 {
                    format!(" and {} other files", stale.len() - 1)
                } else {
                    String::new()
                }
            )));
        }
        Ok(Self { executed })
    }

    /// Mark each unused function or method in `files` with whether it ran. One that ran is only for review:
    /// something calls it that the analysis does not see.
    pub fn apply(&self, findings: &mut [Finding], files: &[FileIndex]) {
        let by_path: HashMap<&Path, &FileIndex> = files
            .iter()
            .map(|file| (file.facts.path.as_path(), file))
            .collect();
        for finding in findings {
            let callable = matches!(
                finding.rule,
                Rule::UnusedFunction
                    | Rule::UnusedMethod
                    | Rule::UnusedProperty
                    | Rule::UnusedProtocolMember
            );
            if !callable || finding.cell.is_some() {
                continue;
            }
            let Some(file) = by_path.get(finding.path.as_path()) else {
                continue;
            };
            let Some(lines) = self.executed.get(&file.facts.absolute) else {
                continue;
            };
            let body = file
                .defs
                .iter()
                .find(|def| def.line == finding.line && Some(&def.name) == finding.name.as_ref())
                .and_then(|def| def.body_lines);
            let Some((first, last)) = body else {
                continue;
            };
            let ran = (first..=last).any(|line| lines.contains(&line));
            finding.ran = Some(ran);
            if ran {
                finding.confidence = Confidence::Review;
            }
        }
    }
}
