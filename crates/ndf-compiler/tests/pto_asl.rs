use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use ndf_compiler::adapters::pto_asl::{
    ASL_DIGEST, AslDeclaration, asl_declarations, asl_digest, display_title, implied_definitions,
    instruction_clause_id, instruction_contract, parse_pto_asl, parse_pto_asl_text,
};
use ndf_compiler::adapters::{Discovery, parse_project, parse_project_with};
use ndf_compiler::manifest::ProjectManifest;
use ndf_compiler::project::load_project_with;
use ndf_core::model::{Graph, LifecycleStatus, NodeKind};
use serde_json::Value;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn pto_asl_matches_the_frozen_oracle() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test(
        "pto-spec",
        &root,
        ["PTO"],
        [
            "architecture",
            "scalar",
            "block",
            "tile",
            "state",
            "memory",
            "concurrency",
        ],
    );
    let expected: BTreeMap<String, Value> = serde_json::from_str(
        &fs::read_to_string(repository().join("tests/golden/pto-asl.json")).unwrap(),
    )
    .unwrap();
    let actual: BTreeMap<String, Value> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "asl"))
        .map(|path| {
            let parsed = parse_pto_asl(&path, &project).unwrap();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                serde_json::to_value(Graph {
                    nodes: parsed.nodes,
                    edges: parsed.edges,
                    diagnostics: parsed.diagnostics,
                })
                .unwrap(),
            )
        })
        .collect();

    assert_eq!(actual, expected);
}

#[test]
fn instruction_identity_and_clause_contracts_are_preserved() {
    assert_eq!(
        instruction_clause_id("block", "BSTART.TLOAD").unwrap(),
        "PTO-INST-BLOCK-BSTART-TLOAD"
    );
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["tile"]);
    let parsed = parse_pto_asl(&root.join("accept.asl"), &project).unwrap();
    let unit = parsed
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-TILE-TLOAD")
        .unwrap();
    assert_eq!(unit.kind, NodeKind::Source);
    assert_eq!(unit.attributes["pto_entity"], "unit");
    assert!(parsed.edges.iter().any(|edge| {
        edge.edge_type == "defined-in"
            && edge.source.local_id() == "PTO-INST-TILE-TLOAD"
            && edge.target.local_id() == "PTO-TILE-TLOAD"
    }));
    let clause = parsed
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-TILE-CAPACITY")
        .unwrap();
    assert_eq!(clause.kind, NodeKind::Requirement);
    assert_eq!(clause.refinement.as_deref(), Some("L1"));
    assert_eq!(clause.status, LifecycleStatus::Active);
    assert!(
        parsed
            .edges
            .iter()
            .any(|edge| edge.edge_type == "references")
    );
}

#[test]
fn instruction_identity_ignores_source_path() {
    let directory = tempfile::tempdir().unwrap();
    let project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    let text = concat!(
        "// PTO-INSTRUCTION: ",
        r#"{"id":"PTO-TILE-TLOAD","surface":"tile","classification":["memory-and-data-movement","regular"],"depends_on":[],"mnemonic":"TLOAD","catalog_records":[{"semantic_handler":"TLOAD","contract_status":"reviewed-complete"}]}"#,
        "\n",
    );

    let original =
        parse_pto_asl_text(text, &directory.path().join("original/TLOAD.asl"), &project).unwrap();
    let moved =
        parse_pto_asl_text(text, &directory.path().join("moved/TLOAD.asl"), &project).unwrap();

    assert_eq!(original.nodes[0].id, moved.nodes[0].id);
    assert_eq!(original.nodes[0].attributes, moved.nodes[0].attributes);
    assert_ne!(original.nodes[0].source.path, moved.nodes[0].source.path);
}

#[test]
fn instruction_facets_are_indexed() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["tile"]);
    let parsed = parse_pto_asl(&root.join("accept.asl"), &project).unwrap();
    let instruction = parsed
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-INST-TILE-TLOAD")
        .unwrap();

    assert_eq!(instruction.attributes["surface"], "tile");
    assert_eq!(instruction.attributes["mnemonic"], "TLOAD");
    assert_eq!(instruction.attributes["semantic_handler"], "TLOAD");
    assert_eq!(instruction.attributes["status"], "reviewed-complete");
    assert_eq!(
        instruction.attributes["semantic_facets"],
        "architectural-state,instruction-semantics"
    );
}

