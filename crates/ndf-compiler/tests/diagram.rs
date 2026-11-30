use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ndf_compiler::adapters::Discovery;
use ndf_compiler::diagram::{
    DiagramRequest, GraphDocument, GroupBy, ROOT_SCOPE, VIEWS, build_diagram,
    build_diagram_with_changes, document_relative_path, export_payload, failure_document, file_uri,
};
use ndf_compiler::project::{find_project_root, load_project, load_project_with};
use serde_json::Value;
use tempfile::tempdir;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_root() -> PathBuf {
    repository()
        .join("tests/fixtures/markdown/project")
        .canonicalize()
        .unwrap()
}

/// Absolute paths in the document replaced by `<root>`, so the golden file is
/// the same on every machine.
fn portable(value: Value, root: &Path) -> Value {
    let root = root.to_string_lossy().into_owned();
    match value {
        Value::String(text) => Value::String(text.replace(&root, "<root>")),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|v| portable(v, root.as_ref()))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, v)| (key, portable(v, root.as_ref())))
                .collect(),
        ),
        other => other,
    }
}

fn pipeline_document() -> ndf_compiler::diagram::GraphDocument {
    let root = fixture_root();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join("docs/pipeline.md"),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap()
}

#[test]
fn the_pipeline_document_matches_the_frozen_diagram() {
    let root = fixture_root();
    let expected: Value = serde_json::from_str(
        &fs::read_to_string(repository().join("tests/golden/diagram-pipeline.json")).unwrap(),
    )
    .unwrap();

    let actual = portable(serde_json::to_value(pipeline_document()).unwrap(), &root);

    assert_eq!(actual, expected);
}

#[test]
fn every_edge_names_a_port_of_a_node_in_the_document() {
    let document = pipeline_document();
    let ports: Vec<&str> = document
        .graph
        .nodes
        .iter()
        .flat_map(|node| node.ports.iter().map(|port| port.id.as_str()))
        .collect();
    assert!(!document.graph.edges.is_empty());
    for edge in &document.graph.edges {
        assert!(ports.contains(&edge.from.as_str()), "{}", edge.from);
        assert!(ports.contains(&edge.to.as_str()), "{}", edge.to);
        // Its type, or how it reads drawn from the intent to the detail.
        let label = edge.meta["label"].as_str().unwrap();
        assert!(
            edge.meta["role"] == label
                || label.ends_with(" by")
                || label.starts_with("refines, from"),
            "{label}"
        );
    }
    let ids: Vec<&str> = document
        .graph
        .edges
        .iter()
        .map(|edge| edge.id.as_str())
        .collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(ids.len(), unique.len(), "edge ids are unique");
}

#[test]
fn an_unresolved_external_target_is_a_blackbox_and_its_clause_is_errored() {
    let document = pipeline_document();
    let blackbox = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:pto-spec.PTO-INST-TILE-TLOAD")
        .expect("external target drawn once");
    assert_eq!(blackbox.kind, "blackbox");
    assert_eq!(blackbox.meta["external"], true);
    assert_eq!(blackbox.label, "pto-spec/PTO-INST-TILE-TLOAD");

    let clause = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:PIPE-PTO-001")
        .unwrap();
    assert_eq!(clause.meta["isErrored"], true);
    assert!(
        clause.meta["errorMessage"]
            .as_str()
            .unwrap()
            .starts_with("NDF-XREF-003:")
    );
    assert_eq!(
        clause.meta["definitionAnnotations"][0]["name"],
        "requirement"
    );
    assert_eq!(clause.footer.as_deref(), Some("PIPE-PTO-001"));
    assert_eq!(
        clause.meta["badges"],
        serde_json::json!([{ "text": "MUST", "tone": "info" }, { "text": "L1", "tone": "neutral" }])
    );
    assert!(
        document
            .diagnostics
            .iter()
            .any(|d| d.code == "NDF-XREF-003")
    );
    assert_eq!(document.diagnostics[0].start_line, 24);
}

#[test]
fn a_file_outside_the_project_is_refused() {
    let root = fixture_root();
    let elsewhere = tempdir().unwrap();
    let file = elsewhere.path().join("other.md");
    fs::write(&file, "# Other\n").unwrap();
    let error = document_relative_path(&root, &file).unwrap_err();
    assert!(error.to_string().contains("outside the NDF project"));
    assert!(find_project_root(&file).is_none());
    assert_eq!(
        find_project_root(&root.join("docs/pipeline.md")).unwrap(),
        root
    );
}

#[test]
fn a_file_that_is_not_a_document_is_refused() {
    let root = fixture_root();
    let loaded = load_project(&root).unwrap();
    let error = build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join("ndf.lock"),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap_err();
    assert!(error.to_string().contains("not an NDF document"));
}

#[test]
fn a_failure_document_is_partial_and_carries_the_reason() {
    let document = failure_document(Path::new("spec/missing.md"), "NDF-DEP-004: dirty");
    assert_eq!(document.partial, Some(true));
    assert_eq!(document.errors[0].message, "NDF-DEP-004: dirty");
    assert_eq!(document.graph.id, "wf:missing");
    assert!(document.graph.nodes.is_empty());
}

#[test]
fn the_export_payload_is_the_pre_normalised_shape() {
    let payload = export_payload(&pipeline_document());
    assert_eq!(payload["network"], "DOC-FIXTURE-PIPELINE");
    let node = &payload["nodes"][0];
    assert!(node.get("metadata").is_some());
    assert!(node.get("meta").is_none());
    let edge = &payload["edges"][0];
    assert!(
        edge["from"]["portId"]
            .as_str()
            .unwrap()
            .starts_with("port:node:scope:root:")
    );
    assert!(
        edge["to"]["portId"]
            .as_str()
            .unwrap()
            .starts_with("port:node:scope:root:")
    );
    assert_eq!(edge["metadata"]["role"], "refines");
}

fn diagram_fixture_root() -> PathBuf {
    repository()
        .join("tests/fixtures/diagram/project")
        .canonicalize()
        .unwrap()
}

fn fixture_document(name: &str) -> ndf_compiler::diagram::GraphDocument {
    let root = diagram_fixture_root();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(format!("docs/{name}.md")),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap()
}

