//! One pass over a file's syntax tree, recording its scopes, definitions, bindings and references.

use crate::index::{
    AttrType, Binding, Bound, Decorator, Def, DefId, DefKind, FileFacts, FileIndex, Import,
    ImportDef, LocalDef, Owner, ParamDef, Ref, RefKind, Scope, ScopeId, ScopeKind, Suppression,
    TypeRef, TypeSource, MODULE_SCOPE,
};
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::visitor::{walk_expr, walk_stmt, Visitor};
use ruff_python_ast::{self as ast, Expr, ExprContext, ModModule, Stmt};
use ruff_python_parser::Parsed;
use ruff_source_file::LineIndex;
use ruff_text_size::{Ranged, TextSize};
use std::collections::{HashMap, HashSet};

/// Decorators whose function's signature is fixed by something else, so a parameter may go unused.
const SIGNATURE_FIXED_BY: &[&str] = &["overload", "abstractmethod", "override"];

/// Index the parsed text of the file `facts` describes.
pub fn collect(facts: FileFacts, text: &str, parsed: &Parsed<ModModule>) -> FileIndex {
    let module = parsed.syntax();
    let lines = LineIndex::from_source_text(text);
    let mut collector = Collector {
        index: FileIndex {
            facts,
            scopes: vec![Scope::new(ScopeKind::Module, None)],
            defs: Vec::new(),
            refs: Vec::new(),
            empty: module.body.is_empty(),
            main_guard: false,
            dynamic: false,
            dynamic_import: false,
            stars: Vec::new(),
            imported: HashSet::new(),
            attr_types: Vec::new(),
            test_params: Vec::new(),
            imports: Vec::new(),
            locals: Vec::new(),
            params: Vec::new(),
            unreachable: Vec::new(),
            nonlocals: HashSet::new(),
            reads_locals: HashSet::new(),
            suppressions: suppressions(parsed, text, &lines),
        },
        text,
        lines,
        scope: MODULE_SCOPE,
        owner: Owner::Module,
        assign_target: false,
        unpacking: None,
        unpackings: 0,
        receiver: None,
        class: None,
        pending_value: None,
    };
    collector.visit_body(&module.body);
    collector.index
}

/// The suppression comments, by line: `# noqa`, `# noqa: F401, F841`, `# unreached: ignore[UR008]`.
fn suppressions(
    parsed: &Parsed<ModModule>,
    text: &str,
    lines: &LineIndex,
) -> HashMap<usize, Suppression> {
    let mut found: HashMap<usize, Suppression> = HashMap::new();
    for token in parsed
        .tokens()
        .iter()
        .filter(|token| token.kind() == TokenKind::Comment)
    {
        let comment = text[token.range()].to_ascii_lowercase();
        let line = lines.line_column(token.start(), text).line.get();
        for (marker, opener) in [("noqa", ':'), ("unreached: ignore", '[')] {
            let Some(at) = comment.find(marker) else {
                continue;
            };
            let rest = comment[at + marker.len()..].trim_start();
            let entry = found.entry(line).or_default();
            match rest.strip_prefix(opener) {
                // Codes until the first word that is not one, or the closing bracket.
                Some(listed) => entry.codes.extend(
                    listed
                        .split(']')
                        .next()
                        .unwrap_or_default()
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|word| !word.is_empty())
                        .take_while(|word| {
                            word.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                                && word.chars().all(|c| c.is_ascii_alphanumeric())
                                && word.chars().any(|c| c.is_ascii_digit())
                        })
                        .map(str::to_ascii_uppercase),
                ),
                None => entry.all = true,
            }
        }
    }
    found
}

/// A statement after which nothing in the same block runs.
fn terminates(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return(_) | Stmt::Raise(_) | Stmt::Break(_) | Stmt::Continue(_) => true,
        Stmt::If(branch) => {
            let has_else = branch
                .elif_else_clauses
                .last()
                .is_some_and(|clause| clause.test.is_none());
            has_else
                && branch.body.last().is_some_and(terminates)
                && branch
                    .elif_else_clauses
                    .iter()
                    .all(|clause| clause.body.last().is_some_and(terminates))
        }
        _ => false,
    }
}

