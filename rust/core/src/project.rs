//! What the project is: its root, each file's module names, and the roots it declares outside Python code.

use crate::index::FileFacts;
use ignore::WalkBuilder;
use std::path::{Path, PathBuf};

/// Config files whose text may name Python objects: Hydra's `_target_`, entry points, plugin lists.
const CONFIG_EXTENSIONS: &[&str] = &["yaml", "yml", "toml", "json", "cfg", "ini"];
/// Larger config files are data, not configuration.
const CONFIG_MAX_BYTES: u64 = 1_000_000;

/// What marks a project's directory.
const PROJECT_MARKERS: &[&str] = &["pyproject.toml", "setup.py", "setup.cfg"];
/// The extension of a project template's files (Copier's default): what they are named before it is rendered.
const TEMPLATE_EXTENSION: &str = "jinja";

/// The directory holding the project's `pyproject.toml` (or `setup.py`/`setup.cfg`), found by walking up from
/// the first checked path; failing that, the checked directory itself.
#[must_use]
pub fn root(paths: &[PathBuf]) -> PathBuf {
    let start = paths.first().cloned().unwrap_or_else(|| PathBuf::from("."));
    let start = std::fs::canonicalize(&start).unwrap_or(start);
    let start = if start.is_file() {
        start.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        start
    };
    start
        .ancestors()
        .find(|dir| {
            PROJECT_MARKERS
                .iter()
                .any(|marker| dir.join(marker).is_file())
        })
        .map_or(start.clone(), Path::to_path_buf)
}

/// The directory of the project `absolute` belongs to: the nearest one nested in `root`, such as a monorepo's
/// package or a project template, else `root`.
fn nearest(absolute: &Path, root: &Path) -> PathBuf {
    absolute
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(root) && *dir != root)
        .find(|dir| {
            PROJECT_MARKERS.iter().any(|marker| {
                dir.join(marker).is_file()
                    || dir.join(format!("{marker}.{TEMPLATE_EXTENSION}")).is_file()
            })
        })
        .unwrap_or(root)
        .to_path_buf()
}

fn dotted(relative: &Path) -> Option<String> {
    let mut parts: Vec<String> = relative
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    let last = parts.pop()?;
    let stem = last
        .strip_suffix(".pyi")
        .or_else(|| last.strip_suffix(".py"))?;
    if stem != "__init__" {
        parts.push(stem.to_owned());
    }
    let valid = !parts.is_empty()
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_'));
    valid.then(|| parts.join("."))
}

/// What is known about `path` from its location: the module names it can be imported as and its role.
#[must_use]
pub fn facts(path: &Path, root: &Path) -> FileFacts {
    let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let file_name = absolute
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Walk up while the directory is a package: the first directory that is not one is where imports start.
    let mut base = absolute.parent().map(Path::to_path_buf).unwrap_or_default();
    while base.join("__init__.py").is_file() && base.parent().is_some() {
        base = base.parent().map(Path::to_path_buf).unwrap_or_default();
    }
    let primary = absolute
        .strip_prefix(&base)
        .ok()
        .and_then(dotted)
        .unwrap_or_else(|| file_name.trim_end_matches(".py").to_owned());
    let mut names = vec![primary.clone()];
    let project = nearest(&absolute, root);
    for start in [
        project.clone(),
        project.join("src"),
        root.to_path_buf(),
        root.join("src"),
    ] {
        if let Some(name) = absolute.strip_prefix(&start).ok().and_then(dotted) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    let is_notebook = crate::source::is_notebook(&absolute);
    if is_notebook {
        return FileFacts {
            path: path.to_path_buf(),
            absolute: absolute.clone(),
            primary: file_name,
            project,
            names: Vec::new(),
            is_package: false,
            is_stub: false,
            is_test: false,
            is_main: false,
            is_notebook,
        };
    }
    let stem = file_name.trim_end_matches(".pyi").trim_end_matches(".py");
    FileFacts {
        path: path.to_path_buf(),
        absolute: absolute.clone(),
        primary,
        project,
        names,
        is_package: stem == "__init__",
        is_stub: file_name.ends_with(".pyi"),
        is_test: stem.starts_with("test_") || stem.ends_with("_test") || stem == "conftest",
        is_main: stem == "__main__",
        is_notebook,
    }
}

/// `module:attribute` references the project's `pyproject.toml` declares: scripts and entry points.
#[must_use]
pub fn declared_entry_points(root: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join("pyproject.toml")) else {
        return Vec::new();
    };
    let Ok(document) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut take = |table: Option<&toml::Value>| {
        if let Some(table) = table.and_then(toml::Value::as_table) {
            found.extend(
                table
                    .values()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned),
            );
        }
    };
    let project = document.get("project");
    take(project.and_then(|p| p.get("scripts")));
    take(project.and_then(|p| p.get("gui-scripts")));
    if let Some(groups) = project
        .and_then(|p| p.get("entry-points"))
        .and_then(toml::Value::as_table)
    {
        for group in groups.values() {
            take(Some(group));
        }
    }
    take(
        document
            .get("tool")
            .and_then(|t| t.get("poetry"))
            .and_then(|p| p.get("scripts")),
    );
    // `module:attr [extra]`: only the reference.
    found
        .into_iter()
        .filter_map(|reference| reference.split_whitespace().next().map(str::to_owned))
        .collect()
}

