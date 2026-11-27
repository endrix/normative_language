//! PTO-SPEC's architecture decision records (ADRs) as `decision` nodes.
//!
//! An ADR is a Markdown file under `docs/status/decisions/` whose front
//! matter, between its first two `---` lines, is one JSON object. Only that
//! object is read; the prose below it is history, not semantics (PTO-SPEC's
//! `AGENTS.md`: "Do not infer semantics from ADR prose"). The file reaches
//! this adapter only through `--discover pto-adrs`: the extension would send
//! it to the Markdown parser, and PTO-SPEC's `ndf.yaml` does not declare it.
//!
//! A record gives one node, `kind=decision` with `pto_entity=decision`, and
//! edges:
//! - `affects` to every identity in `affected_ndf` (clauses) and
//!   `affected_units` (ASL units);
//! - `supersedes` to every ADR in `supersedes`.
//!
//! `superseded_by` is the inverse of a later record's `supersedes` and gives
//! no edge of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use ndf_core::identity::NodeId;
use ndf_core::model::{
    Diagnostic, DiagnosticSeverity, Edge, Graph, LifecycleStatus, Node, NodeKind, ParseResult,
    SourceSpan,
};
use serde_json::{Map, Value};

use crate::CompilerError;
use crate::manifest::ProjectManifest;

/// The folder, under the project root, that `--discover pto-adrs` reads.
pub const PTO_ADRS_DIR: &str = "docs/status/decisions";

const MALFORMED: &str = "NDF-ADR-001";
const UNRESOLVED: &str = "NDF-ADR-002";

/// Whether a file under [`PTO_ADRS_DIR`] is an ADR `--discover pto-adrs`
/// reads: named `ADR-*.md` (so not the `0000-template.md`), its text opening
/// with a front matter whose first line is a JSON object's `{`.
pub fn is_adr(name: &str, text: &str) -> bool {
    name.starts_with("ADR-")
        && name.ends_with(".md")
        && front_matter(text).is_some_and(|(json, _)| json.trim_start().starts_with('{'))
}

/// The text between the first two `---` lines, and the line it starts on.
fn front_matter(text: &str) -> Option<(String, u32)> {
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut body = Vec::new();
    for line in lines {
        if line.trim_end() == "---" {
            return Some((body.join("\n"), 2));
        }
        body.push(line);
    }
    None
}