#[test]
fn the_diagram_fixture_documents_match_their_frozen_diagrams() {
    let root = diagram_fixture_root();
    for name in ["forwarding", "options"] {
        let expected: Value = serde_json::from_str(
            &fs::read_to_string(repository().join(format!("tests/golden/diagram-{name}.json")))
                .unwrap(),
        )
        .unwrap();
        let actual = portable(serde_json::to_value(fixture_document(name)).unwrap(), &root);
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn a_clause_of_another_document_is_an_external_node_of_its_own_kind() {
    let document = fixture_document("forwarding");
    let option = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:PRM-BUF-001")
        .expect("the depends-on target from docs/options.md is drawn");
    assert_eq!(option.kind, "option");
    assert_eq!(option.meta["external"], true);
    assert_eq!(option.label, "Admission buffer depth");
    assert!(
        option.meta["referencedSource"]["file"]
            .as_str()
            .unwrap()
            .ends_with("docs/options.md")
    );
    assert_eq!(option.meta["referencedSource"]["line"], 10);
    // A double-click drills into the document that holds it, as that
    // document: the entity name, and the crumb's instance name, are its id.
    assert_eq!(option.meta["networkInstance"], true);
    assert_eq!(option.meta["referencedEntityName"], "DOC-OPTIONS");
    assert_eq!(option.meta["instanceName"], "DOC-OPTIONS");
    assert_eq!(option.meta["definitionAnnotations"][0]["name"], "option");
    // Drawn so the edge has somewhere to go: the product draws it quieter.
    assert_eq!(option.meta["role"], "neighbour");
    // A reference nothing resolves is a broken link, not a neighbour.
    let missing = document
        .graph
        .nodes
        .iter()
        .find(|node| node.kind == "blackbox")
        .expect("the dangling depends-on target is drawn");
    assert!(missing.meta.get("role").is_none());
    let own = document
        .graph
        .nodes
        .iter()
        .filter(|node| node.meta.get("external").is_none() && node.kind != "group")
        .collect::<Vec<_>>();
    assert!(!own.is_empty());
    assert!(
        own.iter().all(|node| node.meta.get("role").is_none()),
        "the document's own clauses have no role"
    );
    let facts = option.meta["facts"].as_array().unwrap();
    assert!(
        facts
            .iter()
            .any(|fact| fact["label"] == "Document" && fact["value"] == "DOC-OPTIONS")
    );
    assert_eq!(
        facts.last().unwrap()["label"],
        "Body",
        "the body stays last"
    );
}

fn implements_document(name: &str) -> GraphDocument {
    let root = repository()
        .join("tests/fixtures/diagram-implements")
        .canonicalize()
        .unwrap();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(format!("docs/{name}.md")),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap()
}

#[test]
fn a_model_link_that_only_implements_is_a_count_on_its_clauses() {
    let document = implements_document("spec");
    let ids: BTreeSet<&str> = document
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    // The two links that only implement are not drawn; the one that also
    // depends on a clause is, with both its edges.
    assert!(!ids.contains("node:scope:root:MODEL-HALT"));
    assert!(!ids.contains("node:scope:root:MODEL-STAY"));
    assert!(ids.contains("node:scope:root:MODEL-RESET"));
    let edge_ends: BTreeSet<(&str, &str)> = document
        .graph
        .edges
        .iter()
        .map(|edge| (edge.from.as_str(), edge.meta["role"].as_str().unwrap()))
        .collect();
    assert!(edge_ends.iter().all(
        |(from, _): &(&str, &str)| !from.contains("MODEL-HALT") && !from.contains("MODEL-STAY")
    ));
    assert!(edge_ends.contains(&("port:node:scope:root:MODEL-RESET:out", "implements")));
    assert!(edge_ends.contains(&("port:node:scope:root:MODEL-RESET:out", "depends-on")));

    let clause = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap_or_else(|| panic!("{id} is drawn"))
    };
    let badges = |id: &str| -> Vec<String> {
        clause(id).meta["badges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|badge| badge["text"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        badges("node:scope:root:SPEC-HALT-001"),
        ["MUST", "L1", "1 impl"]
    );
    // MODEL-RESET is drawn, so it is an edge, not part of the count; MODEL-HALT
    // says it implements the clause twice (two edges), and is one link.
    assert_eq!(
        badges("node:scope:root:SPEC-HALT-002"),
        ["MUST", "L2", "2 impl"]
    );

    let facts = clause("node:scope:root:SPEC-HALT-002").meta["facts"]
        .as_array()
        .unwrap();
    let labels: Vec<&str> = facts
        .iter()
        .map(|fact| fact["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["ID", "Kind", "Implemented by", "Trace", "Body"]);
    let implemented_by = facts[2]["value"].as_str().unwrap();
    assert_eq!(facts[2]["markdown"], true);
    let lines: Vec<&str> = implemented_by.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with("- [`src/model.py::Model.halt`]("),
        "{implemented_by}"
    );
    assert!(lines[0].ends_with("src/model.py#L2)"), "{implemented_by}");
    assert!(
        lines[1].starts_with("- [`src/model.py::Model.stay`]("),
        "{implemented_by}"
    );
    assert!(lines[1].ends_with("src/model.py#L5)"), "{implemented_by}");
}

#[test]
fn the_document_of_the_model_links_draws_them() {
    let document = implements_document("model");
    let ids: BTreeSet<&str> = document
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    for id in ["MODEL-HALT", "MODEL-STAY", "MODEL-RESET"] {
        assert!(
            ids.contains(format!("node:scope:root:{id}").as_str()),
            "{id}"
        );
    }
    // The clauses they implement are this document's neighbours, drawn.
    assert!(ids.contains("node:scope:root:SPEC-HALT-002"));
    let halt = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:SPEC-HALT-002")
        .unwrap();
    assert!(
        halt.meta["badges"]
            .as_array()
            .unwrap()
            .iter()
            .all(|badge| !badge["text"].as_str().unwrap().ends_with(" impl"))
    );
}

#[test]
fn a_conflict_is_undirected_and_a_dangling_mandatory_edge_reddens_its_clause() {
    let document = fixture_document("forwarding");
    let conflict = document
        .graph
        .edges
        .iter()
        .find(|edge| edge.meta["role"] == "conflicts-with")
        .unwrap();
    assert_eq!(conflict.meta["undirected"], true);
    // A refinement drawn from what it refines has no arrowhead either: the
    // layers say which end is which. Nothing else is undirected.
    assert!(
        document
            .graph
            .edges
            .iter()
            .filter(|edge| edge.meta["role"] != "conflicts-with")
            .all(|edge| edge.meta.get("undirected").is_none()
                || (edge.meta["role"] == "refines" && edge.meta["label"] == "refined by"))
    );

    let clause = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:FWD-ADM-002")
        .unwrap();
    assert_eq!(clause.meta["isErrored"], true);
    assert!(
        clause.meta["errorMessage"]
            .as_str()
            .unwrap()
            .starts_with("NDF-EDGE-001:")
    );
    let missing = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:MISSING-001")
        .expect("the dangling target is drawn as a blackbox");
    assert_eq!(missing.kind, "blackbox");
    assert_eq!(missing.label, "MISSING-001");
    assert_eq!(document.diagnostics.len(), 1);
    assert_eq!(document.diagnostics[0].code, "NDF-EDGE-001");
    assert_eq!(document.diagnostics[0].start_line, 22);
}

#[test]
fn the_options_document_draws_its_coupling_and_the_clause_that_depends_on_it() {
    let document = fixture_document("options");
    let ids: Vec<&str> = document
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "node:scope:root:PRM-BUF-001",
            "node:scope:root:PRM-THR-001",
            "node:scope:root:FWD-ADM-001",
        ]
    );
    let roles: Vec<&str> = document
        .graph
        .edges
        .iter()
        .map(|edge| edge.meta["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["depends-on", "couples-with"]);
    assert!(document.diagnostics.is_empty());
}

fn grouped_document(name: &str, group: GroupBy) -> ndf_compiler::diagram::GraphDocument {
    let root = diagram_fixture_root();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(format!("docs/{name}.md")),
        group,
        workflow: None,
        view: None,
    })
    .unwrap()
}

#[test]
fn grouping_by_refinement_puts_each_clause_in_its_layer_a_neighbour_too_and_a_broken_reference_at_the_root()
 {
    let root = diagram_fixture_root();
    let document = grouped_document("forwarding", GroupBy::Refinement);
    let expected: Value = serde_json::from_str(
        &fs::read_to_string(
            repository().join("tests/golden/diagram-forwarding-by-refinement.json"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        portable(serde_json::to_value(&document).unwrap(), &root),
        expected
    );

    let scopes: Vec<(&str, &str, usize)> = document
        .graph
        .subgraphs
        .iter()
        .map(|scope| (scope.id.as_str(), scope.label.as_str(), scope.nodes.len()))
        .collect();
    assert_eq!(
        scopes,
        [
            ("scope:group:L0", "L0 · intent", 1),
            ("scope:group:L1", "L1 · contract", 2),
            ("scope:group:L2", "L2 · mechanism", 1),
            ("scope:group:L3", "L3 · executable", 1)
        ]
    );
    assert!(
        document
            .graph
            .subgraphs
            .iter()
            .all(|scope| scope.kind == "group")
    );
    let scope_of = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.scope.clone())
            .unwrap()
    };
    assert_eq!(scope_of("node:scope:root:FWD-ADM-001"), "scope:group:L1");
    assert_eq!(
        scope_of("node:scope:root:Q-001"),
        "scope:root",
        "no layer, no group"
    );
    assert_eq!(
        scope_of("node:scope:root:PRM-BUF-001"),
        "scope:group:L2",
        "a neighbour stands in its layer"
    );
    assert_eq!(
        scope_of("node:scope:root:MISSING-001"),
        "scope:root",
        "a reference nothing resolves has no layer"
    );
}

fn ladder_document(group: GroupBy) -> GraphDocument {
    let root = repository()
        .join("tests/fixtures/diagram-ladder")
        .canonicalize()
        .unwrap();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join("docs/ladder.md"),
        group,
        workflow: None,
        view: None,
    })
    .unwrap()
}

