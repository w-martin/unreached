use crate::finding::{Confidence, Finding, Rule};
use ruff_notebook::{Notebook, NotebookIndex};
use ruff_python_ast::{ModModule, PySourceType};
use ruff_python_parser::{ParseOptions, Parsed};
use ruff_source_file::{LineIndex, OneIndexed};
use std::path::Path;

/// A file's Python source and syntax tree. For a notebook the source is its code cells joined, and `notebook`
/// maps its lines back to cells.
#[derive(Debug)]
pub struct Loaded {
    pub text: String,
    pub parsed: Parsed<ModModule>,
    pub notebook: Option<NotebookIndex>,
}

fn unparsable(path: &Path, line: usize, column: usize, message: String) -> Finding {
    Finding {
        path: path.to_path_buf(),
        line,
        cell: None,
        ran: None,
        column,
        rule: Rule::UnparsableFile,
        name: None,
        message,
        confidence: Confidence::High,
    }
}

pub fn is_notebook(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "ipynb")
}

/// Read and parse `path`, a Python file or a Jupyter notebook; a file that cannot be read or parsed becomes a
/// finding instead. A notebook for another language is read as empty.
pub fn load(path: &Path) -> Result<Loaded, Finding> {
    let (text, notebook, source_type) = if is_notebook(path) {
        let notebook = Notebook::from_path(path).map_err(|error| {
            unparsable(path, 1, 1, format!("could not read the notebook: {error}"))
        })?;
        if notebook.is_python_notebook() {
            let text = notebook.source_code().to_owned();
            (text, Some(notebook.into_index()), PySourceType::Ipynb)
        } else {
            (String::new(), None, PySourceType::Ipynb)
        }
    } else {
        let text = std::fs::read_to_string(path)
            .map_err(|error| unparsable(path, 1, 1, format!("could not read the file: {error}")))?;
        (text, None, PySourceType::Python)
    };
    let parsed = ruff_python_parser::parse(&text, ParseOptions::from(source_type))
        .map(|parsed| {
            parsed
                .try_into_module()
                .expect("a source type always parses to a module")
        })
        .map_err(|error| {
            let position =
                LineIndex::from_source_text(&text).line_column(error.location.start(), &text);
            let mut finding = unparsable(
                path,
                position.line.get(),
                position.column.get(),
                format!("not analysed, it does not parse: {}", error.error),
            );
            if let Some(index) = &notebook {
                place_in_cell(&mut finding, index);
            }
            finding
        })?;
    Ok(Loaded {
        text,
        parsed,
        notebook,
    })
}

/// Turn `finding`'s line in a notebook's joined source into a cell and a line within it.
pub fn place_in_cell(finding: &mut Finding, index: &NotebookIndex) {
    let Some(row) = OneIndexed::new(finding.line) else {
        return;
    };
    if let (Some(cell), Some(cell_row)) = (index.cell(row), index.cell_row(row)) {
        finding.cell = Some(cell.get());
        finding.line = cell_row.get();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn written(source: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        written_as("module.py", source)
    }

    fn written_as(name: &str, source: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(name);
        fs::write(&path, source).expect("write module");
        (dir, path)
    }

    #[test]
    fn parses_valid_python() {
        let (_dir, path) = written(b"def f(x):\n    return x\n");

        assert!(load(&path).is_ok_and(|loaded| loaded.parsed.syntax().body.len() == 1));
    }

    #[test]
    fn a_syntax_error_is_reported_where_it_is() {
        let (_dir, path) = written(b"x = 1\ndef broken(:\n");

        let finding = load(&path).expect_err("a syntax error is a finding");

        assert_eq!((finding.rule, finding.line), (Rule::UnparsableFile, 2));
        assert!(
            finding.message.starts_with("not analysed"),
            "{}",
            finding.message
        );
    }

    #[test]
    fn a_file_that_is_not_utf8_is_reported() {
        let (_dir, path) = written(&[0xff, 0xfe, 0x00]);

        let finding = load(&path).expect_err("undecodable bytes are a finding");

        assert_eq!(
            (finding.rule, finding.line, finding.column),
            (Rule::UnparsableFile, 1, 1)
        );
    }

    fn notebook(cells: &[&str]) -> Vec<u8> {
        let cells: Vec<String> = cells
            .iter()
            .map(|source| {
                format!(
                    r#"{{"cell_type": "code", "execution_count": null, "metadata": {{}}, "outputs": [], "source": {}}}"#,
                    serde_json::to_string(source).expect("a string")
                )
            })
            .collect();
        format!(
            r#"{{"cells": [{}], "metadata": {{"language_info": {{"name": "python"}}}}, "nbformat": 4, "nbformat_minor": 5}}"#,
            cells.join(", ")
        )
        .into_bytes()
    }

    #[test]
    fn a_notebook_parses_with_its_magics() {
        let (_dir, path) = written_as(
            "analysis.ipynb",
            &notebook(&["%matplotlib inline\nimport os", "!ls\nos.getcwd()"]),
        );

        let loaded = load(&path).expect("a notebook with magics parses");

        assert!(loaded.notebook.is_some());
        assert!(loaded.text.contains("import os"));
    }

    #[test]
    fn a_syntax_error_in_a_notebook_is_reported_in_its_cell() {
        let (_dir, path) = written_as(
            "analysis.ipynb",
            &notebook(&["x = 1", "y = 2\ndef broken(:"]),
        );

        let finding = load(&path).expect_err("a syntax error is a finding");

        assert_eq!((finding.cell, finding.line), (Some(2), 2));
    }

    #[test]
    fn a_file_that_is_not_a_notebook_is_reported() {
        let (_dir, path) = written_as("analysis.ipynb", b"not json");

        let finding = load(&path).expect_err("invalid JSON is a finding");

        assert_eq!(finding.rule, Rule::UnparsableFile);
    }
}
