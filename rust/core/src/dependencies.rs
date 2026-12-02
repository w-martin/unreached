//! Declared dependencies that nothing imports (UR013).
//!
//! A distribution is matched to the names it is imported by through its installed metadata when the project's
//! environment is present, and otherwise by a table of names that differ and the normalised name. Only a match
//! read from metadata can be sure; a guessed one is for review.

use crate::finding::{Confidence, Finding, Rule};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Distributions imported under another name.
const IMPORT_NAMES: &[(&str, &[&str])] = &[
    ("apache-airflow", &["airflow"]),
    ("attrs", &["attr", "attrs"]),
    ("beautifulsoup4", &["bs4"]),
    ("delta-spark", &["delta"]),
    ("faiss-cpu", &["faiss"]),
    ("faiss-gpu", &["faiss"]),
    ("gitpython", &["git"]),
    ("google-cloud-bigquery", &["google"]),
    ("google-cloud-storage", &["google"]),
    ("hydra-core", &["hydra"]),
    ("ipython", &["IPython"]),
    ("mysqlclient", &["MySQLdb"]),
    ("opencv-contrib-python", &["cv2"]),
    ("opencv-python", &["cv2"]),
    ("opencv-python-headless", &["cv2"]),
    ("pillow", &["PIL"]),
    ("protobuf", &["google"]),
    ("psycopg2-binary", &["psycopg2"]),
    ("psycopg-binary", &["psycopg"]),
    ("pycryptodome", &["Crypto"]),
    ("pygithub", &["github"]),
    ("pyjwt", &["jwt"]),
    ("pymupdf", &["fitz", "pymupdf"]),
    ("pyserial", &["serial"]),
    ("python-dateutil", &["dateutil"]),
    ("python-dotenv", &["dotenv"]),
    ("python-json-logger", &["pythonjsonlogger"]),
    ("python-multipart", &["multipart", "python_multipart"]),
    ("pyyaml", &["yaml"]),
    ("pyzmq", &["zmq"]),
    ("ruamel-yaml", &["ruamel"]),
    ("scikit-image", &["skimage"]),
    ("scikit-learn", &["sklearn"]),
    ("setuptools", &["setuptools", "pkg_resources"]),
    ("umap-learn", &["umap"]),
    ("websocket-client", &["websocket"]),
];

/// Distributions commonly used without being imported: engines and drivers other libraries load by name,
/// servers and tools run as programs, and the interactive stack. Unused, they are for review.
const USED_WITHOUT_IMPORT: &[&str] = &[
    "adlfs",
    "aiosqlite",
    "asyncpg",
    "bottleneck",
    "cx-oracle",
    "email-validator",
    "fastparquet",
    "fsspec",
    "gcsfs",
    "gunicorn",
    "html5lib",
    "httptools",
    "hypercorn",
    "ipykernel",
    "ipython",
    "ipywidgets",
    "jinja2",
    "jupyter",
    "jupyterlab",
    "kaleido",
    "lxml",
    "mysqlclient",
    "nbconvert",
    "notebook",
    "numexpr",
    "odfpy",
    "openpyxl",
    "oracledb",
    "psycopg",
    "psycopg-binary",
    "psycopg2",
    "psycopg2-binary",
    "pyarrow",
    "pymysql",
    "pyodbc",
    "python-calamine",
    "python-multipart",
    "pyxlsb",
    "s3fs",
    "tables",
    "tabulate",
    "tzdata",
    "uvicorn",
    "uvloop",
    "websockets",
    "xlrd",
    "xlsxwriter",
];

/// A dependency as `pyproject.toml` declares it.
#[derive(Debug, PartialEq, Eq)]
pub struct Declared {
    /// The name as written.
    pub name: String,
    pub line: usize,
    pub column: usize,
    /// The line carries `# unreached: ignore` (for every rule, or naming UR013).
    pub ignored: bool,
}

/// What a distribution's installed metadata says about it.
#[derive(Debug, Default)]
pub struct Installed {
    /// The top-level names it can be imported by.
    pub imports: Vec<String>,
    /// It declares entry points: console scripts, or plugins a host loads without the project importing it.
    pub entry_points: bool,
}

