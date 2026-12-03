//! Resolving references across files, and finding what the project's roots reach.
//!
//! Every module and every definition is a node. A reference adds an edge from the code it is in (its owner)
//! to what it resolves to. Edges are *strong* when the reference resolves, and *weak* when it only might
//! reach a definition: an attribute read from a value the analysis does not follow, a string naming it, a
//! decorator that may register it. What the roots reach through strong edges is used; what they reach only
//! through weak ones may be, and is reported for review; what nothing reaches is reported as unused.

mod classes;
mod explain;
mod roots;

pub use explain::{explain, Explanation, Status, Step};

use crate::catalogue::{self, Catalogue, ConventionRoots};
use crate::config::Mode;
use crate::finding::{Confidence, Finding, Rule};
use crate::index::{
    lookup, Binding, Bound, DefId, DefKind, FileIndex, Import, Owner, RefKind, TypeRef,
    MODULE_SCOPE,
};
use classes::{
    has_decorator, is_dunder, members, methods, ClassInfo, PROPERTY_ACCESSORS, PROPERTY_DECORATORS,
};
use roots::Root;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

/// Decorators that return the function they are given, or a wrapper of it, without registering it anywhere.
const TRANSPARENT_DECORATORS: &[&str] = &[
    "abstractmethod",
    "abstractproperty",
    "asynccontextmanager",
    "cache",
    "cached_property",
    "classmethod",
    "contextmanager",
    "dataclass",
    "deleter",
    "deprecated",
    "final",
    "getter",
    "lru_cache",
    "no_type_check",
    "overload",
    "override",
    "property",
    "setter",
    "staticmethod",
    "total_ordering",
    "wraps",
];
/// Resolution follows imports and re-exports; this bounds a cycle of them.
const MAX_DEPTH: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Target {
    Module(usize),
    Def(usize, DefId),
    /// A value the analysis does not follow: an attribute read from it might be anything of that name.
    Opaque,
    /// Something outside the project, or a builtin.
    External,
    /// An instance of the project's class: reading an attribute from it reads the class's.
    Instance(usize, DefId),
}

struct Project<'a> {
    files: &'a [FileIndex],
    /// The built-in catalogues and the project's own.
    catalogues: &'a [&'a Catalogue],
    modules: HashMap<&'a str, Vec<usize>>,
    /// The node of file `f`'s module is `base[f]`; its definition `d` is `base[f] + 1 + d`.
    base: Vec<usize>,
    nodes: usize,
    /// Definitions an attribute read can reach: module-level ones and methods, by name.
    by_name: HashMap<&'a str, Vec<usize>>,
    /// Per file: which imports, locals and parameters some reference resolved through.
    used: Vec<Used>,
    /// Each class's bases, resolved once every file is indexed.
    classes: OnceCell<HashMap<(usize, DefId), ClassInfo>>,
    /// Resolution results, each computed once: without them, names reassigned from themselves
    /// (`df = df.copy()`) make resolution exponential.
    memo: Memo,
}

#[derive(Default)]
struct Memo {
    names: RefCell<HashMap<(usize, usize, String), Vec<Target>>>,
    module_members: RefCell<HashMap<(usize, String), Vec<Target>>>,
    class_members: RefCell<HashMap<(usize, DefId, String), Vec<Target>>>,
    locals: RefCell<HashMap<(usize, usize), Vec<Target>>>,
}

/// `compute`'s result for `key`, computed once. While it is being computed, asking again (a cycle) gets a
/// value the analysis does not follow.
fn memoised<K: Hash + Eq + Clone>(
    cache: &RefCell<HashMap<K, Vec<Target>>>,
    key: K,
    compute: impl FnOnce() -> Vec<Target>,
) -> Vec<Target> {
    if let Some(found) = cache.borrow().get(&key) {
        return found.clone();
    }
    cache.borrow_mut().insert(key.clone(), vec![Target::Opaque]);
    let found = compute();
    cache.borrow_mut().insert(key, found.clone());
    found
}

struct Used {
    imports: Vec<Cell<bool>>,
    locals: Vec<Cell<bool>>,
    params: Vec<Cell<bool>>,
}

impl Used {
    fn new(file: &FileIndex) -> Self {
        let flags = |n: usize| vec![Cell::new(false); n];
        Self {
            imports: flags(file.imports.len()),
            locals: flags(file.locals.len()),
            params: flags(file.params.len()),
        }
    }
}