#[test]
fn colliding_instruction_identities_report_asl_005() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("first.asl"),
        "// PTO-INSTRUCTION: {\"id\":\"PTO-TILE-TLOAD-DOT\",\"surface\":\"tile\",\"classification\":[\"test\"],\"depends_on\":[],\"mnemonic\":\"T.LOAD\"}\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("second.asl"),
        "// PTO-INSTRUCTION: {\"id\":\"PTO-TILE-TLOAD-DASH\",\"surface\":\"tile\",\"classification\":[\"test\"],\"depends_on\":[],\"mnemonic\":\"T-LOAD\"}\n",
    )
    .unwrap();
    let mut project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    project.roots = vec!["*.asl".to_owned()];

    let graph = parse_project(&project).unwrap();

    assert_eq!(graph.diagnostics.len(), 1);
    assert_eq!(graph.diagnostics[0].code, "NDF-ASL-005");
    assert_eq!(graph.diagnostics[0].related.len(), 1);
}

#[test]
fn invalid_and_duplicate_unit_metadata_report_asl_006() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["architecture"]);
    let parsed = parse_pto_asl(&root.join("reject-unit.asl"), &project).unwrap();

    assert_eq!(
        parsed
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect::<Vec<_>>(),
        vec!["NDF-ASL-006"; 4]
    );
    assert!(parsed.diagnostics.iter().all(|diagnostic| {
        diagnostic
            .repair
            .as_deref()
            .is_some_and(|repair| !repair.is_empty())
    }));
    assert!(parsed.diagnostics.iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("unsupported ASL unit dependency: generated:other")
    }));
}

#[test]
fn synthetic_decoder_identity_is_coalesced_per_project() {
    let directory = tempfile::tempdir().unwrap();
    for (file, id) in [
        ("first.asl", "PTO-TILE-FIRST"),
        ("second.asl", "PTO-TILE-SECOND"),
    ] {
        fs::write(
            directory.path().join(file),
            format!(
                "// PTO-UNIT: {{\"id\":\"{id}\",\"surface\":\"tile\",\"classification\":[\"test\"],\"depends_on\":[\"generated:decoders\"]}}\n"
            ),
        )
        .unwrap();
    }
    let mut project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    project.roots = vec!["*.asl".to_owned()];

    let graph = parse_project(&project).unwrap();

    assert!(graph.diagnostics.is_empty());
    assert_eq!(
        graph
            .nodes
            .iter()
            .filter(|node| node.id.local_id() == "PTO-SYNTHETIC-GENERATED-DECODERS")
            .count(),
        1
    );
}

#[test]
fn state_metadata_emits_architecture_node_and_provenance_edges() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["tile"]);
    let parsed = parse_pto_asl(&root.join("accept.asl"), &project).unwrap();
    let state = parsed
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-STATE-TILE-LOCAL")
        .unwrap();

    assert_eq!(state.kind, NodeKind::Architecture);
    assert_eq!(state.attributes["pto_entity"], "state");
    assert_eq!(state.attributes["scope"], "core");
    assert_eq!(state.attributes["members"], "_Tiles,_TileAllocationMasks");
    assert!(parsed.edges.iter().any(|edge| {
        edge.edge_type == "defined-in"
            && edge.source.local_id() == "PTO-STATE-TILE-LOCAL"
            && edge.target.local_id() == "PTO-TILE-TLOAD"
    }));
    assert!(parsed.edges.iter().any(|edge| {
        edge.edge_type == "owns-state"
            && edge.source.local_id() == "PTO-TILE-TLOAD"
            && edge.target.local_id() == "PTO-STATE-TILE-LOCAL"
    }));
}

#[test]
fn invalid_state_metadata_and_references_fail_closed() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["state"]);
    let parsed = parse_pto_asl(&root.join("reject-state.asl"), &project).unwrap();
    let codes = parsed
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        codes,
        vec![
            "NDF-ASL-008",
            "NDF-ASL-009",
            "NDF-ASL-009",
            "NDF-ASL-008",
            "NDF-ASL-008",
            "NDF-ASL-008",
            "NDF-ASL-008",
            "NDF-ASL-009",
        ]
    );
    assert!(parsed.diagnostics.iter().all(|diagnostic| {
        diagnostic
            .repair
            .as_deref()
            .is_some_and(|repair| !repair.is_empty())
    }));
}

fn parse_complete_pto_project(files: &[(&str, &str)]) -> Graph {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in files {
        fs::write(directory.path().join(name), text).unwrap();
    }
    let mut project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["state"]);
    project.roots = vec!["*.asl".to_owned()];
    parse_project(&project).unwrap()
}

fn diagnostic_codes(graph: &Graph) -> Vec<&str> {
    graph
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code.as_str())
        .collect()
}