fn is_constant_false(test: &Expr) -> bool {
    match test {
        Expr::BooleanLiteral(literal) => !literal.value,
        Expr::NumberLiteral(number) => {
            matches!(number.value, ast::Number::Int(ref i) if i.as_u8() == Some(0))
        }
        _ => false,
    }
}

/// A body that does nothing: a docstring, `pass`, `...` or `raise NotImplementedError`.
fn is_stub(body: &[Stmt]) -> bool {
    body.iter().all(|stmt| match stmt {
        Stmt::Pass(_) => true,
        Stmt::Expr(expr) => matches!(
            *expr.value,
            Expr::StringLiteral(_) | Expr::EllipsisLiteral(_)
        ),
        Stmt::Raise(raise) => raise.exc.as_deref().is_some_and(|exc| {
            let callee = match exc {
                Expr::Call(call) => &*call.func,
                other => other,
            };
            matches!(callee, Expr::Name(name) if name.id.as_str() == "NotImplementedError")
        }),
        _ => false,
    })
}

struct Collector<'t> {
    index: FileIndex,
    text: &'t str,
    lines: LineIndex,
    scope: ScopeId,
    owner: Owner,
    /// Visiting the targets of a plain assignment, where a module-level name is a variable definition.
    assign_target: bool,
    /// Visiting the names of one unpacking assignment target, and its number.
    unpacking: Option<usize>,
    unpackings: usize,
    /// In a method (or a function nested in one): the name of its `self` and the class it belongs to.
    receiver: Option<(String, DefId)>,
    /// In a class body: the class.
    class: Option<DefId>,
    /// The type of the value being assigned to a single plain name, for the local it binds.
    pending_value: Option<TypeSource>,
}

/// `a`, `a.b.c`: a name and the attributes read from it, or `None` for anything else.
fn chain(expr: &Expr) -> Option<(String, Vec<String>)> {
    match expr {
        Expr::Name(name) => Some((name.id.to_string(), Vec::new())),
        Expr::Attribute(attribute) => {
            let (base, mut attrs) = chain(&attribute.value)?;
            attrs.push(attribute.attr.id.to_string());
            Some((base, attrs))
        }
        _ => None,
    }
}

