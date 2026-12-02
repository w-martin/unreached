//! Why something is a root: what runs it, or uses it, from outside the code the project writes.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Root {
    TestFile,
    MainModule,
    MainGuard,
    Notebook,
    /// A file a framework runs by convention, such as an Alembic migration.
    Convention(String),
    /// A name a framework reads from a file it runs by convention.
    ConventionName(String),
    /// A class registered by how it is declared: `table=True`, `__tablename__`.
    RegisteredClass,
    /// A test pytest collects, or a test class's test, setup or teardown method.
    Collected,
    /// A function a framework decorator registers.
    Registered(String),
    Fixture,
    /// A decorator the analysis does not know, which may register what it decorates.
    Decorator(String),
    /// Declared in `pyproject.toml`'s scripts or entry points.
    EntryPoint(String),
    /// Named by a dotted path in a config file.
    Config(String),
    /// A word in a config file with the same name.
    ConfigName(String),
    /// Listed in `[tool.unreached] roots`.
    Configured(String),
    /// A public name of a library, used by its importers.
    Library,
    /// A method `getattr(self, ...)` may read.
    GetattrOnSelf,
    /// A name in a module read by a computed name: `getattr(module, ...)`, `globals()`, `__getattr__`.
    Dynamic,
}

impl fmt::Display for Root {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TestFile => write!(f, "pytest runs this test file"),
            Self::MainModule => write!(f, "a `__main__` module runs"),
            Self::MainGuard => write!(
                f,
                "the module runs as a script (`if __name__ == \"__main__\":`)"
            ),
            Self::Notebook => write!(f, "a notebook is run by a person"),
            Self::Convention(framework) => write!(f, "{framework} runs this file by convention"),
            Self::ConventionName(framework) => {
                write!(f, "{framework} reads this name by convention")
            }
            Self::RegisteredClass => {
                write!(f, "its framework registers the class by its declaration")
            }
            Self::Collected => write!(f, "pytest collects and runs it"),
            Self::Registered(decorator) => {
                write!(f, "`@{decorator}` registers it with its framework")
            }
            Self::Fixture => write!(f, "a pytest fixture"),
            Self::Decorator(decorator) => write!(f, "`@{decorator}` may register it"),
            Self::EntryPoint(reference) => {
                write!(f, "`{reference}` is declared in pyproject.toml")
            }
            Self::Config(word) => write!(f, "a config file names `{word}`"),
            Self::ConfigName(word) => write!(f, "a config file mentions `{word}`"),
            Self::Configured(reference) => {
                write!(f, "`{reference}` is listed in [tool.unreached] roots")
            }
            Self::Library => write!(f, "a public name of a library"),
            Self::GetattrOnSelf => {
                write!(f, "`getattr(self, ...)` may read any method of its class")
            }
            Self::Dynamic => write!(f, "its module is read by a computed name"),
        }
    }
}
