//! What changed in a project since an earlier index, marked on a diagram
//! (`ndf diagram --since`).
//!
//! The earlier index is typically `ndf build --revision REV`; the project as
//! it is now is indexed into a temporary file, so both sides are compared by
//! `ndf diff`'s own rules ([`crate::diff::semantic_diff`]): a clause is
//! added, modified, moved, superseded, or only relinked (its edges changed),
//! and a PTO unit whose code changed is modified (its `asl_digest`). A
//! removed clause cannot be drawn, so it is counted and listed in the view's
//! facts instead.

use std::collections::BTreeMap;
use std::path::Path;

use ndf_core::model::Graph;
use ndf_core::version::{FORMAT_VERSION, IR_VERSION, TOOL_VERSION};
use serde_json::{Value, json};

use crate::CompilerError;
use crate::adapters::pto_asl::ASL_DIGEST;
use crate::diagram::GraphDocument;
use crate::diff::semantic_diff;
use crate::index::{BuildProvenance, NdfIndex, NodeRecord, build_index};

/// At most this many removed clauses are listed by ID in a view's facts.
const REMOVED_LISTED: usize = 50;

/// How a clause changed.
#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ChangeKind {
    Added,
    Modified,
    Moved,
    Superseded,
    Relinked,
}

impl ChangeKind {
    /// The badge's text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Moved => "moved",
            Self::Superseded => "superseded",
            Self::Relinked => "relinked",
        }
    }

    fn tone(self) -> &'static str {
        match self {
            Self::Added => "info",
            Self::Modified | Self::Superseded => "warning",
            Self::Moved | Self::Relinked => "neutral",
        }
    }
}

/// A clause that is still there, changed.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Change {
    pub kind: ChangeKind,
    /// What changed, in a line: `text, ASL code`, `from a.md:3`.
    pub detail: String,
    /// Its file now, relative to the project root.
    path: String,
}

/// A clause the earlier index had and the project no longer has.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Removed {
    pub local_id: String,
    /// Its file then, relative to the project root.
    pub path: String,
}

/// The changes since an earlier index.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Changes {
    /// What the earlier side is called: a tag, or its commit.
    pub label: String,
    /// By clause URI.
    pub changed: BTreeMap<String, Change>,
    pub removed: Vec<Removed>,
}

impl Changes {
    /// What changed between `before` and the project's `graph` now.
    /// `label` names the earlier side; without one, the commit the earlier
    /// index records for `project`, shortened.
    pub fn between(
        before: &NdfIndex,
        graph: &Graph,
        project: &str,
        label: Option<&str>,
    ) -> Result<Self, CompilerError> {
        let directory = tempfile::tempdir().map_err(|source| CompilerError::Read {
            path: std::env::temp_dir(),
            source,
        })?;
        let output = directory.path().join("now.sqlite");
        build_index(
            graph,
            &output,
            &BuildProvenance {
                project_commits: vec![(project.to_owned(), "0".repeat(40))],
                format_version: FORMAT_VERSION.to_owned(),
                ir_version: IR_VERSION.to_owned(),
                tool_version: TOOL_VERSION.to_owned(),
                normative_roots: Vec::new(),
            },
        )?;
        let now = NdfIndex::open(&output)?;
        let diff = semantic_diff(before, &now)?;
        let records = |index: &NdfIndex| -> Result<BTreeMap<String, NodeRecord>, CompilerError> {
            Ok(index
                .all_nodes()?
                .into_iter()
                .map(|node| (node.id.clone(), node))
                .collect())
        };
        let old = records(before)?;
        let new = records(&now)?;

        let mut changed = BTreeMap::new();
        let mut put = |uri: &String, kind: ChangeKind, detail: String| {
            if let Some(node) = new.get(uri) {
                changed.insert(
                    uri.clone(),
                    Change {
                        kind,
                        detail,
                        path: node.source.path.clone(),
                    },
                );
            }
        };
        for uri in &diff.added {
            put(uri, ChangeKind::Added, "new".to_owned());
        }
        for uri in &diff.modified {
            put(
                uri,
                ChangeKind::Modified,
                changed_fields(&old[uri], &new[uri]),
            );
        }
        for uri in &diff.moved {
            let source = &old[uri].source;
            put(
                uri,
                ChangeKind::Moved,
                format!("from {}:{}", source.path, source.line),
            );
        }
        for uri in &diff.superseded {
            put(uri, ChangeKind::Superseded, "superseded".to_owned());
        }
        for uri in &diff.edge_only {
            let count = |edges: &[[String; 3]]| {
                edges
                    .iter()
                    .filter(|edge| &edge[0] == uri || &edge[2] == uri)
                    .count()
            };
            put(
                uri,
                ChangeKind::Relinked,
                format!(
                    "{} links added, {} removed",
                    count(&diff.edges_added),
                    count(&diff.edges_removed)
                ),
            );
        }
        let removed = diff
            .removed
            .iter()
            .map(|uri| Removed {
                local_id: local_id(uri).to_owned(),
                path: old[uri].source.path.clone(),
            })
            .collect();
        let label = match label {
            Some(label) => label.to_owned(),
            None => before
                .project_revisions()?
                .get(project)
                .map(|revision| revision.chars().take(12).collect())
                .unwrap_or_else(|| "the earlier index".to_owned()),
        };
        Ok(Self {
            label,
            changed,
            removed,
        })
    }

