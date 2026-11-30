//! Loading a whole project from its manifest: discovery of the project root
//! from any file inside it, and the parse-then-validate sequence every
//! graph-reading command shares.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ndf_core::model::Graph;

use crate::CompilerError;
use crate::adapters::{Discovery, parse_project_with};
use crate::dependencies::{DependencyGraph, load_dependency_graphs, load_dependency_graphs_at};
use crate::manifest::{ProjectLock, ProjectManifest};
use crate::revision::{RevisionTree, checkout_project};
use crate::rules::{ValidationPolicy, validate_project_graph};

/// The nearest ancestor directory of `path` (or `path` itself, when it is a
/// directory) that holds an `ndf.yaml`.
pub fn find_project_root(path: &Path) -> Option<PathBuf> {
    // A bare relative name (`docs/x.md`) would walk up to the empty path, a
    // root that no file is found against: it is taken from the working
    // directory, as the file is.
    let path = std::path::absolute(path).ok()?;
    let start = if path.is_dir() {
        path.as_path()
    } else {
        path.parent()?
    };
    start
        .ancestors()
        .find(|candidate| candidate.join("ndf.yaml").is_file())
        .map(Path::to_path_buf)
}

/// A project as the graph-reading commands see it: its manifest, its
/// validated graph, and the graphs of the dependencies it resolved (those
/// declared with `graph: true`), each with the checkout it was read from.
pub struct LoadedProject {
    pub manifest: ProjectManifest,
    pub graph: Graph,
    pub dependencies: BTreeMap<String, DependencyGraph>,
}

/// Parse and validate the project rooted at `root`, resolving its locked
/// dependencies exactly as `ndf build` and `ndf check` do.
pub fn load_project_graph(root: &Path) -> Result<(ProjectManifest, Graph), CompilerError> {
    load_project_graph_with(root, &[])
}

/// `load_project_graph`, also reading the sources `discovery` finds.
pub fn load_project_graph_with(
    root: &Path,
    discovery: &[Discovery],
) -> Result<(ProjectManifest, Graph), CompilerError> {
    let manifest = ProjectManifest::load(&root.join("ndf.yaml"))?;
    let lock = ProjectLock::load(&root.join("ndf.lock"))?;
    let loaded = load_with(root, manifest, lock, discovery)?;
    Ok((loaded.manifest, loaded.graph))
}

/// Parse and validate the project rooted at `root`, keeping the dependency
/// graphs for anything that draws or navigates across projects.
///
/// A project that declares no dependencies needs no lock: `ndf.lock` may be
/// absent and is then read as empty. A project with dependencies is held to
/// the lock exactly as `load_project_graph` holds it.
pub fn load_project(root: &Path) -> Result<LoadedProject, CompilerError> {
    load_project_with(root, &[])
}

/// `load_project`, also reading the sources `discovery` finds.
pub fn load_project_with(
    root: &Path,
    discovery: &[Discovery],
) -> Result<LoadedProject, CompilerError> {
    let manifest = ProjectManifest::load(&root.join("ndf.yaml"))?;
    let lock = optional_lock(root, &manifest)?;
    load_with(root, manifest, lock, discovery)
}

/// A project as it was at a Git revision, and the tree it was read from.
pub struct RevisionProject {
    /// The project's files at the commit; removed when this is dropped.
    pub tree: RevisionTree,
    pub loaded: LoadedProject,
}

/// The project rooted at `root` as it was at the Git `revision`, read from
/// the repository's objects (see [`crate::revision`]): the work tree and any
/// uncommitted change play no part. Its `ndf.lock` is required, as
/// `load_project_graph_with` (`ndf build`) requires it, and its graph
/// dependencies are read at the commits it pins, from the checkouts under
/// `root` now.
pub fn load_project_at(
    root: &Path,
    revision: &str,
    discovery: &[Discovery],
) -> Result<RevisionProject, CompilerError> {
    let tree = checkout_project(root, revision)?;
    let manifest = ProjectManifest::load(&tree.root().join("ndf.yaml"))?;
    let lock = ProjectLock::load(&tree.root().join("ndf.lock"))?;
    let dependencies = load_dependency_graphs_at(&manifest, &lock, root, &tree)?;
    let loaded = assemble(manifest, dependencies, discovery)?;
    Ok(RevisionProject { tree, loaded })
}

/// The project's `ndf.lock`, read as empty when it is absent and the
/// project declares no dependencies.
fn optional_lock(root: &Path, manifest: &ProjectManifest) -> Result<ProjectLock, CompilerError> {
    let lock_path = root.join("ndf.lock");
    if manifest.dependencies.is_empty() && !lock_path.exists() {
        Ok(ProjectLock {
            format_version: "0.1".to_owned(),
            dependencies: Vec::new(),
        })
    } else {
        ProjectLock::load(&lock_path)
    }
}

fn load_with(
    root: &Path,
    manifest: ProjectManifest,
    lock: ProjectLock,
    discovery: &[Discovery],
) -> Result<LoadedProject, CompilerError> {
    let dependencies = load_dependency_graphs(&manifest, &lock, root)?;
    assemble(manifest, dependencies, discovery)
}

fn assemble(
    manifest: ProjectManifest,
    dependencies: BTreeMap<String, DependencyGraph>,
    discovery: &[Discovery],
) -> Result<LoadedProject, CompilerError> {
    let parsed = parse_project_with(&manifest, discovery)?;
    let diagnostics = validate_project_graph(&parsed, &dependencies, &ValidationPolicy::default());
    Ok(LoadedProject {
        manifest,
        graph: Graph {
            nodes: parsed.nodes,
            edges: parsed.edges,
            diagnostics,
        },
        dependencies,
    })
}