/// PEP 503: lowercase, with runs of `-`, `_` and `.` as one `-`.
pub fn normalise(name: &str) -> String {
    let mut normalised = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !normalised.ends_with('-') {
                normalised.push('-');
            }
        } else {
            normalised.push(c.to_ascii_lowercase());
        }
    }
    normalised
}

fn requirement_name(requirement: &str) -> Option<&str> {
    let end = requirement
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(requirement.len());
    let name = requirement[..end].trim();
    (!name.is_empty()).then_some(name)
}

fn ignored(line: &str) -> bool {
    line.split_once('#')
        .map(|(_, comment)| comment.trim())
        .and_then(|comment| comment.strip_prefix("unreached: ignore"))
        .is_some_and(|rest| rest.is_empty() || rest.contains("UR013"))
}

/// Where `needle` first appears in `text` after byte `after`, skipping its first `lead` bytes: the line, the
/// column, and whether that line suppresses UR013.
fn position(text: &str, needle: &str, after: usize, lead: usize) -> Option<(usize, usize, bool)> {
    let at = after + text.get(after..)?.find(needle)? + lead;
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    Some((
        text[..at].matches('\n').count() + 1,
        text[line_start..at].chars().count() + 1,
        ignored(&text[line_start..line_end]),
    ))
}

/// The runtime dependencies `pyproject.toml` declares: `[project] dependencies` and Poetry's
/// `[tool.poetry.dependencies]`. Extras and development groups hold tools and optional parts, not imports.
pub fn declared(text: &str) -> Vec<Declared> {
    let Ok(document) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let requirements = document
        .get("project")
        .and_then(|project| project.get("dependencies"))
        .and_then(toml::Value::as_array);
    let section = text.find("dependencies").unwrap_or(0);
    for requirement in requirements
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
    {
        let Some(name) = requirement_name(requirement) else {
            continue;
        };
        let (line, column, ignored) = [format!("\"{requirement}\""), format!("'{requirement}'")]
            .iter()
            .find_map(|quoted| position(text, quoted, section, 0))
            .unwrap_or((1, 1, false));
        found.push(Declared {
            name: name.to_owned(),
            line,
            column,
            ignored,
        });
    }
    let poetry = document
        .get("tool")
        .and_then(|tool| tool.get("poetry"))
        .and_then(|poetry| poetry.get("dependencies"))
        .and_then(toml::Value::as_table);
    let header = text.find("[tool.poetry.dependencies]").unwrap_or(0);
    for name in poetry.into_iter().flat_map(toml::Table::keys) {
        if name == "python" {
            continue;
        }
        let (line, column, ignored) =
            position(text, &format!("\n{name}"), header, 1).unwrap_or((1, 1, false));
        found.push(Declared {
            name: name.clone(),
            line,
            column,
            ignored,
        });
    }
    found
}

/// The `site-packages` directories of the project's environment: `.venv` or `venv` at its root, or `active`,
/// the active virtual environment.
fn site_packages(root: &Path, active: Option<&Path>) -> Vec<PathBuf> {
    let mut environments = vec![root.join(".venv"), root.join("venv")];
    environments.extend(active.map(Path::to_path_buf));
    let mut found = Vec::new();
    for environment in environments {
        found.push(environment.join("Lib").join("site-packages"));
        if let Ok(entries) = std::fs::read_dir(environment.join("lib")) {
            found.extend(
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path().join("site-packages")),
            );
        }
    }
    found.retain(|directory| directory.is_dir());
    found.dedup();
    found
}

