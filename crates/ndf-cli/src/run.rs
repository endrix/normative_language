use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use ndf_compiler::CompilerError;
use ndf_compiler::adapters::Discovery;
use ndf_compiler::changes::Changes;
use ndf_compiler::dependencies::resolve_dependencies;
use ndf_compiler::diagram::{GraphDocument, failure_document};
use ndf_compiler::diff::semantic_diff;
use ndf_compiler::export::export_graph;
use ndf_compiler::fix::{FixMode, markdown_paths, safe_fix};
use ndf_compiler::id_allocator::allocate_id;
use ndf_compiler::index::{BuildProvenance, NdfIndex, build_index};
use ndf_compiler::manifest::{ProjectLock, ProjectManifest};
use ndf_compiler::project::{load_project_at, load_project_graph_with, load_project_with};
use ndf_compiler::pto_impact::pto_release_impact;
use ndf_compiler::query::{query_nodes, trace};
use ndf_compiler::report::{CoveragePolicy, coverage};
use ndf_core::identity::NodeId;
use ndf_core::model::{Diagnostic, DiagnosticSeverity, Graph};
use ndf_core::version::{FORMAT_VERSION, IR_VERSION, TOOL_VERSION};
use serde_json::{Value, json};

use crate::args::{
    Arguments, Command, DiagramFormat, DiagramGroup, DiscoverSource, IdCommand, ImpactCommand,
    ReportCommand,
};
use crate::envelope::Envelope;

