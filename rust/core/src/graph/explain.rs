//! Why a definition is used, or why it is not: the path from a root to it, or what refers to it.

use super::roots::Root;
use super::{build, Builder, Inputs, Project, Target};
use crate::index::{DefKind, FileIndex};
use std::collections::VecDeque;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Reached from a root through resolved references.
    Used,
    /// Reached only through a by-name match, a string, an unknown decorator or a computed name.
    Review,
    /// Reached by nothing.
    Unused,
}

/// A module or definition, where it is defined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Its dotted name: the module's, then the enclosing classes and functions.
    pub name: String,
    pub path: PathBuf,
    pub line: usize,
    /// The reference to it from the step before only might reach it (by name, a string, ...).
    pub weak: bool,
    /// For a step outside a path: whether it is itself reached.
    pub status: Status,
}

#[derive(Debug)]
pub struct Explanation {
    pub target: Step,
    pub status: Status,
    /// Why the path's first step is a root.
    pub root: Option<String>,
    /// From a root to the target, the target last. Empty when unused.
    pub path: Vec<Step>,
    /// What refers to the target directly, when it is not used.
    pub users: Vec<Step>,
}

impl Project<'_> {
    fn locate(&self, node: usize) -> (usize, Option<usize>) {
        let f = self.base.partition_point(|&base| base <= node) - 1;
        let d = (node > self.base[f]).then(|| node - self.base[f] - 1);
        (f, d)
    }

    fn step(&self, node: usize, weak: bool, status: Status) -> Step {
        let (f, d) = self.locate(node);
        let file: &FileIndex = &self.files[f];
        let Some(d) = d else {
            return Step {
                name: file.facts.primary.clone(),
                path: file.facts.path.clone(),
                line: 1,
                weak,
                status,
            };
        };
        let mut names = vec![file.defs[d].name.as_str()];
        let mut parent = file.defs[d].parent;
        while let Some(p) = parent {
            names.push(&file.defs[p].name);
            parent = file.defs[p].parent;
        }
        names.push(&file.facts.primary);
        names.reverse();
        Step {
            name: names.join("."),
            path: file.facts.path.clone(),
            line: file.defs[d].line,
            weak,
            status,
        }
    }

    /// The nodes `query` names: a dotted name (`pkg.mod.Class.method`, or `pkg.mod:Class.method`), or a bare
    /// name matching every module-level definition and method so named.
    fn named(&self, query: &str) -> Vec<usize> {
        let mut nodes: Vec<usize> = self
            .resolve_dotted_exact(query)
            .into_iter()
            .filter(|target| matches!(target, Target::Module(_) | Target::Def(..)))
            .filter_map(|target| self.node(target))
            .collect();
        if nodes.is_empty() && !query.contains(['.', ':']) {
            for (f, file) in self.files.iter().enumerate() {
                for (d, def) in file.defs.iter().enumerate() {
                    if def.name == query && (def.kind != DefKind::Variable || def.module_level) {
                        nodes.push(self.def_node(f, d));
                    }
                }
            }
        }
        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }
}

/// Breadth first from the roots, through strong edges only or weak ones too: each node's predecessor, the
/// edge's weakness, and for a root, why it is one.
fn search(builder: &Builder, weak: bool, target: usize) -> Option<(Vec<(usize, bool)>, Root)> {
    let graph = &builder.graph;
    let nodes = graph.strong.len();
    let mut previous: Vec<Option<(usize, bool)>> = vec![None; nodes];
    let mut root_of: Vec<Option<&Root>> = vec![None; nodes];
    let mut seen = vec![false; nodes];
    let mut queue = VecDeque::new();
    let roots = graph.strong_roots.iter().chain(if weak {
        graph.weak_roots.as_slice()
    } else {
        &[]
    });
    for (node, why) in roots {
        if !seen[*node] {
            seen[*node] = true;
            root_of[*node] = Some(why);
            queue.push_back(*node);
        }
    }
    while let Some(node) = queue.pop_front() {
        if node == target {
            let mut path = vec![(node, false)];
            let mut current = node;
            while let Some((before, was_weak)) = previous[current] {
                path.last_mut().expect("the path has a step").1 = was_weak;
                path.push((before, false));
                current = before;
            }
            path.reverse();
            return Some((path, root_of[current]?.clone()));
        }
        let strong = graph.strong[node].iter().map(|&to| (to, false));
        let weak_edges = graph.weak[node]
            .iter()
            .filter(|_| weak)
            .map(|&to| (to, true));
        for (to, was_weak) in strong.chain(weak_edges) {
            if !seen[to] {
                seen[to] = true;
                previous[to] = Some((node, was_weak));
                queue.push_back(to);
            }
        }
    }
    None
}

/// Explain each definition or module `query` names in `files`.
#[must_use]
pub fn explain(files: &[FileIndex], inputs: &Inputs, query: &str) -> Vec<Explanation> {
    let project = Project::new(files, inputs.catalogues);
    let (builder, _) = build(&project, inputs);
    let strong = builder.graph.reach(false);
    let weak = builder.graph.reach(true);
    let status = |node: usize| {
        if strong[node] {
            Status::Used
        } else if weak[node] {
            Status::Review
        } else {
            Status::Unused
        }
    };
    project
        .named(query)
        .into_iter()
        .map(|target| {
            let found = search(&builder, false, target).or_else(|| search(&builder, true, target));
            let (path, root) = match found {
                Some((path, root)) => (
                    path.into_iter()
                        .map(|(node, was_weak)| project.step(node, was_weak, status(node)))
                        .collect(),
                    Some(root.to_string()),
                ),
                None => (Vec::new(), None),
            };
            let users = if path.is_empty() {
                let graph = &builder.graph;
                let mut users: Vec<Step> = (0..graph.strong.len())
                    .filter_map(|from| {
                        if graph.strong[from].contains(&target) {
                            Some(project.step(from, false, status(from)))
                        } else if graph.weak[from].contains(&target) {
                            Some(project.step(from, true, status(from)))
                        } else {
                            None
                        }
                    })
                    .collect();
                users.dedup();
                users
            } else {
                Vec::new()
            };
            Explanation {
                target: project.step(target, false, status(target)),
                status: status(target),
                root,
                path,
                users,
            }
        })
        .collect()
}
