use crate::run_captured;
use std::fs;
use std::path::Path;

fn run_in(dir: &Path, extra: &[&str]) -> (i32, String, String) {
    let mut args = vec![
        "unreached".to_owned(),
        "check".to_owned(),
        dir.to_string_lossy().into_owned(),
    ];
    args.extend(extra.iter().map(|arg| (*arg).to_owned()));
    run_captured(&args)
}

#[test]
fn a_clean_project_exits_zero_with_a_summary() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("a.py"), "def f():\n    return 1\n").expect("write");

    let (status, out, err) = run_in(dir.path(), &[]);

    assert_eq!(
        (status, out.as_str(), err.as_str()),
        (0, "Checked 1 file: nothing unreached.\n", "")
    );
}

#[test]
fn an_unparsable_file_is_reported_and_exits_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("ok.py"), "x = 1\n").expect("write");
    fs::write(dir.path().join("bad.py"), "def broken(:\n").expect("write");

    let (status, out, _) = run_in(dir.path(), &[]);

    assert_eq!(status, 1);
    let first = out.lines().next().expect("a finding line");
    assert!(
        first.ends_with("bad.py:1:12: UR000 not analysed, it does not parse: Expected a parameter or the end of the parameter list"),
        "{first}"
    );
    assert!(out.ends_with("Checked 2 files: 1 finding.\n"), "{out}");
}

#[test]
fn json_output_is_one_document() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join("bad.py"), "def broken(:\n").expect("write");

    let (status, out, _) = run_in(dir.path(), &["--format", "json"]);

    let report: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");
    assert_eq!(status, 1);
    assert_eq!(report["files"], 1);
    assert_eq!(report["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(report["findings"][0]["code"], "UR000");
    assert_eq!(report["findings"][0]["rule"], "unparsable-file");
    assert_eq!(report["findings"][0]["confidence"], "high");
}

#[test]
fn version_goes_to_standard_output() {
    let (status, out, err) = run_captured(&["unreached".to_owned(), "--version".to_owned()]);

    assert_eq!(
        (status, out, err),
        (
            0,
            format!("unreached {}\n", env!("CARGO_PKG_VERSION")),
            String::new()
        )
    );
}

#[test]
fn a_usage_error_goes_to_standard_error_with_status_two() {
    let (status, out, err) = run_captured(&["unreached".to_owned(), "--no-such-flag".to_owned()]);

    assert_eq!((status, out.as_str()), (2, ""));
    assert!(err.contains("--no-such-flag"), "{err}");
}

#[test]
fn a_notebook_finding_names_its_cell_as_ruff_does() {
    let dir = tempfile::tempdir().expect("temp dir");
    let cell = |source: &str| {
        format!(
            r#"{{"cell_type": "code", "execution_count": null, "metadata": {{}}, "outputs": [], "source": "{source}"}}"#
        )
    };
    fs::write(
        dir.path().join("explore.ipynb"),
        format!(
            r#"{{"cells": [{}, {}], "metadata": {{}}, "nbformat": 4, "nbformat_minor": 5}}"#,
            cell("x = 1"),
            cell("import os")
        ),
    )
    .expect("write");

    let (status, out, _) = run_in(dir.path(), &[]);
    let (_, json, _) = run_in(dir.path(), &["--format", "json"]);

    assert_eq!(status, 1);
    let first = out.lines().next().expect("a finding line");
    assert!(
        first.ends_with("explore.ipynb:cell 2:1:8: UR008 `os` is imported but never used"),
        "{first}"
    );
    let report: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    assert_eq!(report["findings"][0]["cell"], 2);
}

fn app(dir: &Path, extra_settings: &str) {
    fs::write(
        dir.join("pyproject.toml"),
        format!("[project.scripts]\ncli = \"app.cli:main\"\n{extra_settings}"),
    )
    .expect("write");
    fs::create_dir_all(dir.join("app")).expect("mkdir");
    fs::write(dir.join("app/__init__.py"), "").expect("write");
    fs::write(
        dir.join("app/cli.py"),
        "def main():\n    helper()\n\ndef helper():\n    pass\n\ndef old():\n    pass\n",
    )
    .expect("write");
}

#[test]
fn explain_prints_the_path_from_the_root() {
    let dir = tempfile::tempdir().expect("temp dir");
    app(dir.path(), "");
    let args: Vec<String> = ["unreached", "explain", "app.cli.helper"]
        .iter()
        .map(|a| (*a).to_owned())
        .chain([dir.path().to_string_lossy().into_owned()])
        .collect();

    let (status, out, _) = run_captured(&args);

    assert_eq!(status, 0);
    assert!(out.contains("`app.cli.helper`"), "{out}");
    assert!(out.contains("is used."), "{out}");
    assert!(
        out.contains("app.cli:main` is declared in pyproject.toml"),
        "{out}"
    );
    assert!(out.contains("-> app.cli.helper"), "{out}");
}

#[test]
fn a_baseline_is_written_then_used_to_report_only_new_findings() {
    let dir = tempfile::tempdir().expect("temp dir");
    app(dir.path(), "");
    let path = dir.path().to_string_lossy().into_owned();
    let baseline = dir.path().join("unreached-baseline.json");

    let (written, out, _) = run_captured(&["unreached".into(), "baseline".into(), path.clone()]);
    let (status, checked, _) = run_in(
        dir.path(),
        &["--baseline", baseline.to_str().expect("a UTF-8 path")],
    );

    assert_eq!(written, 0);
    assert!(out.starts_with("Recorded 1 findings"), "{out}");
    assert!(baseline.is_file());
    assert_eq!(status, 0);
    assert!(
        checked.ends_with("nothing unreached (1 in the baseline left out).\n"),
        "{checked}"
    );
}

#[test]
fn github_annotations_are_errors_or_warnings_by_confidence() {
    let dir = tempfile::tempdir().expect("temp dir");
    app(dir.path(), "");

    let (status, out, _) = run_in(dir.path(), &["--format", "github"]);

    assert_eq!(status, 1);
    let line = out.lines().next().expect("an annotation");
    assert!(line.starts_with("::error file="), "{line}");
    assert!(
        line.ends_with("line=7,col=5,title=unreached UR001::function `old` is never used"),
        "{line}"
    );
}

#[test]
fn invalid_settings_stop_the_check_with_status_two() {
    let dir = tempfile::tempdir().expect("temp dir");
    app(dir.path(), "\n[tool.unreached]\nselct = [\"UR001\"]\n");

    let (status, out, err) = run_in(dir.path(), &[]);

    assert_eq!((status, out.as_str()), (2, ""));
    assert!(err.contains("selct"), "{err}");
}

#[test]
fn the_coverage_gate_fails_below_its_threshold() {
    let dir = tempfile::tempdir().expect("temp dir");
    app(dir.path(), "");
    fs::write(
        dir.path().join("app/cli.py"),
        "def main(obj):\n    obj.maybe()\n    return Thing\n\nclass Thing:\n    def maybe(self):\n        pass\n",
    )
    .expect("write");

    let (passing, _, _) = run_in(dir.path(), &["--coverage-fail-under", "50"]);
    let (failing, _, err) = run_in(dir.path(), &["--coverage-fail-under", "90"]);

    assert_eq!((passing, failing), (0, 1));
    assert!(err.contains("decided 80.0% of 5 definitions"), "{err}");
}