#[test]
fn complete_pto_graph_validation_reports_dependencies_and_cycles() {
    let unknown_unit = parse_complete_pto_project(&[(
        "unknown-unit.asl",
        "// PTO-UNIT: {\"id\":\"PTO-ARCH-UNKNOWN-UNIT\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[\"PTO-ARCH-MISSING\"]}\n",
    )]);
    assert_eq!(diagnostic_codes(&unknown_unit), ["NDF-ASL-007"]);

    let unit_cycle = parse_complete_pto_project(&[(
        "unit-cycle.asl",
        "// PTO-UNIT: {\"id\":\"PTO-ARCH-UNIT-CYCLE\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[\"PTO-ARCH-UNIT-CYCLE\"]}\n",
    )]);
    assert_eq!(diagnostic_codes(&unit_cycle), ["NDF-ASL-007"]);

    let unknown_state = parse_complete_pto_project(&[(
        "unknown-state.asl",
        concat!(
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-UNKNOWN-STATE\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
            "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-UNKNOWN\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-UNKNOWN-STATE\",\"members\":[\"_Known\"],\"depends_on\":[\"PTO-STATE-ARCH-MISSING\"]}\n",
            "var _Known : bits(32);\n",
        ),
    )]);
    assert_eq!(diagnostic_codes(&unknown_state), ["NDF-ASL-009"]);

    let state_cycle = parse_complete_pto_project(&[(
        "state-cycle.asl",
        concat!(
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-STATE-CYCLE\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
            "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-CYCLE\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-STATE-CYCLE\",\"members\":[\"_Known\"],\"depends_on\":[\"PTO-STATE-ARCH-CYCLE\"]}\n",
            "var _Known : bits(32);\n",
        ),
    )]);
    assert_eq!(diagnostic_codes(&state_cycle), ["NDF-ASL-009"]);
}