    /// Mark the changes on a diagram of the project at `project_root`:
    /// - a changed clause gets a badge (`modified`) and a fact saying what
    ///   changed;
    /// - a document of the overview gets a count of its changes;
    /// - the view gets facts that add them up, for the document `scope` (a
    ///   document view) or the whole project, and list the removed clauses.
    pub fn mark(&self, document: &mut GraphDocument, project_root: &Path, scope: Option<&str>) {
        let fact_label = format!("Since {}", self.label);
        let root = project_root
            .canonicalize()
            .unwrap_or_else(|_| project_root.to_path_buf());
        for node in &mut document.graph.nodes {
            // An overview document with a `document` node carries its facts
            // too: it is counted below, not marked as a clause.
            let clause = node
                .meta
                .get("ndf")
                .filter(|ndf| ndf["kind"].as_str() != Some("document"));
            if let Some(ndf) = clause {
                // A clause: marked when it changed.
                let change = ndf["id"].as_str().and_then(|uri| self.changed.get(uri));
                if let Some(change) = change {
                    push_badge(&mut node.meta, change.kind.label(), change.kind.tone());
                    push_fact(
                        &mut node.meta,
                        &fact_label,
                        &format!("{}: {}", change.kind.label(), change.detail),
                    );
                }
                continue;
            }
            // A document of the overview: its changes, counted.
            let Some(file) = node
                .meta
                .get("source")
                .and_then(|source| source["file"].as_str())
            else {
                continue;
            };
            let Ok(relative) = Path::new(file).strip_prefix(&root) else {
                continue;
            };
            let relative = relative.to_string_lossy().replace('\\', "/");
            let summary = self.summary(Some(&relative));
            if summary.total > 0 {
                push_badge(
                    &mut node.meta,
                    &format!("{} changed", summary.total),
                    "warning",
                );
                push_fact(&mut node.meta, &fact_label, &summary.line);
            }
        }

        let summary = self.summary(scope);
        let mut facts = vec![json!({ "label": fact_label, "value": summary.line })];
        let removed: Vec<&Removed> = self
            .removed
            .iter()
            .filter(|removed| scope.is_none_or(|path| removed.path == path))
            .collect();
        if !removed.is_empty() {
            let mut listed: Vec<String> = removed
                .iter()
                .take(REMOVED_LISTED)
                .map(|removed| format!("- `{}` ({})", removed.local_id, removed.path))
                .collect();
            if removed.len() > REMOVED_LISTED {
                listed.push(format!("- and {} more", removed.len() - REMOVED_LISTED));
            }
            facts.push(json!({ "label": "Removed", "value": listed.join("\n"), "markdown": true }));
        }
        let meta = &mut document.graph.meta;
        if !matches!(meta.get("facts"), Some(Value::Array(_))) {
            meta.insert("facts".to_owned(), Value::Array(Vec::new()));
        }
        if let Some(Value::Array(existing)) = meta.get_mut("facts") {
            existing.extend(facts);
        }
    }

    /// The changes in the file `scope` (all files when `None`), in a line.
    fn summary(&self, scope: Option<&str>) -> Summary {
        let in_scope = |path: &str| scope.is_none_or(|scope| scope == path);
        let mut counts: BTreeMap<ChangeKind, usize> = BTreeMap::new();
        for change in self
            .changed
            .values()
            .filter(|change| in_scope(&change.path))
        {
            *counts.entry(change.kind).or_default() += 1;
        }
        let removed = self
            .removed
            .iter()
            .filter(|removed| in_scope(&removed.path))
            .count();
        let mut parts: Vec<String> = counts
            .iter()
            .map(|(kind, count)| format!("{count} {}", kind.label()))
            .collect();
        if removed > 0 {
            parts.push(format!("{removed} removed"));
        }
        let total = counts.values().sum::<usize>() + removed;
        Summary {
            total,
            line: if parts.is_empty() {
                "no changes".to_owned()
            } else {
                parts.join(", ")
            },
        }
    }
}

struct Summary {
    total: usize,
    line: String,
}

/// The fields of a clause that differ, by the names a reader knows them by.
fn changed_fields(old: &NodeRecord, new: &NodeRecord) -> String {
    let mut fields = Vec::new();
    let mut check = |name: &'static str, differs: bool| {
        if differs {
            fields.push(name);
        }
    };
    check("kind", old.kind != new.kind);
    check("title", old.title != new.title);
    check("modality", old.modality != new.modality);
    check("refinement", old.refinement != new.refinement);
    check("domain", old.domain != new.domain);
    check("status", old.status != new.status);
    check("owner", old.owner != new.owner);
    check("text", old.body != new.body);
    check(
        "ASL code",
        old.attributes.get(ASL_DIGEST) != new.attributes.get(ASL_DIGEST),
    );
    if fields.is_empty() {
        "content".to_owned()
    } else {
        fields.join(", ")
    }
}

fn local_id(uri: &str) -> &str {
    uri.strip_prefix("ndf://")
        .and_then(|rest| rest.split_once('/'))
        .map_or(uri, |(_, local)| local)
}

fn push_badge(meta: &mut serde_json::Map<String, Value>, text: &str, tone: &str) {
    if !matches!(meta.get("badges"), Some(Value::Array(_))) {
        meta.insert("badges".to_owned(), Value::Array(Vec::new()));
    }
    if let Some(Value::Array(badges)) = meta.get_mut("badges") {
        badges.push(json!({ "text": text, "tone": tone }));
    }
}

/// A fact before the clause's trace, body or contract, as a fold's is.
fn push_fact(meta: &mut serde_json::Map<String, Value>, label: &str, value: &str) {
    if !matches!(meta.get("facts"), Some(Value::Array(_))) {
        meta.insert("facts".to_owned(), Value::Array(Vec::new()));
    }
    if let Some(Value::Array(facts)) = meta.get_mut("facts") {
        let at = facts
            .iter()
            .position(|fact| matches!(fact["label"].as_str(), Some("Trace" | "Body" | "Contract")))
            .unwrap_or(facts.len());
        facts.insert(at, json!({ "label": label, "value": value }));
    }
}
