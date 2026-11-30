use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use ndf_core::graph::GraphBuilder;
use ndf_core::identity::NodeId;
use ndf_core::model::{Diagnostic, DiagnosticSeverity, Graph, ParseResult, SourceSpan};
use walkdir::WalkDir;

use crate::CompilerError;
use crate::manifest::ProjectManifest;
use crate::markdown::parse_markdown;

pub mod evidence;
pub mod pto_adr;
pub mod pto_asl;
mod pto_graph;
pub mod repository;

pub trait Adapter: Sync {
    fn name(&self) -> &'static str;
    fn parse(&self, path: &Path, manifest: &ProjectManifest) -> Result<ParseResult, CompilerError>;
}

struct MarkdownAdapter;
struct PtoAslAdapter;
struct PtoAdrAdapter;
struct EvidenceAdapter;

impl Adapter for MarkdownAdapter {
    fn name(&self) -> &'static str {
        "markdown"
    }

    fn parse(&self, path: &Path, manifest: &ProjectManifest) -> Result<ParseResult, CompilerError> {
        parse_markdown(path, manifest)
    }
}

impl Adapter for PtoAslAdapter {
    fn name(&self) -> &'static str {
        "pto-asl"
    }

    fn parse(&self, path: &Path, manifest: &ProjectManifest) -> Result<ParseResult, CompilerError> {
        pto_asl::parse_pto_asl(path, manifest)
    }
}

impl Adapter for PtoAdrAdapter {
    fn name(&self) -> &'static str {
        "pto-adr"
    }

    fn parse(&self, path: &Path, manifest: &ProjectManifest) -> Result<ParseResult, CompilerError> {
        pto_adr::parse_pto_adr(path, manifest)
    }
}

impl Adapter for EvidenceAdapter {
    fn name(&self) -> &'static str {
        "evidence"
    }

    fn parse(&self, path: &Path, manifest: &ProjectManifest) -> Result<ParseResult, CompilerError> {
        evidence::parse_evidence_manifest(path, manifest)
    }
}

static MARKDOWN: MarkdownAdapter = MarkdownAdapter;
static PTO_ASL: PtoAslAdapter = PtoAslAdapter;
static PTO_ADR: PtoAdrAdapter = PtoAdrAdapter;
static EVIDENCE: EvidenceAdapter = EvidenceAdapter;

pub fn adapter_for(path: &Path) -> Option<&'static dyn Adapter> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("md") => Some(&MARKDOWN),
        Some("asl") => Some(&PTO_ASL),
        Some("json") => Some(&EVIDENCE),
        _ => None,
    }
}

/// Sources a project does not declare in `roots` but a command may ask ndf to
/// find. Discovery is never on by default: a build without it reads exactly
/// the declared roots, so the index of a committed project does not depend on
/// a flag that is not recorded in it.
#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Discovery {
    /// PTO-SPEC's AVS tests: files under `tests/asl/` of the project root,
    /// ending in `.asl`, that carry a `// PTO-TEST:` record. Fixtures,
    /// canaries, and configuration elsewhere under `tests/` are not read.
    PtoTests,
    /// PTO-SPEC's architecture decision records: `ADR-*.md` files in
    /// `docs/status/decisions/` of the project root with a JSON front
    /// matter, read by the `pto-adr` adapter (the extension would send them
    /// to the Markdown parser). The template is not read.
    PtoAdrs,
}

const PTO_TESTS_DIR: &str = "tests/asl";

pub fn parse_project(manifest: &ProjectManifest) -> Result<Graph, CompilerError> {
    parse_project_with(manifest, &[])
}

