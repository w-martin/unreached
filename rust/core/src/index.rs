//! What one Python file defines, binds and refers to, before anything is resolved across files.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub type ScopeId = usize;
pub type DefId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    Module,
    Class,
    Function,
}

#[derive(Debug)]
pub struct Scope {
    pub kind: ScopeKind,
    pub parent: Option<ScopeId>,
    pub bindings: HashMap<String, Vec<Binding>>,
    /// Names a function declares `global`: they bind and resolve in the module scope.
    pub globals: HashSet<String>,
}

impl Scope {
    pub fn new(kind: ScopeKind, parent: Option<ScopeId>) -> Self {
        Self {
            kind,
            parent,
            bindings: HashMap::new(),
            globals: HashSet::new(),
        }
    }
}

/// What a name is bound to in a scope.
#[derive(Clone, Debug)]
pub enum Binding {
    Def(DefId),
    /// An import, and its entry in `FileIndex::imports`.
    Import(Import, usize),
    /// A function's local variable, and its entry in `FileIndex::locals`.
    Local(usize),
    /// A function's parameter, and its entry in `FileIndex::params`.
    Param(usize),
    /// A loop target, a `with` target, a class attribute: a value the analysis does not follow.
    Opaque,
}

/// Where a name is bound, for reporting it if nothing uses it.
#[derive(Debug)]
pub struct Bound {
    pub name: String,
    pub line: usize,
    pub column: usize,
    pub owner: Owner,
}

/// A function's local variable.
#[derive(Debug)]
pub struct LocalDef {
    pub bound: Bound,
    /// The unpacking it is one name of, as in `a, b = pair`: shared by every name in that assignment.
    pub unpacking: Option<usize>,
    /// What it was assigned, when that says its type.
    pub value: Option<TypeSource>,
}

/// A dotted name in an annotation or a call, and the scope it is resolved in.
#[derive(Clone, Debug)]
pub struct TypeRef {
    pub base: String,
    pub attrs: Vec<String>,
    pub scope: ScopeId,
}

/// Where a value's type comes from.
#[derive(Clone, Debug)]
pub enum TypeSource {
    /// `x: Foo`.
    Annotation(TypeRef),
    /// `x = Foo(...)`: an instance of a class, or what a function is annotated to return.
    Call(TypeRef),
    /// `self.x = x`: whatever the name `x` is in that scope.
    Name { name: String, scope: ScopeId },
}

/// An attribute a class's instances get: `self.x = ...` in a method, or `x: Foo` in the class body.
#[derive(Debug)]
pub struct AttrType {
    pub class: DefId,
    pub attr: String,
    pub source: TypeSource,
}

/// An import binding a name.
#[derive(Debug)]
pub struct ImportDef {
    pub bound: Bound,
    /// `from m import n as n`: the PEP 484 spelling of an intentional re-export.
    pub explicit_reexport: bool,
}

/// A function parameter.
#[derive(Debug)]
pub struct ParamDef {
    pub bound: Bound,
    /// Required by the signature regardless of use: `self`/`cls`, or any parameter of a stub, an abstract
    /// method, an overload or a dunder method.
    pub required: bool,
    /// Its annotation, when it names a type.
    pub annotation: Option<TypeRef>,
    /// For `self` or `cls`: the class whose method this is.
    pub receiver_of: Option<DefId>,
}