pub fn parse_pto_adr(path: &Path, project: &ProjectManifest) -> Result<ParseResult, CompilerError> {
    let text = fs::read_to_string(path).map_err(|source| CompilerError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    parse_pto_adr_text(&text, path, project)
}

pub fn parse_pto_adr_text(
    text: &str,
    source: &Path,
    project: &ProjectManifest,
) -> Result<ParseResult, CompilerError> {
    let path = source
        .strip_prefix(&project.root)
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .map_err(|_| {
            CompilerError::Contract(format!(
                "source is outside project root: {}",
                source.display()
            ))
        })?;
    let malformed = |message: String, line: u32| ParseResult {
        nodes: Vec::new(),
        edges: Vec::new(),
        diagnostics: vec![diagnostic(
            MALFORMED,
            DiagnosticSeverity::Error,
            format!("invalid PTO ADR record: {message}"),
            &path,
            line,
            "Give the ADR a JSON front matter with string id, title and status, and lists \
             affected_ndf, affected_units and supersedes, as 0000-template.md does.",
            None,
        )],
    };
    let Some((json, first_line)) = front_matter(text) else {
        return Ok(malformed(
            "no front matter between two --- lines".to_owned(),
            1,
        ));
    };
    let metadata = match serde_json::from_str::<Value>(&json) {
        Ok(Value::Object(metadata)) => metadata,
        Ok(_) => {
            return Ok(malformed(
                "front matter is not a JSON object".to_owned(),
                first_line,
            ));
        }
        Err(error) => return Ok(malformed(format!("invalid JSON: {error}"), first_line)),
    };
    // The record's span: the line its id is written on, so a link to the
    // decision lands on its record.
    let line = json
        .lines()
        .position(|line| line.trim_start().starts_with("\"id\""))
        .map_or(first_line, |index| first_line + index as u32);
    let record = match Record::read(&metadata) {
        Ok(record) => record,
        Err(message) => return Ok(malformed(message, line)),
    };
    let Ok(id) = NodeId::new(&project.project, record.id) else {
        return Ok(malformed(
            format!("id is not an NDF identity: {}", record.id),
            line,
        ));
    };
    let span = SourceSpan::new(&path, line).expect("positive front matter line");

    let mut diagnostics = Vec::new();
    let mut edges = Vec::new();
    // A clause named among the clauses and the units is one edge.
    let named: BTreeSet<(&str, &str)> = record
        .affected_ndf
        .iter()
        .chain(&record.affected_units)
        .map(|name| ("affects", *name))
        .chain(record.supersedes.iter().map(|name| ("supersedes", *name)))
        .collect();
    for (edge_type, name) in named {
        match NodeId::new(&project.project, name) {
            Ok(target) => edges.push(
                Edge::new(id.clone(), target, edge_type, Some(span.clone()))
                    .expect("edge type is not empty"),
            ),
            Err(_) => diagnostics.push(diagnostic(
                MALFORMED,
                DiagnosticSeverity::Error,
                format!(
                    "invalid PTO ADR record: {edge_type} target is not an NDF identity: {name}"
                ),
                &path,
                line,
                "Name clauses, units and ADRs by their identities.",
                Some(id.clone()),
            )),
        }
    }

    let node = Node {
        id,
        kind: NodeKind::Decision,
        title: record.title.to_owned(),
        source: span,
        modality: None,
        refinement: None,
        domain: None,
        status: record.status,
        owner: Some("pto-spec".to_owned()),
        body: String::new(),
        attributes: record.attributes(&metadata),
    };
    Ok(ParseResult {
        nodes: vec![node],
        edges,
        diagnostics,
    })
}

/// The fields of an ADR record a node is made of.
struct Record<'a> {
    id: &'a str,
    title: &'a str,
    adr_status: &'a str,
    status: LifecycleStatus,
    affected_ndf: Vec<&'a str>,
    affected_units: Vec<&'a str>,
    supersedes: Vec<&'a str>,
}

impl<'a> Record<'a> {
    fn read(metadata: &'a Map<String, Value>) -> Result<Self, String> {
        let string = |name: &str| {
            metadata
                .get(name)
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| format!("missing string {name}"))
        };
        let list = |name: &str| {
            strings(metadata, name).ok_or_else(|| format!("missing list of strings {name}"))
        };
        let adr_status = string("status")?;
        let status = match adr_status {
            "accepted" => LifecycleStatus::Active,
            "superseded" => LifecycleStatus::Superseded,
            "draft" => LifecycleStatus::Draft,
            "rejected" => LifecycleStatus::Retired,
            other => return Err(format!("unknown status {other:?}")),
        };
        Ok(Self {
            id: string("id")?,
            title: string("title")?,
            adr_status,
            status,
            affected_ndf: list("affected_ndf")?,
            affected_units: list("affected_units")?,
            supersedes: list("supersedes")?,
        })
    }

    /// `pto_entity=decision`, the status as the ADR says it, and the
    /// record's other scalar and list fields that say when and for what it
    /// holds. Absent or null fields are left out.
    fn attributes(&self, metadata: &Map<String, Value>) -> BTreeMap<String, String> {
        let mut attributes = BTreeMap::from([
            ("pto_entity".to_owned(), "decision".to_owned()),
            ("adr_status".to_owned(), self.adr_status.to_owned()),
        ]);
        for name in [
            "title_zh",
            "created",
            "accepted",
            "superseded",
            "baseline",
            "release_impact",
            "implementation_issue",
        ] {
            if let Some(value) = metadata.get(name).and_then(Value::as_str) {
                attributes.insert(name.to_owned(), value.to_owned());
            }
        }
        for name in ["release_boundary", "interface_change"] {
            if let Some(value) = metadata.get(name).and_then(Value::as_bool) {
                attributes.insert(name.to_owned(), value.to_string());
            }
        }
        for name in ["target_releases", "resolves", "legacy_ids"] {
            if let Some(values) = strings(metadata, name).filter(|values| !values.is_empty()) {
                attributes.insert(name.to_owned(), values.join(","));
            }
        }
        attributes
    }
}