impl<'a> Project<'a> {
    fn new(files: &'a [FileIndex], catalogues: &'a [&'a Catalogue]) -> Self {
        let mut modules: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut base = Vec::with_capacity(files.len());
        let mut nodes = 0;
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for (f, file) in files.iter().enumerate() {
            for name in &file.facts.names {
                modules.entry(name.as_str()).or_default().push(f);
            }
            base.push(nodes);
            for (d, def) in file.defs.iter().enumerate() {
                if def.module_level || def.kind == DefKind::Method {
                    by_name
                        .entry(def.name.as_str())
                        .or_default()
                        .push(nodes + 1 + d);
                }
            }
            nodes += 1 + file.defs.len();
        }
        // A module with both a `.py` and a `.pyi` is the `.py`: the stub only describes it.
        for candidates in modules.values_mut() {
            if candidates.iter().any(|&f| !files[f].facts.is_stub) {
                candidates.retain(|&f| !files[f].facts.is_stub);
            }
        }
        Self {
            files,
            catalogues,
            modules,
            base,
            nodes,
            by_name,
            used: files.iter().map(Used::new).collect(),
            classes: OnceCell::new(),
            memo: Memo::default(),
        }
    }

    fn module_node(&self, f: usize) -> usize {
        self.base[f]
    }

    fn def_node(&self, f: usize, d: DefId) -> usize {
        self.base[f] + 1 + d
    }

    fn node(&self, target: Target) -> Option<usize> {
        match target {
            Target::Module(f) => Some(self.module_node(f)),
            Target::Def(f, d) => Some(self.def_node(f, d)),
            Target::Opaque | Target::External | Target::Instance(..) => None,
        }
    }

    fn modules_named(&self, name: &str) -> &[usize] {
        self.modules.get(name).map_or(&[], Vec::as_slice)
    }

    /// The modules file `f` gets by importing `name`: those of its own project, else any other's.
    fn modules_from(&self, f: usize, name: &str) -> Vec<usize> {
        let all = self.modules_named(name);
        let project = &self.files[f].facts.project;
        let own: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&m| self.files[m].facts.project == *project)
            .collect();
        if own.is_empty() {
            all.to_vec()
        } else {
            own
        }
    }

    fn resolve_name(&self, f: usize, scope: usize, name: &str, depth: usize) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        memoised(&self.memo.names, (f, scope, name.to_owned()), || {
            self.resolve_name_once(f, scope, name, depth)
        })
    }

    fn resolve_name_once(&self, f: usize, scope: usize, name: &str, depth: usize) -> Vec<Target> {
        let file = &self.files[f];
        if let Some(bindings) = lookup(file, scope, name) {
            return bindings
                .iter()
                .flat_map(|b| self.resolve_binding(f, b, depth + 1))
                .collect();
        }
        let starred: Vec<Target> = file
            .stars
            .iter()
            .flat_map(|module| self.modules_from(f, module))
            .flat_map(|m| {
                lookup(&self.files[m], MODULE_SCOPE, name)
                    .map(|_| self.resolve_name(m, MODULE_SCOPE, name, depth + 1))
                    .unwrap_or_default()
            })
            .collect();
        if starred.is_empty() {
            vec![Target::External]
        } else {
            starred
        }
    }

    fn resolve_binding(&self, f: usize, binding: &Binding, depth: usize) -> Vec<Target> {
        match binding {
            Binding::Def(d) => vec![Target::Def(f, *d)],
            Binding::Opaque => vec![Target::Opaque],
            Binding::Local(id) => {
                self.used[f].locals[*id].set(true);
                match &self.files[f].locals[*id].value {
                    Some(value) => memoised(&self.memo.locals, (f, *id), || {
                        self.source_targets(f, value, depth + 1)
                    }),
                    None => vec![Target::Opaque],
                }
            }
            Binding::Param(id) => {
                self.used[f].params[*id].set(true);
                let param = &self.files[f].params[*id];
                match (param.receiver_of, &param.annotation) {
                    (Some(class), _) => vec![Target::Instance(f, class)],
                    (None, Some(annotation)) => self.type_targets(f, annotation, depth + 1),
                    (None, None) => vec![Target::Opaque],
                }
            }
            Binding::Import(import, id) => {
                self.used[f].imports[*id].set(true);
                self.resolve_import(f, import, depth)
            }
        }
    }

    fn resolve_import(&self, f: usize, import: &Import, depth: usize) -> Vec<Target> {
        match import {
            Import::Module(dotted) => {
                let found = self.modules_from(f, dotted);
                if found.is_empty() {
                    vec![Target::External]
                } else {
                    found.iter().map(|&m| Target::Module(m)).collect()
                }
            }
            Import::From { module, name } => {
                let found = self.modules_from(f, module);
                if found.is_empty() {
                    return vec![Target::External];
                }
                found
                    .iter()
                    .flat_map(|&m| self.member(Target::Module(m), name, depth + 1))
                    .collect()
            }
        }
    }

    /// What reading `attr` from `target` reaches.
    fn member(&self, target: Target, attr: &str, depth: usize) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        match target {
            Target::Module(m) => memoised(&self.memo.module_members, (m, attr.to_owned()), || {
                self.module_member(m, attr, depth)
            }),
            Target::Def(f, d) | Target::Instance(f, d)
                if self.files[f].defs[d].kind == DefKind::Class =>
            {
                self.class_lookup(f, d, attr, depth + 1)
            }
            // A property's value is the instance its lookup also returned: the method itself has nothing to read.
            Target::Def(f, d)
                if self.files[f].defs[d].kind == DefKind::Method
                    && has_decorator(&self.files[f], d, PROPERTY_DECORATORS) =>
            {
                Vec::new()
            }
            Target::Def(..) | Target::Instance(..) => vec![Target::Opaque],
            Target::Opaque => vec![Target::Opaque],
            Target::External => vec![Target::External],
        }
    }

    fn module_member(&self, m: usize, attr: &str, depth: usize) -> Vec<Target> {
        let file = &self.files[m];
        let mut found = match file.scopes[MODULE_SCOPE].bindings.get(attr) {
            Some(bindings) => bindings
                .iter()
                .flat_map(|b| self.resolve_binding(m, b, depth + 1))
                .collect(),
            None => Vec::new(),
        };
        for name in &file.facts.names {
            found.extend(
                self.modules_from(m, &format!("{name}.{attr}"))
                    .into_iter()
                    .map(Target::Module),
            );
        }
        if found.is_empty() {
            found.push(Target::Opaque);
        }
        found
    }

    /// `a.b.c` or `a.b:c`: the longest module prefix, then attributes read from it.
    fn resolve_dotted(&self, text: &str) -> Vec<Target> {
        self.dotted(text).0
    }

    /// What the whole of the dotted name `text` names, without the modules and classes on the way.
    fn resolve_dotted_exact(&self, text: &str) -> Vec<Target> {
        self.dotted(text).1
    }

    /// Everything a dotted name reaches on the way, and what its last part names.
    fn dotted(&self, text: &str) -> (Vec<Target>, Vec<Target>) {
        let (module_part, attr_part) = match text.split_once(':') {
            Some((module, attrs)) => (module, Some(attrs)),
            None => (text, None),
        };
        let parts: Vec<&str> = module_part.split('.').collect();
        let split = (1..=parts.len())
            .rev()
            .find(|&n| !self.modules_named(&parts[..n].join(".")).is_empty());
        let Some(split) = split else {
            return (Vec::new(), Vec::new());
        };
        if attr_part.is_some() && split != parts.len() {
            return (Vec::new(), Vec::new());
        }
        let mut current: Vec<Target> = self
            .modules_named(&parts[..split].join("."))
            .iter()
            .map(|&m| Target::Module(m))
            .collect();
        let rest = parts[split..]
            .iter()
            .copied()
            .chain(attr_part.into_iter().flat_map(|a| a.split('.')));
        let mut reached = current.clone();
        for attr in rest {
            current = current
                .into_iter()
                .flat_map(|t| self.member(t, attr, 0))
                .filter(|t| matches!(t, Target::Module(_) | Target::Def(..)))
                .collect();
            reached.extend(current.iter().copied());
        }
        (reached, current)
    }

    fn mentioned_module(&self, f: usize, mentions: &HashSet<String>) -> bool {
        self.files[f].facts.names.iter().any(|name| {
            mentions.iter().any(|mention| {
                mention == name
                    || mention.starts_with(&format!("{name}."))
                    || mention.starts_with(&format!("{name}:"))
            })
        })
    }
}