#[test]
fn complete_pto_graph_is_valid_and_deterministic() {
    let owner = (
        "owner.asl",
        concat!(
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-OWNER\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
            "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-OWNER\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-OWNER\",\"members\":[\"_Owner\"],\"depends_on\":[]}\n",
            "var _Owner : bits(32);\n",
        ),
    );
    let dependency = (
        "dependency.asl",
        concat!(
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-DEPENDENCY\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[\"PTO-ARCH-OWNER\"]}\n",
            "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-DEPENDENCY\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-DEPENDENCY\",\"members\":[\"_Dependency\"],\"depends_on\":[\"PTO-STATE-ARCH-OWNER\"]}\n",
            "var _Dependency : bits(32);\n",
        ),
    );

    let forward = parse_complete_pto_project(&[owner, dependency]);
    let reverse = parse_complete_pto_project(&[dependency, owner]);

    assert!(forward.diagnostics.is_empty());
    assert_eq!(
        serde_json::to_vec(&forward).unwrap(),
        serde_json::to_vec(&reverse).unwrap()
    );
}

#[test]
fn complete_pto_graph_fixture_reports_each_cycle_source_once() {
    let root = repository().join("tests/fixtures/pto-asl-project");
    let project = ProjectManifest::load(&root.join("ndf.yaml")).unwrap();

    let graph = parse_project(&project).unwrap();

    assert_eq!(diagnostic_codes(&graph), ["NDF-ASL-007", "NDF-ASL-007"]);
    assert_eq!(
        graph
            .diagnostics
            .iter()
            .filter_map(|diagnostic| diagnostic.subject.as_ref())
            .map(|subject| subject.local_id())
            .collect::<Vec<_>>(),
        ["PTO-ARCH-CYCLE-A", "PTO-ARCH-CYCLE-B"]
    );
}

#[test]
fn complete_pto_graph_uses_pto_diagnostics_for_cross_file_duplicates() {
    let duplicate_unit = parse_complete_pto_project(&[
        (
            "first.asl",
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-DUPLICATE\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
        ),
        (
            "second.asl",
            "// PTO-UNIT: {\"id\":\"PTO-ARCH-DUPLICATE\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
        ),
    ]);
    assert_eq!(diagnostic_codes(&duplicate_unit), ["NDF-ASL-006"]);

    let duplicate_state = parse_complete_pto_project(&[
        (
            "first.asl",
            concat!(
                "// PTO-UNIT: {\"id\":\"PTO-ARCH-FIRST\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
                "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-DUPLICATE\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-FIRST\",\"members\":[\"_First\"],\"depends_on\":[]}\n",
                "var _First : bits(32);\n",
            ),
        ),
        (
            "second.asl",
            concat!(
                "// PTO-UNIT: {\"id\":\"PTO-ARCH-SECOND\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n",
                "// PTO-STATE: {\"id\":\"PTO-STATE-ARCH-DUPLICATE\",\"classification\":[\"arch\",\"test\"],\"scope\":\"core\",\"owner\":\"PTO-ARCH-SECOND\",\"members\":[\"_Second\"],\"depends_on\":[]}\n",
                "var _Second : bits(32);\n",
            ),
        ),
    ]);
    assert_eq!(diagnostic_codes(&duplicate_state), ["NDF-ASL-008"]);
}

#[test]
fn a_viewer_names_units_instructions_and_clauses_as_a_reader_does() {
    let root = repository().join("tests/fixtures/pto-asl");
    let project = ProjectManifest::for_test("pto-spec", &root, ["PTO"], ["tile"]);
    let parsed = parse_pto_asl(&root.join("accept.asl"), &project).unwrap();
    let title = |local: &str| {
        let node = parsed
            .nodes
            .iter()
            .find(|node| node.id.local_id() == local)
            .unwrap();
        display_title(node)
    };
    assert_eq!(title("PTO-TILE-TLOAD").as_deref(), Some("accept.asl"));
    assert_eq!(title("PTO-INST-TILE-TLOAD").as_deref(), Some("TLOAD"));
    // The first sentence, cut at a word past a heading's length.
    assert_eq!(
        title("PTO-TILE-CAPACITY").as_deref(),
        Some("Tile capacity is defined per selected PE; see…")
    );
    assert_eq!(
        title("PTO-TILE-CAPACITY-MECHANISM").as_deref(),
        Some("The implementation tracks capacity in tile state")
    );
    // A state keeps the title the graph gives it.
    assert_eq!(title("PTO-STATE-TILE-LOCAL"), None);

    // A long first sentence is cut at a word; a line that only links is not
    // the clause's words.
    let text = "// NDF-BEGIN: PTO-LONG-001\n\
        // ndf: kind=contract level=L1 layer=tile status=accepted\n\
        // Issue: https://example.org/issues/1\n\
        // Every valid finite floating or scale encoding with a finite-binary\n\
        // decomposition MUST decompose without host arithmetic. More follows.\n\
        // NDF-END: PTO-LONG-001\n\
        // NDF-BEGIN: PTO-SHORT-001\n\
        // ndf: kind=contract level=L1 layer=tile status=accepted\n\
        // Reads [[PTO-STATE-TILE-LOCAL]] first. Then more.\n\
        // NDF-END: PTO-SHORT-001\n";
    let parsed = parse_pto_asl_text(text, &root.join("long.asl"), &project).unwrap();
    assert_eq!(
        display_title(&parsed.nodes[0]).as_deref(),
        Some("Every valid finite floating or scale encoding with a…")
    );
    // Its mentions as plain identities.
    assert_eq!(
        display_title(&parsed.nodes[1]).as_deref(),
        Some("Reads PTO-STATE-TILE-LOCAL first")
    );
    // The graph's own title is unchanged: release impact compares it.
    assert_eq!(parsed.nodes[0].title, "Long 001");
}

#[test]
fn an_instruction_contract_reads_as_markdown() {
    let line = concat!(
        "// PTO-INSTRUCTION: ",
        r#"{"id":"PTO-SCALAR-X","surface":"scalar","mnemonic":"X","summary":"X loads a pair.","#,
        r#""catalog_records":[{"asm":"x Dst, Src","encoding_kind":"HL48","length_bits":48,"#,
        r#""encoding":[{"match":"0x6","mask":"0x7"}],"#,
        r#""fields":[{"name":"Dst","pieces":[{"instruction_lsb":23,"width":5}]},"#,
        r#"{"name":"Imm","pieces":[{"instruction_lsb":7,"width":1},{"instruction_lsb":40,"width":4}]}]}],"#,
        r#""contract":{"canonical_assembly":["x Dst, Src"],"operands":[{"field":"Dst","role":"destination"}],"#,
        r#""field_zero_meanings":{"Dst":"Encoded zero discards the result."},"#,
        r#""legality":["Src must be aligned."],"exceptions":[],"#,
        r#""field_contracts":{"Imm":{"ref":"PTO-FIELD-IMM"}}}}"#,
    );
    let contract = instruction_contract(line).unwrap();
    assert_eq!(
        contract,
        "X loads a pair.\n\n\
         **Assembly**\n\n- `x Dst, Src`\n\n\
         **Operands**\n\n- `Dst`: destination. Encoded zero discards the result.\n\n\
         **Encoding**\n\n\
         - `x Dst, Src`: HL48, 48 bits, match `0x6` under mask `0x7`\n  - `Dst` [27:23]\n  - `Imm` [7] [43:40]\n\n\
         **Legality**\n\n- Src must be aligned.\n\n\
         **Field contracts**\n\n- `Imm`: [[PTO-FIELD-IMM]]"
    );
    assert_eq!(instruction_contract("// PTO-UNIT: {}"), None);
}

#[test]
fn a_clause_written_in_a_unit_is_defined_in_it_wherever_the_header_is() {
    let directory = tempfile::tempdir().unwrap();
    let project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    let text = concat!(
        "// NDF-BEGIN: PTO-EARLY-001\n",
        "// ndf: kind=contract level=L1 layer=tile status=accepted\n",
        "// The clause comes first.\n",
        "// NDF-END: PTO-EARLY-001\n",
        r#"// PTO-UNIT: {"id":"PTO-TILE-EARLY","surface":"tile","classification":["early"],"depends_on":[]}"#,
        "\n",
    );
    let parsed = parse_pto_asl_text(text, &directory.path().join("early.asl"), &project).unwrap();
    // The graph records no such edge ...
    assert!(
        !parsed
            .edges
            .iter()
            .any(|edge| edge.edge_type == "defined-in")
    );
    // ... a reader sees one.
    let graph = Graph {
        nodes: parsed.nodes,
        edges: parsed.edges,
        diagnostics: parsed.diagnostics,
    };
    let implied: Vec<_> = implied_definitions(&graph)
        .into_iter()
        .map(|(clause, unit)| (clause.id.local_id(), unit.id.local_id()))
        .collect();
    assert_eq!(implied, [("PTO-EARLY-001", "PTO-TILE-EARLY")]);
}

#[test]
fn an_asl_file_declares_what_starts_its_lines() {
    let text = "pure func Add(a: integer) => integer\nbegin\n    let x = 1;\nend;\n\
        readonly impdef func Hook()\ntype Mode of enumeration { A, B };\n\
        var _State : bits(4);\n// func Commented()\n  func Indented()\nconstant LIMIT = 4;\n";
    let declared: Vec<_> = asl_declarations(text)
        .into_iter()
        .map(
            |AslDeclaration {
                 keyword,
                 name,
                 line,
             }| (keyword, name, line),
        )
        .collect();
    assert_eq!(
        declared,
        [
            ("func", "Add".to_owned(), 1),
            ("func", "Hook".to_owned(), 5),
            ("type", "Mode".to_owned(), 6),
            ("var", "_State".to_owned(), 7),
            ("constant", "LIMIT".to_owned(), 10),
        ]
    );
}

fn test_fixture() -> ProjectManifest {
    let root = repository().join("tests/fixtures/pto-asl-tests");
    ProjectManifest::load(&root.join("ndf.yaml")).unwrap()
}

fn has_node(graph: &Graph, local_id: &str) -> bool {
    graph
        .nodes
        .iter()
        .any(|node| node.id.local_id() == local_id)
}

#[test]
fn pto_tests_are_read_only_when_discovered() {
    let project = test_fixture();

    let declared = parse_project(&project).unwrap();
    assert!(
        declared.diagnostics.is_empty(),
        "{:?}",
        declared.diagnostics
    );
    assert!(
        declared
            .nodes
            .iter()
            .all(|node| node.kind != NodeKind::Test)
    );
    assert_eq!(
        serde_json::to_vec(&declared).unwrap(),
        serde_json::to_vec(&parse_project_with(&project, &[]).unwrap()).unwrap(),
        "no discovery is exactly the declared roots"
    );

    let discovered = parse_project_with(&project, &[Discovery::PtoTests]).unwrap();
    assert!(
        discovered.diagnostics.is_empty(),
        "{:?}",
        discovered.diagnostics
    );
    let tests = discovered
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Test)
        .map(|node| node.id.local_id())
        .collect::<Vec<_>>();
    assert_eq!(
        tests,
        [
            "PTO-AVS-TILE-WIDGET-EXEC-001",
            "PTO-AVS-TILE-WIDGET-UNIT-001"
        ]
    );
    // A helper without a PTO-TEST record, and a fixture copy outside the
    // project's own tests/asl, are never read.
    assert!(!has_node(&discovered, "PTO-TILE-HELPER"));
    assert!(!has_node(&discovered, "PTO-AVS-DECOY-001"));
    assert_eq!(discovered.nodes.len(), declared.nodes.len() + 2);
}

