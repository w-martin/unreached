//! What frameworks do with code the project itself never calls (see `catalogues/README.md`).

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const SOURCES: &[(&str, &str)] = &[
    ("alembic", include_str!("../catalogues/alembic.toml")),
    ("invoke", include_str!("../catalogues/invoke.toml")),
    ("kedro", include_str!("../catalogues/kedro.toml")),
    ("lightning", include_str!("../catalogues/lightning.toml")),
    ("sklearn", include_str!("../catalogues/sklearn.toml")),
    ("torch", include_str!("../catalogues/torch.toml")),
    ("celery", include_str!("../catalogues/celery.toml")),
    ("click", include_str!("../catalogues/click.toml")),
    ("fastapi", include_str!("../catalogues/fastapi.toml")),
    ("flask", include_str!("../catalogues/flask.toml")),
    ("nox", include_str!("../catalogues/nox.toml")),
    ("pandera", include_str!("../catalogues/pandera.toml")),
    ("pydantic", include_str!("../catalogues/pydantic.toml")),
    ("pytest", include_str!("../catalogues/pytest.toml")),
    ("pytest_bdd", include_str!("../catalogues/pytest_bdd.toml")),
    ("python", include_str!("../catalogues/python.toml")),
    ("sphinx", include_str!("../catalogues/sphinx.toml")),
    ("sqlalchemy", include_str!("../catalogues/sqlalchemy.toml")),
    ("stdlib", include_str!("../catalogues/stdlib.toml")),
    (
        "typedframes",
        include_str!("../catalogues/typedframes.toml"),
    ),
];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalogue {
    pub name: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub registers: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub registering_keywords: Vec<String>,
    #[serde(default)]
    pub registering_attributes: Vec<String>,
    #[serde(default)]
    pub conventions: Vec<Convention>,
    #[serde(default)]
    pub bases: Vec<Bases>,
}

/// Base classes whose subclasses' methods the framework calls: their hooks.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bases {
    /// The classes, by their last name.
    pub names: Vec<String>,
    /// Methods the framework calls, and nested classes it reads; `*` matches any characters, as in `on_*` or `*_step`.
    pub hooks: Vec<String>,
    /// The packages providing these bases, when not the catalogue's own `modules`.
    #[serde(default)]
    pub modules: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Convention {
    pub marker: String,
    pub modules: Vec<String>,
    #[serde(default)]
    pub names: Vec<String>,
}

impl Catalogue {
    /// Whether this catalogue applies in a file importing the top-level packages `imported`.
    pub fn applies(&self, imported: &std::collections::HashSet<String>) -> bool {
        self.modules.iter().any(|module| imported.contains(module))
    }
}

/// What a framework base class's subclasses get called on by the framework, for a base named `base` in a file
/// importing `imported`: `None` when none of `catalogues` knows the base.
pub fn hooks_of<'c>(
    catalogues: &[&'c Catalogue],
    base: &str,
    imported: &std::collections::HashSet<String>,
) -> Option<Vec<&'c str>> {
    let mut known = false;
    let mut hooks = Vec::new();
    for catalogue in catalogues {
        for bases in &catalogue.bases {
            let modules = if bases.modules.is_empty() {
                &catalogue.modules
            } else {
                &bases.modules
            };
            if bases.names.iter().any(|name| name == base)
                && modules.iter().any(|m| imported.contains(m))
            {
                known = true;
                hooks.extend(bases.hooks.iter().map(String::as_str));
            }
        }
    }
    known.then_some(hooks)
}

/// Whether `name` matches a hook pattern, where `*` matches any characters.
pub fn hook_matches(pattern: &str, name: &str) -> bool {
    segment_matches(pattern, name)
}

/// The built-in catalogues. They are compiled in and checked by the tests, so a parse failure is a bug.
pub fn builtin() -> &'static [Catalogue] {
    static CATALOGUES: OnceLock<Vec<Catalogue>> = OnceLock::new();
    CATALOGUES.get_or_init(|| {
        SOURCES
            .iter()
            .map(|(name, text)| {
                toml::from_str(text)
                    .unwrap_or_else(|error| panic!("catalogue {name} does not parse: {error}"))
            })
            .collect()
    })
}

/// Files a framework runs by convention: each with the module-level names it reads, and the framework.
#[derive(Debug, Default)]
pub struct ConventionRoots {
    pub files: Vec<(PathBuf, Vec<String>, String)>,
}

