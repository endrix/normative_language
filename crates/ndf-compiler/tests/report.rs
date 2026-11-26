use std::collections::BTreeMap;
use std::path::Path;

use ndf_compiler::index::{BuildProvenance, NdfIndex, build_index};
use ndf_compiler::manifest::ProjectManifest;
use ndf_compiler::report::{CoveragePolicy, Verifier, coverage};
use ndf_core::identity::NodeId;
use ndf_core::model::{Edge, Graph, LifecycleStatus, Modality, Node, NodeKind, SourceSpan};

fn node(local_id: &str, kind: NodeKind, attributes: &[(&str, &str)]) -> Node {
    Node {
        id: NodeId::new("fixture", local_id).unwrap(),
        kind,
        title: local_id.to_owned(),
        source: SourceSpan::new("asl/x.asl", 1).unwrap(),
        modality: None,
        refinement: None,
        domain: None,
        status: LifecycleStatus::Active,
        owner: None,
        body: String::new(),
        attributes: attributes
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    }
}

fn verifies(source: &Node, target: &Node) -> Edge {
    Edge::new(
        source.id.clone(),
        target.id.clone(),
        "verifies",
        Some(source.source.clone()),
    )
    .unwrap()
}

/// An L1 MUST requirement nothing verifies, an instruction two tests verify,
/// a model nothing verifies, and a verification clause that verifies the
/// requirement's neighbour.
fn index(directory: &Path) -> NdfIndex {
    let mut requirement = node("FX-REQ-001", NodeKind::Requirement, &[]);
    requirement.modality = Some(Modality::Must);
    requirement.refinement = Some("L1".to_owned());
    let mut verified = requirement.clone();
    verified.id = NodeId::new("fixture", "FX-REQ-002").unwrap();
    let instruction = node(
        "FX-INST-ADD",
        NodeKind::Definition,
        &[("pto_entity", "instruction")],
    );
    let other_definition = node("FX-DEF-001", NodeKind::Definition, &[]);
    let model = node("FX-MODEL-001", NodeKind::Model, &[]);
    let fault = node(
        "FX-AVS-ADD-002",
        NodeKind::Test,
        &[("pto_entity", "test"), ("test_kind", "fault")],
    );
    let execution = node(
        "FX-AVS-ADD-001",
        NodeKind::Test,
        &[("pto_entity", "test"), ("test_kind", "execution")],
    );
    let check = node("FX-VER-001", NodeKind::Verification, &[]);
    let graph = Graph {
        edges: vec![
            verifies(&fault, &instruction),
            verifies(&execution, &instruction),
            verifies(&check, &verified),
        ],
        nodes: vec![
            requirement,
            verified,
            instruction,
            other_definition,
            model,
            fault,
            execution,
            check,
        ],
        diagnostics: Vec::new(),
    };
    let output = directory.join("graph.sqlite");
    build_index(
        &graph,
        &output,
        &BuildProvenance {
            project_commits: vec![("fixture".to_owned(), "1".repeat(40))],
            format_version: "0.2".to_owned(),
            ir_version: "0.1".to_owned(),
            tool_version: "0.1.0".to_owned(),
            normative_roots: Vec::new(),
        },
    )
    .unwrap();
    NdfIndex::open(&output).unwrap()
}

fn uri(local_id: &str) -> String {
    format!("ndf://fixture/{local_id}")
}

fn manifest_with(policies: &str) -> ProjectManifest {
    let mut manifest = ProjectManifest::for_test("fixture", Path::new("."), ["FX"], ["core"]);
    manifest.policies = serde_yaml_ng::from_str(policies).unwrap();
    manifest
}