#[derive(Default)]
struct Graph {
    strong: Vec<Vec<usize>>,
    weak: Vec<Vec<usize>>,
    incoming: Vec<usize>,
    strong_roots: Vec<(usize, Root)>,
    weak_roots: Vec<(usize, Root)>,
}

impl Graph {
    fn new(nodes: usize) -> Self {
        Self {
            strong: vec![Vec::new(); nodes],
            weak: vec![Vec::new(); nodes],
            incoming: vec![0; nodes],
            ..Self::default()
        }
    }

    fn edge(&mut self, from: usize, to: usize, strong: bool) {
        if from == to {
            return;
        }
        if strong {
            self.strong[from].push(to);
        } else {
            self.weak[from].push(to);
        }
        self.incoming[to] += 1;
    }

    fn root(&mut self, node: usize, strong: bool, why: Root) {
        if strong {
            self.strong_roots.push((node, why));
        } else {
            self.weak_roots.push((node, why));
        }
    }

    fn reach(&self, weak: bool) -> Vec<bool> {
        let mut seen = vec![false; self.strong.len()];
        let roots = self.strong_roots.iter().chain(if weak {
            self.weak_roots.as_slice()
        } else {
            &[]
        });
        let mut queue: VecDeque<usize> = roots.map(|(node, _)| *node).collect();
        while let Some(node) = queue.pop_front() {
            if std::mem::replace(&mut seen[node], true) {
                continue;
            }
            queue.extend(self.strong[node].iter().copied());
            if weak {
                queue.extend(self.weak[node].iter().copied());
            }
        }
        seen
    }
}

struct Builder<'p, 'a> {
    project: &'p Project<'a>,
    graph: Graph,
    /// Protocol members, and the methods implementing them.
    protocol_members: HashSet<usize>,
    mentions: HashSet<String>,
    dynamic_files: HashSet<usize>,
}

impl Builder<'_, '_> {
    fn by_name(&mut self, from: usize, name: &str) {
        if let Some(targets) = self.project.by_name.get(name) {
            for &to in targets {
                self.graph.edge(from, to, false);
            }
        }
    }

    fn edges_to(&mut self, from: usize, targets: &[Target]) {
        for &target in targets {
            if let Some(to) = self.project.node(target) {
                self.graph.edge(from, to, true);
            }
        }
    }

    fn chain(
        &mut self,
        f: usize,
        scope: usize,
        from: usize,
        base: &str,
        attrs: &[String],
    ) -> Vec<Target> {
        let current = self.project.resolve_name(f, scope, base, 0);
        self.edges_to(from, &current);
        self.attributes(from, current, attrs)
    }

    /// Read `attrs` one after another from `current`, adding an edge to each thing reached. Once a value is
    /// one the analysis does not follow, each later attribute may be anything of that name.
    fn attributes(
        &mut self,
        from: usize,
        mut current: Vec<Target>,
        attrs: &[String],
    ) -> Vec<Target> {
        let mut opaque = current.contains(&Target::Opaque);
        current.retain(|t| *t != Target::Opaque);
        for attr in attrs {
            if opaque {
                self.by_name(from, attr);
                continue;
            }
            let next: Vec<Target> = current
                .iter()
                .flat_map(|&t| self.project.member(t, attr, 0))
                .collect();
            self.edges_to(from, &next);
            opaque = next.contains(&Target::Opaque);
            current = next.into_iter().filter(|t| *t != Target::Opaque).collect();
        }
        current
    }

