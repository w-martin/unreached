//! Classes: their bases, what reading an attribute from an instance reaches, and which methods frameworks,
//! subclasses and Protocols call without the project naming them.

use super::{memoised, Project, Target, MAX_DEPTH};
use crate::catalogue;
use crate::index::{Binding, DefId, DefKind, FileIndex, TypeRef, TypeSource};
use std::collections::HashMap;

/// Bases whose subclasses gain no methods anyone calls implicitly, beyond Python's own dunders.
const NEUTRAL_BASES: &[&str] = &[
    "object",
    "ABC",
    "ABCMeta",
    "Generic",
    "Protocol",
    "NamedTuple",
    "TypedDict",
    "Exception",
    "BaseException",
];

/// Decorators that make a method a property: reading the attribute calls it.
pub const PROPERTY_DECORATORS: &[&str] = &["property", "cached_property"];
/// Decorators that add a setter, deleter or getter to an existing property.
pub const PROPERTY_ACCESSORS: &[&str] = &["setter", "deleter", "getter"];

/// A class's direct bases: the project's own classes, and others by their last name with the file naming them.
#[derive(Debug, Default)]
pub struct ClassInfo {
    pub project_bases: Vec<(usize, DefId)>,
    pub external_bases: Vec<(String, usize)>,
}

fn is_neutral(base: &str) -> bool {
    NEUTRAL_BASES.contains(&base)
        || base.ends_with("Error")
        || base.ends_with("Exception")
        || base.ends_with("Warning")
}

pub fn is_dunder(name: &str) -> bool {
    name.len() > 4 && name.starts_with("__") && name.ends_with("__")
}

/// The methods a class defines in its body, by name.
pub fn methods(file: &FileIndex, class: DefId) -> Vec<(&str, DefId)> {
    members(file, class)
        .into_iter()
        .filter(|(_, d)| file.defs[*d].kind == DefKind::Method)
        .collect()
}

/// The methods and classes a class defines in its body, by name.
pub fn members(file: &FileIndex, class: DefId) -> Vec<(&str, DefId)> {
    let Some(scope) = file.defs[class].class_scope else {
        return Vec::new();
    };
    file.scopes[scope]
        .bindings
        .iter()
        .flat_map(|(name, bindings)| {
            bindings.iter().filter_map(move |binding| match binding {
                Binding::Def(d)
                    if matches!(file.defs[*d].kind, DefKind::Method | DefKind::Class) =>
                {
                    Some((name.as_str(), *d))
                }
                _ => None,
            })
        })
        .collect()
}

pub fn has_decorator(file: &FileIndex, def: DefId, names: &[&str]) -> bool {
    file.defs[def]
        .decorators
        .iter()
        .any(|decorator| names.contains(&decorator.last.as_str()))
}