/// A rule's suppression on one line: `# noqa`, `# noqa: F401`, `# unreached: ignore[UR008]`.
#[derive(Debug, Default)]
pub struct Suppression {
    /// Every rule.
    pub all: bool,
    /// The codes named, upper-cased: ruff's (`F401`) or ours (`UR008`).
    pub codes: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Import {
    /// `import a.b` binds `a` to module `a`; `import a.b as x` binds `x` to module `a.b`.
    Module(String),
    /// `from m import n`: name `n` of module `m` (made absolute when it was relative).
    From { module: String, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefKind {
    Function,
    Class,
    Method,
    /// A name assigned at module level.
    Variable,
}

#[derive(Debug)]
pub struct Def {
    pub name: String,
    pub kind: DefKind,
    /// The function or class this is defined inside, if any.
    pub parent: Option<DefId>,
    pub module_level: bool,
    pub line: usize,
    /// For a function or method: the first and last lines of its body, which run only when it is called.
    pub body_lines: Option<(usize, usize)>,
    pub column: usize,
    pub decorators: Vec<Decorator>,
    /// For a class: the last name of each base, e.g. `TestCase` for `unittest.TestCase`.
    pub bases: Vec<String>,
    /// For a class: each base as a dotted name, resolved in `bound_in`.
    pub base_chains: Vec<(String, Vec<String>)>,
    /// The scope the definition's name is bound in.
    pub bound_in: ScopeId,
    /// For a function or method: its return annotation, when it names a type.
    pub returns: Option<TypeRef>,
    /// For a method: annotated `-> Self`, so it returns an instance of the class it is called on.
    pub returns_self: bool,
    /// For a class: its body's scope, where its methods are bound.
    pub class_scope: Option<ScopeId>,
    /// For a class: its keywords given as `True`, such as `table` in `class Hero(SQLModel, table=True)`.
    pub true_keywords: Vec<String>,
}

#[derive(Debug)]
pub struct Decorator {
    /// The decorator's last name: `fixture` for `@pytest.fixture(autouse=True)`.
    pub last: String,
    pub autouse: bool,
}

/// Which node a reference belongs to: the code that runs when that node is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Module,
    Def(DefId),
}

#[derive(Debug)]
pub struct Ref {
    pub scope: ScopeId,
    pub owner: Owner,
    pub kind: RefKind,
}

#[derive(Debug)]
pub enum RefKind {
    /// `a`, or `a.b.c`: a name and the attributes read from it.
    Chain { base: String, attrs: Vec<String> },
    /// An attribute read from something that is not a plain name, e.g. `f().attr`.
    Attr(String),
    /// A module that runs here: an import statement, or `importlib.import_module("m")`.
    Execute(String),
    /// A string literal that looks like a name or a dotted path.
    Str(String),
    /// `getattr(a.b, name)` with a computed name: anything in `a.b` may be read.
    DynamicOn { base: String, attrs: Vec<String> },
    /// `getattr(importlib.import_module("m"), name)`.
    DynamicModule(String),
    /// `f(...).a.b`: attributes read from what calling the dotted name `callee` returns.
    CallChain {
        callee: (String, Vec<String>),
        attrs: Vec<String>,
    },
}

/// What is known about a file before it is read: its module names and role.
#[derive(Clone, Debug)]
pub struct FileFacts {
    pub path: PathBuf,
    /// The canonical path, to compare with paths found elsewhere.
    pub absolute: PathBuf,
    /// The dotted name found by walking up `__init__.py` files; relative imports resolve from it.
    pub primary: String,
    /// The directory of the project the file belongs to: the checked one, or one nested in it.
    pub project: PathBuf,
    /// Every dotted name the file may be imported as.
    pub names: Vec<String>,
    pub is_package: bool,
    pub is_stub: bool,
    pub is_test: bool,
    pub is_main: bool,
    /// A Jupyter notebook: run by a person, and imported by no one.
    pub is_notebook: bool,
}

#[derive(Debug)]
pub struct FileIndex {
    pub facts: FileFacts,
    pub scopes: Vec<Scope>,
    pub defs: Vec<Def>,
    pub refs: Vec<Ref>,
    /// The file has no statements at all.
    pub empty: bool,
    /// The module runs code under `if __name__ == "__main__":`.
    pub main_guard: bool,
    /// The module reads its own namespace dynamically: `globals()`, or defines `__getattr__`.
    pub dynamic: bool,
    /// Somewhere a module is imported by a computed name.
    pub dynamic_import: bool,
    /// Modules imported with `from m import *`.
    pub stars: Vec<String>,
    /// The top-level packages the file imports, which decide the framework catalogues that apply to it.
    pub imported: HashSet<String>,
    pub attr_types: Vec<AttrType>,
    /// Parameter names of the functions in a test file: the fixtures they request.
    pub test_params: Vec<String>,
    pub imports: Vec<ImportDef>,
    pub locals: Vec<LocalDef>,
    pub params: Vec<ParamDef>,
    /// The first statement of each block that can never run.
    pub unreachable: Vec<Bound>,
    /// Names some function declares `nonlocal`: assigning them reaches an enclosing function's variable.
    pub nonlocals: HashSet<String>,
    /// Functions that read their own locals by name (`locals()`, `vars()`, `eval`, `exec`).
    pub reads_locals: HashSet<DefId>,
    /// Suppression comments, by line.
    pub suppressions: HashMap<usize, Suppression>,
}

pub const MODULE_SCOPE: ScopeId = 0;

/// Python's rules for where a name used in `scope` is bound: the scope itself, then enclosing function
/// scopes and the module, skipping class bodies; `global` names go to the module.
pub fn lookup<'a>(index: &'a FileIndex, scope: ScopeId, name: &str) -> Option<&'a [Binding]> {
    let mut current = Some(scope);
    let mut first = true;
    while let Some(id) = current {
        let here = &index.scopes[id];
        if here.globals.contains(name) {
            return index.scopes[MODULE_SCOPE]
                .bindings
                .get(name)
                .map(Vec::as_slice);
        }
        let visible = first || here.kind != ScopeKind::Class;
        if visible {
            if let Some(bindings) = here.bindings.get(name) {
                return Some(bindings);
            }
        }
        first = false;
        current = here.parent;
    }
    None
}