#[test]
fn the_default_report_has_its_three_lists_and_evidence_adds_two() {
    let directory = tempfile::tempdir().unwrap();
    let index = index(directory.path());

    let plain = coverage(&index, &CoveragePolicy::default(), false).unwrap();
    assert_eq!(plain.unverified, [uri("FX-REQ-001")]);
    assert_eq!(plain.population, None);
    assert_eq!(plain.verified_by, None);
    let serialized = serde_json::to_value(&plain).unwrap();
    assert_eq!(
        serialized.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["open_items", "tbd", "unverified"]
    );

    // The same population, written as a query, with what verifies it.
    let evidence = coverage(&index, &CoveragePolicy::default(), true).unwrap();
    assert_eq!(evidence.unverified, plain.unverified);
    assert_eq!(evidence.open_items, plain.open_items);
    assert_eq!(evidence.tbd, plain.tbd);
    assert_eq!(
        evidence.population.unwrap(),
        [uri("FX-REQ-001"), uri("FX-REQ-002")]
    );
    assert_eq!(
        evidence.verified_by.unwrap(),
        BTreeMap::from([(
            uri("FX-REQ-002"),
            vec![Verifier {
                by: uri("FX-VER-001"),
                kind: "verification".to_owned(),
            }]
        )])
    );
}

#[test]
fn pto_executable_is_instructions_and_models_with_their_test_kinds() {
    let directory = tempfile::tempdir().unwrap();
    let index = index(directory.path());
    let policy = CoveragePolicy::named("pto-executable").unwrap();

    let plain = coverage(&index, &policy, false).unwrap();
    assert_eq!(plain.unverified, [uri("FX-MODEL-001")]);
    assert_eq!(plain.population, None);

    let evidence = coverage(&index, &policy, true).unwrap();
    assert_eq!(
        evidence.population.unwrap(),
        [uri("FX-INST-ADD"), uri("FX-MODEL-001")]
    );
    assert_eq!(
        evidence.verified_by.unwrap(),
        BTreeMap::from([(
            uri("FX-INST-ADD"),
            vec![
                Verifier {
                    by: uri("FX-AVS-ADD-001"),
                    kind: "execution".to_owned(),
                },
                Verifier {
                    by: uri("FX-AVS-ADD-002"),
                    kind: "fault".to_owned(),
                },
            ]
        )])
    );
    assert!(CoveragePolicy::named("everything").is_err());
}

#[test]
fn a_manifest_population_is_the_union_of_its_queries() {
    let directory = tempfile::tempdir().unwrap();
    let index = index(directory.path());

    let policy = CoveragePolicy::from_manifest(&manifest_with(
        "coverage:\n  population:\n    - kind=model\n    - kind=definition\n",
    ))
    .unwrap();
    let report = coverage(&index, &policy, true).unwrap();
    assert_eq!(
        report.population.unwrap(),
        [uri("FX-DEF-001"), uri("FX-INST-ADD"), uri("FX-MODEL-001")]
    );
    assert_eq!(report.unverified, [uri("FX-DEF-001"), uri("FX-MODEL-001")]);

    // No coverage policy, or one without a population, is the default.
    for policies in ["{}", "release: strict\n", "coverage: {}\n"] {
        assert_eq!(
            CoveragePolicy::from_manifest(&manifest_with(policies)).unwrap(),
            CoveragePolicy::default(),
            "{policies}"
        );
    }
}

#[test]
fn a_malformed_coverage_policy_fails_closed() {
    for policies in [
        "coverage: strict\n",
        "coverage:\n  populations: [kind=model]\n",
        "coverage:\n  population: kind=model\n",
        "coverage:\n  population: []\n",
        "coverage:\n  population: [1]\n",
    ] {
        assert!(
            CoveragePolicy::from_manifest(&manifest_with(policies)).is_err(),
            "{policies}"
        );
    }

    let directory = tempfile::tempdir().unwrap();
    let index = index(directory.path());
    let policy =
        CoveragePolicy::from_manifest(&manifest_with("coverage:\n  population: [colour=red]\n"))
            .unwrap();
    let error = coverage(&index, &policy, false).unwrap_err().to_string();
    assert!(error.contains("colour=red"), "{error}");
}
