//! The project's `[tool.unreached]` settings, read from its `pyproject.toml`.

use crate::catalogue::Catalogue;
use crate::finding::{Confidence, Finding};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// A problem with the configuration or the data given, which stops the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Whether the project is run (an application: only what its roots reach is used) or imported (a library:
/// its public names are used by its importers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// An application if it declares any root (scripts, `__main__`, tests, ...), else a library.
    #[default]
    Auto,
    App,
    Library,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Config {
    /// Rule codes, or code prefixes such as `UR00`, to report. Empty: every rule.
    #[serde(default)]
    pub select: Vec<String>,
    /// Rule codes, or prefixes, never to report.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Files not analysed at all, in `.gitignore` syntax relative to the project root.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Rules not reported in some files: `.gitignore`-style pattern to codes or prefixes.
    #[serde(default)]
    pub per_file_ignores: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub mode: Mode,
    /// Extra roots, as `module:attribute` or dotted names, for code run in ways the analysis cannot see.
    #[serde(default)]
    pub roots: Vec<String>,
    pub min_confidence: Option<Confidence>,
    /// Findings recorded by `unreached baseline`, not reported again. Relative to the project root.
    pub baseline: Option<PathBuf>,
    /// The least share, in percent, of definitions whose use must be decided without guessing.
    pub coverage_fail_under: Option<f64>,
    /// coverage.py's JSON report (`coverage json`), relative to the project root.
    pub coverage: Option<PathBuf>,
    /// The project's own framework catalogues, in the built-in catalogues' format.
    #[serde(default)]
    pub catalogues: Vec<Catalogue>,
}

impl Config {
    /// `[tool.unreached]` from `root`'s `pyproject.toml`; the defaults when there is none.
    ///
    /// # Errors
    /// When `pyproject.toml` does not parse, or `[tool.unreached]` has an unknown key or a wrong value.
    pub fn load(root: &Path) -> Result<Self, Error> {
        let path = root.join("pyproject.toml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(Self::default());
        };
        let document: toml::Table = text
            .parse()
            .map_err(|error| Error(format!("{}: {error}", path.display())))?;
        let Some(section) = document.get("tool").and_then(|tool| tool.get("unreached")) else {
            return Ok(Self::default());
        };
        section
            .clone()
            .try_into()
            .map_err(|error| Error(format!("{} [tool.unreached]: {error}", path.display())))
    }

    /// Whether a finding with `code` is reported anywhere.
    #[must_use]
    pub fn selects(&self, code: &str) -> bool {
        (self.select.is_empty() || self.select.iter().any(|s| code.starts_with(s.as_str())))
            && !self.ignore.iter().any(|s| code.starts_with(s.as_str()))
    }
}

fn patterns(root: &Path, globs: &[String]) -> Result<Gitignore, Error> {
    let mut builder = GitignoreBuilder::new(root);
    for glob in globs {
        builder
            .add_line(None, glob)
            .map_err(|error| Error(format!("[tool.unreached] pattern `{glob}`: {error}")))?;
    }
    builder
        .build()
        .map_err(|error| Error(format!("[tool.unreached]: {error}")))
}

/// `exclude` and `per-file-ignores`, compiled against the project root.
pub struct Paths {
    exclude: Gitignore,
    per_file: Vec<(Gitignore, Vec<String>)>,
}

impl Paths {
    /// # Errors
    /// When a pattern is not valid `.gitignore` syntax.
    pub fn new(root: &Path, config: &Config) -> Result<Self, Error> {
        Ok(Self {
            exclude: patterns(root, &config.exclude)?,
            per_file: config
                .per_file_ignores
                .iter()
                .map(|(glob, codes)| {
                    Ok((patterns(root, std::slice::from_ref(glob))?, codes.clone()))
                })
                .collect::<Result<_, Error>>()?,
        })
    }

    fn matches(patterns: &Gitignore, absolute: &Path) -> bool {
        absolute.starts_with(patterns.path())
            && patterns
                .matched_path_or_any_parents(absolute, false)
                .is_ignore()
    }

    #[must_use]
    pub fn excluded(&self, absolute: &Path) -> bool {
        Self::matches(&self.exclude, absolute)
    }

    /// Whether `per-file-ignores` drops `finding`, whose file is at `absolute`.
    #[must_use]
    pub fn ignores(&self, finding: &Finding, absolute: &Path) -> bool {
        let code = finding.rule.code();
        self.per_file.iter().any(|(patterns, codes)| {
            Self::matches(patterns, absolute) && codes.iter().any(|c| code.starts_with(c.as_str()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn loaded(section: &str) -> Result<Config, Error> {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            dir.path().join("pyproject.toml"),
            format!("[project]\nname = \"demo\"\n\n[tool.unreached]\n{section}"),
        )
        .expect("write pyproject");
        Config::load(dir.path())
    }

    #[test]
    fn settings_are_read_from_tool_unreached() {
        let config = loaded(
            "select = [\"UR00\"]\nignore = [\"UR009\"]\nmode = \"library\"\nmin-confidence = \"review\"\nroots = [\"app.jobs:nightly\"]\n[tool.unreached.per-file-ignores]\n\"tests/**\" = [\"UR007\"]\n",
        )
        .expect("valid settings");

        assert_eq!(config.mode, Mode::Library);
        assert_eq!(config.min_confidence, Some(Confidence::Review));
        assert!(config.selects("UR001"));
        assert!(!config.selects("UR009"));
        assert!(!config.selects("UR013"));
        assert_eq!(config.per_file_ignores["tests/**"], ["UR007"]);
    }

    #[test]
    fn an_unknown_key_is_an_error_naming_it() {
        let error = loaded("selct = [\"UR001\"]\n").expect_err("a typo is an error");

        assert!(error.0.contains("selct"), "{error}");
    }

    #[test]
    fn no_section_means_the_defaults() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            dir.path().join("pyproject.toml"),
            "[project]\nname = \"demo\"\n",
        )
        .expect("write");

        let config = Config::load(dir.path()).expect("defaults");

        assert!(config.selects("UR013"));
        assert_eq!(config.mode, Mode::Auto);
    }

    #[test]
    fn exclusions_and_per_file_ignores_use_gitignore_patterns() {
        let root = Path::new("/p");
        let config = Config {
            exclude: vec!["generated/".to_owned(), "*_pb2.py".to_owned()],
            ..Config::default()
        };

        let paths = Paths::new(root, &config).expect("valid patterns");

        assert!(paths.excluded(Path::new("/p/generated/models.py")));
        assert!(paths.excluded(Path::new("/p/src/api/user_pb2.py")));
        assert!(!paths.excluded(Path::new("/p/src/api/user.py")));
        assert!(!paths.excluded(Path::new("/elsewhere/generated/models.py")));
    }
}