fn top_level_names(dist_info: &Path) -> Vec<String> {
    if let Ok(text) = std::fs::read_to_string(dist_info.join("top_level.txt")) {
        let names: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| name.replace('/', "."))
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    let Ok(record) = std::fs::read_to_string(dist_info.join("RECORD")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = record
        .lines()
        .filter_map(|line| line.split(',').next())
        .filter_map(|path| {
            let mut parts = path.split('/');
            let first = parts.next()?;
            let nested = parts.next().is_some();
            if first.starts_with("..")
                || first.ends_with(".dist-info")
                || first.ends_with(".data")
                || first == "__pycache__"
            {
                return None;
            }
            if nested {
                return Some(first.to_owned());
            }
            let module = first.strip_suffix(".py").or_else(|| {
                (first.ends_with(".so") || first.ends_with(".pyd"))
                    .then(|| first.split('.').next().unwrap_or(first))
            })?;
            Some(module.to_owned())
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Every installed distribution in the project's environment, by normalised name.
pub fn installed(root: &Path, active: Option<&Path>) -> HashMap<String, Installed> {
    let mut found = HashMap::new();
    for directory in site_packages(root, active) {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with(".dist-info"))
            {
                continue;
            }
            let Some(name) = std::fs::read_to_string(path.join("METADATA"))
                .ok()
                .and_then(|metadata| {
                    metadata
                        .lines()
                        .find_map(|line| line.strip_prefix("Name:").map(|n| normalise(n.trim())))
                })
            else {
                continue;
            };
            found.entry(name).or_insert_with(|| Installed {
                imports: top_level_names(&path),
                entry_points: path.join("entry_points.txt").is_file(),
            });
        }
    }
    found
}

/// The UR013 findings for the project at `root`: declared dependencies whose import names no file imports
/// and no config file names. `imported` is every top-level module the project's files import.
pub fn findings(
    root: &Path,
    imported: &HashSet<String>,
    config_words: &[String],
    installed: &HashMap<String, Installed>,
) -> Vec<Finding> {
    let pyproject = root.join("pyproject.toml");
    let Ok(text) = std::fs::read_to_string(&pyproject) else {
        return Vec::new();
    };
    // Only dotted paths, such as Hydra's `_target_`: a bare word is as likely the dependency's own declaration.
    let configured: HashSet<&str> = config_words
        .iter()
        .filter(|word| word.contains(['.', ':']))
        .filter_map(|word| word.split(['.', ':']).next())
        .collect();
    let path = std::env::current_dir()
        .ok()
        .and_then(|cwd| std::fs::canonicalize(cwd).ok())
        .and_then(|cwd| pyproject.strip_prefix(cwd).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| pyproject.clone());
    let mut found = Vec::new();
    for dependency in declared(&text) {
        if dependency.ignored {
            continue;
        }
        let normalised = normalise(&dependency.name);
        let metadata = installed
            .get(&normalised)
            .filter(|installed| !installed.imports.is_empty());
        let guessed: Vec<String> = IMPORT_NAMES
            .iter()
            .find(|(name, _)| *name == normalised)
            .map_or_else(
                || vec![normalised.replace('-', "_")],
                |(_, imports)| imports.iter().map(|&i| i.to_owned()).collect(),
            );
        let imports = metadata.map_or(&guessed, |installed| &installed.imports);
        let used = imports.iter().any(|name| {
            let top = name.split('.').next().unwrap_or(name);
            imported.contains(top) || configured.contains(top)
        });
        if used {
            continue;
        }
        let implicit = USED_WITHOUT_IMPORT.contains(&normalised.as_str())
            || metadata.is_some_and(|installed| installed.entry_points);
        let sure = metadata.is_some() && !implicit;
        let message = if sure {
            format!("dependency `{}` is never imported", dependency.name)
        } else if implicit {
            format!("dependency `{}` is never imported, though it may be used as a program, a plugin or by another library", dependency.name)
        } else {
            format!("dependency `{}` may be unused: nothing imports `{}`, its likely import name, but it is not installed to confirm", dependency.name, imports.join("`, `"))
        };
        found.push(Finding {
            path: path.clone(),
            line: dependency.line,
            cell: None,
            ran: None,
            column: dependency.column,
            rule: Rule::UnusedDependency,
            name: Some(dependency.name),
            message,
            confidence: if sure {
                Confidence::High
            } else {
                Confidence::Review
            },
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn names_normalise_as_pep_503_says() {
        assert_eq!(normalise("Scikit_Learn"), "scikit-learn");
        assert_eq!(normalise("ruamel.yaml"), "ruamel-yaml");
        assert_eq!(normalise("a-_.b"), "a-b");
    }

    #[test]
    fn declared_dependencies_are_found_where_they_are_written() {
        let text = "[project]\nname = \"demo\"\ndependencies = [\n    \"pandas>=2\",\n    'uvicorn[standard]; python_version > \"3\"',\n    \"pyarrow\",  # unreached: ignore[UR013]\n]\n\n[tool.poetry.dependencies]\npython = \"^3.11\"\nrequests = \"*\"\n";

        let found = declared(text);

        let summary: Vec<(&str, usize, usize, bool)> = found
            .iter()
            .map(|d| (d.name.as_str(), d.line, d.column, d.ignored))
            .collect();
        assert_eq!(
            summary,
            [
                ("pandas", 4, 5, false),
                ("uvicorn", 5, 5, false),
                ("pyarrow", 6, 5, true),
                ("requests", 11, 1, false),
            ]
        );
    }

    fn dist_info(
        site: &Path,
        name: &str,
        top_level: Option<&str>,
        record: &str,
        entry_points: bool,
    ) {
        let directory = site.join(format!("{}-1.0.dist-info", name.replace('-', "_")));
        fs::create_dir_all(&directory).expect("create dist-info");
        fs::write(
            directory.join("METADATA"),
            format!("Metadata-Version: 2.1\nName: {name}\n"),
        )
        .expect("write METADATA");
        if let Some(top_level) = top_level {
            fs::write(directory.join("top_level.txt"), top_level).expect("write top_level");
        }
        fs::write(directory.join("RECORD"), record).expect("write RECORD");
        if entry_points {
            fs::write(
                directory.join("entry_points.txt"),
                "[console_scripts]\nx = y:z\n",
            )
            .expect("write entry points");
        }
    }

    #[test]
    fn installed_metadata_gives_import_names_and_entry_points() {
        let dir = tempfile::tempdir().expect("temp dir");
        let site = dir.path().join(".venv/lib/python3.15/site-packages");
        dist_info(&site, "PyYAML", Some("_yaml\nyaml\n"), "", false);
        dist_info(
            &site,
            "attrs",
            None,
            "attr/__init__.py,,\nattrs/__init__.py,,\nattrs-1.0.dist-info/RECORD,,\n",
            false,
        );
        dist_info(
            &site,
            "six",
            None,
            "six.py,,\n__pycache__/six.pyc,,\n",
            false,
        );
        dist_info(&site, "uvicorn", Some("uvicorn"), "", true);

        let found = installed(dir.path(), None);

        assert_eq!(found["pyyaml"].imports, ["_yaml", "yaml"]);
        assert_eq!(found["attrs"].imports, ["attr", "attrs"]);
        assert_eq!(found["six"].imports, ["six"]);
        assert!(found["uvicorn"].entry_points);
    }

    #[test]
    fn only_a_dependency_confirmed_by_metadata_and_never_imported_is_sure() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            dir.path().join("pyproject.toml"),
            "[project]\ndependencies = [\"PyYAML\", \"requests\", \"uvicorn\", \"pyarrow\", \"rich\", \"hydra-core\"]\n",
        )
        .expect("write pyproject");
        let site = dir.path().join(".venv/lib/python3.15/site-packages");
        dist_info(&site, "PyYAML", Some("yaml"), "", false);
        dist_info(&site, "requests", Some("requests"), "", false);
        dist_info(&site, "uvicorn", Some("uvicorn"), "", true);
        dist_info(&site, "pyarrow", Some("pyarrow"), "", false);
        let imported: HashSet<String> = ["yaml".to_owned()].into();
        let config = ["hydra.utils.instantiate".to_owned(), "requests".to_owned()];

        let found = findings(dir.path(), &imported, &config, &installed(dir.path(), None));

        let summary: Vec<(&str, Confidence)> = found
            .iter()
            .map(|f| (f.name.as_deref().unwrap_or_default(), f.confidence))
            .collect();
        assert_eq!(
            summary,
            [
                ("requests", Confidence::High),
                ("uvicorn", Confidence::Review),
                ("pyarrow", Confidence::Review),
                ("rich", Confidence::Review),
            ]
        );
        assert!(found.iter().all(|f| f.rule == Rule::UnusedDependency));
    }
}
