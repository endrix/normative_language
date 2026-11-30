//! PTO-SPEC's ADRs, read with `--discover pto-adrs`, on the
//! `pto-asl-diagram` fixture: three ADRs in `docs/status/decisions/` (one
//! superseded by an accepted one on a release boundary, and a draft), the
//! template and an index that are not ADRs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ndf_compiler::adapters::pto_adr::{is_adr, parse_pto_adr_text};
use ndf_compiler::adapters::{Discovery, parse_project, parse_project_with};
use ndf_compiler::manifest::ProjectManifest;
use ndf_compiler::project::load_project_with;
use ndf_core::model::{DiagnosticSeverity, Graph, LifecycleStatus, NodeKind};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/pto-asl-diagram")
        .canonicalize()
        .unwrap()
}

fn manifest() -> ProjectManifest {
    ProjectManifest::load(&root().join("ndf.yaml")).unwrap()
}

fn decisions(graph: &Graph) -> BTreeSet<&str> {
    graph
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Decision)
        .map(|node| node.id.local_id())
        .collect()
}

fn edges(graph: &Graph) -> BTreeSet<(&str, &str, &str)> {
    graph
        .edges
        .iter()
        .filter(|edge| edge.source.local_id().starts_with("ADR-"))
        .map(|edge| {
            (
                edge.source.local_id(),
                edge.edge_type.as_str(),
                edge.target.local_id(),
            )
        })
        .collect()
}

#[test]
fn adrs_are_read_only_when_discovered() {
    let manifest = manifest();

    assert_eq!(
        decisions(&parse_project(&manifest).unwrap()),
        BTreeSet::new()
    );
    assert_eq!(
        decisions(&parse_project_with(&manifest, &[Discovery::PtoTests]).unwrap()),
        BTreeSet::new()
    );
    // The template and the index are in the folder but are not ADRs.
    let graph = parse_project_with(&manifest, &[Discovery::PtoAdrs]).unwrap();
    assert_eq!(
        decisions(&graph),
        BTreeSet::from(["ADR-TILE-0001", "ADR-TILE-0002", "ADR-TILE-0003"])
    );
    assert!(
        !graph
            .nodes
            .iter()
            .any(|node| node.source.path.ends_with("0000-template.md"))
    );
    assert!(
        !graph
            .nodes
            .iter()
            .any(|node| node.source.path.ends_with("README.md"))
    );
}

#[test]
fn a_decision_affects_what_it_names_and_supersedes_its_predecessor() {
    let graph = parse_project_with(&manifest(), &[Discovery::PtoAdrs]).unwrap();

    // A clause named among both the clauses and the units is one edge, and
    // superseded_by gives none of its own.
    assert_eq!(
        edges(&graph),
        BTreeSet::from([
            ("ADR-TILE-0001", "affects", "PTO-TILE-WIDGET-CONTRACT-001"),
            ("ADR-TILE-0002", "affects", "PTO-TILE-GADGET-CONTRACT-001"),
            ("ADR-TILE-0002", "affects", "PTO-TILE-WIDGET"),
            ("ADR-TILE-0002", "affects", "PTO-TILE-WIDGET-CONTRACT-001"),
            ("ADR-TILE-0002", "supersedes", "ADR-TILE-0001"),
            ("ADR-TILE-0003", "affects", "PTO-TILE-GADGET"),
        ])
    );
}

#[test]
fn a_decision_keeps_its_record() {
    let graph = parse_project_with(&manifest(), &[Discovery::PtoAdrs]).unwrap();
    let node = |id: &str| {
        graph
            .nodes
            .iter()
            .find(|node| node.id.local_id() == id)
            .unwrap()
    };

    let accepted = node("ADR-TILE-0002");
    assert_eq!(accepted.title, "A gadget accepts what a widget publishes");
    assert_eq!(accepted.status, LifecycleStatus::Active);
    assert_eq!(accepted.owner.as_deref(), Some("pto-spec"));
    assert_eq!(accepted.body, "");
    // Its span is the line its id is written on.
    assert_eq!(
        (accepted.source.path.as_str(), accepted.source.line),
        (
            "docs/status/decisions/ADR-TILE-0002-widget-and-gadget.md",
            3
        )
    );
    assert_eq!(
        accepted.attributes,
        BTreeMap::from(
            [
                ("pto_entity", "decision"),
                ("adr_status", "accepted"),
                ("title_zh", "小工具接受部件发布的内容"),
                ("created", "2026-02-01"),
                ("accepted", "2026-02-01"),
                ("baseline", "2222222222222222222222222222222222222222"),
                ("release_impact", "required"),
                ("implementation_issue", "https://example.invalid/issues/2"),
                ("release_boundary", "true"),
                ("interface_change", "false"),
                ("target_releases", "0.2,0.3"),
                ("legacy_ids", "ADR-0002"),
                ("unresolved_targets", "PTO-TILE-RETIRED-001"),
            ]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
        )
    );
    assert_eq!(node("ADR-TILE-0001").status, LifecycleStatus::Superseded);
    assert_eq!(node("ADR-TILE-0001").attributes["superseded"], "2026-02-01");
    assert_eq!(node("ADR-TILE-0003").status, LifecycleStatus::Draft);
    assert!(!node("ADR-TILE-0003").attributes.contains_key("accepted"));
}