pub fn run(arguments: Arguments) -> Result<Envelope, CompilerError> {
    match arguments.command {
        Some(Command::Build {
            root,
            output,
            format: _,
            discover,
            revision,
        }) => {
            let discovery = DiscoverSource::all(&discover);
            // At a revision, the commit stands for the project's revision; the
            // normative roots are still the work tree's, which the index must
            // stay out of.
            let (manifest, graph, commit) = match revision {
                Some(revision) => {
                    let project = load_project_at(&root, &revision, &discovery)?;
                    let commit = project.tree.commit().to_owned();
                    (project.loaded.manifest, project.loaded.graph, Some(commit))
                }
                None => {
                    let (manifest, graph) = project_graph(&root, &discovery)?;
                    (manifest, graph, None)
                }
            };
            let provenance = BuildProvenance {
                project_commits: vec![(
                    manifest.project.clone(),
                    commit.clone().unwrap_or_else(|| revision_of(&root)),
                )],
                ..provenance(&root, &manifest)
            };
            let build = build_index(&graph, &output, &provenance)?;
            let mut data = json!({
                "output": build.output,
                "semantic_hash": build.semantic_hash,
                "node_count": build.node_count,
                "edge_count": build.edge_count,
            });
            if let Some(commit) = commit {
                data["revision"] = json!(commit);
            }
            Envelope::checked(
                "build",
                !has_errors(&graph),
                data,
                diagnostic_values(&graph.diagnostics)?,
            )
            .map_err(Into::into)
        }
        Some(Command::Check {
            root,
            format: _,
            discover,
        }) => {
            let (_, graph) = project_graph(&root, &DiscoverSource::all(&discover))?;
            Envelope::checked(
                "check",
                !has_errors(&graph),
                json!({
                    "node_count": graph.nodes.len(),
                    "edge_count": graph.edges.len(),
                }),
                diagnostic_values(&graph.diagnostics)?,
            )
            .map_err(Into::into)
        }
        Some(Command::Show {
            uri,
            index,
            format: _,
        }) => {
            let index = NdfIndex::open(&index)?;
            let resolved = index.resolve_uri(&uri)?;
            let node = index
                .get_node(&resolved)?
                .ok_or_else(|| CompilerError::Contract(format!("unknown NDF ID: {uri}")))?;
            Envelope::success("show", node, Vec::new()).map_err(Into::into)
        }
        Some(Command::Trace {
            uri,
            edges,
            index,
            format: _,
        }) => {
            let index = NdfIndex::open(&index)?;
            let edge_types: Vec<_> = if edges.is_empty() {
                vec!["refines"]
            } else {
                edges.iter().map(String::as_str).collect()
            };
            Envelope::success("trace", trace(&index, &uri, &edge_types)?, Vec::new())
                .map_err(Into::into)
        }
        Some(Command::Query {
            index,
            expression,
            format: _,
        }) => {
            let index = NdfIndex::open(&index)?;
            Envelope::success("query", query_nodes(&index, &expression)?, Vec::new())
                .map_err(Into::into)
        }
        Some(Command::Report { command }) => match command {
            ReportCommand::Coverage {
                index,
                format: _,
                manifest,
                policy,
                evidence,
            } => {
                let policy = match (manifest, policy) {
                    (Some(manifest), _) => {
                        // A bare file name has an empty parent, which the
                        // manifest's root cannot be resolved from.
                        let manifest = std::path::absolute(&manifest).unwrap_or(manifest);
                        CoveragePolicy::from_manifest(&ProjectManifest::load(&manifest)?)?
                    }
                    (None, Some(name)) => CoveragePolicy::named(name.name())?,
                    (None, None) => CoveragePolicy::default(),
                };
                let index = NdfIndex::open(&index)?;
                Envelope::success(
                    "report coverage",
                    coverage(&index, &policy, evidence)?,
                    Vec::new(),
                )
                .map_err(Into::into)
            }
            ReportCommand::Dependencies { root, format: _ } => {
                let manifest = ProjectManifest::load(&root.join("ndf.yaml"))?;
                let lock = ProjectLock::load(&root.join("ndf.lock"))?;
                Envelope::success(
                    "report dependencies",
                    resolve_dependencies(&manifest, &lock, &root)?,
                    Vec::new(),
                )
                .map_err(Into::into)
            }
        },
        Some(Command::Diff {
            before,
            after,
            format: _,
        }) => {
            let before = NdfIndex::open(&before)?;
            let after = NdfIndex::open(&after)?;
            Envelope::success("diff", semantic_diff(&before, &after)?, Vec::new())
                .map_err(Into::into)
        }
        Some(Command::Impact { command }) => match command {
            ImpactCommand::PtoRelease {
                before,
                after,
                consumer_index,
                format: _,
            } => {
                let before = NdfIndex::open(&before)?;
                let after = NdfIndex::open(&after)?;
                let consumer = NdfIndex::open(&consumer_index)?;
                Envelope::success(
                    "impact pto-release",
                    pto_release_impact(&before, &after, &consumer)?,
                    Vec::new(),
                )
                .map_err(Into::into)
            }
        },
        Some(Command::Export {
            index,
            output,
            format: _,
        }) => {
            let index = NdfIndex::open(&index)?;
            Envelope::success("export", export_graph(&index, &output)?, Vec::new())
                .map_err(Into::into)
        }
        Some(Command::Id { command }) => match command {
            IdCommand::Allocate {
                prefix,
                index,
                format: _,
            } => {
                let mut occupied = BTreeSet::new();
                if index.exists() {
                    let index = NdfIndex::open(&index)?;
                    for node in index.all_nodes()? {
                        let id = NodeId::parse(&node.id, None)
                            .map_err(|error| CompilerError::Contract(error.to_string()))?;
                        occupied.insert(id.local_id().to_owned());
                    }
                }
                Envelope::success(
                    "id allocate",
                    json!({"id": allocate_id(&prefix, &occupied)?}),
                    Vec::new(),
                )
                .map_err(Into::into)
            }
        },
        Some(Command::Fix {
            mut paths,
            generated_only,
            check,
        }) => {
            if paths.is_empty() {
                paths = markdown_paths(&std::env::current_dir().map_err(|source| {
                    CompilerError::Read {
                        path: PathBuf::from("."),
                        source,
                    }
                })?)?;
            }
            let result = safe_fix(
                &paths,
                &FixMode {
                    generated_only,
                    check,
                    ..FixMode::default()
                },
            )?;
            Envelope::checked(
                "fix",
                result.diagnostics.is_empty(),
                json!({"changed": result.changed}),
                diagnostic_values(&result.diagnostics)?,
            )
            .map_err(Into::into)
        }
        Some(Command::Diagram {
            file,
            format,
            group,
            workflow,
            view,
            discover,
            since,
            since_label,
        }) => {
            debug_assert_eq!(
                format,
                DiagramFormat::Json,
                "graph output is printed by main"
            );
            let (document, ok) = diagram_document(
                &file,
                group_by(&group),
                workflow.as_deref(),
                view.as_deref(),
                &DiscoverSource::all(&discover),
                since.as_deref().map(|index| Since {
                    index,
                    label: since_label.as_deref(),
                }),
            )?;
            Envelope::checked("diagram", ok, document, Vec::new()).map_err(Into::into)
        }
        None => Err(CompilerError::Contract("a command is required".to_owned())),
    }
}