#[test]
fn a_test_record_is_a_test_node_that_verifies_its_requirements() {
    let graph = parse_project_with(&test_fixture(), &[Discovery::PtoTests]).unwrap();
    let test = graph
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-AVS-TILE-WIDGET-EXEC-001")
        .unwrap();

    assert_eq!(test.kind, NodeKind::Test);
    assert_eq!(test.title, "A widget publishes its result");
    assert_eq!(test.body, "the published result is visible");
    assert_eq!(test.status, LifecycleStatus::Active);
    assert_eq!(test.source.path, "tests/asl/widget/widget-exec-001.asl");
    assert_eq!(test.source.line, 2);
    assert_eq!(test.attributes["pto_entity"], "test");
    assert_eq!(test.attributes["test_kind"], "execution");
    assert_eq!(test.attributes["unit"], "asl/widget.asl");
    assert!(!test.attributes.contains_key("related_sources"));
    assert!(!test.attributes.contains_key("scaffold_unit"));
    let verifies = graph
        .edges
        .iter()
        .filter(|edge| edge.source == test.id)
        .map(|edge| (edge.edge_type.as_str(), edge.target.local_id()))
        .collect::<Vec<_>>();
    assert_eq!(verifies, [("verifies", "PTO-TILE-WIDGET-CONTRACT-001")]);
}