#[test]
fn an_unresolved_target_is_kept_on_a_boundary_decision_and_warned_otherwise() {
    let loaded = load_project_with(&root(), &[Discovery::PtoAdrs]).unwrap();

    // No edge reaches an identity the project does not have.
    let ids: BTreeSet<_> = loaded.graph.nodes.iter().map(|node| &node.id).collect();
    assert!(
        loaded
            .graph
            .edges
            .iter()
            .all(|edge| ids.contains(&edge.target))
    );
    // The release-boundary ADR names one that existed at its baseline: no
    // diagnostic. The draft names one that does not exist: a warning.
    let diagnostics: Vec<_> = loaded
        .graph
        .diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code.as_str(),
                diagnostic.severity,
                diagnostic.primary.path.as_str(),
                diagnostic.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        diagnostics,
        [(
            "NDF-ADR-002",
            DiagnosticSeverity::Warning,
            "docs/status/decisions/ADR-TILE-0003-gadget-draft.md",
            "PTO ADR ADR-TILE-0003 affects an identity the project does not have: PTO-TILE-MISSING"
        )]
    );
}

#[test]
fn an_adr_is_found_by_its_name_and_a_broken_record_is_reported_not_left_out() {
    assert!(is_adr("ADR-X-0001-x.md"));
    assert!(!is_adr("0000-template.md"));
    assert!(!is_adr("ADR-X-0001-x.txt"));
    // A record discovery finds by name, whose front matter is broken: each
    // is reported, none silently dropped.
    let manifest = manifest();
    let path = root().join("docs/status/decisions/ADR-TILE-0099-broken.md");
    for text in [
        "---\ndoc_id: DOC-X\n---\n# X\n",
        "# X\n",
        "---\n{\"id\": \"ADR-TILE-0099\"}\n",
        "\u{feff}---\n{\"id\": \"ADR-TILE-0099\"}\n---\n",
    ] {
        let parsed = parse_pto_adr_text(text, &path, &manifest).unwrap();
        assert!(parsed.nodes.is_empty(), "{text:?}");
        assert_eq!(
            parsed
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code.as_str())
                .collect::<Vec<_>>(),
            ["NDF-ADR-001"],
            "{text:?}"
        );
    }
}

#[test]
fn malformed_records_report_adr_001() {
    let manifest = manifest();
    let path = root().join("docs/status/decisions/ADR-TILE-0009-x.md");
    let valid = r#""id": "ADR-TILE-0009", "title": "X", "status": "accepted", "affected_ndf": [], "affected_units": [], "supersedes": []"#;
    for (front_matter, message) in [
        ("no front matter", "no front matter between two --- lines"),
        ("---\n{\"id\": \n---\n", "invalid JSON"),
        ("---\n[1, 2]\n---\n", "front matter is not a JSON object"),
        (
            &format!(
                "---\n{{{}}}\n---\n",
                valid.replace(r#""id": "ADR-TILE-0009", "#, "")
            ),
            "missing string id",
        ),
        (
            &format!(
                "---\n{{{}}}\n---\n",
                valid.replace(r#""title": "X""#, r#""title": """#)
            ),
            "missing string title",
        ),
        (
            &format!("---\n{{{}}}\n---\n", valid.replace("accepted", "proposed")),
            "unknown status \"proposed\"",
        ),
        (
            &format!(
                "---\n{{{}}}\n---\n",
                valid.replace(r#""supersedes": []"#, r#""supersedes": "ADR-1""#)
            ),
            "missing list of strings supersedes",
        ),
        (
            &format!(
                "---\n{{{}}}\n---\n",
                valid.replace("ADR-TILE-0009", "adr 9")
            ),
            "id is not an NDF identity: adr 9",
        ),
        (
            &format!(
                "---\n{{{}}}\n---\n",
                valid.replace(r#""affected_units": []"#, r#""affected_units": ["a unit"]"#)
            ),
            "affects target is not an NDF identity: a unit",
        ),
    ] {
        let parsed = parse_pto_adr_text(front_matter, &path, &manifest).unwrap();
        let codes: Vec<_> = parsed
            .diagnostics
            .iter()
            .map(|diagnostic| (diagnostic.code.as_str(), diagnostic.severity))
            .collect();
        assert_eq!(
            codes,
            [("NDF-ADR-001", DiagnosticSeverity::Error)],
            "{front_matter}"
        );
        assert!(
            parsed.diagnostics[0].message.contains(message),
            "{front_matter}: {}",
            parsed.diagnostics[0].message
        );
        assert!(parsed.edges.is_empty(), "{front_matter}");
    }
}