    fn execute(&mut self, f: usize, from: usize, dotted: &str) {
        let parts: Vec<&str> = dotted.split('.').collect();
        for n in 1..=parts.len() {
            let modules = self.project.modules_from(f, &parts[..n].join("."));
            for m in modules {
                let to = self.project.module_node(m);
                self.graph.edge(from, to, true);
            }
        }
    }

    fn string(&mut self, f: usize, scope: usize, from: usize, text: &str) {
        self.mentions.insert(text.to_owned());
        // A name in a string, such as a quoted annotation, uses the binding it names in this scope.
        let first = text.split(['.', ':']).next().unwrap_or(text);
        if let Some(bindings) = lookup(&self.project.files[f], scope, first) {
            for binding in bindings {
                self.project.resolve_binding(f, binding, 0);
            }
        }
        if text.contains(['.', ':']) {
            let targets = self.project.resolve_dotted(text);
            if targets.is_empty() {
                let last = text.rsplit(['.', ':']).next().unwrap_or(text).to_owned();
                self.by_name(from, &last);
            } else {
                self.edges_to(from, &targets);
            }
        } else {
            self.by_name(from, text);
        }
    }

    fn references(&mut self, f: usize) {
        let project = self.project;
        let file = &project.files[f];
        for reference in &file.refs {
            let from = match reference.owner {
                Owner::Module => project.module_node(f),
                Owner::Def(d) => project.def_node(f, d),
            };
            match &reference.kind {
                RefKind::Chain { base, attrs } => {
                    self.chain(f, reference.scope, from, base, attrs);
                }
                RefKind::Attr(name) => self.by_name(from, name),
                RefKind::Execute(dotted) => self.execute(f, from, dotted),
                RefKind::Str(text) => self.string(f, reference.scope, from, text),
                RefKind::DynamicOn { base, attrs } => {
                    for target in self.chain(f, reference.scope, from, base, attrs) {
                        match target {
                            Target::Module(m) => {
                                self.dynamic_files.insert(m);
                            }
                            // `getattr(self, name)`: any of the class's methods may be read.
                            Target::Def(cf, cd) | Target::Instance(cf, cd)
                                if project.files[cf].defs[cd].kind == DefKind::Class =>
                            {
                                for (_, method) in methods(&project.files[cf], cd) {
                                    self.graph.root(
                                        project.def_node(cf, method),
                                        false,
                                        Root::GetattrOnSelf,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
                RefKind::CallChain { callee, attrs } => {
                    let callee = TypeRef {
                        base: callee.0.clone(),
                        attrs: callee.1.clone(),
                        scope: reference.scope,
                    };
                    let returned = project.call_result(f, &callee, 0);
                    self.attributes(from, returned, attrs);
                }
                RefKind::DynamicModule(dotted) => {
                    self.dynamic_files
                        .extend(project.modules_named(dotted).iter().copied());
                }
            }
        }
    }

    fn structure(&mut self, f: usize) {
        let project = self.project;
        let file = &project.files[f];
        let module = project.module_node(f);
        for name in &file.facts.names {
            let mut parent = name.as_str();
            while let Some((up, _)) = parent.rsplit_once('.') {
                parent = up;
                for p in project.modules_from(f, parent) {
                    self.graph.edge(module, project.module_node(p), true);
                }
            }
        }
        for (d, def) in file.defs.iter().enumerate() {
            if def.kind == DefKind::Class {
                self.class_members(f, d);
            }
        }
    }

    /// A class's members used without the project naming them: dunders Python calls, hooks a framework uses,
    /// and overrides, which are used wherever what they override is (and the other way round).
    fn class_members(&mut self, f: usize, class: DefId) {
        let project = self.project;
        let file = &project.files[f];
        let class_node = project.def_node(f, class);
        let ancestors = project.ancestors(f, class);
        for (name, member) in members(file, class) {
            let node = project.def_node(f, member);
            if is_dunder(name) || project.is_hook(f, class, name) {
                self.graph.edge(class_node, node, true);
            }
            for &(af, ad) in &ancestors {
                for (inherited, base_member) in members(&project.files[af], ad) {
                    if inherited == name {
                        let base_node = project.def_node(af, base_member);
                        self.graph.edge(base_node, node, true);
                        self.graph.edge(node, base_node, true);
                    }
                }
            }
        }
    }

    /// A Protocol's members run wherever any class that implements it (by having all of them) runs them,
    /// and the other way round.
    fn protocols(&mut self) {
        let project = self.project;
        let classes: Vec<(usize, DefId)> = project
            .files
            .iter()
            .enumerate()
            .flat_map(|(f, file)| {
                file.defs
                    .iter()
                    .enumerate()
                    .filter(|(_, def)| def.kind == DefKind::Class)
                    .map(move |(d, _)| (f, d))
            })
            .collect();
        for &(pf, pd) in classes.iter().filter(|&&(f, d)| project.is_protocol(f, d)) {
            let members: Vec<(&str, DefId)> = methods(&project.files[pf], pd)
                .into_iter()
                .filter(|(name, _)| !is_dunder(name))
                .collect();
            if members.is_empty() {
                continue;
            }
            for &(_, member) in &members {
                self.protocol_members.insert(project.def_node(pf, member));
            }
            for &(cf, cd) in &classes {
                if (cf, cd) == (pf, pd) || project.is_protocol(cf, cd) {
                    continue;
                }
                let implemented = methods(&project.files[cf], cd);
                let complete = members
                    .iter()
                    .all(|(name, _)| implemented.iter().any(|(own, _)| own == name));
                if !complete {
                    continue;
                }
                for &(name, member) in &members {
                    for &(_, method) in implemented.iter().filter(|(own, _)| *own == name) {
                        let (a, b) = (project.def_node(pf, member), project.def_node(cf, method));
                        self.graph.edge(a, b, true);
                        self.graph.edge(b, a, true);
                        self.protocol_members.insert(b);
                    }
                }
            }
        }
    }

    fn file_roots(&mut self, f: usize, fixtures: &HashSet<&str>, conventions: &ConventionRoots) {
        let project = self.project;
        let file = &project.files[f];
        let facts = &file.facts;
        let convention = conventions.names_for(&facts.absolute);
        let runs = if facts.is_test {
            Some(Root::TestFile)
        } else if facts.is_main {
            Some(Root::MainModule)
        } else if facts.is_notebook {
            Some(Root::Notebook)
        } else if file.main_guard {
            Some(Root::MainGuard)
        } else {
            convention.map(|(_, framework)| Root::Convention(framework.to_owned()))
        };
        if let Some(why) = runs {
            self.graph.root(project.module_node(f), true, why);
        }
        if let Some((names, framework)) = convention {
            // A framework reads these names from the module, whether defined there or imported into it.
            for (name, bindings) in &file.scopes[MODULE_SCOPE].bindings {
                if names
                    .iter()
                    .any(|pattern| catalogue::hook_matches(pattern, name))
                {
                    for binding in bindings {
                        for node in project
                            .resolve_binding(f, binding, 0)
                            .into_iter()
                            .filter_map(|t| project.node(t))
                        {
                            self.graph
                                .root(node, true, Root::ConventionName(framework.to_owned()));
                        }
                    }
                }
            }
        }
        let active = active_catalogues(project.catalogues, file);
        for (d, def) in file.defs.iter().enumerate() {
            let node = project.def_node(f, d);
            if registered_class(file, d, &active) {
                self.graph.root(node, true, Root::RegisteredClass);
            }
            let collected = facts.is_test
                && def.module_level
                && match def.kind {
                    DefKind::Function => {
                        def.name.starts_with("test") || def.name.starts_with("pytest_")
                    }
                    DefKind::Class => {
                        def.name.starts_with("Test")
                            || def.bases.iter().any(|b| b.ends_with("TestCase"))
                    }
                    _ => false,
                };
            if collected {
                self.graph.root(node, true, Root::Collected);
                if def.kind == DefKind::Class {
                    // pytest runs a test class's `test*` methods and its setup and teardown.
                    for (name, method) in methods(file, d) {
                        let lower = name.to_ascii_lowercase();
                        if ["test", "setup", "teardown", "asyncsetup", "asyncteardown"]
                            .iter()
                            .any(|prefix| lower.starts_with(prefix))
                        {
                            self.graph
                                .root(project.def_node(f, method), true, Root::Collected);
                        }
                    }
                }
            }
            for decorator in &def.decorators {
                let registers = active
                    .iter()
                    .any(|catalogue| catalogue.registers.contains(&decorator.last));
                if registers {
                    self.graph
                        .root(node, true, Root::Registered(decorator.last.clone()));
                } else if decorator.last == "fixture" {
                    let requested = decorator.autouse || fixtures.contains(def.name.as_str());
                    self.graph.root(node, requested, Root::Fixture);
                } else if !TRANSPARENT_DECORATORS.contains(&decorator.last.as_str()) {
                    self.graph
                        .root(node, false, Root::Decorator(decorator.last.clone()));
                }
            }
        }
    }

    /// Something used from outside the project. A class is used with its interface: code outside calls its
    /// public methods.
    fn external_root(&mut self, target: Target, why: &Root) {
        let project = self.project;
        let Some(node) = project.node(target) else {
            return;
        };
        self.graph.root(node, true, why.clone());
        if let Target::Def(f, d) = target {
            if project.files[f].defs[d].kind == DefKind::Class {
                for (name, method) in methods(&project.files[f], d) {
                    if !name.starts_with('_') {
                        self.graph
                            .root(project.def_node(f, method), true, why.clone());
                    }
                }
            }
        }
    }

    fn declared_roots(&mut self, inputs: &Inputs) {
        let declared = inputs
            .entry_points
            .iter()
            .map(|reference| (reference, Root::EntryPoint(reference.clone())))
            .chain(
                inputs
                    .roots
                    .iter()
                    .map(|reference| (reference, Root::Configured(reference.clone()))),
            );
        for (reference, why) in declared {
            for target in self.project.resolve_dotted(reference) {
                self.external_root(target, &why);
            }
        }
        let config_words = inputs.config_words;
        for word in config_words {
            self.mentions.insert(word.clone());
            // A class named in config (Hydra's `_target_`) is instantiated: its methods run through framework
            // hooks or the project's own calls, not because the config names the class.
            if word.contains(['.', ':']) {
                let targets = self.project.resolve_dotted(word);
                for node in targets.into_iter().filter_map(|t| self.project.node(t)) {
                    self.graph.root(node, true, Root::Config(word.clone()));
                }
            }
            for piece in word.split(['.', ':']) {
                if let Some(nodes) = self.project.by_name.get(piece) {
                    for &node in nodes {
                        self.graph.root(node, false, Root::ConfigName(word.clone()));
                    }
                }
            }
        }
    }

    /// With no roots at all the project is a library: every module is imported by someone, and every public
    /// name is used by someone.
    fn library_roots(&mut self) {
        let project = self.project;
        for (f, file) in project.files.iter().enumerate() {
            self.graph.root(project.module_node(f), true, Root::Library);
            let private_module = file
                .facts
                .primary
                .split('.')
                .any(|part| part.starts_with('_') && part != "__init__");
            for (d, def) in file.defs.iter().enumerate() {
                if def.module_level && !def.name.starts_with('_') && !private_module {
                    self.external_root(Target::Def(f, d), &Root::Library);
                }
            }
        }
    }
}

/// The framework catalogues that apply in `file`: those of the frameworks it imports.
fn active_catalogues<'c>(catalogues: &[&'c Catalogue], file: &FileIndex) -> Vec<&'c Catalogue> {
    catalogues
        .iter()
        .copied()
        .filter(|catalogue| catalogue.applies(&file.imported))
        .collect()
}

/// A class the framework registers by how it is declared: `table=True`, or a `__tablename__`.
fn registered_class(file: &FileIndex, d: DefId, active: &[&Catalogue]) -> bool {
    let def = &file.defs[d];
    let attributes = def.class_scope.map(|scope| &file.scopes[scope].bindings);
    active.iter().any(|catalogue| {
        def.true_keywords
            .iter()
            .any(|keyword| catalogue.registering_keywords.contains(keyword))
            || catalogue
                .registering_attributes
                .iter()
                .any(|name| attributes.is_some_and(|bindings| bindings.contains_key(name)))
    })
}

/// The framework whose model or schema a class is, by its base.
fn model_of<'c>(catalogues: &[&'c Catalogue], file: &FileIndex, d: DefId) -> Option<&'c Catalogue> {
    let bases = &file.defs[d].bases;
    active_catalogues(catalogues, file)
        .into_iter()
        .find(|catalogue| bases.iter().any(|base| catalogue.models.contains(base)))
}