impl Project<'_> {
    /// A dotted name, resolved without adding edges: what an annotation or a base names.
    pub(super) fn resolve_chain(
        &self,
        f: usize,
        scope: usize,
        base: &str,
        attrs: &[String],
        depth: usize,
    ) -> Vec<Target> {
        let mut current = self.resolve_name(f, scope, base, depth + 1);
        for attr in attrs {
            current = current
                .into_iter()
                .flat_map(|t| self.member(t, attr, depth + 1))
                .collect();
        }
        current
    }

    pub(super) fn compute_classes(&self) -> HashMap<(usize, DefId), ClassInfo> {
        let mut classes = HashMap::new();
        for (f, file) in self.files.iter().enumerate() {
            for (d, def) in file.defs.iter().enumerate() {
                if def.kind != DefKind::Class {
                    continue;
                }
                let mut info = ClassInfo::default();
                for (base, attrs) in &def.base_chains {
                    let found: Vec<(usize, DefId)> = self
                        .resolve_chain(f, def.bound_in, base, attrs, 0)
                        .into_iter()
                        .filter_map(|target| match target {
                            Target::Def(bf, bd)
                                if self.files[bf].defs[bd].kind == DefKind::Class =>
                            {
                                Some((bf, bd))
                            }
                            _ => None,
                        })
                        .collect();
                    if found.is_empty() {
                        info.external_bases
                            .push((attrs.last().unwrap_or(base).clone(), f));
                    } else {
                        info.project_bases.extend(found);
                    }
                }
                classes.insert((f, d), info);
            }
        }
        classes
    }

    fn class_info(&self, f: usize, class: DefId) -> Option<&ClassInfo> {
        self.classes
            .get()
            .and_then(|classes| classes.get(&(f, class)))
    }

    /// The project's classes `class` inherits from, nearest first, without repeats.
    pub(super) fn ancestors(&self, f: usize, class: DefId) -> Vec<(usize, DefId)> {
        let mut found: Vec<(usize, DefId)> = Vec::new();
        let mut queue = vec![(f, class)];
        while let Some(current) = queue.pop() {
            if let Some(info) = self.class_info(current.0, current.1) {
                for &base in &info.project_bases {
                    if base != (f, class) && !found.contains(&base) {
                        found.push(base);
                        queue.push(base);
                    }
                }
            }
        }
        found
    }

    fn external_bases(&self, f: usize, class: DefId) -> Vec<(String, usize)> {
        std::iter::once((f, class))
            .chain(self.ancestors(f, class))
            .filter_map(|(cf, cd)| self.class_info(cf, cd))
            .flat_map(|info| info.external_bases.iter().cloned())
            .collect()
    }

    /// Whether every base outside the project is one whose implicit calls are known: then a member nothing
    /// names is unused, rather than possibly an override something outside the project calls.
    pub(super) fn class_closed(&self, f: usize, class: DefId) -> bool {
        self.external_bases(f, class).iter().all(|(base, file)| {
            is_neutral(base)
                || catalogue::hooks_of(self.catalogues, base, &self.files[*file].imported).is_some()
        })
    }

    /// Whether a framework the class derives from uses its member `name`.
    pub(super) fn is_hook(&self, f: usize, class: DefId, name: &str) -> bool {
        self.external_bases(f, class).iter().any(|(base, file)| {
            catalogue::hooks_of(self.catalogues, base, &self.files[*file].imported)
                .is_some_and(|hooks| hooks.iter().any(|hook| catalogue::hook_matches(hook, name)))
        })
    }

    pub(super) fn is_protocol(&self, f: usize, class: DefId) -> bool {
        self.class_info(f, class).is_some_and(|info| {
            info.external_bases
                .iter()
                .any(|(base, _)| base == "Protocol")
        })
    }

    /// What an annotation names: an instance of a project class, or a value the analysis does not follow.
    pub(super) fn type_targets(&self, f: usize, type_ref: &TypeRef, depth: usize) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        let classes: Vec<Target> = self
            .resolve_chain(f, type_ref.scope, &type_ref.base, &type_ref.attrs, depth)
            .into_iter()
            .filter_map(|target| match target {
                Target::Def(cf, cd) if self.files[cf].defs[cd].kind == DefKind::Class => {
                    Some(Target::Instance(cf, cd))
                }
                _ => None,
            })
            .collect();
        if classes.is_empty() {
            vec![Target::Opaque]
        } else {
            classes
        }
    }

    pub(super) fn source_targets(
        &self,
        f: usize,
        source: &TypeSource,
        depth: usize,
    ) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        match source {
            TypeSource::Annotation(type_ref) => self.type_targets(f, type_ref, depth + 1),
            TypeSource::Name { name, scope } => self.resolve_name(f, *scope, name, depth + 1),
            TypeSource::Call(callee) => self.call_result(f, callee, depth + 1),
        }
    }

    /// What calling the dotted name `callee` returns: an instance of a class it names, or what the function
    /// or method it names is annotated to return. `-> Self` is the class the method was called on.
    pub(super) fn call_result(&self, f: usize, callee: &TypeRef, depth: usize) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        let called: Vec<(Option<Target>, Target)> = match callee.attrs.split_last() {
            Some((last, prefix)) => self
                .resolve_chain(f, callee.scope, &callee.base, prefix, depth)
                .into_iter()
                .flat_map(|receiver| {
                    self.member(receiver, last, depth + 1)
                        .into_iter()
                        .map(move |target| (Some(receiver), target))
                })
                .collect(),
            None => self
                .resolve_name(f, callee.scope, &callee.base, depth + 1)
                .into_iter()
                .map(|target| (None, target))
                .collect(),
        };
        let mut found = Vec::new();
        for (receiver, target) in called {
            match target {
                Target::Def(cf, cd) => {
                    let def = &self.files[cf].defs[cd];
                    match (&def.kind, &def.returns, receiver) {
                        (DefKind::Class, _, _) => found.push(Target::Instance(cf, cd)),
                        (_, _, Some(Target::Def(rf, rd) | Target::Instance(rf, rd)))
                            if def.returns_self =>
                        {
                            found.push(Target::Instance(rf, rd));
                        }
                        (_, Some(returns), _) => {
                            found.extend(self.type_targets(cf, returns, depth + 1))
                        }
                        _ => found.push(Target::Opaque),
                    }
                }
                _ => found.push(Target::Opaque),
            }
        }
        if found.is_empty() {
            found.push(Target::Opaque);
        }
        found
    }

    /// What reading `attr` from the class `class`, or one of its instances, reaches: its own methods and
    /// attributes, else those it inherits from the project's classes.
    pub(super) fn class_lookup(
        &self,
        f: usize,
        class: DefId,
        attr: &str,
        depth: usize,
    ) -> Vec<Target> {
        if depth > MAX_DEPTH {
            return vec![Target::Opaque];
        }
        memoised(
            &self.memo.class_members,
            (f, class, attr.to_owned()),
            || self.class_lookup_once(f, class, attr, depth),
        )
    }

    fn class_lookup_once(&self, f: usize, class: DefId, attr: &str, depth: usize) -> Vec<Target> {
        let file = &self.files[f];
        let mut found = Vec::new();
        let bindings = file.defs[class]
            .class_scope
            .and_then(|scope| file.scopes[scope].bindings.get(attr));
        for binding in bindings.into_iter().flatten() {
            for target in self.resolve_binding(f, binding, depth + 1) {
                match target {
                    Target::Opaque => {}
                    Target::Def(mf, md) => {
                        found.push(target);
                        let returns = &self.files[mf].defs[md].returns;
                        if has_decorator(&self.files[mf], md, PROPERTY_DECORATORS) {
                            match returns {
                                Some(returns) => {
                                    found.extend(self.type_targets(mf, returns, depth + 1))
                                }
                                None => found.push(Target::Opaque),
                            }
                        }
                    }
                    other => found.push(other),
                }
            }
        }
        for typed in file
            .attr_types
            .iter()
            .filter(|t| t.class == class && t.attr == attr)
        {
            found.extend(self.source_targets(f, &typed.source, depth + 1));
        }
        if found.is_empty() {
            for (bf, bd) in self.ancestors(f, class) {
                let inherited = self.class_lookup(bf, bd, attr, depth + 1);
                if inherited != [Target::Opaque] {
                    return inherited;
                }
            }
            found.push(Target::Opaque);
        }
        found
    }
}