#[test]
fn a_unit_record_in_a_test_file_is_folded_into_the_test() {
    let graph = parse_project_with(&test_fixture(), &[Discovery::PtoTests]).unwrap();
    let test = graph
        .nodes
        .iter()
        .find(|node| node.id.local_id() == "PTO-AVS-TILE-WIDGET-UNIT-001")
        .unwrap();

    // The scaffold names a mnemonic in its classification and depends on a
    // clause; as a unit both would fail, as part of the test they are kept.
    assert!(!has_node(&graph, "PTO-TEST-TILE-WIDGET-UNIT-001"));
    assert_eq!(
        test.attributes["scaffold_unit"],
        "PTO-TEST-TILE-WIDGET-UNIT-001"
    );
    assert_eq!(test.attributes["test_kind"], "boundary");
    assert_eq!(test.attributes["related_sources"], "asl/widget.asl");
    let edges = graph
        .edges
        .iter()
        .filter(|edge| edge.source == test.id)
        .map(|edge| {
            (
                edge.edge_type.as_str(),
                edge.target.local_id(),
                edge.source_span.as_ref().unwrap().line,
            )
        })
        .collect::<Vec<_>>();
    // An empty requirements list is valid: the test covers only its unit.
    assert_eq!(
        edges,
        [
            ("depends-on", "PTO-TILE-WIDGET", 1),
            ("depends-on", "PTO-TILE-WIDGET-CONTRACT-001", 1),
        ]
    );
}

#[test]
fn a_test_file_in_the_declared_roots_is_read_once() {
    let directory = tempfile::tempdir().unwrap();
    let tests = directory.path().join("tests/asl");
    fs::create_dir_all(&tests).unwrap();
    fs::write(
        tests.join("only.asl"),
        "// PTO-TEST: {\"id\":\"PTO-AVS-ONLY-001\",\"source\":\"asl/x.asl\",\"requirements\":[],\"kind\":\"execution\",\"summary\":\"Only\",\"pass_condition\":\"holds\",\"related_sources\":[]}\n",
    )
    .unwrap();
    let mut project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    project.roots = vec!["tests/**/*.asl".to_owned()];

    let declared = parse_project(&project).unwrap();
    let both = parse_project_with(&project, &[Discovery::PtoTests]).unwrap();

    assert!(has_node(&declared, "PTO-AVS-ONLY-001"));
    assert!(both.diagnostics.is_empty(), "{:?}", both.diagnostics);
    assert_eq!(
        serde_json::to_vec(&declared).unwrap(),
        serde_json::to_vec(&both).unwrap()
    );
}

fn test_record_codes(text: &str) -> (Vec<String>, usize) {
    let directory = tempfile::tempdir().unwrap();
    let project = ProjectManifest::for_test("pto-spec", directory.path(), ["PTO"], ["tile"]);
    let parsed = parse_pto_asl_text(text, &directory.path().join("t.asl"), &project).unwrap();
    assert!(parsed.diagnostics.iter().all(|diagnostic| {
        diagnostic
            .repair
            .as_deref()
            .is_some_and(|repair| !repair.is_empty())
    }));
    (
        parsed
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.clone())
            .collect(),
        parsed
            .nodes
            .iter()
            .filter(|node| node.kind == NodeKind::Test)
            .count(),
    )
}

