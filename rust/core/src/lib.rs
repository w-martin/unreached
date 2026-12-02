//! Pure-Rust core of unreached: finding the Python code that nothing reaches.

mod baseline;
mod catalogue;
mod collect;
mod config;
mod coverage;
mod dependencies;
mod discover;
mod finding;
mod graph;
mod index;
mod project;
mod source;

#[cfg(test)]
mod tests;

pub use config::{Config, Error, Mode};
pub use discover::python_files;
pub use finding::{Confidence, Finding, Rule};
pub use graph::{Explanation, Status, Step};

use catalogue::{Catalogue, ConventionRoots};
use index::FileIndex;
use rayon::prelude::*;
use ruff_notebook::NotebookIndex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The outcome of checking a set of paths.
#[derive(Debug, Default)]
pub struct Report {
    /// The project root: the directory holding `pyproject.toml`.
    pub root: PathBuf,
    /// How many Python files were read.
    pub files: usize,
    /// What was found, ordered by path, then position.
    pub findings: Vec<Finding>,
    /// Definitions and modules whose use was decided without guessing, of `definitions`.
    pub decided: usize,
    pub definitions: usize,
    /// Findings the baseline records, left out of `findings`.
    pub baselined: usize,
}

impl Report {
    /// The share of definitions decided without guessing, in percent; 100 with none.
    #[must_use]
    pub fn decided_percent(&self) -> f64 {
        if self.definitions == 0 {
            return 100.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let share = self.decided as f64 / self.definitions as f64;
        share * 100.0
    }
}

/// The project root for `paths`: the directory holding `pyproject.toml`, `setup.py` or `setup.cfg` above the
/// first path; else that path.
#[must_use]
pub fn root(paths: &[PathBuf]) -> PathBuf {
    project::root(paths)
}

/// The project, read and indexed.
struct Prepared {
    root: PathBuf,
    files: usize,
    unparsable: Vec<Finding>,
    indexes: Vec<FileIndex>,
    notebooks: HashMap<PathBuf, NotebookIndex>,
    entry_points: Vec<String>,
    config_words: Vec<String>,
    conventions: ConventionRoots,
}

fn prepare(
    paths: &[PathBuf],
    config: &Config,
    catalogues: &[&Catalogue],
) -> Result<Prepared, Error> {
    let root = project::root(paths);
    let excluded = config::Paths::new(&root, config)?;
    let files: Vec<PathBuf> = python_files(paths)
        .into_iter()
        .filter(|path| {
            std::fs::canonicalize(path).map_or(true, |absolute| !excluded.excluded(&absolute))
        })
        .collect();
    // Each file is parsed and indexed in one step, so only the files being worked on hold a syntax tree.
    let loaded: Vec<_> = files
        .par_iter()
        .map(|path| {
            source::load(path).map(|mut loaded| {
                let notebook = loaded.notebook.take();
                let index =
                    collect::collect(project::facts(path, &root), &loaded.text, &loaded.parsed);
                (index, notebook)
            })
        })
        .collect();
    let mut unparsable = Vec::new();
    let mut indexes = Vec::new();
    let mut notebooks = HashMap::new();
    for result in loaded {
        match result {
            Ok((index, notebook)) => {
                if let Some(notebook) = notebook {
                    notebooks.insert(index.facts.path.clone(), notebook);
                }
                indexes.push(index);
            }
            Err(finding) => unparsable.push(finding),
        }
    }
    let absolute: Vec<PathBuf> = indexes
        .iter()
        .map(|index| index.facts.absolute.clone())
        .collect();
    let conventions = catalogue::convention_roots(
        catalogues,
        &project::convention_markers(&root, catalogues),
        &absolute,
    );
    Ok(Prepared {
        entry_points: project::declared_entry_points(&root),
        config_words: project::config_words(
            &root,
            &[&config.baseline, &config.coverage]
                .into_iter()
                .flatten()
                .map(|path| root.join(path))
                .collect::<Vec<_>>(),
        ),
        files: files.len(),
        root,
        unparsable,
        indexes,
        notebooks,
        conventions,
    })
}

impl Prepared {
    fn inputs<'i>(
        &'i self,
        config: &'i Config,
        catalogues: &'i [&'i Catalogue],
    ) -> graph::Inputs<'i> {
        graph::Inputs {
            entry_points: &self.entry_points,
            config_words: &self.config_words,
            conventions: &self.conventions,
            roots: &config.roots,
            mode: config.mode,
            catalogues,
        }
    }
}