pub fn group_by(group: &DiagramGroup) -> ndf_compiler::diagram::GroupBy<'_> {
    match group {
        DiagramGroup::None => ndf_compiler::diagram::GroupBy::None,
        DiagramGroup::Refinement => ndf_compiler::diagram::GroupBy::Refinement,
        DiagramGroup::Domain => ndf_compiler::diagram::GroupBy::Domain,
        DiagramGroup::Attribute(key) => ndf_compiler::diagram::GroupBy::Attribute(key),
    }
}

/// What `ndf diagram --since INDEX [--since-label TEXT]` asks to mark.
pub struct Since<'a> {
    pub index: &'a Path,
    pub label: Option<&'a str>,
}

/// The diagram of the document at `file`, and whether it is clean: built from
/// a project that loaded and carrying no error diagnostic. A project that
/// fails to load (a missing lock, a dirty dependency) yields a partial document
/// carrying the reason, so a diagram consumer shows the message where the
/// diagram would be. A file that is in no NDF project at all is the one hard
/// error.
///
/// `discovery` names sources the project does not declare that are read as
/// well (`--discover`); empty, the project is exactly its declared roots.
/// `since` marks what changed since an earlier index (`Changes::mark`).
pub fn diagram_document(
    file: &Path,
    group: ndf_compiler::diagram::GroupBy<'_>,
    workflow: Option<&str>,
    view: Option<&str>,
    discovery: &[Discovery],
    since: Option<Since<'_>>,
) -> Result<(GraphDocument, bool), CompilerError> {
    // The project's files are matched against the file by absolute path; a
    // relative one (`asl/x.asl`, run from the project root) would find none.
    let absolute = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let file = absolute.as_path();
    let root = ndf_compiler::project::find_project_root(file).ok_or_else(|| {
        CompilerError::Contract(format!(
            "{} is not inside an NDF project (no ndf.yaml in any parent directory)",
            file.display()
        ))
    })?;
    let loaded = match load_project_with(&root, discovery) {
        Ok(loaded) => loaded,
        Err(error) => return Ok((failure_document(file, error.to_string()), false)),
    };
    let request = ndf_compiler::diagram::DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file,
        group,
        workflow,
        view,
    };
    let document = match since {
        None => ndf_compiler::diagram::build_diagram(&request)?,
        Some(since) => {
            // A missing index is the caller's mistake, not the project's: an
            // error, not a document drawn without the marks it asked for.
            if !since.index.is_file() {
                return Err(CompilerError::Contract(format!(
                    "no index at {}",
                    since.index.display()
                )));
            }
            let before = NdfIndex::open(since.index)?;
            let changes = Changes::between(
                &before,
                &loaded.graph,
                &loaded.manifest.project,
                since.label,
            )?;
            ndf_compiler::diagram::build_diagram_with_changes(&request, &changes)?
        }
    };
    let clean = document
        .diagnostics
        .iter()
        .all(|diagnostic| diagnostic.severity != "error");
    Ok((document, clean))
}

fn project_graph(
    root: &Path,
    discovery: &[Discovery],
) -> Result<(ProjectManifest, Graph), CompilerError> {
    load_project_graph_with(root, discovery)
}

fn provenance(root: &Path, manifest: &ProjectManifest) -> BuildProvenance {
    BuildProvenance {
        project_commits: vec![(manifest.project.clone(), revision_of(root))],
        format_version: FORMAT_VERSION.to_owned(),
        ir_version: IR_VERSION.to_owned(),
        tool_version: TOOL_VERSION.to_owned(),
        normative_roots: normative_roots(root, manifest),
    }
}

fn revision_of(root: &Path) -> String {
    let output = ProcessCommand::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output();
    let revision = output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .unwrap_or_default();
    if revision.len() == 40 {
        revision
    } else {
        "0".repeat(40)
    }
}

fn normative_roots(root: &Path, manifest: &ProjectManifest) -> Vec<PathBuf> {
    manifest
        .roots
        .iter()
        .map(|pattern| {
            let prefix = pattern
                .find(['*', '?', '['])
                .map_or(pattern.as_str(), |index| &pattern[..index])
                .trim_end_matches('/');
            if prefix.is_empty() {
                root.to_path_buf()
            } else {
                root.join(prefix)
            }
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn diagnostic_values(diagnostics: &[Diagnostic]) -> Result<Vec<Value>, CompilerError> {
    diagnostics
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(Into::into)
}

fn has_errors(graph: &Graph) -> bool {
    graph
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
}