/// `parse_project`, also reading the sources `discovery` finds. A discovered
/// file the declared roots already match is read once.
pub fn parse_project_with(
    manifest: &ProjectManifest,
    discovery: &[Discovery],
) -> Result<Graph, CompilerError> {
    let mut globs = GlobSetBuilder::new();
    for pattern in &manifest.roots {
        globs.add(Glob::new(pattern).map_err(|error| {
            CompilerError::Contract(format!("invalid project root glob {pattern}: {error}"))
        })?);
    }
    let globs = globs
        .build()
        .map_err(|error| CompilerError::Contract(format!("invalid project root globs: {error}")))?;
    let mut paths = Vec::new();
    for entry in WalkDir::new(&manifest.root) {
        let entry = entry.map_err(|error| {
            CompilerError::Contract(format!(
                "failed to walk project {}: {error}",
                manifest.root.display()
            ))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(&manifest.root)
            .expect("walked path is under project root");
        if globs.is_match(relative) {
            paths.push(entry.path().to_path_buf());
        }
    }
    // A discovered file names its adapter; a declared one is dispatched by
    // its extension, as it always was.
    let mut paths: Vec<(PathBuf, Option<&'static dyn Adapter>)> =
        paths.into_iter().map(|path| (path, None)).collect();
    if discovery.contains(&Discovery::PtoTests) {
        paths.extend(
            discover_pto_tests(&manifest.root, &globs)?
                .into_iter()
                .map(|path| (path, None)),
        );
    }
    if discovery.contains(&Discovery::PtoAdrs) {
        paths.extend(
            discover_pto_adrs(&manifest.root, &globs)?
                .into_iter()
                .map(|path| (path, Some(&PTO_ADR as &'static dyn Adapter))),
        );
    }
    paths.sort_by(|left, right| left.0.cmp(&right.0));

    let mut graph = GraphBuilder::default();
    let mut instruction_identities: BTreeMap<NodeId, (String, String, SourceSpan)> =
        BTreeMap::new();
    let mut pto_identities: BTreeMap<NodeId, (String, SourceSpan)> = BTreeMap::new();
    let mut synthetic_decoder_seen = false;
    for (path, discovered) in paths {
        let adapter = discovered.or_else(|| adapter_for(&path)).ok_or_else(|| {
            CompilerError::Contract(format!(
                "no built-in adapter for project source: {}",
                path.display()
            ))
        })?;
        let parsed = adapter.parse(&path, manifest)?;
        let mut rejected_pto_ids = BTreeSet::new();
        for node in parsed.nodes {
            if node.id.local_id() == "PTO-SYNTHETIC-GENERATED-DECODERS"
                && node.attributes.get("pto_entity").map(String::as_str) == Some("synthetic-unit")
            {
                if synthetic_decoder_seen {
                    continue;
                }
                synthetic_decoder_seen = true;
            }
            if let Some(entity) = node.attributes.get("pto_entity")
                && matches!(entity.as_str(), "unit" | "state")
            {
                if let Some((existing_entity, existing_source)) = pto_identities.get(&node.id) {
                    let code = if entity == "state" || existing_entity == "state" {
                        "NDF-ASL-008"
                    } else {
                        "NDF-ASL-006"
                    };
                    graph.add_diagnostic(Diagnostic {
                        code: code.to_owned(),
                        severity: DiagnosticSeverity::Error,
                        message: format!("duplicate PTO {entity} identity: {}", node.id),
                        primary: node.source.clone(),
                        related: vec![existing_source.clone()],
                        repair: Some(
                            "Keep one canonical PTO metadata record for each identity.".to_owned(),
                        ),
                        subject: Some(node.id.clone()),
                    });
                    rejected_pto_ids.insert(node.id);
                    continue;
                }
                pto_identities.insert(node.id.clone(), (entity.clone(), node.source.clone()));
            }
            if node.id.local_id().starts_with("PTO-INST-")
                && let (Some(surface), Some(mnemonic)) = (
                    node.attributes.get("surface"),
                    node.attributes.get("mnemonic"),
                )
            {
                if let Some((existing_surface, existing_mnemonic, existing_source)) =
                    instruction_identities.get(&node.id)
                    && (existing_surface != surface || existing_mnemonic != mnemonic)
                {
                    graph.add_diagnostic(Diagnostic {
                        code: "NDF-ASL-005".to_owned(),
                        severity: DiagnosticSeverity::Error,
                        message: format!(
                            "conflicting PTO instruction identity {}: {existing_surface} {existing_mnemonic} and {surface} {mnemonic}",
                            node.id
                        ),
                        primary: node.source.clone(),
                        related: vec![existing_source.clone()],
                        repair: Some(
                            "Use distinct surface and mnemonic pairs that derive distinct stable identities."
                                .to_owned(),
                        ),
                        subject: Some(node.id.clone()),
                    });
                    continue;
                }
                instruction_identities
                    .entry(node.id.clone())
                    .or_insert_with(|| (surface.clone(), mnemonic.clone(), node.source.clone()));
            }
            graph.add_node(node);
        }
        for edge in parsed.edges {
            if !rejected_pto_ids.contains(&edge.source) && !rejected_pto_ids.contains(&edge.target)
            {
                graph.add_edge(edge);
            }
        }
        for diagnostic in parsed.diagnostics {
            graph.add_diagnostic(diagnostic);
        }
    }
    let mut graph = graph.finish();
    if discovery.contains(&Discovery::PtoAdrs) {
        graph = pto_adr::resolve_decision_targets(graph);
    }
    let has_pto_entities = graph.nodes.iter().any(|node| {
        node.attributes
            .get("pto_entity")
            .is_some_and(|entity| matches!(entity.as_str(), "unit" | "synthetic-unit" | "state"))
    });
    if manifest.project == "pto-spec" || has_pto_entities {
        Ok(pto_graph::validate_pto_graph(graph))
    } else {
        Ok(graph)
    }
}

/// The PTO ADRs in `docs/status/decisions/` that the declared roots do not
/// already match, in no particular order (the caller sorts).
fn discover_pto_adrs(root: &Path, declared: &GlobSet) -> Result<Vec<PathBuf>, CompilerError> {
    let directory = root.join(pto_adr::PTO_ADRS_DIR);
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(&directory).map_err(|source| CompilerError::Read {
        path: directory.clone(),
        source,
    })?;
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| CompilerError::Read {
            path: directory.clone(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !path.is_file() || !name.starts_with("ADR-") || !name.ends_with(".md") {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .expect("listed path is under project root");
        if declared.is_match(relative) {
            continue;
        }
        // By name only: a record whose front matter is broken still goes to
        // the adapter, which says so (NDF-ADR-001), rather than leaving it out.
        if pto_adr::is_adr(name) {
            found.push(path);
        }
    }
    Ok(found)
}

/// The PTO test files under `tests/asl/` that the declared roots do not
/// already match, in no particular order (the caller sorts).
fn discover_pto_tests(root: &Path, declared: &GlobSet) -> Result<Vec<PathBuf>, CompilerError> {
    let directory = root.join(PTO_TESTS_DIR);
    if !directory.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in WalkDir::new(&directory) {
        let entry = entry.map_err(|error| {
            CompilerError::Contract(format!("failed to walk {}: {error}", directory.display()))
        })?;
        let path = entry.path();
        if !entry.file_type().is_file()
            || path.extension().and_then(|extension| extension.to_str()) != Some("asl")
        {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .expect("walked path is under project root");
        if declared.is_match(relative) {
            continue;
        }
        let text = fs::read_to_string(path).map_err(|source| CompilerError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        if pto_asl::test_record_line(&text).is_some() {
            found.push(path.to_path_buf());
        }
    }
    Ok(found)
}