struct Reached {
    strong: Vec<bool>,
    weak: Vec<bool>,
}

fn is_reportable(name: &str) -> bool {
    name != "_" && !(name.starts_with("__") && name.ends_with("__"))
}

fn module_findings(
    project: &Project,
    reached: &Reached,
    f: usize,
    mentions: &HashSet<String>,
    dynamic_import: bool,
) -> Option<Finding> {
    let file = &project.files[f];
    let node = project.module_node(f);
    if reached.strong[node] {
        return None;
    }
    let weakly = reached.weak[node];
    // Only the topmost unreached package is reported: everything inside it is unreached with it.
    let parent = file
        .facts
        .primary
        .rsplit_once('.')
        .map(|(parent, _)| parent);
    let parent_unreached = parent.is_some_and(|parent| {
        project.modules_from(f, parent).into_iter().any(|p| {
            let parent_node = project.module_node(p);
            if weakly {
                !reached.strong[parent_node]
            } else {
                !reached.weak[parent_node]
            }
        })
    });
    if parent_unreached {
        return None;
    }
    let sure = !weakly && !dynamic_import && !project.mentioned_module(f, mentions);
    let message = if sure {
        format!("module `{}` is never imported", file.facts.primary)
    } else {
        format!("module `{}` may be unused: nothing that runs imports it, though it could be loaded by name", file.facts.primary)
    };
    Some(Finding {
        path: file.facts.path.clone(),
        cell: None,
        ran: None,
        line: 1,
        column: 1,
        rule: Rule::UnreachedModule,
        name: Some(file.facts.primary.clone()),
        message,
        confidence: if sure {
            Confidence::High
        } else {
            Confidence::Review
        },
    })
}