fn strings<'a>(metadata: &'a Map<String, Value>, name: &str) -> Option<Vec<&'a str>> {
    metadata
        .get(name)?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect()
}

/// Whether `node` is a PTO-SPEC ADR (`pto_entity=decision`).
pub fn is_pto_decision(node: &Node) -> bool {
    node.kind == NodeKind::Decision
        && node
            .attributes
            .get("pto_entity")
            .is_some_and(|entity| entity == "decision")
}

/// Drop the ADR edges whose target the project does not have, so the graph
/// holds only edges it can index. PTO-SPEC lets a release-boundary ADR
/// (`release_boundary: true`) name what existed at its baseline and is gone
/// now: those targets are kept on the decision as `unresolved_targets`. Any
/// other unresolved target is a warning, `NDF-ADR-002`.
pub fn resolve_decision_targets(mut graph: Graph) -> Graph {
    let ids: BTreeSet<NodeId> = graph.nodes.iter().map(|node| node.id.clone()).collect();
    let boundary: BTreeSet<NodeId> = graph
        .nodes
        .iter()
        .filter(|node| {
            is_pto_decision(node)
                && node.attributes.get("release_boundary").map(String::as_str) == Some("true")
        })
        .map(|node| node.id.clone())
        .collect();
    let decisions: BTreeSet<NodeId> = graph
        .nodes
        .iter()
        .filter(|node| is_pto_decision(node))
        .map(|node| node.id.clone())
        .collect();
    let mut retired: BTreeMap<NodeId, BTreeSet<String>> = BTreeMap::new();
    let mut warnings = Vec::new();
    graph.edges.retain(|edge| {
        if !decisions.contains(&edge.source)
            || !matches!(edge.edge_type.as_str(), "affects" | "supersedes")
            || ids.contains(&edge.target)
        {
            return true;
        }
        if boundary.contains(&edge.source) {
            retired
                .entry(edge.source.clone())
                .or_default()
                .insert(edge.target.local_id().to_owned());
        } else if let Some(span) = &edge.source_span {
            warnings.push(diagnostic(
                UNRESOLVED,
                DiagnosticSeverity::Warning,
                format!(
                    "PTO ADR {} {} an identity the project does not have: {}",
                    edge.source.local_id(),
                    edge.edge_type,
                    edge.target.local_id()
                ),
                &span.path,
                span.line,
                "Name an identity the project has, or mark the ADR release_boundary if it \
                 names one that existed at its baseline.",
                Some(edge.source.clone()),
            ));
        }
        false
    });
    for node in &mut graph.nodes {
        if let Some(targets) = retired.remove(&node.id) {
            node.attributes.insert(
                "unresolved_targets".to_owned(),
                targets.into_iter().collect::<Vec<_>>().join(","),
            );
        }
    }
    graph.diagnostics.extend(warnings);
    graph
}

fn diagnostic(
    code: &str,
    severity: DiagnosticSeverity,
    message: impl Into<String>,
    path: &str,
    line: u32,
    repair: &str,
    subject: Option<NodeId>,
) -> Diagnostic {
    Diagnostic {
        code: code.to_owned(),
        severity,
        message: message.into(),
        primary: SourceSpan::new(path, line).expect("positive line"),
        related: Vec::new(),
        repair: Some(repair.to_owned()),
        subject,
    }
}