impl ConventionRoots {
    /// The names a framework reads from `path` by convention, and the framework, if it runs `path` at all.
    pub fn names_for(&self, path: &Path) -> Option<(&[String], &str)> {
        self.files
            .iter()
            .find(|(file, _, _)| file == path)
            .map(|(_, names, framework)| (names.as_slice(), framework.as_str()))
    }
}

/// `*` matches any characters within one path segment; nothing else is special.
fn segment_matches(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((prefix, rest)) => {
            let Some(remaining) = text.strip_prefix(prefix) else {
                return false;
            };
            (0..=remaining.len())
                .filter(|&i| remaining.is_char_boundary(i))
                .any(|i| segment_matches(rest, &remaining[i..]))
        }
    }
}

fn glob_matches(pattern: &str, relative: &Path) -> bool {
    let parts: Vec<String> = relative
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    let patterns: Vec<&str> = pattern.split('/').collect();
    patterns.len() == parts.len()
        && patterns
            .iter()
            .zip(&parts)
            .all(|(p, t)| segment_matches(p, t))
}

/// The files frameworks run by convention: `markers` are the project's files named like some convention's
/// marker, and `python` its Python files, both absolute.
pub fn convention_roots(
    catalogues: &[&Catalogue],
    markers: &[PathBuf],
    python: &[PathBuf],
) -> ConventionRoots {
    let mut roots = ConventionRoots::default();
    for catalogue in catalogues {
        for convention in &catalogue.conventions {
            let directories = markers
                .iter()
                .filter(|marker| {
                    marker
                        .file_name()
                        .is_some_and(|name| name == convention.marker.as_str())
                })
                .filter_map(|marker| marker.parent());
            for directory in directories {
                for file in python {
                    let Ok(relative) = file.strip_prefix(directory) else {
                        continue;
                    };
                    if convention
                        .modules
                        .iter()
                        .any(|pattern| glob_matches(pattern, relative))
                    {
                        match roots.files.iter_mut().find(|(known, _, _)| known == file) {
                            Some((_, names, _)) => names.extend(convention.names.iter().cloned()),
                            None => roots.files.push((
                                file.clone(),
                                convention.names.clone(),
                                catalogue.name.clone(),
                            )),
                        }
                    }
                }
            }
        }
    }
    roots
}

/// The built-in catalogues followed by `extra`, the project's own.
pub fn with_builtin(extra: &[Catalogue]) -> Vec<&Catalogue> {
    builtin().iter().chain(extra).collect()
}

/// The file names that mark a convention's directory.
pub fn marker_names<'c>(catalogues: &[&'c Catalogue]) -> Vec<&'c str> {
    catalogues
        .iter()
        .flat_map(|catalogue| &catalogue.conventions)
        .map(|convention| convention.marker.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_catalogue_parses_and_has_a_name() {
        assert_eq!(builtin().len(), SOURCES.len());
        assert!(builtin().iter().all(|catalogue| !catalogue.name.is_empty()));
    }

    #[test]
    fn a_star_matches_within_one_segment() {
        assert!(glob_matches(
            "versions/*.py",
            Path::new("versions/abc_init.py")
        ));
        assert!(glob_matches("env.py", Path::new("env.py")));
        assert!(!glob_matches(
            "versions/*.py",
            Path::new("versions/sub/abc.py")
        ));
        assert!(!glob_matches(
            "versions/*.py",
            Path::new("versions/abc.pyi")
        ));
    }

    #[test]
    fn alembic_runs_env_and_every_migration_next_to_its_template() {
        let markers = [PathBuf::from("/p/app/alembic/script.py.mako")];
        let python = [
            PathBuf::from("/p/app/alembic/env.py"),
            PathBuf::from("/p/app/alembic/versions/1_init.py"),
            PathBuf::from("/p/app/models.py"),
        ];

        let roots = convention_roots(&with_builtin(&[]), &markers, &python);

        assert!(roots
            .names_for(Path::new("/p/app/alembic/env.py"))
            .is_some());
        let (names, framework) = roots
            .names_for(Path::new("/p/app/alembic/versions/1_init.py"))
            .expect("a migration");
        assert_eq!(framework, "Alembic");
        assert!(names.contains(&"upgrade".to_owned()));
        assert!(roots.names_for(Path::new("/p/app/models.py")).is_none());
    }
}