/// The class an annotation names, seeing through `Optional[X]`, `X | None`, `Annotated[X, ...]` and quotes.
fn annotated_type(expr: &Expr) -> Option<(String, Vec<String>)> {
    match expr {
        Expr::Name(_) | Expr::Attribute(_) => chain(expr),
        Expr::StringLiteral(literal) => {
            let text = literal.value.to_str();
            let valid = text.split('.').all(|part| {
                !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_')
            });
            let mut parts = text.split('.').map(str::to_owned);
            let base = parts.next()?;
            valid.then(|| (base, parts.collect()))
        }
        Expr::Subscript(subscript) => {
            let (base, attrs) = chain(&subscript.value)?;
            let wrapper = attrs.last().unwrap_or(&base);
            if !matches!(
                wrapper.as_str(),
                "Optional" | "Annotated" | "Final" | "ClassVar"
            ) {
                return None;
            }
            match &*subscript.slice {
                Expr::Tuple(tuple) => tuple.elts.first().and_then(annotated_type),
                other => annotated_type(other),
            }
        }
        Expr::BinOp(binary) => {
            let is_none = |e: &Expr| matches!(e, Expr::NoneLiteral(_));
            if is_none(&binary.right) {
                annotated_type(&binary.left)
            } else if is_none(&binary.left) {
                annotated_type(&binary.right)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn string_literal(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::StringLiteral(literal) => Some(literal.value.to_str()),
        _ => None,
    }
}

/// A string that may name something: an identifier or a dotted path, optionally `module:attribute`.
fn looks_like_a_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 200
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || c == ':')
        && text
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
}

fn is_main_guard(test: &Expr) -> bool {
    let Expr::Compare(compare) = test else {
        return false;
    };
    let [left, right] = &*compare.operands else {
        return false;
    };
    let is_name = |e: &Expr| matches!(e, Expr::Name(n) if n.id.as_str() == "__name__");
    let is_main = |e: &Expr| string_literal(e) == Some("__main__");
    (is_name(left) && is_main(right)) || (is_main(left) && is_name(right))
}

fn decorator(expr: &Expr) -> Decorator {
    let (callee, autouse) = match expr {
        Expr::Call(call) => (
            &*call.func,
            call.arguments.keywords.iter().any(|keyword| {
                keyword
                    .arg
                    .as_ref()
                    .is_some_and(|arg| arg.id.as_str() == "autouse")
                    && matches!(keyword.value, Expr::BooleanLiteral(ref b) if b.value)
            }),
        ),
        other => (other, false),
    };
    let last = chain(callee)
        .map(|(base, attrs)| attrs.last().cloned().unwrap_or(base))
        .unwrap_or_default();
    Decorator { last, autouse }
}

impl Collector<'_> {
    fn position(&self, offset: TextSize) -> (usize, usize) {
        let position = self.lines.line_column(offset, self.text);
        (position.line.get(), position.column.get())
    }

    fn bound(&self, name: &str, offset: TextSize) -> Bound {
        let (line, column) = self.position(offset);
        Bound {
            name: name.to_owned(),
            line,
            column,
            owner: self.owner,
        }
    }

    fn type_ref(&self, expr: &Expr) -> Option<TypeRef> {
        annotated_type(expr).map(|(base, attrs)| TypeRef {
            base,
            attrs,
            scope: self.scope,
        })
    }

    /// What an assigned value says about its type.
    fn value_type(&self, value: &Expr) -> Option<TypeSource> {
        match value {
            Expr::Name(name) => Some(TypeSource::Name {
                name: name.id.to_string(),
                scope: self.scope,
            }),
            Expr::Call(call) => chain(&call.func).map(|(base, attrs)| {
                TypeSource::Call(TypeRef {
                    base,
                    attrs,
                    scope: self.scope,
                })
            }),
            _ => None,
        }
    }

    /// `self.attr = value` in a method, or `attr: T` in a class body: a type for the class's attribute.
    fn attribute_type(&mut self, target: &Expr, source: Option<TypeSource>) {
        let Some(source) = source else {
            return;
        };
        let (class, attr) = match target {
            Expr::Attribute(attribute) => match (&*attribute.value, &self.receiver) {
                (Expr::Name(name), Some((receiver, class))) if name.id.as_str() == receiver => {
                    (*class, attribute.attr.id.to_string())
                }
                _ => return,
            },
            Expr::Name(name) if self.index.scopes[self.scope].kind == ScopeKind::Class => {
                match self.class {
                    Some(class) => (class, name.id.to_string()),
                    None => return,
                }
            }
            _ => return,
        };
        self.index.attr_types.push(AttrType {
            class,
            attr,
            source,
        });
    }

    fn reference(&mut self, kind: RefKind) {
        self.index.refs.push(Ref {
            scope: self.scope,
            owner: self.owner,
            kind,
        });
    }

    fn bind(&mut self, name: &str, binding: Binding) {
        let scope = if self.index.scopes[self.scope].globals.contains(name) {
            MODULE_SCOPE
        } else {
            self.scope
        };
        self.index.scopes[scope]
            .bindings
            .entry(name.to_owned())
            .or_default()
            .push(binding);
    }

    fn parent_def(&self) -> Option<DefId> {
        match self.owner {
            Owner::Module => None,
            Owner::Def(id) => Some(id),
        }
    }

    fn new_def(&mut self, name: &str, kind: DefKind, offset: TextSize) -> DefId {
        let (line, column) = self.position(offset);
        self.index.defs.push(Def {
            name: name.to_owned(),
            kind,
            parent: self.parent_def(),
            module_level: self.scope == MODULE_SCOPE,
            line,
            body_lines: None,
            column,
            decorators: Vec::new(),
            bases: Vec::new(),
            class_scope: None,
            true_keywords: Vec::new(),
            base_chains: Vec::new(),
            bound_in: self.scope,
            returns: None,
            returns_self: false,
        });
        self.index.defs.len() - 1
    }

    fn push_scope(&mut self, kind: ScopeKind) -> ScopeId {
        self.index.scopes.push(Scope::new(kind, Some(self.scope)));
        self.index.scopes.len() - 1
    }

    /// The module a relative import names, made absolute from this file's own name.
    fn absolute(&self, module: Option<&str>, level: u32) -> String {
        if level == 0 {
            return module.unwrap_or_default().to_owned();
        }
        let mut parts: Vec<&str> = self.index.facts.primary.split('.').collect();
        if !self.index.facts.is_package {
            parts.pop();
        }
        for _ in 1..level {
            parts.pop();
        }
        if let Some(module) = module {
            parts.push(module);
        }
        parts.join(".")
    }

    fn function_def(&mut self, function: &ast::StmtFunctionDef) {
        let in_class = self.index.scopes[self.scope].kind == ScopeKind::Class;
        let kind = if in_class {
            DefKind::Method
        } else {
            DefKind::Function
        };
        let name = function.name.id.as_str();
        let id = self.new_def(name, kind, function.name.start());
        if let Some(first) = function.body.first() {
            self.index.defs[id].body_lines = Some((
                self.position(first.start()).0,
                self.position(function.end()).0,
            ));
        }
        if self.scope == MODULE_SCOPE && name == "__getattr__" {
            self.index.dynamic = true;
        }
        self.bind(name, Binding::Def(id));
        let outer_owner = std::mem::replace(&mut self.owner, Owner::Def(id));
        for item in &function.decorator_list {
            self.index.defs[id]
                .decorators
                .push(decorator(&item.expression));
            self.visit_expr(&item.expression);
        }
        let parameters = &function.parameters;
        let all = parameters
            .posonlyargs
            .iter()
            .chain(&parameters.args)
            .chain(&parameters.kwonlyargs);
        for parameter in all.clone() {
            if let Some(default) = &parameter.default {
                self.visit_expr(default);
            }
            if let Some(annotation) = &parameter.parameter.annotation {
                self.visit_expr(annotation);
            }
        }
        for parameter in parameters.vararg.iter().chain(&parameters.kwarg) {
            if let Some(annotation) = &parameter.annotation {
                self.visit_expr(annotation);
            }
        }
        if let Some(returns) = &function.returns {
            self.visit_expr(returns);
            self.index.defs[id].returns = self.type_ref(returns);
            self.index.defs[id].returns_self = kind == DefKind::Method
                && annotated_type(returns)
                    .is_some_and(|(base, attrs)| attrs.last().unwrap_or(&base) == "Self");
        }
        let annotations: Vec<Option<TypeRef>> = parameters
            .posonlyargs
            .iter()
            .chain(&parameters.args)
            .chain(&parameters.kwonlyargs)
            .map(|p| {
                p.parameter
                    .annotation
                    .as_deref()
                    .and_then(|a| self.type_ref(a))
            })
            .chain(
                parameters
                    .vararg
                    .iter()
                    .chain(&parameters.kwarg)
                    .map(|_| None),
            )
            .collect();
        // The class this is a method of: what owned the definition before the method itself took over.
        let class = match outer_owner {
            Owner::Def(class) if kind == DefKind::Method => Some(class),
            _ => None,
        };
        let outer_scope = self.scope;
        self.scope = self.push_scope(ScopeKind::Function);
        let names = all.map(|parameter| &parameter.parameter.name).chain(
            parameters
                .vararg
                .iter()
                .chain(&parameters.kwarg)
                .map(|p| &p.name),
        );
        let decorators = &self.index.defs[id].decorators;
        let is_static = decorators.iter().any(|d| d.last == "staticmethod");
        let fixed = is_stub(&function.body)
            || (name.starts_with("__") && name.ends_with("__"))
            || decorators
                .iter()
                .any(|d| SIGNATURE_FIXED_BY.contains(&d.last.as_str()));
        let outer_receiver = self.receiver.clone();
        for ((position, parameter), annotation) in names.enumerate().zip(annotations) {
            let receiver = position == 0 && kind == DefKind::Method && !is_static;
            if receiver {
                self.receiver = class.map(|class| (parameter.id.to_string(), class));
            }
            let param = ParamDef {
                bound: self.bound(parameter.id.as_str(), parameter.start()),
                required: fixed || receiver || parameter.id.as_str().starts_with('_'),
                annotation,
                receiver_of: class.filter(|_| receiver),
            };
            self.index.params.push(param);
            let binding = Binding::Param(self.index.params.len() - 1);
            self.bind(parameter.id.as_str(), binding);
            if self.index.facts.is_test {
                self.index.test_params.push(parameter.id.to_string());
            }
        }
        let outer_class = self.class.take();
        self.visit_body(&function.body);
        self.class = outer_class;
        self.receiver = outer_receiver;
        self.scope = outer_scope;
        self.owner = outer_owner;
    }

    fn class_def(&mut self, class: &ast::StmtClassDef) {
        let name = class.name.id.as_str();
        let id = self.new_def(name, DefKind::Class, class.name.start());
        self.bind(name, Binding::Def(id));
        let outer_owner = std::mem::replace(&mut self.owner, Owner::Def(id));
        for item in &class.decorator_list {
            self.index.defs[id]
                .decorators
                .push(decorator(&item.expression));
            self.visit_expr(&item.expression);
        }
        if let Some(arguments) = &class.arguments {
            for keyword in &arguments.keywords {
                if let (Some(arg), Expr::BooleanLiteral(value)) = (&keyword.arg, &keyword.value) {
                    if value.value {
                        self.index.defs[id].true_keywords.push(arg.id.to_string());
                    }
                }
            }
            for base in &arguments.args {
                if let Some((first, attrs)) = chain(base) {
                    self.index.defs[id]
                        .bases
                        .push(attrs.last().cloned().unwrap_or_else(|| first.clone()));
                    self.index.defs[id].base_chains.push((first, attrs));
                }
            }
            self.visit_arguments(arguments);
        }
        let outer_scope = self.scope;
        self.scope = self.push_scope(ScopeKind::Class);
        self.index.defs[id].class_scope = Some(self.scope);
        let outer_class = self.class.replace(id);
        let outer_receiver = self.receiver.take();
        self.visit_body(&class.body);
        self.receiver = outer_receiver;
        self.class = outer_class;
        self.scope = outer_scope;
        self.owner = outer_owner;
    }

    fn import_binding(
        &mut self,
        bound: &str,
        import: Import,
        alias: &ast::Alias,
        explicit_reexport: bool,
    ) {
        let bound_at = self.bound(bound, alias.start());
        self.index.imports.push(ImportDef {
            bound: bound_at,
            explicit_reexport,
        });
        let id = self.index.imports.len() - 1;
        self.bind(bound, Binding::Import(import, id));
    }

    fn import(&mut self, import: &ast::StmtImport) {
        for alias in &import.names {
            let dotted = alias.name.id.to_string();
            self.reference(RefKind::Execute(dotted.clone()));
            self.index
                .imported
                .insert(dotted.split('.').next().unwrap_or_default().to_owned());
            match &alias.asname {
                Some(asname) => {
                    let reexport = asname.id.as_str() == dotted;
                    self.import_binding(
                        asname.id.as_str(),
                        Import::Module(dotted),
                        alias,
                        reexport,
                    );
                }
                None => {
                    let first = dotted.split('.').next().unwrap_or_default().to_owned();
                    self.import_binding(&first.clone(), Import::Module(first), alias, false);
                }
            }
        }
    }

    fn import_from(&mut self, import: &ast::StmtImportFrom) {
        let module = self.absolute(import.module.as_ref().map(|m| m.id.as_str()), import.level);
        self.reference(RefKind::Execute(module.clone()));
        if import.level == 0 {
            self.index
                .imported
                .insert(module.split('.').next().unwrap_or_default().to_owned());
        }
        for alias in &import.names {
            let name = alias.name.id.as_str();
            if name == "*" {
                self.index.stars.push(module.clone());
                continue;
            }
            self.reference(RefKind::Execute(format!("{module}.{name}")));
            let bound = alias
                .asname
                .as_ref()
                .map_or(name, |asname| asname.id.as_str());
            let import = Import::From {
                module: module.clone(),
                name: name.to_owned(),
            };
            if module == "__future__" {
                self.bind(bound, Binding::Opaque);
            } else {
                let reexport = alias
                    .asname
                    .as_ref()
                    .is_some_and(|asname| asname.id.as_str() == name);
                self.import_binding(bound, import, alias, reexport);
            }
        }
    }

    /// `__all__ = [...]` at module level: the module refers to every name it lists.
    fn dunder_all(&mut self, value: &Expr) {
        let (Expr::List(ast::ExprList { elts, .. }) | Expr::Tuple(ast::ExprTuple { elts, .. })) =
            value
        else {
            return;
        };
        for name in elts.iter().filter_map(string_literal) {
            self.reference(RefKind::Chain {
                base: name.to_owned(),
                attrs: Vec::new(),
            });
        }
    }

    fn assign_targets<'a>(&mut self, targets: impl IntoIterator<Item = &'a Expr>) {
        self.assign_target = true;
        for target in targets {
            if matches!(target, Expr::Tuple(_) | Expr::List(_)) {
                self.unpacking = Some(self.unpackings);
                self.unpackings += 1;
            }
            self.visit_expr(target);
            self.unpacking = None;
        }
        self.assign_target = false;
    }

    fn call(&mut self, call: &ast::ExprCall) {
        let callee = chain(&call.func).map(|(base, attrs)| attrs.last().cloned().unwrap_or(base));
        let args = &call.arguments.args;
        match (callee.as_deref(), args.first()) {
            (Some("getattr"), Some(receiver)) => self.getattr(receiver, args.get(1)),
            (Some("__import__" | "import_module"), Some(first)) => match string_literal(first) {
                Some(module) => self.reference(RefKind::Execute(module.to_owned())),
                None => self.index.dynamic_import = true,
            },
            (Some("globals"), None) => self.index.dynamic = true,
            (Some("vars"), None) | (Some("locals" | "eval" | "exec"), _) => {
                if self.scope == MODULE_SCOPE {
                    self.index.dynamic = true;
                } else if let Some(function) = self.parent_def() {
                    self.index.reads_locals.insert(function);
                }
            }
            _ => {}
        }
    }

    fn getattr(&mut self, receiver: &Expr, name: Option<&Expr>) {
        let literal = name.and_then(string_literal);
        match (chain(receiver), literal) {
            (Some((base, mut attrs)), Some(name)) => {
                attrs.push(name.to_owned());
                self.reference(RefKind::Chain { base, attrs });
            }
            (None, Some(name)) => self.reference(RefKind::Attr(name.to_owned())),
            (Some((base, attrs)), None) => self.reference(RefKind::DynamicOn { base, attrs }),
            (None, None) => match receiver {
                Expr::Call(inner) => {
                    let imported = chain(&inner.func).is_some_and(|(b, a)| {
                        matches!(
                            a.last().unwrap_or(&b).as_str(),
                            "__import__" | "import_module"
                        )
                    });
                    match inner.arguments.args.first().and_then(string_literal) {
                        Some(module) if imported => {
                            self.reference(RefKind::DynamicModule(module.to_owned()))
                        }
                        _ => {}
                    }
                }
                // `getattr(sys.modules[__name__], name)`: this module, read by a computed name.
                Expr::Subscript(subscript)
                    if chain(&subscript.value)
                        .is_some_and(|(_, attrs)| attrs.last().is_some_and(|a| a == "modules")) =>
                {
                    self.index.dynamic = true;
                }
                _ => {}
            },
        }
    }

    fn attribute<'a>(&mut self, attribute: &'a ast::ExprAttribute) {
        if let Some((base, mut attrs)) = chain(&attribute.value) {
            attrs.push(attribute.attr.id.to_string());
            self.reference(RefKind::Chain { base, attrs });
            return;
        }
        // Not a plain dotted name: the innermost value is evaluated as usual. Attributes read from a call of a
        // dotted name are resolved through what it returns; from anything else, each may be any project
        // attribute of that name.
        let mut names = vec![attribute.attr.id.to_string()];
        let mut current: &'a Expr = &attribute.value;
        while let Expr::Attribute(inner) = current {
            names.push(inner.attr.id.to_string());
            current = &inner.value;
        }
        names.reverse();
        match current {
            Expr::Call(call) if chain(&call.func).is_some() => {
                let callee = chain(&call.func).unwrap_or_default();
                self.reference(RefKind::CallChain {
                    callee,
                    attrs: names,
                });
            }
            _ => {
                for name in names {
                    self.reference(RefKind::Attr(name));
                }
            }
        }
        self.visit_expr(current);
    }
}