#[test]
fn a_document_by_refinement_is_a_ladder_of_its_layers_its_neighbours_in_theirs() {
    let document = ladder_document(GroupBy::Refinement);
    let frames: Vec<(&str, Option<u32>, Vec<&str>)> = document
        .graph
        .subgraphs
        .iter()
        .map(|scope| {
            (
                scope.label.as_str(),
                scope.rank,
                scope
                    .nodes
                    .iter()
                    .map(|id| id.rsplit(':').next().unwrap())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        frames,
        [
            ("L0 · intent", Some(0), vec!["LAD-000"]),
            ("L1 · contract", Some(1), vec!["LAD-001"]),
            // The document's own clause first, its neighbours after it.
            (
                "L2 · mechanism",
                Some(2),
                vec!["LAD-002", "NEI-001", "NEI-002"]
            ),
            ("L3 · executable", Some(3), vec!["LAD-003"]),
        ]
    );
    let node = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == format!("node:scope:root:{id}"))
            .unwrap()
    };
    assert_eq!(node("Q-001").scope, "scope:root", "no layer, no rung");
    assert_eq!(node("NEI-001").meta["role"], "neighbour");
}

#[test]
fn a_document_draws_its_edges_from_the_intent_to_the_detail() {
    for group in [GroupBy::Refinement, GroupBy::None] {
        let document = ladder_document(group);
        let edge = |source: &str, target: &str, role: &str| {
            let id = format!(
                "edge:port:node:scope:root:{source}:out->port:node:scope:root:{target}:in:{role}"
            );
            document
                .graph
                .edges
                .iter()
                .find(|edge| edge.id == id)
                .unwrap_or_else(|| panic!("{id}"))
        };
        let ends = |edge: &ndf_compiler::diagram::DiagramEdge| {
            (
                edge.from.split(':').nth_back(1).unwrap().to_owned(),
                edge.to.split(':').nth_back(1).unwrap().to_owned(),
            )
        };

        // Refined by: from what is refined to its refiner, no arrowhead. The
        // edge keeps its id and its role: edits read them.
        let refines = edge("LAD-002", "LAD-001", "refines");
        assert_eq!(ends(refines), ("LAD-001".to_owned(), "LAD-002".to_owned()));
        assert_eq!(refines.meta["role"], "refines");
        assert_eq!(refines.meta["label"], "refined by");
        assert_eq!(refines.meta["undirected"], true);

        // Verified by: from the clause to its test, an arrow still.
        let verifies = edge("LAD-003", "LAD-001", "verifies");
        assert_eq!(ends(verifies), ("LAD-001".to_owned(), "LAD-003".to_owned()));
        assert_eq!(verifies.meta["label"], "verified by");
        assert!(verifies.meta.get("undirected").is_none());

        // An L1 clause refining an L2 one runs against the layers: drawn as
        // declared, as a warning.
        let upside_down = edge("LAD-001", "NEI-002", "refines");
        assert_eq!(
            ends(upside_down),
            ("LAD-001".to_owned(), "NEI-002".to_owned())
        );
        assert_eq!(upside_down.meta["tone"], "warning");
        assert_eq!(upside_down.meta["label"], "refines, from L1 to L2");
        assert!(upside_down.meta.get("undirected").is_none());

        // Other types, and an end with no layer, stay as declared.
        let depends = edge("LAD-002", "NEI-001", "depends-on");
        assert_eq!(ends(depends), ("LAD-002".to_owned(), "NEI-001".to_owned()));
        assert_eq!(depends.meta["label"], "depends-on");
        let blocks = edge("Q-001", "LAD-002", "blocks");
        assert_eq!(ends(blocks), ("Q-001".to_owned(), "LAD-002".to_owned()));
        assert!(
            document
                .graph
                .edges
                .iter()
                .all(|edge| edge.meta.get("tone").is_none() || edge.id == upside_down.id)
        );
    }
}

#[test]
fn a_clause_of_the_document_carries_its_rule_and_a_neighbour_its_title_only() {
    let document = ladder_document(GroupBy::Refinement);
    let summary = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == format!("node:scope:root:{id}"))
            .unwrap()
            .meta
            .get("summary")
            .cloned()
    };
    assert_eq!(
        summary("LAD-001"),
        Some(Value::String(
            "Entering the trap state MUST stop the machine permanently: the state is absorbing, and only reset leaves it.".to_owned()
        ))
    );
    assert_eq!(
        summary("LAD-002"),
        Some(Value::String(
            "A one-bit register `halted` MUST hold the halt; see the state.".to_owned()
        ))
    );
    assert_eq!(summary("Q-001"), None, "no modal word, no rule");
    assert_eq!(summary("NEI-001"), None, "a neighbour is its title");
}

#[test]
fn grouping_by_domain_and_not_at_all() {
    let by_domain = grouped_document("forwarding", GroupBy::Domain);
    assert_eq!(by_domain.graph.subgraphs.len(), 1);
    assert_eq!(by_domain.graph.subgraphs[0].label, "forwarding");
    assert_eq!(by_domain.graph.subgraphs[0].nodes.len(), 5);

    let flat = grouped_document("forwarding", GroupBy::None);
    assert!(flat.graph.subgraphs.is_empty());
    assert!(
        flat.graph
            .nodes
            .iter()
            .all(|node| node.scope == "scope:root")
    );
    assert_eq!(GroupBy::parse("refinement"), Some(GroupBy::Refinement));
    assert_eq!(GroupBy::parse("loud"), None);
}

#[test]
fn badges_say_the_modality_the_layer_and_a_status_that_is_not_active() {
    let document = grouped_document("forwarding", GroupBy::None);
    let badges = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.meta["badges"].clone())
            .unwrap()
    };
    assert_eq!(
        badges("node:scope:root:FWD-ADM-002"),
        serde_json::json!([
            { "text": "SHOULD", "tone": "neutral" },
            { "text": "L1", "tone": "neutral" },
            { "text": "draft", "tone": "neutral" }
        ])
    );
    assert_eq!(
        badges("node:scope:root:Q-001"),
        serde_json::json!([{ "text": "open", "tone": "warning" }])
    );
    assert_eq!(
        badges("node:scope:root:FWD-ADM-000"),
        serde_json::json!([{ "text": "L0", "tone": "neutral" }]),
        "an active clause carries no status badge"
    );
    let options = grouped_document("options", GroupBy::None);
    assert_eq!(
        options.graph.nodes[0].meta["badges"][0],
        serde_json::json!({ "text": "TBD", "tone": "warning" })
    );
}

/// A diagram of the `tests/fixtures/diagram/project` fixture by unit name
/// and view, flat.
fn unit_document(
    file: &str,
    workflow: Option<&str>,
    view: Option<&str>,
) -> Result<GraphDocument, String> {
    let root = diagram_fixture_root();
    let loaded = load_project(&root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(file),
        group: GroupBy::None,
        workflow,
        view,
    })
    .map_err(|error| error.to_string())
}