fn method_rule(
    file: &FileIndex,
    d: DefId,
    node: usize,
    protocol_members: &HashSet<usize>,
) -> Option<Rule> {
    if has_decorator(file, d, PROPERTY_ACCESSORS) {
        None
    } else if has_decorator(file, d, PROPERTY_DECORATORS) {
        Some(Rule::UnusedProperty)
    } else if protocol_members.contains(&node) {
        Some(Rule::UnusedProtocolMember)
    } else {
        Some(Rule::UnusedMethod)
    }
}

fn def_findings(
    project: &Project,
    graph: &Graph,
    reached: &Reached,
    protocol_members: &HashSet<usize>,
    f: usize,
    findings: &mut Vec<Finding>,
) {
    let file = &project.files[f];
    let module_strong = reached.strong[project.module_node(f)];
    for (d, def) in file.defs.iter().enumerate() {
        let node = project.def_node(f, d);
        let rule = match def.kind {
            DefKind::Function => Rule::UnusedFunction,
            DefKind::Class if model_of(project.catalogues, file, d).is_some() => Rule::UnusedModel,
            DefKind::Class => Rule::UnusedClass,
            // A notebook's top-level names are left for the person running it to inspect.
            DefKind::Variable if file.facts.is_notebook && def.module_level => continue,
            DefKind::Variable => Rule::UnusedVariable,
            DefKind::Method => match method_rule(file, d, node, protocol_members) {
                Some(rule) => rule,
                None => continue,
            },
        };
        if reached.strong[node] || !is_reportable(&def.name) {
            continue;
        }
        let weakly = reached.weak[node];
        let parent_covers = def.parent.is_some_and(|p| {
            let parent = project.def_node(f, p);
            !reached.weak[parent] || (weakly && !reached.strong[parent])
        });
        if parent_covers {
            continue;
        }
        let what = match rule {
            Rule::UnusedModel => model_of(project.catalogues, file, d)
                .map_or_else(String::new, |catalogue| {
                    format!("{} model class", catalogue.name)
                }),
            Rule::UnusedClass => "class".to_owned(),
            Rule::UnusedVariable => "variable".to_owned(),
            Rule::UnusedMethod => "method".to_owned(),
            Rule::UnusedProperty => "property".to_owned(),
            Rule::UnusedProtocolMember => "Protocol member".to_owned(),
            _ => "function".to_owned(),
        };
        // A member of a class deriving from an unknown library class may override one the library uses.
        let open_class = matches!(def.kind, DefKind::Method | DefKind::Class)
            && def
                .parent
                .is_some_and(|class| !project.class_closed(f, class));
        let sure = !weakly && module_strong && !open_class;
        let message = if !sure {
            format!("{what} `{}` may be unused: it is only reached by name, through a decorator, a string, getattr or an attribute the analysis cannot follow", def.name)
        } else if graph.incoming[node] == 0 {
            format!("{what} `{}` is never used", def.name)
        } else {
            format!(
                "{what} `{}` is only used by code that is itself unused",
                def.name
            )
        };
        findings.push(Finding {
            path: file.facts.path.clone(),
            cell: None,
            ran: None,
            line: def.line,
            column: def.column,
            rule,
            name: Some(def.name.clone()),
            message,
            confidence: if sure {
                Confidence::High
            } else {
                Confidence::Review
            },
        });
    }
}

