use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What kind of finding this is. Each rule has a stable code, used to select, ignore and suppress it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rule {
    /// A file that could not be read or parsed, so nothing in it, or reached only from it, was analysed.
    UnparsableFile,
    UnusedFunction,
    UnusedClass,
    /// A name assigned at module level that nothing reads.
    UnusedVariable,
    /// A name assigned in a function that nothing reads.
    UnusedLocal,
    UnusedImport,
    UnusedParameter,
    UnreachableCode,
    /// A model or schema class (pydantic, SQLModel, typedframes) nothing uses.
    UnusedModel,
    UnusedMethod,
    /// A property, or a provider on a dependency-injection container, nothing reads.
    UnusedProperty,
    /// A Protocol member nothing calls, or a method implementing one.
    UnusedProtocolMember,
    /// A module nothing that runs imports.
    UnreachedModule,
    EmptyFile,
    /// A dependency `pyproject.toml` declares that nothing imports.
    UnusedDependency,
}

impl Rule {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnparsableFile => "UR000",
            Self::UnusedFunction => "UR001",
            Self::UnusedClass => "UR002",
            Self::UnusedVariable => "UR006",
            Self::UnusedLocal => "UR007",
            Self::UnusedImport => "UR008",
            Self::UnusedParameter => "UR009",
            Self::UnreachableCode => "UR010",
            Self::UnusedModel => "UR014",
            Self::UnusedMethod => "UR003",
            Self::UnusedProperty => "UR004",
            Self::UnusedProtocolMember => "UR005",
            Self::UnreachedModule => "UR011",
            Self::EmptyFile => "UR012",
            Self::UnusedDependency => "UR013",
        }
    }
}

/// How sure a finding is. `Review` findings are hidden unless asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Confidence {
    Review,
    High,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub path: PathBuf,
    /// 1-based.
    pub line: usize,
    /// For a notebook, the 1-based code cell `line` is in, counting every cell; `line` is then within the cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<usize>,
    /// 1-based, in characters.
    pub column: usize,
    pub rule: Rule,
    /// What the finding is about: a definition's name, or a module's dotted name.
    pub name: Option<String>,
    pub message: String,
    pub confidence: Confidence,
    /// With coverage data: whether the code ran. Set for functions and methods only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ran: Option<bool>,
}