fn golden(name: &str) -> Value {
    serde_json::from_str(
        &fs::read_to_string(repository().join(format!("tests/golden/diagram-{name}.json")))
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn every_document_carries_the_project_outline() {
    let root = diagram_fixture_root();
    for name in ["forwarding", "options"] {
        let document = fixture_document(name);
        let outline = document
            .hierarchy
            .as_ref()
            .expect("outline on every document");
        assert!(outline.path.is_empty());
        assert_eq!(outline.workflow_name, "diagram");
        assert_eq!(
            outline.source_uri,
            file_uri(&root.join("ndf.yaml").to_string_lossy())
        );
        assert_eq!(outline.node_count, Some(2));
        assert!(!outline.truncated);
        // The documents' folder, a heading transparent to paths.
        assert_eq!(outline.children.len(), 1);
        let folder = &outline.children[0];
        assert_eq!(folder.role, Some("group"));
        assert_eq!(folder.label.as_deref(), Some("docs"));
        let documents: Vec<(Vec<String>, String, Option<usize>)> = folder
            .children
            .iter()
            .map(|child| {
                (
                    child.path.clone(),
                    child.workflow_name.clone(),
                    child.node_count,
                )
            })
            .collect();
        assert_eq!(
            documents,
            [
                (
                    vec!["DOC-FORWARDING".to_owned()],
                    "DOC-FORWARDING".to_owned(),
                    Some(5)
                ),
                (
                    vec!["DOC-OPTIONS".to_owned()],
                    "DOC-OPTIONS".to_owned(),
                    Some(2)
                )
            ]
        );
        assert!(folder.children[1].source_uri.ends_with("/docs/options.md"));
        // Each document's clauses, in document order, as rows that name their node.
        let options = &folder.children[1];
        assert_eq!(options.children.len(), 2);
        assert!(
            options
                .children
                .iter()
                .all(|clause| clause.role == Some("node")
                    && clause.path.len() == 2
                    && clause.path[0] == "DOC-OPTIONS"
                    && clause.node_id.as_deref()
                        == Some(format!("node:{}:{}", ROOT_SCOPE, clause.path[1]).as_str())
                    && clause.children.is_empty())
        );
    }
    // Every unit lists the same views, on the root and on each clause.
    let document = fixture_document("forwarding");
    let views: Vec<&str> = document.graph.meta["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|view| view["id"].as_str().unwrap())
        .collect();
    assert_eq!(views, VIEWS.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    assert!(
        document
            .graph
            .nodes
            .iter()
            .filter(|node| node.kind != "blackbox")
            .all(|node| node.meta["views"] == document.graph.meta["views"])
    );
}

#[test]
fn the_project_overview_draws_one_node_per_document_and_adds_up_the_edges() {
    let root = diagram_fixture_root();
    let overview = unit_document("ndf.yaml", None, None).unwrap();
    assert_eq!(
        portable(serde_json::to_value(&overview).unwrap(), &root),
        golden("project")
    );
    // Naming the project from any file of it is the same overview.
    let by_name = unit_document("docs/options.md", Some("diagram"), None).unwrap();
    assert_eq!(by_name.graph, overview.graph);

    assert_eq!(overview.graph.id, "wf:diagram");
    assert_eq!(overview.graph.meta["workflow"], "diagram");
    // Nothing in the overview can be written: the platform offers no palette.
    // A Markdown document's own view can.
    assert_eq!(overview.graph.meta["readOnly"], true);
    let document = unit_document("docs/options.md", None, None).unwrap();
    assert!(document.graph.meta.get("readOnly").is_none());
    let documents: Vec<(&str, &str, Option<&str>)> = overview
        .graph
        .nodes
        .iter()
        .map(|node| {
            (
                node.id.as_str(),
                node.label.as_str(),
                node.footer.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        documents,
        [
            (
                "node:scope:root:DOC-FORWARDING",
                "DOC-FORWARDING",
                Some("Forwarding")
            ),
            (
                "node:scope:root:DOC-OPTIONS",
                "DOC-OPTIONS",
                Some("Design options")
            )
        ]
    );
    for node in &overview.graph.nodes {
        assert_eq!(node.kind, "document");
        assert_eq!(node.meta["networkInstance"], true);
        assert_eq!(node.meta["referencedEntityName"], node.label);
        assert_eq!(node.meta["instanceName"], node.label);
        assert_eq!(node.meta["definitionAnnotations"][0]["name"], "document");
    }
    let forwarding = &overview.graph.nodes[0];
    assert_eq!(forwarding.meta["badges"][0]["text"], "5 clauses");
    assert!(
        forwarding.meta["referencedSource"]["file"]
            .as_str()
            .unwrap()
            .ends_with("docs/forwarding.md")
    );
    // The one dangling edge of forwarding.md reddens its document node.
    assert_eq!(forwarding.meta["isErrored"], true);
    // One edge between the two documents: the depends-on from FWD-ADM-001 to
    // PRM-BUF-001. A dangling in-project target is not drawn here.
    let edges: Vec<(&str, &str, &str)> = overview
        .graph
        .edges
        .iter()
        .map(|edge| {
            (
                edge.from.as_str(),
                edge.to.as_str(),
                edge.meta["label"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [(
            "port:node:scope:root:DOC-FORWARDING:out",
            "port:node:scope:root:DOC-OPTIONS:in",
            "depends-on"
        )]
    );
    assert_eq!(overview.graph.edges[0].meta["count"], 1);
    // Every diagnostic of the project, for the Problems panel.
    assert_eq!(overview.diagnostics.len(), 1);
}

#[test]
fn a_trace_follows_one_edge_type_across_documents() {
    let root = diagram_fixture_root();
    let trace = unit_document(
        "docs/forwarding.md",
        Some("DOC-FORWARDING"),
        Some("depends-on"),
    )
    .unwrap();
    assert_eq!(
        portable(serde_json::to_value(&trace).unwrap(), &root),
        golden("forwarding-depends-on-trace")
    );
    assert_eq!(trace.graph.id, "wf:DOC-FORWARDING");
    assert_eq!(trace.graph.meta["view"], "depends-on");
    assert_eq!(trace.graph.meta["viewLabel"], "Dependencies");
    assert_eq!(trace.graph.meta["title"], "Dependencies: Forwarding");
    // Every clause of the document is a seed, the targets are reached: the
    // option in the other document (navigable, not external) and the dangling
    // MISSING-001 (a blackbox).
    let ids: Vec<&str> = trace
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "node:scope:root:FWD-ADM-000",
            "node:scope:root:FWD-ADM-001",
            "node:scope:root:FWD-ADM-002",
            "node:scope:root:Q-001",
            "node:scope:root:VER-ADM-001",
            "node:scope:root:PRM-BUF-001",
            "node:scope:root:MISSING-001"
        ]
    );
    let option = trace
        .graph
        .nodes
        .iter()
        .find(|node| node.id.ends_with("PRM-BUF-001"))
        .unwrap();
    assert_eq!(option.kind, "option");
    assert!(option.meta.get("external").is_none());
    assert_eq!(option.meta["networkInstance"], true);
    assert_eq!(option.meta["referencedEntityName"], "DOC-OPTIONS");
    let missing = trace
        .graph
        .nodes
        .iter()
        .find(|node| node.id.ends_with("MISSING-001"))
        .unwrap();
    assert_eq!(missing.kind, "blackbox");
    // Only edges of the traced type.
    let roles: Vec<&str> = trace
        .graph
        .edges
        .iter()
        .map(|edge| edge.meta["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["depends-on", "depends-on"]);

    // From one clause, both ways: what it refines and what refines it.
    let from_clause =
        unit_document("docs/forwarding.md", Some("FWD-ADM-000"), Some("refines")).unwrap();
    assert_eq!(from_clause.graph.id, "wf:FWD-ADM-000");
    assert_eq!(
        from_clause.graph.meta["title"],
        "Refinement trace: Forwarding intent"
    );
    assert_eq!(
        from_clause.graph.meta["ndf"]["id"],
        "ndf://diagram/FWD-ADM-000"
    );
    let ids: Vec<&str> = from_clause
        .graph
        .nodes
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["node:scope:root:FWD-ADM-000", "node:scope:root:FWD-ADM-001"]
    );
    assert_eq!(from_clause.graph.edges.len(), 1);
    // Every clause in the trace is in the shown document: nothing to navigate.
    assert!(
        from_clause
            .graph
            .nodes
            .iter()
            .all(|node| node.meta.get("networkInstance").is_none())
    );
}

#[test]
fn a_unit_is_named_by_document_id_title_or_clause_id() {
    let by_id = unit_document("docs/forwarding.md", Some("DOC-OPTIONS"), None).unwrap();
    let by_title = unit_document("docs/forwarding.md", Some("Design options"), None).unwrap();
    let by_file = fixture_document("options");
    assert_eq!(by_id.graph, by_file.graph);
    assert_eq!(by_title.graph, by_file.graph);
    // A clause names the document that holds it when no view is asked for.
    let by_clause = unit_document("docs/forwarding.md", Some("PRM-BUF-001"), None).unwrap();
    assert_eq!(by_clause.graph, by_file.graph);
    let error = unit_document("docs/forwarding.md", Some("NOPE"), None).unwrap_err();
    assert!(
        error.contains("no document or clause named NOPE"),
        "{error}"
    );
}

#[test]
fn an_asl_unit_reads_as_its_file_its_instruction_and_contract_and_is_not_edited() {
    let directory = tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    fs::copy(
        repository().join("tests/fixtures/pto-asl-project/ndf.yaml"),
        root.join("ndf.yaml"),
    )
    .unwrap();
    fs::write(
        root.join("X.LD.asl"),
        concat!(
            "// NDF-BEGIN: PTO-X-LD-001\n",
            "// ndf: kind=contract level=L1 layer=architecture status=accepted\n",
            "// X.LD MUST load one aligned word. It never writes back.\n",
            "// NDF-END: PTO-X-LD-001\n",
            r#"// PTO-INSTRUCTION: {"id":"PTO-SCALAR-X-LD","surface":"scalar","classification":["agu"],"depends_on":[],"mnemonic":"X.LD","summary":"X.LD loads a word.","catalog_records":[{"asm":"x.ld Dst","encoding_kind":"L32","length_bits":32,"fields":[{"name":"Dst","pieces":[{"instruction_lsb":7,"width":5}]}]}],"contract":{"legality":["The address is aligned."]}}"#,
            "\n",
            "pure func XLoadSize() => integer\nbegin\n    return 4;\nend;\n",
        ),
    )
    .unwrap();
    let loaded = load_project(&root).unwrap();
    let document = build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join("X.LD.asl"),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap();
    let node = |local: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id.ends_with(&format!(":{local}")))
            .unwrap()
    };
    let fact = |local: &str, label: &str| {
        node(local).meta["facts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|fact| fact["label"] == label)
            .map(|fact| fact["value"].as_str().unwrap().to_owned())
    };
    // Named the way a reader looks for them.
    assert_eq!(node("PTO-SCALAR-X-LD").label, "X.LD.asl");
    assert_eq!(node("PTO-INST-SCALAR-X-LD").label, "X.LD");
    assert_eq!(
        node("PTO-X-LD-001").label,
        "X.LD MUST load one aligned word"
    );
    // The unit stands for its file, and lists what it declares.
    assert_eq!(
        node("PTO-SCALAR-X-LD").meta["open"]["file"],
        root.join("X.LD.asl").to_string_lossy().as_ref()
    );
    assert!(
        fact("PTO-SCALAR-X-LD", "Functions")
            .unwrap()
            .contains("[`XLoadSize`](")
    );
    // The instruction's contract, from its metadata line.
    let contract = fact("PTO-INST-SCALAR-X-LD", "Contract").unwrap();
    assert!(contract.starts_with("X.LD loads a word."), "{contract}");
    assert!(contract.contains("- `Dst` [11:7]"), "{contract}");
    assert!(contract.contains("**Legality**"), "{contract}");
    // The clause is drawn defined in the unit, though its header comes after.
    let roles: BTreeSet<(String, &str)> = document
        .graph
        .edges
        .iter()
        .map(|edge| (edge.id.clone(), edge.meta["role"].as_str().unwrap()))
        .collect();
    assert!(roles.iter().any(|(id, role)| *role == "defined-in"
        && id.contains("PTO-X-LD-001:out")
        && id.contains("PTO-SCALAR-X-LD:in")));
    assert!(
        fact("PTO-X-LD-001", "Trace")
            .unwrap()
            .contains("defined-in → [PTO-SCALAR-X-LD]")
    );
    // An adapter's clauses are not edited in the diagram: the view is
    // read-only, and their fields are facts, with no parameters to change.
    assert_eq!(document.graph.meta["readOnly"], true);
    for drawn in &document.graph.nodes {
        assert!(drawn.meta.get("parameters").is_none(), "{}", drawn.id);
    }
    assert_eq!(fact("PTO-X-LD-001", "Status").as_deref(), Some("active"));
}

#[test]
fn an_asl_file_is_a_document_named_by_its_stem_and_needs_no_lock() {
    let root = repository()
        .join("tests/fixtures/pto-asl-project")
        .canonicalize()
        .unwrap();
    assert!(
        !root.join("ndf.lock").exists(),
        "the fixture has no lock on purpose"
    );
    let loaded = load_project(&root).unwrap();
    assert!(loaded.dependencies.is_empty());
    let document = build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join("owner.asl"),
        group: GroupBy::None,
        workflow: None,
        view: None,
    })
    .unwrap();
    assert_eq!(
        portable(serde_json::to_value(&document).unwrap(), &root),
        golden("asl-owner")
    );
    assert_eq!(document.graph.id, "wf:owner");
    assert_eq!(document.graph.meta["workflow"], "owner");
    let kinds: Vec<(&str, &str)> = document
        .graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.kind.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("node:scope:root:PTO-ARCH-OWNER", "source"),
            ("node:scope:root:PTO-STATE-ARCH-OWNER", "architecture"),
            ("node:scope:root:PTO-ARCH-DEPENDENCY", "source"),
            ("node:scope:root:PTO-STATE-ARCH-DEPENDENCY", "architecture")
        ]
    );
    let roles: Vec<&str> = document
        .graph
        .edges
        .iter()
        .map(|edge| edge.meta["role"].as_str().unwrap())
        .collect();
    assert_eq!(
        roles,
        ["depends-on", "owns-state", "depends-on", "defined-in"]
    );
    // The unit in the other file drills into that file, by its stem.
    let dependency = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id.ends_with(":PTO-ARCH-DEPENDENCY"))
        .unwrap();
    assert_eq!(dependency.meta["external"], true);
    assert_eq!(dependency.meta["referencedEntityName"], "dependency");
    let outline = document.hierarchy.unwrap();
    assert_eq!(outline.workflow_name, "pto-spec");
    let names: Vec<&str> = outline
        .children
        .iter()
        .map(|child| child.workflow_name.as_str())
        .collect();
    assert_eq!(names, ["cycle-a", "cycle-b", "dependency", "owner"]);
    // A project with dependencies is still held to its lock.
    let error = load_project(&repository().join("tests/fixtures/diagram/project")).map(|_| ());
    assert!(error.is_ok());
}

#[test]
fn a_file_uri_percent_encodes_what_a_consumer_would() {
    assert_eq!(
        file_uri("/home/e/spec/docs/pipeline.md"),
        "file:///home/e/spec/docs/pipeline.md"
    );
    assert_eq!(
        file_uri("/home/e/my spec/d%c.md"),
        "file:///home/e/my%20spec/d%25c.md"
    );
    assert_eq!(
        file_uri("/tmp/ünïcode.md"),
        "file:///tmp/%C3%BCn%C3%AFcode.md"
    );
}

/// A diagram of the PTO fixture with two units, their contracts and four
/// tests: one verifying the widget, one the widget and the gadget, one the
/// gadget, and one depending on the widget through its scaffold.
fn pto_diagram(
    file: &str,
    workflow: Option<&str>,
    view: Option<&str>,
    discovery: &[Discovery],
) -> GraphDocument {
    pto_grouped(file, workflow, view, discovery, GroupBy::None)
}

fn pto_grouped(
    file: &str,
    workflow: Option<&str>,
    view: Option<&str>,
    discovery: &[Discovery],
    group: GroupBy,
) -> GraphDocument {
    let root = repository()
        .join("tests/fixtures/pto-asl-diagram")
        .canonicalize()
        .unwrap();
    let loaded = load_project_with(&root, discovery).unwrap();
    build_diagram(&DiagramRequest {
        project_root: &root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(file),
        group,
        workflow,
        view,
    })
    .unwrap()
}

fn drawn(document: &GraphDocument) -> BTreeSet<String> {
    document
        .graph
        .nodes
        .iter()
        .map(|node| node.id.trim_start_matches("node:scope:root:").to_owned())
        .collect()
}

#[test]
fn a_pto_test_that_only_verifies_is_a_count_on_its_clauses() {
    let document = pto_diagram("asl/widget.asl", None, None, &[Discovery::PtoTests]);

    // The two tests that only verify are not drawn; the scaffolded one,
    // which depends on the widget, is, with its edges.
    assert_eq!(
        drawn(&document),
        BTreeSet::from(
            [
                "PTO-AVS-TILE-WIDGET-UNIT-001",
                "PTO-TILE-WIDGET",
                "PTO-TILE-WIDGET-CONTRACT-001",
            ]
            .map(str::to_owned)
        )
    );
    assert!(
        document.graph.edges.iter().all(|edge| {
            !edge.from.contains("WIDGET-EXEC") && !edge.from.contains("WIDGET-FAULT")
        })
    );

    let contract = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id.ends_with("PTO-TILE-WIDGET-CONTRACT-001"))
        .unwrap();
    let badges: Vec<&str> = contract.meta["badges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|badge| badge["text"].as_str().unwrap())
        .collect();
    assert!(badges.contains(&"2 tests"), "{badges:?}");
    let facts = contract.meta["facts"].as_array().unwrap();
    let labels: Vec<&str> = facts
        .iter()
        .map(|fact| fact["label"].as_str().unwrap())
        .collect();
    let verified = labels.iter().position(|&label| label == "Verified by");
    assert!(
        verified.is_some() && verified < labels.iter().position(|&label| label == "Trace"),
        "{labels:?}"
    );
    let value = facts[verified.unwrap()]["value"].as_str().unwrap();
    let lines: Vec<&str> = value.lines().collect();
    assert_eq!(lines[0], "1 execution, 1 fault");
    assert!(lines[1].starts_with("- execution [`PTO-AVS-TILE-WIDGET-EXEC-001`]("));
    assert!(
        lines[1]
            .ends_with("tests/asl/widget/widget-exec-001.asl#L2): A widget publishes its result")
    );
    assert!(lines[2].starts_with("- fault [`PTO-AVS-TILE-WIDGET-FAULT-001`]("));
    assert!(lines[2].contains("widget-fault-001.asl#L1)"));

    // Without discovery there is nothing to fold.
    let declared = pto_diagram("asl/widget.asl", None, None, &[]);
    assert_eq!(
        drawn(&declared),
        BTreeSet::from(["PTO-TILE-WIDGET", "PTO-TILE-WIDGET-CONTRACT-001"].map(str::to_owned))
    );
}

#[test]
fn a_verifies_trace_draws_the_tests_and_stops_at_them() {
    let trace = pto_diagram(
        "asl/widget.asl",
        Some("PTO-TILE-WIDGET-CONTRACT-001"),
        Some("verifies"),
        &[Discovery::PtoTests],
    );
    // Not the gadget the fault test also verifies, nor the gadget's test.
    assert_eq!(
        drawn(&trace),
        BTreeSet::from(
            [
                "PTO-AVS-TILE-WIDGET-EXEC-001",
                "PTO-AVS-TILE-WIDGET-FAULT-001",
                "PTO-TILE-WIDGET-CONTRACT-001",
            ]
            .map(str::to_owned)
        )
    );
    assert_eq!(trace.graph.edges.len(), 2);

    // A test the trace starts from is followed: the clauses it verifies, and
    // their tests, which stop it.
    let from_test = pto_diagram(
        "tests/asl/widget/widget-fault-001.asl",
        None,
        Some("verifies"),
        &[Discovery::PtoTests],
    );
    assert_eq!(
        drawn(&from_test),
        BTreeSet::from(
            [
                "PTO-AVS-TILE-GADGET-BOUND-001",
                "PTO-AVS-TILE-WIDGET-EXEC-001",
                "PTO-AVS-TILE-WIDGET-FAULT-001",
                "PTO-TILE-GADGET-CONTRACT-001",
                "PTO-TILE-WIDGET-CONTRACT-001",
            ]
            .map(str::to_owned)
        )
    );
}

#[test]
fn test_files_are_documents_the_overview_and_outline_do_not_list() {
    let declared = pto_diagram("ndf.yaml", None, None, &[]);
    let discovered = pto_diagram("ndf.yaml", None, None, &[Discovery::PtoTests]);

    assert_eq!(discovered.hierarchy, declared.hierarchy);
    assert_eq!(discovered.graph.nodes, declared.graph.nodes);
    assert_eq!(discovered.graph.edges, declared.graph.edges);
    let facts = |document: &GraphDocument| -> Vec<(String, String)> {
        document.graph.meta["facts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|fact| {
                (
                    fact["label"].as_str().unwrap().to_owned(),
                    fact["value"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|&(label, value)| (label.to_owned(), value.to_owned()))
            .collect()
    };
    assert_eq!(
        facts(&declared),
        pairs(&[
            ("Project", "pto-spec"),
            ("Documents", "2"),
            ("Clauses", "4"),
            ("Edges", "0"),
        ])
    );
    assert_eq!(
        facts(&discovered),
        pairs(&[
            ("Project", "pto-spec"),
            ("Documents", "2"),
            ("Clauses", "4"),
            ("Tests", "4"),
            ("Edges", "6"),
        ])
    );

    // Opened, a test file is drawn: its test and the clauses it verifies.
    let opened = pto_diagram(
        "tests/asl/widget/widget-fault-001.asl",
        None,
        None,
        &[Discovery::PtoTests],
    );
    assert_eq!(
        drawn(&opened),
        BTreeSet::from(
            [
                "PTO-AVS-TILE-WIDGET-FAULT-001",
                "PTO-TILE-GADGET-CONTRACT-001",
                "PTO-TILE-WIDGET-CONTRACT-001",
            ]
            .map(str::to_owned)
        )
    );
}

fn badges(document: &GraphDocument, local_id: &str) -> Vec<String> {
    let node = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == format!("node:scope:root:{local_id}"))
        .unwrap_or_else(|| panic!("{local_id} is drawn"));
    node.meta["badges"]
        .as_array()
        .map(|badges| {
            badges
                .iter()
                .map(|badge| badge["text"].as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn fact(document: &GraphDocument, local_id: &str, label: &str) -> Option<String> {
    let node = document
        .graph
        .nodes
        .iter()
        .find(|node| node.id == format!("node:scope:root:{local_id}"))?;
    node.meta["facts"]
        .as_array()?
        .iter()
        .find(|fact| fact["label"] == label)
        .map(|fact| fact["value"].as_str().unwrap().to_owned())
}

fn view_ids(document: &GraphDocument) -> Vec<String> {
    document.graph.meta["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|view| view["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_pto_adr_that_only_affects_is_a_count_on_its_clauses() {
    let both = [Discovery::PtoTests, Discovery::PtoAdrs];
    let document = pto_diagram("asl/widget.asl", None, None, &both);
    let tests_only = pto_diagram("asl/widget.asl", None, None, &[Discovery::PtoTests]);

    // No ADR is drawn: the drawing is the one the tests alone give.
    assert_eq!(drawn(&document), drawn(&tests_only));
    assert_eq!(document.graph.edges, tests_only.graph.edges);

    // The contract counts its two ADRs after its tests, and lists them by
    // status, each linked to its record.
    assert_eq!(
        badges(&document, "PTO-TILE-WIDGET-CONTRACT-001"),
        ["L1", "2 tests", "2 ADRs"]
    );
    let decided = fact(&document, "PTO-TILE-WIDGET-CONTRACT-001", "Decided by").unwrap();
    let lines: Vec<&str> = decided.lines().collect();
    assert_eq!(lines[0], "1 accepted, 1 superseded");
    assert!(
        lines[1].starts_with("- accepted [`ADR-TILE-0002`](")
            && lines[1].ends_with(
                "/docs/status/decisions/ADR-TILE-0002-widget-and-gadget.md#L3): A gadget accepts what a widget publishes"
            ),
        "{}",
        lines[1]
    );
    assert!(
        lines[2].starts_with("- superseded [`ADR-TILE-0001`]("),
        "{}",
        lines[2]
    );
    assert_eq!(lines.len(), 3);
    // The unit an ADR names counts it too.
    assert_eq!(badges(&document, "PTO-TILE-WIDGET"), ["1 ADR"]);
    // Every unit offers the decisions' trace, since the project has ADRs.
    assert_eq!(
        view_ids(&document),
        ["refines", "verifies", "depends-on", "affects"]
    );
    assert_eq!(view_ids(&tests_only), ["refines", "verifies", "depends-on"]);
}

#[test]
fn an_affects_trace_draws_the_adrs_and_stops_at_them() {
    let adrs = [Discovery::PtoAdrs];
    // From a clause: its two ADRs, and not what else the accepted one affects.
    let clause = pto_diagram(
        "asl/widget.asl",
        Some("PTO-TILE-WIDGET-CONTRACT-001"),
        Some("affects"),
        &adrs,
    );
    assert_eq!(
        drawn(&clause),
        BTreeSet::from(
            [
                "ADR-TILE-0001",
                "ADR-TILE-0002",
                "PTO-TILE-WIDGET-CONTRACT-001"
            ]
            .map(str::to_owned)
        )
    );
    assert_eq!(clause.graph.edges.len(), 2);

    // From an ADR: everything it affects, and the other ADRs on those
    // clauses, as leaves (the trace runs both ways).
    let decision = pto_diagram(
        "docs/status/decisions/ADR-TILE-0002-widget-and-gadget.md",
        Some("ADR-TILE-0002"),
        Some("affects"),
        &adrs,
    );
    assert_eq!(
        drawn(&decision),
        BTreeSet::from(
            [
                "ADR-TILE-0001",
                "ADR-TILE-0002",
                "PTO-TILE-GADGET-CONTRACT-001",
                "PTO-TILE-WIDGET",
                "PTO-TILE-WIDGET-CONTRACT-001",
            ]
            .map(str::to_owned)
        )
    );
}

#[test]
fn adr_files_are_documents_the_overview_and_outline_do_not_list() {
    let declared = pto_diagram("ndf.yaml", None, None, &[]);
    let discovered = pto_diagram(
        "ndf.yaml",
        None,
        None,
        &[Discovery::PtoTests, Discovery::PtoAdrs],
    );

    // The same overview, but for the decisions' trace each unit offers.
    assert_eq!(discovered.hierarchy, declared.hierarchy);
    assert_eq!(drawn(&discovered), drawn(&declared));
    assert_eq!(discovered.graph.edges, declared.graph.edges);
    let without_views = |document: &GraphDocument| {
        let mut nodes = document.graph.nodes.clone();
        for node in &mut nodes {
            node.meta.remove("views");
        }
        nodes
    };
    assert_eq!(without_views(&discovered), without_views(&declared));
    assert_eq!(
        view_ids(&discovered).last().map(String::as_str),
        Some("affects")
    );
    let facts: Vec<(&str, &str)> = discovered.graph.meta["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fact| {
            (
                fact["label"].as_str().unwrap(),
                fact["value"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            ("Project", "pto-spec"),
            ("Documents", "2"),
            ("Clauses", "4"),
            ("Tests", "4"),
            ("Decisions", "3"),
            ("Edges", "12"),
        ]
    );

    // Opened, an ADR is drawn with what it affects.
    let opened = pto_diagram(
        "docs/status/decisions/ADR-TILE-0003-gadget-draft.md",
        None,
        None,
        &[Discovery::PtoAdrs],
    );
    assert_eq!(
        drawn(&opened),
        BTreeSet::from(["ADR-TILE-0003", "PTO-TILE-GADGET"].map(str::to_owned))
    );
}

#[test]
fn a_group_is_none_refinement_domain_or_an_attribute() {
    assert_eq!(GroupBy::parse("none"), Some(GroupBy::None));
    assert_eq!(GroupBy::parse("refinement"), Some(GroupBy::Refinement));
    assert_eq!(GroupBy::parse("domain"), Some(GroupBy::Domain));
    assert_eq!(
        GroupBy::parse("attribute:surface"),
        Some(GroupBy::Attribute("surface"))
    );
    assert_eq!(
        GroupBy::parse("attribute:test_kind"),
        Some(GroupBy::Attribute("test_kind"))
    );
    for invalid in [
        "attribute:",
        "attribute:Surface",
        "attribute:a b",
        "surface",
        "layer",
        "",
    ] {
        assert_eq!(GroupBy::parse(invalid), None, "{invalid}");
    }
}

#[test]
fn grouping_by_an_attribute_puts_each_clause_in_its_value_and_the_outline_follows() {
    let document = pto_grouped(
        "asl/widget.asl",
        None,
        None,
        &[],
        GroupBy::Attribute("surface"),
    );

    // The unit has a surface, the contract none: it stays at the root.
    let scopes: Vec<(&str, &[String], Option<u32>)> = document
        .graph
        .subgraphs
        .iter()
        .map(|scope| (scope.label.as_str(), scope.nodes.as_slice(), scope.rank))
        .collect();
    assert_eq!(
        scopes,
        [(
            "tile",
            &["node:scope:root:PTO-TILE-WIDGET".to_owned()][..],
            None
        )]
    );
    let scope_of = |id: &str| {
        document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == format!("node:scope:root:{id}"))
            .map(|node| node.scope.as_str())
    };
    assert_eq!(scope_of("PTO-TILE-WIDGET"), Some("scope:group:tile"));
    assert_eq!(scope_of("PTO-TILE-WIDGET-CONTRACT-001"), Some(ROOT_SCOPE));

    // The outline groups each document's clauses the same way.
    let outline = serde_json::to_value(&document.hierarchy).unwrap();
    let widget = outline["children"][0]["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["workflowName"] == "widget")
        .unwrap();
    let groups: Vec<(&str, &str)> = widget["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["label"].as_str().unwrap(),
                row["path"][1].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("no surface", "surface:no surface"),
            ("tile", "surface:tile")
        ]
    );
}

#[test]
fn changes_since_an_earlier_index_are_marked_on_the_clauses_documents_and_view() {
    use ndf_compiler::changes::Changes;
    use ndf_compiler::index::{BuildProvenance, NdfIndex, build_index};

    let root = repository()
        .join("tests/fixtures/pto-asl-diagram")
        .canonicalize()
        .unwrap();
    let loaded = load_project(&root).unwrap();
    // The earlier side differs from the project now in one way per change.
    let mut before = loaded.graph.clone();
    let node = |graph: &ndf_core::model::Graph, id: &str| -> usize {
        graph
            .nodes
            .iter()
            .position(|node| node.id.local_id() == id)
            .unwrap()
    };
    let at = node(&before, "PTO-TILE-WIDGET-CONTRACT-001");
    before.nodes[at].body = "A widget MUST publish.".to_owned();
    let at = node(&before, "PTO-TILE-WIDGET");
    before.nodes[at]
        .attributes
        .insert("asl_digest".to_owned(), "0".repeat(64));
    let at = node(&before, "PTO-TILE-GADGET");
    before.nodes[at].source.line += 1;
    let contract = node(&before, "PTO-TILE-WIDGET-CONTRACT-001");
    let mut retired = before.nodes[contract].clone();
    retired.id = ndf_core::identity::NodeId::new("pto-spec", "PTO-TILE-WIDGET-OLD-001").unwrap();
    before.nodes.push(retired);
    let added = node(&before, "PTO-TILE-GADGET-CONTRACT-001");
    let added_id = before.nodes.remove(added).id;
    before
        .edges
        .retain(|edge| edge.source != added_id && edge.target != added_id);
    let directory = tempdir().unwrap();
    let index = directory.path().join("before.sqlite");
    build_index(
        &before,
        &index,
        &BuildProvenance {
            project_commits: vec![(
                "pto-spec".to_owned(),
                "0123456789abcdef".repeat(3)[..40].to_owned(),
            )],
            format_version: "0.2".to_owned(),
            ir_version: "0.1".to_owned(),
            tool_version: "0.1.0".to_owned(),
            normative_roots: Vec::new(),
        },
    )
    .unwrap();
    let changes = Changes::between(
        &NdfIndex::open(&index).unwrap(),
        &loaded.graph,
        "pto-spec",
        None,
    )
    .unwrap();
    let draw = |file: &str| {
        build_diagram_with_changes(
            &DiagramRequest {
                project_root: &root,
                manifest: &loaded.manifest,
                graph: &loaded.graph,
                dependencies: &loaded.dependencies,
                file: &root.join(file),
                group: GroupBy::None,
                workflow: None,
                view: None,
            },
            &changes,
        )
        .unwrap()
    };
    let marks = |document: &GraphDocument, id: &str| -> (Vec<Value>, Vec<Value>) {
        let node = document
            .graph
            .nodes
            .iter()
            .find(|node| node.id == format!("node:scope:root:{id}"))
            .unwrap();
        let since = |key: &str| -> Vec<Value> {
            node.meta[key]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| {
                    item["label"]
                        .as_str()
                        .is_some_and(|label| label.starts_with("Since"))
                        || matches!(
                            item["text"].as_str(),
                            Some("added" | "modified" | "moved" | "relinked")
                        )
                        || item["text"]
                            .as_str()
                            .is_some_and(|text| text.ends_with(" changed"))
                })
                .cloned()
                .collect()
        };
        (since("badges"), since("facts"))
    };

    // The label is the earlier index's commit, shortened.
    assert_eq!(changes.label, "0123456789ab");
    // The document: each changed clause says how, the view adds them up and
    // lists the clause that is gone.
    let widget = draw("asl/widget.asl");
    assert_eq!(
        marks(&widget, "PTO-TILE-WIDGET"),
        (
            vec![serde_json::json!({ "text": "modified", "tone": "warning" })],
            vec![
                serde_json::json!({ "label": "Since 0123456789ab", "value": "modified: ASL code" })
            ]
        )
    );
    assert_eq!(
        marks(&widget, "PTO-TILE-WIDGET-CONTRACT-001").1,
        [serde_json::json!({ "label": "Since 0123456789ab", "value": "modified: text" })]
    );
    assert_eq!(
        widget.graph.meta["facts"],
        serde_json::json!([
            { "label": "Since 0123456789ab", "value": "2 modified, 1 removed" },
            {
                "label": "Removed",
                "value": "- `PTO-TILE-WIDGET-OLD-001` (asl/widget.asl)",
                "markdown": true
            }
        ])
    );
    let gadget = draw("asl/gadget.asl");
    assert_eq!(
        marks(&gadget, "PTO-TILE-GADGET-CONTRACT-001").1,
        [serde_json::json!({ "label": "Since 0123456789ab", "value": "added: new" })]
    );
    assert_eq!(
        marks(&gadget, "PTO-TILE-GADGET").1,
        [
            serde_json::json!({ "label": "Since 0123456789ab", "value": "moved: from asl/gadget.asl:2" })
        ]
    );
    // The overview: each document counts its changes.
    let overview = draw("ndf.yaml");
    assert_eq!(
        marks(&overview, "widget"),
        (
            vec![serde_json::json!({ "text": "3 changed", "tone": "warning" })],
            vec![
                serde_json::json!({ "label": "Since 0123456789ab", "value": "2 modified, 1 removed" })
            ]
        )
    );
    // Without --since, the same diagram has none of it.
    let plain = pto_diagram("asl/widget.asl", None, None, &[]);
    assert!(plain.graph.meta.get("facts").is_none());
}

/// A project in a temporary directory: `ndf.yaml` and `ndf.lock` with no
/// dependencies, and `files` (relative path, text).
fn temporary_project(manifest: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("ndf.yaml"), manifest).unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    for (path, text) in files {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    directory
}

fn draw(root: &Path, file: &str, workflow: Option<&str>) -> GraphDocument {
    let loaded = load_project(root).unwrap();
    build_diagram(&DiagramRequest {
        project_root: root,
        manifest: &loaded.manifest,
        graph: &loaded.graph,
        dependencies: &loaded.dependencies,
        file: &root.join(file),
        group: GroupBy::None,
        workflow,
        view: None,
    })
    .unwrap()
}

#[test]
fn files_of_one_stem_in_two_folders_are_two_documents_and_a_folder_is_one_outline_row() {
    let unit = |id: &str| {
        format!(
            "// PTO-UNIT: {{\"id\":\"{id}\",\"surface\":\"tile\",\"classification\":[\"test\"],\"depends_on\":[]}}\nvar _X : bits(1);\n"
        )
    };
    let (a_decode, b_decode, x, y) = (
        unit("PTO-TILE-A-DECODE"),
        unit("PTO-TILE-B-DECODE"),
        unit("PTO-TILE-X"),
        unit("PTO-TILE-Y"),
    );
    // In path order a/sub/y.asl comes between a/decode.asl and a/x.asl.
    let directory = temporary_project(
        "format_version: '0.2'\nproject: pto-spec\nroots: ['asl/**/*.asl']\nid_prefixes: [PTO]\ndomains: [architecture]\npolicies: {}\ndependencies: {}\n",
        &[
            ("asl/a/decode.asl", &a_decode),
            ("asl/b/decode.asl", &b_decode),
            ("asl/a/x.asl", &x),
            ("asl/a/sub/y.asl", &y),
        ],
    );
    let root = directory.path().canonicalize().unwrap();

    let overview = draw(&root, "ndf.yaml", None);
    let documents: Vec<(&str, &str)> = overview
        .graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.label.as_str()))
        .collect();
    assert_eq!(
        documents,
        [
            ("node:scope:root:asl/a/decode.asl", "asl/a/decode.asl"),
            ("node:scope:root:y", "y"),
            ("node:scope:root:x", "x"),
            ("node:scope:root:asl/b/decode.asl", "asl/b/decode.asl"),
        ]
    );
    // One row per folder, its documents together.
    let outline = overview.hierarchy.as_ref().unwrap();
    let folders: Vec<(String, usize)> = outline
        .children
        .iter()
        .map(|row| (row.path.join("/"), row.children.len()))
        .collect();
    assert_eq!(
        folders,
        [
            ("dir:asl/a".to_owned(), 2),
            ("dir:asl/a/sub".to_owned(), 1),
            ("dir:asl/b".to_owned(), 1),
        ]
    );
    // A document named by its path is drawn by that name.
    let b = draw(&root, "ndf.yaml", Some("asl/b/decode.asl"));
    assert_eq!(b.graph.nodes[0].id, "node:scope:root:PTO-TILE-B-DECODE");
}

#[test]
fn a_target_a_clause_names_twice_is_one_edge() {
    let directory = temporary_project(
        "format_version: '0.2'\nproject: demo\nroots: ['docs/*.md']\nid_prefixes: [D]\ndomains: [core]\npolicies: {}\ndependencies: {}\n",
        &[(
            "docs/a.md",
            "---\ndoc_id: DOC-A\nstatus: draft\nauthority: normative\nowner: core\n---\n\n# A\n\n## Base {#D-001}\n<!-- ndf: kind=requirement modality=must refinement=L1 domain=core status=draft -->\n\nThe base MUST hold.\n\n## Uses {#D-002}\n<!-- ndf: kind=requirement modality=must refinement=L1 domain=core status=draft depends-on=D-001,D-001 -->\n\nIt MUST use the base.\n",
        )],
    );
    let root = directory.path().canonicalize().unwrap();
    let document = draw(&root, "docs/a.md", None);
    let ids: Vec<&str> = document
        .graph
        .edges
        .iter()
        .map(|edge| edge.id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["edge:port:node:scope:root:D-002:out->port:node:scope:root:D-001:in:depends-on"]
    );
}

#[test]
fn an_overview_document_with_a_document_node_counts_its_changes_too() {
    use ndf_compiler::changes::Changes;
    use ndf_compiler::index::{BuildProvenance, NdfIndex, build_index};

    let root = diagram_fixture_root();
    let loaded = load_project(&root).unwrap();
    let mut before = loaded.graph.clone();
    let at = before
        .nodes
        .iter()
        .position(|node| node.id.local_id() == "FWD-ADM-001")
        .unwrap();
    before.nodes[at].body = "An earlier text.".to_owned();
    let directory = tempdir().unwrap();
    let index = directory.path().join("before.sqlite");
    build_index(
        &before,
        &index,
        &BuildProvenance {
            project_commits: vec![(loaded.manifest.project.clone(), "0".repeat(40))],
            format_version: "0.2".to_owned(),
            ir_version: "0.1".to_owned(),
            tool_version: "0.1.0".to_owned(),
            normative_roots: Vec::new(),
        },
    )
    .unwrap();
    let changes = Changes::between(
        &NdfIndex::open(&index).unwrap(),
        &loaded.graph,
        &loaded.manifest.project,
        Some("v1"),
    )
    .unwrap();
    let overview = build_diagram_with_changes(
        &DiagramRequest {
            project_root: &root,
            manifest: &loaded.manifest,
            graph: &loaded.graph,
            dependencies: &loaded.dependencies,
            file: &root.join("ndf.yaml"),
            group: GroupBy::None,
            workflow: None,
            view: None,
        },
        &changes,
    )
    .unwrap();
    let forwarding = overview
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "node:scope:root:DOC-FORWARDING")
        .unwrap();
    assert_eq!(forwarding.meta["ndf"]["kind"], "document");
    assert!(
        forwarding.meta["badges"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!({ "text": "1 changed", "tone": "warning" })),
        "{:?}",
        forwarding.meta["badges"]
    );
    assert!(
        forwarding.meta["facts"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!({ "label": "Since v1", "value": "1 modified" }))
    );
}

#[test]
fn the_decisions_trace_is_labelled_as_its_view_is_offered() {
    assert_eq!(ndf_compiler::diagram::view_label("affects"), "Decisions");
    assert_eq!(
        ndf_compiler::diagram::view_label("refines"),
        "Refinement trace"
    );
}