fn project_files(root: &Path) -> impl Iterator<Item = ignore::DirEntry> {
    WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| entry.depth() == 0 || !crate::discover::is_skipped(entry))
        .build()
        .filter_map(Result::ok)
}

/// The project's files that mark a framework's conventional directory, such as Alembic's `script.py.mako`.
#[must_use]
pub fn convention_markers(
    root: &Path,
    catalogues: &[&crate::catalogue::Catalogue],
) -> Vec<PathBuf> {
    let names = crate::catalogue::marker_names(catalogues);
    project_files(root)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| names.contains(&name))
        })
        .filter_map(|entry| std::fs::canonicalize(entry.path()).ok())
        .collect()
}

/// Reports written about the project, not configuration: their names would keep alive what they report.
const REPORT_NAMES: &[&str] = &["unreached-baseline.json", "coverage.json"];

/// Every word in the project's config files that could name a Python object: identifiers and dotted paths.
/// `reports` are files to leave out, such as the configured baseline and coverage data.
#[must_use]
pub fn config_words(root: &Path, reports: &[PathBuf]) -> Vec<String> {
    let reports: Vec<PathBuf> = reports
        .iter()
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .collect();
    let mut words = Vec::new();
    for entry in project_files(root) {
        let path = entry.path();
        let is_report = entry
            .file_name()
            .to_str()
            .is_some_and(|name| REPORT_NAMES.contains(&name))
            || std::fs::canonicalize(path).is_ok_and(|absolute| reports.contains(&absolute));
        if is_report {
            continue;
        }
        // A template's Python cannot be parsed until it is rendered, so it only names what it uses.
        let is_template = path.extension().is_some_and(|e| e == TEMPLATE_EXTENSION);
        let rendered = if is_template {
            path.with_extension("")
        } else {
            path.to_path_buf()
        };
        let is_config = rendered.extension().is_some_and(|extension| {
            CONFIG_EXTENSIONS.iter().any(|known| extension == *known)
                || (is_template && extension == "py")
        });
        let small = entry
            .metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() <= CONFIG_MAX_BYTES);
        if !(is_config && small) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            words.extend(
                text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.' || c == ':'))
                    .map(|word| word.trim_matches(|c| c == '.' || c == ':'))
                    .filter(|word| {
                        word.chars()
                            .next()
                            .is_some_and(|c| c.is_alphabetic() || c == '_')
                    })
                    .map(str::to_owned),
            );
        }
    }
    words.sort();
    words.dedup();
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(root: &Path, relative: &str, text: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("has a parent")).expect("create directories");
        fs::write(&path, text).expect("write");
        path
    }

    #[test]
    fn a_package_module_is_named_from_above_its_top_package() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        touch(&root, "pyproject.toml", "");
        touch(&root, "src/pkg/__init__.py", "");
        let module = touch(&root, "src/pkg/sub/mod.py", "");
        touch(&root, "src/pkg/sub/__init__.py", "");

        let facts = facts(&module, &root);

        assert_eq!(facts.primary, "pkg.sub.mod");
        assert_eq!(facts.names, ["pkg.sub.mod", "src.pkg.sub.mod"]);
    }

    #[test]
    fn a_package_named_src_keeps_its_name() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        touch(&root, "src/__init__.py", "");
        let module = touch(&root, "src/train.py", "");

        assert_eq!(facts(&module, &root).primary, "src.train");
    }

    #[test]
    fn test_files_and_packages_are_recognised() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        let test = touch(&root, "tests/test_api.py", "");
        let conftest = touch(&root, "tests/conftest.py", "");
        let init = touch(&root, "pkg/__init__.py", "");

        assert!(facts(&test, &root).is_test);
        assert!(facts(&conftest, &root).is_test);
        let package = facts(&init, &root);
        assert!(package.is_package);
        assert_eq!(package.primary, "pkg");
    }

    #[test]
    fn root_is_where_pyproject_is() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("canonical");
        touch(&root, "pyproject.toml", "");
        touch(&root, "src/pkg/__init__.py", "");

        assert_eq!(super::root(&[root.join("src")]), root);
    }

    #[test]
    fn entry_points_come_from_scripts_and_entry_point_groups() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(
            dir.path(),
            "pyproject.toml",
            "[project.scripts]\ncli = \"pkg.cli:main\"\n[project.entry-points.\"pkg.plugins\"]\ncsv = \"pkg.plugins:Csv [extra]\"\n",
        );

        assert_eq!(
            declared_entry_points(dir.path()),
            ["pkg.cli:main", "pkg.plugins:Csv"]
        );
    }

    #[test]
    fn config_words_include_dotted_targets() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(
            dir.path(),
            "configs/model.yaml",
            "_target_: src.models.Net\nlr: 0.1\n",
        );

        let words = config_words(dir.path(), &[]);

        assert!(words.contains(&"src.models.Net".to_owned()), "{words:?}");
        assert!(words.contains(&"lr".to_owned()));
    }
}