impl<'a> Visitor<'a> for Collector<'_> {
    fn visit_body(&mut self, body: &'a [Stmt]) {
        if let Some(position) = body.iter().position(terminates) {
            if let Some(next) = body.get(position + 1) {
                let never = self.bound("", next.start());
                self.index.unreachable.push(never);
            }
        }
        for stmt in body {
            self.visit_stmt(stmt);
        }
    }

    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::FunctionDef(function) => self.function_def(function),
            Stmt::ClassDef(class) => self.class_def(class),
            Stmt::Import(import) => self.import(import),
            Stmt::ImportFrom(import) => self.import_from(import),
            Stmt::Assign(assign) => {
                self.visit_expr(&assign.value);
                let is_all = assign
                    .targets
                    .iter()
                    .any(|t| matches!(t, Expr::Name(n) if n.id.as_str() == "__all__"));
                if is_all && self.scope == MODULE_SCOPE {
                    self.dunder_all(&assign.value);
                }
                for target in &assign.targets {
                    let source = self.value_type(&assign.value);
                    self.attribute_type(target, source);
                }
                if let [Expr::Name(_)] = assign.targets.as_slice() {
                    self.pending_value = self.value_type(&assign.value);
                }
                self.assign_targets(&assign.targets);
                self.pending_value = None;
            }
            Stmt::AnnAssign(assign) => {
                self.visit_expr(&assign.annotation);
                let annotation = self
                    .type_ref(&assign.annotation)
                    .map(TypeSource::Annotation);
                self.attribute_type(&assign.target, annotation.clone());
                self.pending_value = annotation;
                match &assign.value {
                    Some(value) => {
                        self.visit_expr(value);
                        self.assign_targets([&*assign.target]);
                    }
                    None => self.visit_expr(&assign.target),
                }
                self.pending_value = None;
            }
            Stmt::AugAssign(assign) => {
                self.visit_expr(&assign.value);
                if let Expr::Name(name) = &*assign.target {
                    if name.id.as_str() == "__all__" && self.scope == MODULE_SCOPE {
                        self.dunder_all(&assign.value);
                    }
                    self.reference(RefKind::Chain {
                        base: name.id.to_string(),
                        attrs: Vec::new(),
                    });
                }
                self.visit_expr(&assign.target);
            }
            Stmt::Global(global) => {
                for name in &global.names {
                    self.index.scopes[self.scope]
                        .globals
                        .insert(name.id.to_string());
                }
            }
            Stmt::Nonlocal(nonlocal) => {
                self.index
                    .nonlocals
                    .extend(nonlocal.names.iter().map(|name| name.id.to_string()));
            }
            Stmt::If(branch) if self.scope == MODULE_SCOPE && is_main_guard(&branch.test) => {
                self.index.main_guard = true;
                walk_stmt(self, stmt);
            }
            Stmt::If(branch) if is_constant_false(&branch.test) => {
                if let Some(first) = branch.body.first() {
                    let never = self.bound("", first.start());
                    self.index.unreachable.push(never);
                }
                walk_stmt(self, stmt);
            }
            _ => walk_stmt(self, stmt),
        }
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) => match name.ctx {
                ExprContext::Load => self.reference(RefKind::Chain {
                    base: name.id.to_string(),
                    attrs: Vec::new(),
                }),
                ExprContext::Store => {
                    let binding = if self.assign_target && self.scope == MODULE_SCOPE {
                        let existing = self.index.scopes[MODULE_SCOPE]
                            .bindings
                            .get(name.id.as_str())
                            .and_then(|bindings| {
                                bindings.iter().find_map(|b| match b {
                                    Binding::Def(id)
                                        if self.index.defs[*id].kind == DefKind::Variable =>
                                    {
                                        Some(*id)
                                    }
                                    _ => None,
                                })
                            });
                        Binding::Def(existing.unwrap_or_else(|| {
                            self.new_def(name.id.as_str(), DefKind::Variable, name.start())
                        }))
                    } else if self.assign_target
                        && self.index.scopes[self.scope].kind == ScopeKind::Function
                        && !self.index.scopes[self.scope]
                            .globals
                            .contains(name.id.as_str())
                        && !name.id.as_str().starts_with('_')
                    {
                        let local = LocalDef {
                            bound: self.bound(name.id.as_str(), name.start()),
                            unpacking: self.unpacking,
                            value: self.pending_value.clone(),
                        };
                        self.index.locals.push(local);
                        Binding::Local(self.index.locals.len() - 1)
                    } else {
                        Binding::Opaque
                    };
                    self.bind(name.id.as_str(), binding);
                }
                ExprContext::Del => self.reference(RefKind::Chain {
                    base: name.id.to_string(),
                    attrs: Vec::new(),
                }),
                ExprContext::Invalid => {}
            },
            Expr::Attribute(attribute) => match attribute.ctx {
                ExprContext::Load => self.attribute(attribute),
                _ => {
                    let outer = std::mem::replace(&mut self.assign_target, false);
                    self.visit_expr(&attribute.value);
                    self.assign_target = outer;
                }
            },
            Expr::Subscript(_) if self.assign_target => {
                let outer = std::mem::replace(&mut self.assign_target, false);
                walk_expr(self, expr);
                self.assign_target = outer;
            }
            Expr::Call(call) => {
                self.call(call);
                walk_expr(self, expr);
            }
            Expr::StringLiteral(literal) => {
                let text = literal.value.to_str();
                if looks_like_a_name(text) {
                    self.reference(RefKind::Str(text.to_owned()));
                }
            }
            Expr::Lambda(lambda) => {
                if let Some(parameters) = &lambda.parameters {
                    for parameter in parameters.iter_non_variadic_params() {
                        if let Some(default) = &parameter.default {
                            self.visit_expr(default);
                        }
                    }
                }
                let outer_scope = self.scope;
                self.scope = self.push_scope(ScopeKind::Function);
                if let Some(parameters) = &lambda.parameters {
                    for parameter in parameters.iter() {
                        self.bind(parameter.name().id.as_str(), Binding::Opaque);
                    }
                }
                self.visit_expr(&lambda.body);
                self.scope = outer_scope;
            }
            _ => walk_expr(self, expr),
        }
    }
}
