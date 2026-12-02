use ignore::WalkBuilder;
use std::path::{Path, PathBuf};

/// Directories that hold installed, generated or cached code, never the project's own.
const SKIPPED_DIRECTORIES: &[&str] = &[
    ".git",
    ".hg",
    ".ipynb_checkpoints",
    ".mypy_cache",
    ".nox",
    ".pytest_cache",
    ".ruff_cache",
    ".tox",
    ".venv",
    "__pycache__",
    "build",
    "dist",
    "node_modules",
    "site-packages",
    "target",
    "venv",
];

/// A directory never walked into: an environment, a cache, or build output.
pub fn is_skipped(entry: &ignore::DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_dir())
        && SKIPPED_DIRECTORIES
            .iter()
            .any(|name| entry.file_name() == *name)
}

fn is_python(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "py" || extension == "pyi" || extension == "ipynb")
}

/// The Python files under `paths`, sorted. A file named directly is always included; a directory is walked,
/// honouring `.gitignore` (inside a git repository or not) and leaving out `SKIPPED_DIRECTORIES`.
#[must_use]
pub fn python_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for root in paths {
        if root.is_file() {
            files.push(root.clone());
            continue;
        }
        let walker = WalkBuilder::new(root)
            .hidden(false)
            .require_git(false)
            .filter_entry(|entry| entry.depth() == 0 || !is_skipped(entry))
            .build();
        files.extend(
            walker
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry.file_type().is_some_and(|kind| kind.is_file()) && is_python(entry.path())
                })
                .map(ignore::DirEntry::into_path),
        );
    }
    files.sort();
    files.dedup();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn touch(root: &Path, relative: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("a relative path has a parent"))
            .expect("create directories");
        fs::write(path, "").expect("write file");
    }

    fn relative(root: &Path, files: &[PathBuf]) -> Vec<String> {
        files
            .iter()
            .map(|file| {
                file.strip_prefix(root)
                    .expect("under root")
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn finds_python_sources_stubs_and_notebooks_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(dir.path(), "pkg/a.py");
        touch(dir.path(), "pkg/b.pyi");
        touch(dir.path(), "pkg/c.txt");
        touch(dir.path(), "pkg/notebook.ipynb");
        touch(
            dir.path(),
            "pkg/.ipynb_checkpoints/notebook-checkpoint.ipynb",
        );

        assert_eq!(
            relative(dir.path(), &python_files(&[dir.path().to_path_buf()])),
            ["pkg/a.py", "pkg/b.pyi", "pkg/notebook.ipynb"]
        );
    }

    #[test]
    fn skips_environments_caches_and_build_output() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(dir.path(), "src/app.py");
        touch(dir.path(), ".venv/lib/site-packages/dep.py");
        touch(dir.path(), "src/__pycache__/app.py");
        touch(dir.path(), "build/lib/app.py");

        assert_eq!(
            relative(dir.path(), &python_files(&[dir.path().to_path_buf()])),
            ["src/app.py"]
        );
    }

    #[test]
    fn honours_gitignore_outside_a_repository() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(dir.path(), "kept.py");
        touch(dir.path(), "generated/out.py");
        fs::write(dir.path().join(".gitignore"), "generated/\n").expect("write .gitignore");

        assert_eq!(
            relative(dir.path(), &python_files(&[dir.path().to_path_buf()])),
            ["kept.py"]
        );
    }

    #[test]
    fn a_file_named_directly_is_always_checked() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(dir.path(), "build/script.py");
        let file = dir.path().join("build/script.py");

        assert_eq!(python_files(&[file.clone(), file.clone()]), [file]);
    }

    #[test]
    fn a_skipped_name_given_as_the_root_is_still_walked() {
        let dir = tempfile::tempdir().expect("temp dir");
        touch(dir.path(), "build/tool.py");
        let root = dir.path().join("build");

        assert_eq!(
            relative(&root, &python_files(std::slice::from_ref(&root))),
            ["tool.py"]
        );
    }
}