#[test]
fn malformed_test_records_report_asl_010() {
    const VALID: &str = "// PTO-TEST: {\"id\":\"PTO-AVS-OK-001\",\"source\":\"asl/x.asl\",\"requirements\":[\"PTO-X-001\"],\"kind\":\"fault\",\"summary\":\"Ok\",\"pass_condition\":\"holds\",\"related_sources\":[]}\n";
    let asl_010 = |count: usize| vec!["NDF-ASL-010".to_owned(); count];

    assert_eq!(test_record_codes(VALID), (vec![], 1));
    assert_eq!(
        test_record_codes("// PTO-TEST: {not json}\n"),
        (asl_010(1), 0)
    );
    assert_eq!(test_record_codes("// PTO-TEST: [1]\n"), (asl_010(1), 0));
    // Each required field, missing or mistyped.
    for broken in [
        VALID.replace("\"kind\":\"fault\",", ""),
        VALID.replace("\"source\":\"asl/x.asl\"", "\"source\":\"\""),
        VALID.replace("[\"PTO-X-001\"]", "\"PTO-X-001\""),
        VALID.replace("PTO-X-001", "x-001"),
        VALID.replace("PTO-AVS-OK-001", "avs-ok"),
        VALID.replace("\"summary\":\"Ok\",", ""),
        VALID.replace("\"pass_condition\":\"holds\",", ""),
        VALID.replace("\"related_sources\":[]", "\"related_sources\":[\"\"]"),
    ] {
        assert_eq!(test_record_codes(&broken), (asl_010(1), 0), "{broken}");
    }
    // A second record is reported; the first still stands.
    assert_eq!(
        test_record_codes(&format!("{VALID}{}", VALID.replace("OK-001", "OK-002"))),
        (asl_010(1), 1)
    );
    // A malformed scaffold is reported; the test still stands.
    assert_eq!(
        test_record_codes(&format!(
            "// PTO-UNIT: {{\"id\":\"PTO-TEST-OK\",\"depends_on\":[\"lower-case\"]}}\n{VALID}"
        )),
        (asl_010(1), 1)
    );
    // Inside an NDF region the record is body text, not a test.
    assert_eq!(
        test_record_codes(&format!(
            "// NDF-BEGIN: PTO-X-001\n// ndf: kind=contract level=L1 layer=tile status=accepted\n{VALID}// NDF-END: PTO-X-001\n"
        )),
        (asl_010(1), 0)
    );
}

#[test]
fn a_dangling_test_requirement_fails_validation() {
    let directory = tempfile::tempdir().unwrap();
    let tests = directory.path().join("tests/asl");
    fs::create_dir_all(&tests).unwrap();
    fs::write(
        directory.path().join("ndf.yaml"),
        "format_version: \"0.2\"\nproject: pto-spec\nroots:\n  - \"asl/**/*.asl\"\nid_prefixes:\n  - PTO\ndomains:\n  - tile\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        tests.join("dangling.asl"),
        "// PTO-TEST: {\"id\":\"PTO-AVS-DANGLING-001\",\"source\":\"asl/x.asl\",\"requirements\":[\"PTO-MISSING-001\"],\"kind\":\"execution\",\"summary\":\"Dangling\",\"pass_condition\":\"holds\",\"related_sources\":[]}\n",
    )
    .unwrap();

    let loaded = load_project_with(directory.path(), &[Discovery::PtoTests]).unwrap();

    assert_eq!(
        loaded
            .graph
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect::<Vec<_>>(),
        ["NDF-EDGE-001"]
    );
}

const UNIT: &str = r#"// PTO-UNIT: {"id":"PTO-X","surface":"tile","classification":["test"],"depends_on":[]}
// PTO-REVIEW: {"review_method":"formal-definition-read","outcome":"FORMAL-COMPLETE"}
// DOC-BEGIN: operation
// The unit's value is one.
pure func XValue() => integer
begin
    let name : string = "a b // c";
    return 1; // one
end;
// DOC-END: operation
"#;

