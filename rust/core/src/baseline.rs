//! Findings an existing project accepts for now, so a check fails only on new ones.
//!
//! A finding is recorded by its file (relative to the project root), rule and name, not its line, so edits
//! elsewhere in the file do not bring it back; repeats are counted.

use crate::config::Error;
use crate::finding::Finding;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    findings: Vec<Entry>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    path: String,
    code: String,
    name: String,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    count: usize,
}

const fn one() -> usize {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_one(count: &usize) -> bool {
    *count == 1
}

type Key = (String, String, String);

fn key(root: &Path, finding: &Finding) -> Key {
    let absolute = std::fs::canonicalize(&finding.path).unwrap_or_else(|_| finding.path.clone());
    let path = absolute
        .strip_prefix(root)
        .unwrap_or(&absolute)
        .to_string_lossy()
        .replace('\\', "/");
    (
        path,
        finding.rule.code().to_owned(),
        finding
            .name
            .clone()
            .unwrap_or_else(|| finding.message.clone()),
    )
}

fn counts<'f>(root: &Path, findings: impl Iterator<Item = &'f Finding>) -> BTreeMap<Key, usize> {
    let mut counts = BTreeMap::new();
    for finding in findings {
        *counts.entry(key(root, finding)).or_default() += 1;
    }
    counts
}

/// The baseline document recording `findings` of the project at `root`.
#[must_use]
pub fn render<'f>(root: &Path, findings: impl Iterator<Item = &'f Finding>) -> String {
    let document = Document {
        version: VERSION,
        findings: counts(root, findings)
            .into_iter()
            .map(|((path, code, name), count)| Entry {
                path,
                code,
                name,
                count,
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&document).unwrap_or_default();
    text.push('\n');
    text
}

/// Drop from `findings` those the baseline at `path` records, returning how many were dropped.
///
/// # Errors
/// When the baseline cannot be read or is not one `unreached baseline` wrote.
pub fn apply(path: &Path, root: &Path, findings: &mut Vec<Finding>) -> Result<usize, Error> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| Error(format!("baseline {}: {error}", path.display())))?;
    let document: Document = serde_json::from_str(&text)
        .map_err(|error| Error(format!("baseline {}: {error}", path.display())))?;
    if document.version != VERSION {
        return Err(Error(format!(
            "baseline {}: version {} is not {VERSION}; write it again with `unreached baseline`",
            path.display(),
            document.version
        )));
    }
    let mut remaining: BTreeMap<Key, usize> = document
        .findings
        .into_iter()
        .map(|entry| ((entry.path, entry.code, entry.name), entry.count))
        .collect();
    let before = findings.len();
    findings.retain(|finding| match remaining.get_mut(&key(root, finding)) {
        Some(count) if *count > 0 => {
            *count -= 1;
            false
        }
        _ => true,
    });
    Ok(before - findings.len())
}