/// Check every Python file under `paths`, as one project configured by `config`.
///
/// # Errors
/// When `config` has an invalid pattern, or its coverage data or baseline cannot be used.
pub fn check(paths: &[PathBuf], config: &Config) -> Result<Report, Error> {
    let catalogues = catalogue::with_builtin(&config.catalogues);
    let prepared = prepare(paths, config, &catalogues)?;
    let root = &prepared.root;
    let coverage = config
        .coverage
        .as_ref()
        .map(|path| coverage::Coverage::load(&root.join(path), root))
        .transpose()?;
    let analysis = graph::analyse(&prepared.indexes, &prepared.inputs(config, &catalogues));
    let mut findings = prepared.unparsable.clone();
    findings.extend(analysis.findings);
    let absolute: Vec<PathBuf> = prepared
        .indexes
        .iter()
        .map(|index| index.facts.absolute.clone())
        .collect();
    let mut imported: HashSet<String> = prepared
        .indexes
        .iter()
        .flat_map(|index| index.imported.iter().cloned())
        .collect();
    imported.extend(imports_outside(root, &absolute));
    let active = std::env::var_os("VIRTUAL_ENV").map(PathBuf::from);
    findings.extend(dependencies::findings(
        root,
        &imported,
        &prepared.config_words,
        &dependencies::installed(root, active.as_deref()),
    ));
    if let Some(coverage) = &coverage {
        coverage.apply(&mut findings, &prepared.indexes);
    }
    for finding in &mut findings {
        if let Some(index) = prepared.notebooks.get(&finding.path) {
            if finding.cell.is_none() {
                source::place_in_cell(finding, index);
            }
        }
    }
    let per_file = config::Paths::new(root, config)?;
    findings.retain(|finding| {
        let absolute =
            std::fs::canonicalize(&finding.path).unwrap_or_else(|_| finding.path.clone());
        config.selects(finding.rule.code()) && !per_file.ignores(finding, &absolute)
    });
    let baselined = match &config.baseline {
        Some(path) => baseline::apply(&root.join(path), root, &mut findings)?,
        None => 0,
    };
    findings.sort_by(|a, b| {
        (&a.path, a.cell, a.line, a.column).cmp(&(&b.path, b.cell, b.line, b.column))
    });
    Ok(Report {
        root: prepared.root.clone(),
        files: prepared.files,
        findings,
        decided: analysis.decided,
        definitions: analysis.definitions,
        baselined,
    })
}

/// Why each module or definition `query` names is used, or is not.
///
/// # Errors
/// When `config` has an invalid pattern.
pub fn explain(paths: &[PathBuf], config: &Config, query: &str) -> Result<Vec<Explanation>, Error> {
    let catalogues = catalogue::with_builtin(&config.catalogues);
    let prepared = prepare(paths, config, &catalogues)?;
    Ok(graph::explain(
        &prepared.indexes,
        &prepared.inputs(config, &catalogues),
        query,
    ))
}

/// The baseline document recording `findings` of the project at `root`, for `Config::baseline`.
#[must_use]
pub fn baseline(root: &Path, findings: &[Finding]) -> String {
    baseline::render(root, findings.iter())
}

/// The top-level modules imported by the project's Python files that were not checked: a dependency is
/// declared for the whole project, so it is used if anything in the project imports it.
fn imports_outside(root: &Path, checked: &[PathBuf]) -> HashSet<String> {
    let declares = std::fs::read_to_string(root.join("pyproject.toml"))
        .is_ok_and(|text| !dependencies::declared(&text).is_empty());
    if !declares {
        return HashSet::new();
    }
    let checked: HashSet<&PathBuf> = checked.iter().collect();
    python_files(&[root.to_path_buf()])
        .par_iter()
        .filter(|path| {
            std::fs::canonicalize(path).map_or(true, |absolute| !checked.contains(&absolute))
        })
        .filter_map(|path| {
            let loaded = source::load(path).ok()?;
            Some(
                collect::collect(project::facts(path, root), &loaded.text, &loaded.parsed).imported,
            )
        })
        .reduce(HashSet::new, |mut all, imported| {
            all.extend(imported);
            all
        })
}