#[test]
fn a_units_fingerprint_follows_its_code_and_records_and_not_its_prose() {
    let base = asl_digest(UNIT);
    assert_eq!(base.len(), 64);
    assert!(base.chars().all(|character| character.is_ascii_hexdigit()));

    let same = [
        (
            "reformatted",
            UNIT.replace("XValue() => integer", "XValue()\n    =>   integer")
                .replace("    return 1;", "\treturn  1 ;"),
        ),
        (
            "a comment",
            UNIT.replace("The unit's value is one.", "The value is one, always."),
        ),
        (
            "a block comment",
            UNIT.replace("begin\n", "begin /* a note\n spanning lines */\n"),
        ),
        (
            "the review record",
            UNIT.replace("FORMAL-COMPLETE", "FORMAL-PARTIAL"),
        ),
        (
            "a prose annotation",
            UNIT.replace(
                "// DOC-BEGIN",
                "// PTO-REQ-X-001: exact integer result.\n// DOC-BEGIN",
            ),
        ),
        (
            "the markers",
            UNIT.replace("DOC-BEGIN: operation", "DOC-BEGIN: semantics"),
        ),
        (
            "a record's spacing",
            UNIT.replace(r#""surface":"tile""#, r#""surface" : "tile""#),
        ),
    ];
    for (what, text) in same {
        assert_eq!(asl_digest(&text), base, "{what} is not a change");
    }

    let different = [
        ("the code", UNIT.replace("return 1;", "return 2;")),
        (
            "a unit record",
            UNIT.replace(r#""surface":"tile""#, r#""surface":"block""#),
        ),
        (
            "an instruction record",
            UNIT.replace(
                "// PTO-REVIEW",
                "// PTO-INSTRUCTION: {\"mnemonic\":\"X\"}\n// PTO-REVIEW",
            ),
        ),
        (
            "a token boundary",
            UNIT.replace("pure func XValue", "pure funcXValue"),
        ),
        (
            "a string's spacing",
            UNIT.replace(r#""a b // c""#, r#""a  b // c""#),
        ),
        (
            "a comment marker inside a string",
            UNIT.replace(r#""a b // c""#, r#""a b // d""#),
        ),
    ];
    for (what, text) in different {
        assert_ne!(asl_digest(&text), base, "{what} is a change");
    }
}

#[test]
fn a_unit_carries_its_files_fingerprint_and_nothing_else_does() {
    let root = repository()
        .join("tests/fixtures/pto-asl-project")
        .canonicalize()
        .unwrap();
    let manifest = ProjectManifest::load(&root.join("ndf.yaml")).unwrap();
    let path = root.join("owner.asl");
    let parsed = parse_pto_asl(&path, &manifest).unwrap();
    let digests: Vec<(&str, Option<&String>)> = parsed
        .nodes
        .iter()
        .map(|node| (node.id.local_id(), node.attributes.get(ASL_DIGEST)))
        .collect();

    let expected = asl_digest(&fs::read_to_string(&path).unwrap());
    assert_eq!(
        digests,
        [
            ("PTO-ARCH-OWNER", Some(&expected)),
            ("PTO-STATE-ARCH-OWNER", None),
        ]
    );
}

#[test]
fn a_scaffold_that_alone_depends_on_the_generated_decoders_has_their_node() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: pto-spec\nroots: ['asl/**/*.asl']\nid_prefixes: [PTO]\ndomains: [tile]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("asl")).unwrap();
    fs::write(
        root.join("asl/widget.asl"),
        "// PTO-UNIT: {\"id\":\"PTO-TILE-WIDGET\",\"surface\":\"tile\",\"classification\":[\"widget\"],\"depends_on\":[]}\nvar _W : bits(1);\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("tests/asl/widget")).unwrap();
    fs::write(
        root.join("tests/asl/widget/decode-001.asl"),
        "// PTO-UNIT: {\"id\":\"PTO-TEST-TILE-WIDGET-DECODE-001\",\"surface\":\"tile\",\"classification\":[\"widget\"],\"depends_on\":[\"generated:decoders\"]}\n// PTO-TEST: {\"id\":\"PTO-AVS-TILE-WIDGET-DECODE-001\",\"source\":\"asl/widget.asl\",\"requirements\":[\"PTO-TILE-WIDGET\"],\"kind\":\"decode\",\"summary\":\"The widget decodes\",\"pass_condition\":\"it decodes\",\"related_sources\":[\"asl/widget.asl\"]}\n",
    )
    .unwrap();

    let loaded = load_project_with(root, &[Discovery::PtoTests]).unwrap();
    let decoders: Vec<_> = loaded
        .graph
        .nodes
        .iter()
        .filter(|node| node.id.local_id() == "PTO-SYNTHETIC-GENERATED-DECODERS")
        .collect();
    assert_eq!(decoders.len(), 1);
    assert!(
        loaded
            .graph
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "NDF-EDGE-001"),
        "{:?}",
        loaded.graph.diagnostics
    );
}