fn owner_reached(project: &Project, reached: &Reached, f: usize, owner: Owner) -> bool {
    match owner {
        Owner::Module => reached.weak[project.module_node(f)],
        Owner::Def(d) => reached.weak[project.def_node(f, d)],
    }
}

fn bound_finding(
    file: &FileIndex,
    bound: &Bound,
    rule: Rule,
    message: String,
    confidence: Confidence,
) -> Finding {
    Finding {
        path: file.facts.path.clone(),
        cell: None,
        ran: None,
        line: bound.line,
        column: bound.column,
        rule,
        name: (!bound.name.is_empty()).then(|| bound.name.clone()),
        message,
        confidence,
    }
}

/// Unused imports, locals and parameters, and code that can never run, in code that is itself reached:
/// inside unused code, the unused definition is the finding.
fn binding_findings(
    project: &Project,
    reached: &Reached,
    f: usize,
    fixtures: &HashSet<&str>,
) -> Vec<Finding> {
    let file = &project.files[f];
    let used = &project.used[f];
    let live = |owner| owner_reached(project, reached, f, owner);
    let reads_locals = |owner| matches!(owner, Owner::Def(d) if file.reads_locals.contains(&d));
    let mut findings = Vec::new();
    for (i, import) in file.imports.iter().enumerate() {
        let bound = &import.bound;
        let requested_fixture = file.facts.is_test && fixtures.contains(bound.name.as_str());
        if used.imports[i].get()
            || import.explicit_reexport
            || requested_fixture
            || !live(bound.owner)
        {
            continue;
        }
        // A package's imports may be its public interface, and a module read dynamically may use any name.
        let sure = !file.facts.is_package && !file.dynamic;
        findings.push(bound_finding(
            file,
            bound,
            Rule::UnusedImport,
            format!("`{}` is imported but never used", bound.name),
            if sure {
                Confidence::High
            } else {
                Confidence::Review
            },
        ));
    }
    for (i, local) in file.locals.iter().enumerate() {
        let bound = &local.bound;
        let skipped = file.nonlocals.contains(&bound.name) || reads_locals(bound.owner);
        if used.locals[i].get() || skipped || !live(bound.owner) {
            continue;
        }
        // `a, b = pair` with `a` used names `b` for readability: unpacking needs a name for every element.
        let partly_used = local.unpacking.is_some_and(|group| {
            file.locals
                .iter()
                .zip(&used.locals)
                .any(|(other, used)| other.unpacking == Some(group) && used.get())
        });
        findings.push(bound_finding(
            file,
            bound,
            Rule::UnusedLocal,
            if partly_used {
                format!(
                    "local variable `{}` is never used, though others unpacked with it are",
                    bound.name
                )
            } else {
                format!("local variable `{}` is assigned but never used", bound.name)
            },
            if partly_used {
                Confidence::Review
            } else {
                Confidence::High
            },
        ));
    }
    for (i, param) in file.params.iter().enumerate() {
        let bound = &param.bound;
        if used.params[i].get() || param.required || reads_locals(bound.owner) || !live(bound.owner)
        {
            continue;
        }
        findings.push(bound_finding(
            file,
            bound,
            Rule::UnusedParameter,
            format!("parameter `{}` is never used", bound.name),
            Confidence::Review,
        ));
    }
    for never in &file.unreachable {
        findings.push(bound_finding(
            file,
            never,
            Rule::UnreachableCode,
            "this code can never run".to_owned(),
            Confidence::High,
        ));
    }
    findings
}

/// Whether a comment on the finding's line suppresses it: `# noqa`, a ruff code for the same check, or ours.
fn suppressed(file: &FileIndex, finding: &Finding) -> bool {
    let Some(suppression) = file.suppressions.get(&finding.line) else {
        return false;
    };
    let ruff: &[&str] = match finding.rule {
        Rule::UnusedLocal => &["F841"],
        Rule::UnusedImport => &["F401"],
        Rule::UnreachableCode => &["PLW0101"],
        _ => &[],
    };
    suppression.all
        || suppression.codes.iter().any(|code| {
            code == finding.rule.code()
                || ruff.contains(&code.as_str())
                || (finding.rule == Rule::UnusedParameter && code.starts_with("ARG"))
        })
}

/// What the analysis needs besides the files: the roots the project declares outside Python code, and how
/// it is configured.
pub struct Inputs<'i> {
    pub entry_points: &'i [String],
    pub config_words: &'i [String],
    pub conventions: &'i ConventionRoots,
    /// `[tool.unreached] roots`.
    pub roots: &'i [String],
    pub mode: Mode,
    pub catalogues: &'i [&'i Catalogue],
}

/// What the analysis found, and how much of the project it could decide.
#[derive(Debug, Default)]
pub struct Analysis {
    pub findings: Vec<Finding>,
    /// Definitions and modules whose use was decided: used through resolved references, or reached by none.
    pub decided: usize,
    /// Every definition and module outside stubs.
    pub definitions: usize,
}

/// The graph of `project`, with its roots.
fn build<'p, 'a>(project: &'p Project<'a>, inputs: &Inputs) -> (Builder<'p, 'a>, bool) {
    let files = project.files;
    let _ = project.classes.set(project.compute_classes());
    let mut builder = Builder {
        project,
        graph: Graph::new(project.nodes),
        mentions: HashSet::new(),
        dynamic_files: HashSet::new(),
        protocol_members: HashSet::new(),
    };
    let fixtures = fixtures(files);
    for f in 0..files.len() {
        builder.structure(f);
        builder.references(f);
        builder.file_roots(f, &fixtures, inputs.conventions);
    }
    builder.protocols();
    builder.declared_roots(inputs);
    let app = match inputs.mode {
        Mode::App => true,
        Mode::Library => false,
        Mode::Auto => !builder.graph.strong_roots.is_empty(),
    };
    if !app {
        builder.library_roots();
    }
    let dynamic: Vec<usize> = (0..files.len())
        .filter(|f| builder.dynamic_files.contains(f) || files[*f].dynamic)
        .collect();
    for f in dynamic {
        for (d, def) in files[f].defs.iter().enumerate() {
            if def.module_level {
                builder
                    .graph
                    .root(project.def_node(f, d), false, Root::Dynamic);
            }
        }
    }
    (builder, app)
}

/// The fixtures some test asks for by naming a parameter after it.
fn fixtures(files: &[FileIndex]) -> HashSet<&str> {
    files
        .iter()
        .flat_map(|file| file.test_params.iter().map(String::as_str))
        .collect()
}

/// The findings for `files`, the project's indexed files.
#[must_use]
pub fn analyse(files: &[FileIndex], inputs: &Inputs) -> Analysis {
    let project = Project::new(files, inputs.catalogues);
    let (builder, app) = build(&project, inputs);
    let fixtures = fixtures(files);
    let Builder {
        graph,
        mentions,
        protocol_members,
        ..
    } = builder;
    let reached = Reached {
        strong: graph.reach(false),
        weak: graph.reach(true),
    };
    let (mut decided, mut definitions) = (0, 0);
    for (f, file) in files.iter().enumerate() {
        if file.facts.is_stub {
            continue;
        }
        for node in project.module_node(f)..project.def_node(f, file.defs.len()) {
            definitions += 1;
            if reached.strong[node] || !reached.weak[node] {
                decided += 1;
            }
        }
    }
    let dynamic_import = files.iter().any(|file| file.dynamic_import);
    let mut findings = Vec::new();
    for (f, file) in files.iter().enumerate() {
        if file.facts.is_stub {
            continue;
        }
        let mut found = Vec::new();
        if file.empty && !file.facts.is_package && !file.facts.is_notebook {
            found.push(Finding {
                path: file.facts.path.clone(),
                cell: None,
                ran: None,
                line: 1,
                column: 1,
                rule: Rule::EmptyFile,
                name: Some(file.facts.primary.clone()),
                message: "the file is empty".to_owned(),
                confidence: Confidence::High,
            });
        }
        // An empty `__init__.py` only marks a directory as a package: there is no code in it to be unused.
        if app && !file.empty {
            found.extend(module_findings(
                &project,
                &reached,
                f,
                &mentions,
                dynamic_import,
            ));
        }
        if reached.weak[project.module_node(f)] {
            def_findings(&project, &graph, &reached, &protocol_members, f, &mut found);
            found.extend(binding_findings(&project, &reached, f, &fixtures));
        }
        findings.extend(
            found
                .into_iter()
                .filter(|finding| !suppressed(file, finding)),
        );
    }
    Analysis {
        findings,
        decided,
        definitions,
    }
}
