use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ndf_compiler::index::{BuildProvenance, build_index};
use ndf_core::identity::NodeId;
use ndf_core::model::{Edge, Graph, LifecycleStatus, Node, NodeKind, SourceSpan};
use serde_json::{Value, json};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn ndf(cwd: &Path, arguments: &[&str]) -> (i32, Value) {
    let output = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
        .args(arguments)
        .current_dir(cwd)
        .output()
        .unwrap();
    let payload = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid JSON ({error}): stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.code().unwrap(), payload)
}

fn assert_envelope(status: i32, payload: &Value, command: &str) {
    assert_eq!(status, 0, "{payload}");
    assert_eq!(payload["schema_version"], "0.1");
    assert_eq!(payload["command"], command);
    assert_eq!(payload["ok"], true);
    assert!(payload.get("data").is_some());
    assert!(payload["diagnostics"].is_array());
}

fn git(path: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn initialize_pto_dependency(root: &Path) -> String {
    let dependency = root.join("deps/pto-spec");
    fs::create_dir_all(dependency.join("asl")).unwrap();
    git(&dependency, &["init", "-q"]);
    git(
        &dependency,
        &["config", "user.email", "ndf@example.invalid"],
    );
    git(&dependency, &["config", "user.name", "NDF Test"]);
    fs::write(
        dependency.join("ndf.yaml"),
        "format_version: '0.2'\nproject: pto-spec\nroots: ['asl/**/*.asl']\nid_prefixes: [PTO]\ndomains: [architecture]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        dependency.join("asl/contracts.asl"),
        r#"// NDF-BEGIN: PTO-CONTRACT-001
// ndf: kind=contract level=L1 layer=architecture status=accepted
// The released architecture contract is authoritative.
// NDF-END: PTO-CONTRACT-001
// NDF-BEGIN: PTO-INST-TILE-TLOAD
// ndf: kind=contract level=L1 layer=tile status=accepted
// TLOAD is an accepted tile instruction.
// NDF-END: PTO-INST-TILE-TLOAD
"#,
    )
    .unwrap();
    git(&dependency, &["add", "ndf.yaml", "asl/contracts.asl"]);
    git(&dependency, &["commit", "-qm", "PTO graph fixture"]);
    git(&dependency, &["rev-parse", "HEAD"])
}

fn write_lock(root: &Path, revision: &str) {
    fs::write(
        root.join("ndf.lock"),
        format!(
            "format_version: '0.1'\ndependencies:\n  pto-spec:\n    uri: https://example.invalid/pto-spec.git\n    revision: {revision}\n    path: deps/pto-spec\n"
        ),
    )
    .unwrap();
}

fn impact_node(project: &str, local_id: &str, handler: Option<&str>) -> Node {
    let mut attributes = BTreeMap::new();
    if let Some(handler) = handler {
        attributes.insert("semantic_handler".to_owned(), handler.to_owned());
        attributes.insert(
            "semantic_facets".to_owned(),
            "instruction-semantics".to_owned(),
        );
    }
    Node {
        id: NodeId::new(project, local_id).unwrap(),
        kind: NodeKind::Architecture,
        title: local_id.to_owned(),
        source: SourceSpan::new(format!("docs/{local_id}.md"), 1).unwrap(),
        modality: None,
        refinement: None,
        domain: None,
        status: LifecycleStatus::Active,
        owner: None,
        body: String::new(),
        attributes,
    }
}

fn impact_provenance(project: &str) -> BuildProvenance {
    BuildProvenance {
        project_commits: vec![(project.to_owned(), "0".repeat(40))],
        format_version: "0.2".to_owned(),
        ir_version: "0.1".to_owned(),
        tool_version: "0.1.0".to_owned(),
        normative_roots: Vec::new(),
    }
}

fn impact_indexes(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let before = root.join("before.sqlite");
    let after = root.join("after.sqlite");
    let consumer = root.join("consumer.sqlite");
    let target = "PTO-INST-TILE-TLOAD";
    build_index(
        &Graph {
            nodes: vec![impact_node("pto-spec", target, Some("TLOAD"))],
            ..Graph::default()
        },
        &before,
        &impact_provenance("pto-spec"),
    )
    .unwrap();
    build_index(
        &Graph {
            nodes: vec![impact_node("pto-spec", target, Some("ExecuteTileLoadV2"))],
            ..Graph::default()
        },
        &after,
        &impact_provenance("pto-spec"),
    )
    .unwrap();
    let consumer_node = impact_node("davincioo", "DAV-ISA-TLOAD", None);
    build_index(
        &Graph {
            edges: vec![
                Edge::new(
                    consumer_node.id.clone(),
                    NodeId::new("pto-spec", target).unwrap(),
                    "conforms-to",
                    None,
                )
                .unwrap(),
            ],
            nodes: vec![consumer_node],
            diagnostics: Vec::new(),
        },
        &consumer,
        &impact_provenance("davincioo"),
    )
    .unwrap();
    (before, after, consumer)
}

fn cross_project_fixture(root: &Path, target: &str) {
    let revision = initialize_pto_dependency(root);

    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(
        root.join("docs/consumer.md"),
        format!(
            r#"---
doc_id: DOC-CONSUMER
status: active
authority: normative
owner: architecture
---

# Consumer

## External contract {{#REQ-001}}
<!-- ndf: kind=requirement modality=must refinement=L1 status=active conforms-to=ndf://pto-spec/{target} -->

The consumer MUST preserve the external contract.
"#
        ),
    )
    .unwrap();
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: consumer\nroots: ['docs/**/*.md']\nid_prefixes: [DOC, REQ]\ndomains: []\npolicies: {}\ndependencies:\n  pto-spec:\n    path: deps/pto-spec\n    graph: true\n",
    )
    .unwrap();
    write_lock(root, &revision);
}

fn graph_command_fixture(root: &Path) {
    let revision = initialize_pto_dependency(root);
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::copy(
        repository().join("tests/fixtures/markdown/project/docs/pipeline.md"),
        root.join("docs/pipeline.md"),
    )
    .unwrap();
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: fixture\nroots: ['docs/**/*.md']\nid_prefixes: [DOC, PIPE]\ndomains: [core]\npolicies: {}\ndependencies:\n  pto-spec:\n    path: deps/pto-spec\n    graph: true\n",
    )
    .unwrap();
    write_lock(root, &revision);
}

#[test]
fn graph_commands_emit_versioned_machine_envelopes() {
    let directory = tempfile::tempdir().unwrap();
    graph_command_fixture(directory.path());
    let root = directory.path().to_string_lossy();
    let commands: &[(&[&str], &str)] = &[
        (
            &[
                "build",
                "--root",
                &root,
                "--output",
                "graph.sqlite",
                "--format",
                "json",
            ],
            "build",
        ),
        (&["check", "--root", &root, "--format", "json"], "check"),
        (
            &[
                "show",
                "ndf://fixture/PIPE-ISSUE-001",
                "--index",
                "graph.sqlite",
                "--format",
                "json",
            ],
            "show",
        ),
        (
            &[
                "trace",
                "PIPE-ISSUE-010",
                "--edge",
                "refines",
                "--format",
                "json",
            ],
            "trace",
        ),
        (
            &["report", "coverage", "--format", "json"],
            "report coverage",
        ),
        (
            &["diff", "graph.sqlite", "graph.sqlite", "--format", "json"],
            "diff",
        ),
        (
            &[
                "export",
                "--index",
                "graph.sqlite",
                "--output",
                "graph.json",
                "--format",
                "ndf-json",
            ],
            "export",
        ),
        (
            &["id", "allocate", "PIPE-ISSUE", "--format", "json"],
            "id allocate",
        ),
        (&["fix", "--generated-only", "--check"], "fix"),
    ];

    for (arguments, command) in commands {
        let (status, payload) = ndf(directory.path(), arguments);
        assert_envelope(status, &payload, command);
    }
}

#[test]
fn query_command_filters_pto_state_attributes() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("state.sqlite");
    let mut state = impact_node("pto-spec", "PTO-STATE-TILE-SHARED", None);
    state
        .attributes
        .insert("pto_entity".to_owned(), "state".to_owned());
    build_index(
        &Graph {
            nodes: vec![state],
            ..Graph::default()
        },
        &output,
        &impact_provenance("pto-spec"),
    )
    .unwrap();
    let index = output.to_string_lossy();

    let (status, payload) = ndf(
        directory.path(),
        &[
            "query",
            "--index",
            &index,
            "--expression",
            "kind=architecture and attributes.pto_entity=state",
            "--format",
            "json",
        ],
    );

    assert_envelope(status, &payload, "query");
    assert_eq!(payload["data"].as_array().unwrap().len(), 1);
    assert_eq!(
        payload["data"][0]["id"],
        "ndf://pto-spec/PTO-STATE-TILE-SHARED"
    );
}

#[test]
fn dependency_report_reads_an_exact_local_checkout() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let dependency = root.join("deps/tool");
    fs::create_dir_all(&dependency).unwrap();
    for arguments in [
        &["init", "-q"][..],
        &["config", "user.email", "ndf@example.invalid"],
        &["config", "user.name", "NDF Test"],
    ] {
        assert!(
            Command::new("git")
                .args(arguments)
                .current_dir(&dependency)
                .status()
                .unwrap()
                .success()
        );
    }
    fs::write(dependency.join("README.md"), "fixture\n").unwrap();
    for arguments in [&["add", "README.md"][..], &["commit", "-qm", "fixture"]] {
        assert!(
            Command::new("git")
                .args(arguments)
                .current_dir(&dependency)
                .status()
                .unwrap()
                .success()
        );
    }
    let revision = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&dependency)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let revision = revision.trim();
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: fixture\nroots: []\nid_prefixes: [REQ]\ndependencies:\n  tool:\n    path: deps/tool\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        format!(
            "format_version: '0.1'\ndependencies:\n  tool:\n    uri: https://example.invalid/tool.git\n    revision: {revision}\n    path: deps/tool\n"
        ),
    )
    .unwrap();

    let root_argument = root.to_string_lossy();
    let (status, payload) = ndf(
        root,
        &[
            "report",
            "dependencies",
            "--root",
            &root_argument,
            "--format",
            "json",
        ],
    );

    assert_envelope(status, &payload, "report dependencies");
    assert_eq!(payload["data"][0]["revision"], revision);
}

#[test]
fn check_rejects_a_missing_cross_project_conformance_target() {
    let directory = tempfile::tempdir().unwrap();
    cross_project_fixture(directory.path(), "PTO-MISSING-001");
    let root = directory.path().to_string_lossy();

    let (status, payload) = ndf(
        directory.path(),
        &["check", "--root", &root, "--format", "json"],
    );

    assert_eq!(status, 1, "{payload}");
    assert_eq!(payload["ok"], false);
    assert_eq!(payload["diagnostics"][0]["code"], "NDF-XREF-002");
}

#[test]
fn pto_release_impact_emits_a_deterministic_versioned_envelope() {
    let directory = tempfile::tempdir().unwrap();
    let (before, after, consumer) = impact_indexes(directory.path());
    let arguments = [
        "impact",
        "pto-release",
        "--before",
        before.to_str().unwrap(),
        "--after",
        after.to_str().unwrap(),
        "--consumer-index",
        consumer.to_str().unwrap(),
        "--format",
        "json",
    ];

    let (first_status, first) = ndf(directory.path(), &arguments);
    let (second_status, second) = ndf(directory.path(), &arguments);

    assert_envelope(first_status, &first, "impact pto-release");
    assert_eq!(second_status, 0);
    assert_eq!(first, second);
    assert_eq!(first["data"]["schema_version"], "1");
    assert_eq!(first["data"]["compatibility"], "breaking");
}

#[test]
fn checked_in_cli_smoke_fixture_is_self_contained() {
    let root = repository().join("tests/fixtures/cli-smoke/project");
    let root_argument = root.to_string_lossy();

    let (status, payload) = ndf(
        &root,
        &["check", "--root", &root_argument, "--format", "json"],
    );

    assert_envelope(status, &payload, "check");
    assert_eq!(payload["data"]["node_count"], 2);
}

fn raw(cwd: &Path, binary: &Path, arguments: &[&str], input: &str) -> (i32, String, String) {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(binary)
        .args(arguments)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn diagram_graph_format_prints_the_bare_document_for_a_diagram_consumer() {
    let root = repository().join("tests/fixtures/cli-smoke/project");
    let file = root.join("docs/smoke.md");

    let (status, stdout, _) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf"),
        &["diagram", file.to_str().unwrap(), "--format", "graph"],
        "",
    );

    assert_eq!(status, 0);
    let document: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["version"], "1.0");
    assert!(document.get("schema_version").is_none(), "no envelope");
    assert_eq!(document["graph"]["id"], "wf:DOC-CLI-SMOKE");
    assert_eq!(document["graph"]["meta"]["workflow"], "DOC-CLI-SMOKE");
    let node = &document["graph"]["nodes"][0];
    assert_eq!(node["id"], "node:scope:root:SMOKE-001");
    assert_eq!(node["kind"], "requirement");
    assert_eq!(node["label"], "Self-contained contract");
    assert_eq!(node["ports"][0]["id"], "port:node:scope:root:SMOKE-001:in");
    assert_eq!(node["ports"][1]["direction"], "out");
    assert_eq!(
        node["meta"]["definitionAnnotations"][0]["name"],
        "requirement"
    );
    assert_eq!(node["meta"]["source"]["line"], 10);
    assert!(
        node["meta"]["source"]["file"]
            .as_str()
            .unwrap()
            .ends_with("docs/smoke.md")
    );
}

#[test]
fn diagram_json_format_wraps_the_document_in_the_envelope() {
    let root = repository().join("tests/fixtures/cli-smoke/project");
    let file = root.join("docs/smoke.md");

    let (status, payload) = ndf(&root, &["diagram", file.to_str().unwrap()]);

    assert_envelope(status, &payload, "diagram");
    assert_eq!(payload["data"]["version"], "1.0");
    assert_eq!(
        payload["data"]["graph"]["nodes"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn diagram_reads_a_file_named_relative_to_the_working_directory() {
    let root = repository()
        .join("tests/fixtures/cli-smoke/project")
        .canonicalize()
        .unwrap();
    let (status, payload) = ndf(&root, &["diagram", "docs/smoke.md"]);
    assert_envelope(status, &payload, "diagram");
    assert_eq!(payload["data"]["graph"]["id"], "wf:DOC-CLI-SMOKE");
    assert_eq!(
        payload["data"]["graph"]["nodes"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn sidecar_refuses_to_edit_a_file_an_adapter_reads() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = repository().join("tests/fixtures/pto-asl-project");
    for name in ["ndf.yaml", "owner.asl", "dependency.asl"] {
        fs::copy(source.join(name), root.join(name)).unwrap();
    }
    let file = root.join("owner.asl");
    let original = fs::read_to_string(&file).unwrap();
    let response = sidecar(
        root,
        serde_json::json!({
            "file": file.to_str().unwrap(),
            "op": "ndf.createNode",
            "args": { "type": "requirement", "name": "New" }
        }),
    );
    assert_eq!(response["status"], "error", "{response}");
    assert_eq!(response["diagnostic"]["code"], "read_only", "{response}");
    assert!(
        response["message"].as_str().unwrap().contains("owner.asl"),
        "{response}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
}

#[test]
fn diagram_refuses_a_file_outside_every_project_with_exit_two() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("loose.md");
    fs::write(&file, "# Loose\n").unwrap();

    let (status, stdout, stderr) = raw(
        directory.path(),
        assert_cmd::cargo::cargo_bin!("ndf"),
        &["diagram", file.to_str().unwrap(), "--format", "graph"],
        "",
    );

    assert_eq!(status, 2);
    assert_eq!(stdout, "");
    assert!(stderr.contains("not inside an NDF project"), "{stderr}");
}

#[test]
fn diagram_resolves_a_locked_cross_project_target_into_its_checkout() {
    let directory = tempfile::tempdir().unwrap();
    graph_command_fixture(directory.path());
    let file = directory.path().join("docs/pipeline.md");

    let (status, stdout, _) = raw(
        directory.path(),
        assert_cmd::cargo::cargo_bin!("ndf"),
        &["diagram", file.to_str().unwrap(), "--format", "graph"],
        "",
    );

    assert_eq!(status, 0);
    let document: Value = serde_json::from_str(&stdout).unwrap();
    let nodes = document["graph"]["nodes"].as_array().unwrap();
    // The target is a clause of the dependency's graph: drawn as the clause
    // it is, external to the document, with its source in the locked
    // checkout and a drill-down into the file that holds it.
    let target = nodes
        .iter()
        .find(|node| node["id"] == "node:scope:root:pto-spec.PTO-INST-TILE-TLOAD")
        .unwrap();
    assert_ne!(target["kind"], "blackbox");
    assert_eq!(target["meta"]["external"], true);
    assert_eq!(target["meta"]["networkInstance"], true);
    assert_eq!(target["meta"]["referencedEntityName"], "contracts");
    let checkout = directory
        .path()
        .canonicalize()
        .unwrap()
        .join("deps/pto-spec/asl/contracts.asl");
    assert_eq!(
        target["meta"]["referencedSource"]["file"],
        checkout.to_string_lossy().as_ref()
    );
    assert!(
        target["meta"]["badges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|badge| badge["text"] == "pto-spec"),
        "{}",
        target["meta"]["badges"]
    );
    assert!(
        target["meta"]["facts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fact| fact["label"] == "Project" && fact["value"] == "pto-spec")
    );
    let conforming = nodes
        .iter()
        .find(|node| node["id"] == "node:scope:root:PIPE-PTO-001")
        .unwrap();
    assert!(
        conforming["meta"].get("isErrored").is_none(),
        "{conforming}"
    );
    assert_eq!(document["graph"]["edges"].as_array().unwrap().len(), 3);

    // The project overview draws the dependency as one blackbox with its
    // checkout, and the edge into it added up.
    let manifest = directory.path().join("ndf.yaml");
    let (status, stdout, _) = raw(
        directory.path(),
        assert_cmd::cargo::cargo_bin!("ndf"),
        &["diagram", manifest.to_str().unwrap(), "--format", "graph"],
        "",
    );
    assert_eq!(status, 0);
    let overview: Value = serde_json::from_str(&stdout).unwrap();
    let project = overview["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "node:scope:root:pto-spec")
        .unwrap();
    assert_eq!(project["kind"], "blackbox");
    assert!(
        project["meta"]["facts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|fact| fact["label"] == "Checkout")
    );
    let edges = overview["graph"]["edges"].as_array().unwrap();
    assert!(edges.iter().any(|edge| {
        edge["to"] == "port:node:scope:root:pto-spec:in" && edge["meta"]["role"] == "conforms-to"
    }));
}

#[test]
fn sidecar_answers_capabilities_export_and_refuses_unknown_ops() {
    let root = repository().join("tests/fixtures/cli-smoke/project");
    let file = root.join("docs/smoke.md");
    let input = format!(
        "{{\"op\":\"ndf.getCapabilities\"}}\n{{\"file\":{file},\"op\":\"ndf.exportGraph\",\"args\":{{}}}}\n{{\"file\":{file},\"op\":\"ndf.runWorkflow\",\"args\":{{}}}}\nnot json\n",
        file = serde_json::to_string(file.to_str().unwrap()).unwrap()
    );

    let (status, stdout, _) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf-sidecar"),
        &[],
        &input,
    );

    assert_eq!(status, 0);
    let responses: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(responses.len(), 4);

    let capabilities = &responses[0];
    assert_eq!(capabilities["status"], "ok");
    assert_eq!(capabilities["diagnostic"]["protocolVersion"], 2);
    let ops = capabilities["diagnostic"]["supportedOps"]
        .as_array()
        .unwrap();
    for op in [
        "getCapabilities",
        "exportGraph",
        "listTaskTypes",
        "listInstanceNames",
        "createNode",
        "renameNode",
        "deleteNode",
        "connect",
        "deleteEdge",
        "updateNodeParameter",
    ] {
        assert!(ops.contains(&Value::String(op.to_owned())), "{op}");
    }
    assert_eq!(
        capabilities["diagnostic"]["features"]["sourceTruthEdits"],
        true
    );
    assert_eq!(
        capabilities["diagnostic"]["features"]["expectedRevision"],
        true
    );
    let roles = capabilities["diagnostic"]["edgeRoles"].as_array().unwrap();
    assert_eq!(roles[0]["id"], "refines");
    assert!(roles.iter().any(|role| role["id"] == "conforms-to"));

    let export = &responses[1];
    assert_eq!(export["status"], "ok");
    assert_eq!(export["revision"].as_str().unwrap().len(), 64);
    assert_eq!(export["diagnostic"]["partial"], false);
    assert_eq!(export["diagnostic"]["graph"]["network"], "DOC-CLI-SMOKE");
    let node = &export["diagnostic"]["graph"]["nodes"][0];
    assert_eq!(node["id"], "node:scope:root:SMOKE-001");
    assert!(node.get("metadata").is_some());

    assert_eq!(responses[2]["status"], "error");
    assert_eq!(responses[2]["diagnostic"]["code"], "unsupported_op");
    assert_eq!(responses[3]["diagnostic"]["code"], "parse_error");
}

#[test]
fn diagram_groups_clauses_by_domain_on_request() {
    let root = repository().join("tests/fixtures/diagram/project");
    let file = root.join("docs/forwarding.md");

    let (status, stdout, _) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf"),
        &[
            "diagram",
            file.to_str().unwrap(),
            "--format",
            "graph",
            "--group",
            "domain",
        ],
        "",
    );

    assert_eq!(status, 0);
    let document: Value = serde_json::from_str(&stdout).unwrap();
    let scopes = document["graph"]["subgraphs"].as_array().unwrap();
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0]["kind"], "group");
    assert_eq!(scopes[0]["label"], "forwarding");
    assert_eq!(scopes[0]["nodes"].as_array().unwrap().len(), 5);
    let clause = document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "node:scope:root:FWD-ADM-001")
        .unwrap();
    assert_eq!(clause["scope"], "scope:group:forwarding");
    assert_eq!(clause["meta"]["badges"][0]["text"], "MUST");
}

#[test]
fn diagram_draws_a_named_unit_and_its_trace_view() {
    let root = repository().join("tests/fixtures/diagram/project");
    let file = root.join("docs/forwarding.md");
    let (status, stdout, _) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf"),
        &[
            "diagram",
            file.to_str().unwrap(),
            "--format",
            "graph",
            "--workflow",
            "FWD-ADM-001",
            "--view",
            "refines",
            "--group",
            "refinement",
        ],
        "",
    );
    assert_eq!(status, 0);
    let document: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["graph"]["id"], "wf:FWD-ADM-001");
    assert_eq!(document["graph"]["meta"]["view"], "refines");
    let ids: Vec<&str> = document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["node:scope:root:FWD-ADM-001", "node:scope:root:FWD-ADM-000"]
    );
    // Grouping applies to a trace too.
    let labels: Vec<&str> = document["graph"]["subgraphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| scope["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["L0", "L1"]);
    // The outline rides on every unit: the documents under their folder.
    assert_eq!(document["hierarchy"]["workflowName"], "diagram");
    assert_eq!(document["hierarchy"]["children"][0]["role"], "group");
    assert_eq!(
        document["hierarchy"]["children"][0]["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // The sidecar takes the same words as arguments of the export op.
    let request = serde_json::json!({
        "file": file.to_str().unwrap(),
        "op": "ndf.exportGraph",
        "args": { "workflow": "DOC-FORWARDING", "view": "depends-on" }
    });
    let (status, stdout, _) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf-sidecar"),
        &[],
        &format!("{request}\n"),
    );
    assert_eq!(status, 0);
    let response: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(response["status"], "ok");
    assert_eq!(response["diagnostic"]["graph"]["network"], "DOC-FORWARDING");
    assert_eq!(
        response["diagnostic"]["graph"]["metadata"]["view"],
        "depends-on"
    );
    assert!(
        response["diagnostic"]["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == "node:scope:root:PRM-BUF-001")
    );

    // A unit the project does not have is the one hard failure.
    let (status, _, stderr) = raw(
        &root,
        assert_cmd::cargo::cargo_bin!("ndf"),
        &[
            "diagram",
            file.to_str().unwrap(),
            "--format",
            "graph",
            "--workflow",
            "NOPE",
        ],
        "",
    );
    assert_eq!(status, 2);
    assert!(
        stderr.contains("no document or clause named NOPE"),
        "{stderr}"
    );
}

/// One sidecar request, its parsed response.
fn sidecar(root: &Path, request: Value) -> Value {
    let (status, stdout, stderr) = raw(
        root,
        assert_cmd::cargo::cargo_bin!("ndf-sidecar"),
        &[],
        &format!("{request}\n"),
    );
    assert_eq!(status, 0, "{stderr}");
    serde_json::from_str(stdout.trim()).unwrap()
}

#[test]
fn sidecar_mutations_round_trip_on_a_copy_of_the_fixture() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let source = repository().join("tests/fixtures/diagram/project");
    fs::create_dir_all(root.join("docs")).unwrap();
    for name in [
        "ndf.yaml",
        "ndf.lock",
        "docs/forwarding.md",
        "docs/options.md",
    ] {
        fs::copy(source.join(name), root.join(name)).unwrap();
    }
    let file = root.join("docs/forwarding.md");
    let file_text = file.to_str().unwrap();
    let original = fs::read_to_string(&file).unwrap();
    let request = |op: &str, args: Value| serde_json::json!({ "file": file_text, "op": format!("ndf.{op}"), "args": args });

    // The listings the palette asks for.
    let names = sidecar(
        root,
        request(
            "listInstanceNames",
            serde_json::json!({ "workflow": "DOC-FORWARDING" }),
        ),
    );
    assert_eq!(names["diagnostic"]["names"][0], "Forwarding intent");
    let types = sidecar(root, request("listTaskTypes", serde_json::json!({})));
    assert_eq!(types["diagnostic"]["types"].as_array().unwrap().len(), 13);
    let instances = sidecar(
        root,
        request("listWorkflowInstances", serde_json::json!({})),
    );
    assert_eq!(
        instances["diagnostic"]["candidates"][0]["name"],
        "DOC-FORWARDING"
    );

    // A clause: the next id of the prefix the document uses, tbd and draft.
    let created = sidecar(
        root,
        request(
            "createNode",
            serde_json::json!({
                "workflow": "DOC-FORWARDING", "type": "requirement", "name": "Admission latency", "params": { "refinement": "L1" }
            }),
        ),
    );
    assert_eq!(created["status"], "ok", "{created}");
    assert_eq!(created["diagnostic"]["id"], "FWD-ADM-003");
    assert_eq!(created["revision"].as_str().unwrap().len(), 64);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.ends_with(
        "## Admission latency {#FWD-ADM-003}\n<!-- ndf: kind=requirement modality=tbd refinement=L1 status=draft -->\n\n"
    ), "{text}");

    // Edges: by title, the role named; the default role when none is.
    let connected = sidecar(
        root,
        request(
            "connect",
            serde_json::json!({
                "workflow": "DOC-FORWARDING",
                "from_port": { "type": "actor", "actor": "Admission latency", "port": "out" },
                "to_port": { "type": "actor", "actor": "Forwarding intent", "port": "in" },
                "role": "refines"
            }),
        ),
    );
    assert_eq!(connected["status"], "ok", "{connected}");
    assert_eq!(connected["diagnostic"]["target"], "FWD-ADM-000");
    let by_default = sidecar(
        root,
        request(
            "connect",
            serde_json::json!({
                "from_port": "Admission latency.out", "to_port": "Admission buffer depth.in"
            }),
        ),
    );
    assert_eq!(by_default["diagnostic"]["role"], "references");
    assert_eq!(by_default["diagnostic"]["target"], "PRM-BUF-001");
    let twice = sidecar(
        root,
        request(
            "connect",
            serde_json::json!({
                "from_port": "FWD-ADM-003.out", "to_port": "FWD-ADM-000.in", "role": "refines"
            }),
        ),
    );
    assert_eq!(twice["diagnostic"]["code"], "edge_exists");

    // Drawn as a document's diagram draws it, from the intent to the detail:
    // the detail declares it. A verification from its clause to its test.
    let verified = sidecar(
        root,
        request(
            "connect",
            serde_json::json!({
                "from_port": "FWD-ADM-002.out", "to_port": "VER-ADM-001.in", "role": "verifies"
            }),
        ),
    );
    assert_eq!(verified["status"], "ok", "{verified}");
    assert_eq!(verified["diagnostic"]["source"], "VER-ADM-001");
    assert_eq!(verified["diagnostic"]["target"], "FWD-ADM-002");
    // Removed the way it is drawn too.
    let unverified = sidecar(
        root,
        request(
            "deleteEdge",
            serde_json::json!({
                "from_expr": "FWD-ADM-002.out", "to_expr": "VER-ADM-001.in", "role": "verifies"
            }),
        ),
    );
    assert_eq!(unverified["status"], "ok", "{unverified}");
    assert_eq!(unverified["diagnostic"]["source"], "VER-ADM-001");
    // A detail written in another document declares it there, not here.
    let elsewhere = sidecar(
        root,
        request(
            "connect",
            serde_json::json!({
                "from_port": "FWD-ADM-003.out", "to_port": "PRM-BUF-001.in", "role": "refines"
            }),
        ),
    );
    assert_eq!(
        elsewhere["diagnostic"]["code"], "declared_elsewhere",
        "{elsewhere}"
    );

    // A field; a value the parser refuses leaves the file as it was.
    let set = sidecar(
        root,
        request(
            "updateNodeParameter",
            serde_json::json!({
                "entity": "Admission latency", "parameterName": "modality", "newValue": "must"
            }),
        ),
    );
    assert_eq!(set["status"], "ok", "{set}");
    let before_refusal = fs::read_to_string(&file).unwrap();
    let refused = sidecar(
        root,
        request(
            "updateNodeParameter",
            serde_json::json!({
                "entity": "Admission latency", "parameterName": "kind", "newValue": "bogus"
            }),
        ),
    );
    assert_eq!(refused["status"], "error");
    assert_eq!(refused["diagnostic"]["code"], "invalid_result");
    assert_eq!(fs::read_to_string(&file).unwrap(), before_refusal);
    assert!(before_refusal.contains(
        "<!-- ndf: kind=requirement modality=must references=PRM-BUF-001 refinement=L1 refines=FWD-ADM-000 status=draft -->"
    ), "{before_refusal}");

    // A title; the id never changes.
    let renamed = sidecar(
        root,
        request(
            "renameNode",
            serde_json::json!({
                "old": "Admission latency", "new": "Admission latency bound"
            }),
        ),
    );
    assert_eq!(renamed["diagnostic"]["id"], "FWD-ADM-003");
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("## Admission latency bound {#FWD-ADM-003}")
    );

    // A clause with dependents stays; the edges go first, by name or by id,
    // the dangling one too.
    let held = sidecar(
        root,
        request(
            "deleteNode",
            serde_json::json!({ "name": "Forwarding intent" }),
        ),
    );
    assert_eq!(held["diagnostic"]["code"], "has_dependents");
    assert_eq!(
        held["diagnostic"]["dependents"],
        serde_json::json!(["FWD-ADM-001 (refines)", "FWD-ADM-003 (refines)"])
    );
    let removed = sidecar(
        root,
        request(
            "deleteEdge",
            serde_json::json!({
                "from_expr": "Admission latency bound.out", "to_expr": "Forwarding intent.in", "role": "refines"
            }),
        ),
    );
    assert_eq!(removed["status"], "ok", "{removed}");
    let dangling = sidecar(
        root,
        request(
            "deleteEdge",
            serde_json::json!({
                "from_expr": "Admission under pressure.out", "to_expr": "MISSING-001.in"
            }),
        ),
    );
    assert_eq!(dangling["status"], "ok", "{dangling}");
    assert!(
        !fs::read_to_string(&file)
            .unwrap()
            .contains("depends-on=MISSING-001")
    );
    let missing = sidecar(
        root,
        request(
            "deleteEdge",
            serde_json::json!({
                "from_expr": "Admission under pressure.out", "to_expr": "MISSING-001.in"
            }),
        ),
    );
    assert_eq!(missing["diagnostic"]["code"], "edge_not_found");

    // A stale revision is refused; the right one goes through.
    let stale = sidecar(
        root,
        request(
            "deleteNode",
            serde_json::json!({ "name": "FWD-ADM-003", "expectedRevision": "0000" }),
        ),
    );
    assert_eq!(
        stale["diagnostic"]["code"],
        "concurrent_source_modification"
    );
    assert_eq!(stale["diagnostic"]["expectedRevision"], "0000");
    let revision = stale["revision"].as_str().unwrap().to_owned();
    let deleted = sidecar(
        root,
        request(
            "deleteNode",
            serde_json::json!({ "name": "FWD-ADM-003", "expectedRevision": revision }),
        ),
    );
    assert_eq!(deleted["status"], "ok", "{deleted}");
    let unknown = sidecar(
        root,
        request("deleteNode", serde_json::json!({ "name": "Nobody" })),
    );
    assert_eq!(unknown["diagnostic"]["code"], "node_not_found");

    // What is left is the original with the dangling edge gone, and the
    // project checks clean: the clause that was added and removed left no
    // trace. The lines an edit touched are in the canonical order it writes:
    // the dangling edge's and the test's, whose verification came and went.
    let final_text = fs::read_to_string(&file).unwrap();
    let expected: String = original
        .split_inclusive('\n')
        .map(|line| {
            if !line.contains("depends-on=MISSING-001") && !line.contains("verifies=FWD-ADM-001") {
                return line.to_owned();
            }
            let inner = line
                .trim()
                .trim_start_matches("<!-- ndf:")
                .trim_end_matches("-->");
            let mut tokens: Vec<&str> = inner
                .split_whitespace()
                .filter(|token| *token != "depends-on=MISSING-001")
                .collect();
            tokens.sort_unstable();
            format!("<!-- ndf: {} -->\n", tokens.join(" "))
        })
        .collect();
    assert_eq!(final_text, expected);
    let (status, payload) = ndf(root, &["check", "--root", root.to_str().unwrap()]);
    assert_eq!(status, 0, "{payload}");
}

#[test]
fn discover_pto_tests_adds_test_files_only_when_asked() {
    let root = repository().join("tests/fixtures/pto-asl-tests");
    let output = tempfile::tempdir().unwrap();

    let (status, declared) = ndf(&root, &["check", "--root", "."]);
    assert_envelope(status, &declared, "check");
    let (status, discovered) = ndf(&root, &["check", "--root", ".", "--discover", "pto-tests"]);
    assert_envelope(status, &discovered, "check");
    assert_eq!(
        discovered["data"]["node_count"].as_u64().unwrap(),
        declared["data"]["node_count"].as_u64().unwrap() + 2
    );

    let index = output.path().join("graph.sqlite");
    let (status, build) = ndf(
        &root,
        &[
            "build",
            "--root",
            ".",
            "--output",
            index.to_str().unwrap(),
            "--discover",
            "pto-tests",
        ],
    );
    assert_envelope(status, &build, "build");
    let (status, tests) = ndf(
        &root,
        &[
            "query",
            "--index",
            index.to_str().unwrap(),
            "--expression",
            "kind=test and attributes.test_kind=execution",
        ],
    );
    assert_envelope(status, &tests, "query");
    let ids = tests["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["ndf://pto-spec/PTO-AVS-TILE-WIDGET-EXEC-001"]);

    let diagram = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
        .args([
            "diagram",
            "ndf.yaml",
            "--format",
            "graph",
            "--discover",
            "pto-tests",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(diagram.status.success());
    let unknown = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
        .args(["check", "--root", ".", "--discover", "everything"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(!unknown.status.success(), "an unknown source is refused");
}

#[test]
fn report_coverage_takes_a_population_and_adds_evidence_only_when_asked() {
    let root = repository().join("tests/fixtures/pto-asl-tests");
    let output = tempfile::tempdir().unwrap();
    let index = output.path().join("graph.sqlite");
    let index = index.to_str().unwrap();
    let (status, build) = ndf(
        &root,
        &[
            "build",
            "--root",
            ".",
            "--output",
            index,
            "--discover",
            "pto-tests",
        ],
    );
    assert_envelope(status, &build, "build");

    let (status, plain) = ndf(&root, &["report", "coverage", "--index", index]);
    assert_envelope(status, &plain, "report coverage");
    let keys = |answer: &Value| {
        answer["data"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&plain), ["open_items", "tbd", "unverified"]);

    let policy = output.path().join("ndf.yaml");
    fs::write(
        &policy,
        fs::read_to_string(root.join("ndf.yaml")).unwrap().replace(
            "policies: {}",
            "policies:\n  coverage:\n    population:\n      - kind=requirement and refinement=L1",
        ),
    )
    .unwrap();
    let policy = policy.to_str().unwrap();
    let (status, evidence) = ndf(
        &root,
        &[
            "report",
            "coverage",
            "--index",
            index,
            "--manifest",
            policy,
            "--evidence",
        ],
    );
    assert_envelope(status, &evidence, "report coverage");
    assert_eq!(
        keys(&evidence),
        [
            "open_items",
            "population",
            "tbd",
            "unverified",
            "verified_by"
        ]
    );
    assert_eq!(
        evidence["data"]["population"],
        json!(["ndf://pto-spec/PTO-TILE-WIDGET-CONTRACT-001"])
    );
    assert_eq!(evidence["data"]["unverified"], json!([]));
    assert_eq!(
        evidence["data"]["verified_by"],
        json!({"ndf://pto-spec/PTO-TILE-WIDGET-CONTRACT-001": [
            {"by": "ndf://pto-spec/PTO-AVS-TILE-WIDGET-EXEC-001", "kind": "execution"}
        ]})
    );

    // A manifest named relative to the working directory.
    let (status, relative) = ndf(
        output.path(),
        &[
            "report",
            "coverage",
            "--index",
            index,
            "--manifest",
            "ndf.yaml",
            "--evidence",
        ],
    );
    assert_envelope(status, &relative, "report coverage");
    assert_eq!(relative["data"], evidence["data"]);

    let (status, named) = ndf(
        &root,
        &[
            "report",
            "coverage",
            "--index",
            index,
            "--policy",
            "pto-executable",
            "--evidence",
        ],
    );
    assert_envelope(status, &named, "report coverage");
    assert_eq!(named["data"]["population"], json!([]));

    let both = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
        .args([
            "report",
            "coverage",
            "--index",
            index,
            "--manifest",
            policy,
            "--policy",
            "pto-executable",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(
        !both.status.success(),
        "a manifest and a named policy conflict"
    );

    let invalid = output.path().join("invalid.yaml");
    fs::write(
        &invalid,
        fs::read_to_string(root.join("ndf.yaml")).unwrap().replace(
            "policies: {}",
            "policies:\n  coverage:\n    population: [colour=red]",
        ),
    )
    .unwrap();
    let (status, refused) = ndf(
        &root,
        &[
            "report",
            "coverage",
            "--index",
            index,
            "--manifest",
            invalid.to_str().unwrap(),
        ],
    );
    assert_ne!(status, 0);
    assert_eq!(refused["ok"], false);
}

#[test]
fn discover_pto_adrs_adds_decisions_with_both_switches() {
    let root = repository().join("tests/fixtures/pto-asl-diagram");
    let output = tempfile::tempdir().unwrap();
    let count = |answer: &Value, field: &str| answer["data"][field].as_u64().unwrap();

    let (status, declared) = ndf(&root, &["check", "--root", "."]);
    assert_envelope(status, &declared, "check");
    let (status, adrs) = ndf(&root, &["check", "--root", ".", "--discover", "pto-adrs"]);
    assert_envelope(status, &adrs, "check");
    assert_eq!(
        count(&adrs, "node_count"),
        count(&declared, "node_count") + 3
    );
    assert_eq!(
        count(&adrs, "edge_count"),
        count(&declared, "edge_count") + 6
    );
    // The draft names a unit the project does not have: a warning, not a failure.
    assert_eq!(adrs["ok"], true);
    let codes: Vec<_> = adrs["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic["code"].as_str().unwrap(),
                diagnostic["severity"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(codes, [("NDF-ADR-002", "warning")]);

    let index = output.path().join("graph.sqlite");
    let (status, build) = ndf(
        &root,
        &[
            "build",
            "--root",
            ".",
            "--output",
            index.to_str().unwrap(),
            "--discover",
            "pto-tests",
            "--discover",
            "pto-adrs",
        ],
    );
    assert_envelope(status, &build, "build");
    assert_eq!(
        count(&build, "node_count"),
        count(&declared, "node_count") + 4 + 3
    );
    let (status, accepted) = ndf(
        &root,
        &[
            "query",
            "--index",
            index.to_str().unwrap(),
            "--expression",
            "kind=decision and status=active",
        ],
    );
    assert_envelope(status, &accepted, "query");
    let ids: Vec<_> = accepted["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["ndf://pto-spec/ADR-TILE-0002"]);
    let (status, trace) = ndf(
        &root,
        &[
            "trace",
            "ADR-TILE-0002",
            "--edge",
            "supersedes",
            "--index",
            index.to_str().unwrap(),
        ],
    );
    assert_envelope(status, &trace, "trace");
    assert!(trace.to_string().contains("ADR-TILE-0001"), "{trace}");
}

#[test]
fn diagram_groups_by_an_attribute_and_refuses_a_malformed_group() {
    let root = repository().join("tests/fixtures/pto-asl-diagram");
    let (status, document) = ndf(
        &root,
        &["diagram", "asl/widget.asl", "--group", "attribute:surface"],
    );
    assert_envelope(status, &document, "diagram");
    let labels: Vec<_> = document["data"]["graph"]["subgraphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| scope["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["tile"]);

    let output = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
        .args(["diagram", "asl/widget.asl", "--group", "attribute:"])
        .current_dir(&root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("attribute:<key>"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A Git repository at `root` with a committer, for the revision tests.
fn repository_at(root: &Path) {
    fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.email", "ndf@example.invalid"]);
    git(root, &["config", "user.name", "NDF Test"]);
}

fn build_data(cwd: &Path, arguments: &[&str]) -> Value {
    let (status, payload) = ndf(cwd, arguments);
    assert_envelope(status, &payload, "build");
    assert_eq!(payload["ok"], true, "{payload}");
    payload["data"].clone()
}

#[test]
fn build_at_a_revision_is_the_build_of_that_commit_and_leaves_the_work_tree_alone() {
    let directory = tempfile::tempdir().unwrap();
    let work = directory.path().join("repository");
    // The project is a subdirectory of its repository.
    let project = work.join("spec");
    repository_at(&work);
    fs::create_dir_all(project.join("docs")).unwrap();
    let pipeline = project.join("docs/pipeline.md");
    fs::write(
        &pipeline,
        r#"---
doc_id: DOC-PIPE
status: active
authority: normative
owner: architecture
---

# Pipeline

## Issue width {#PIPE-001}
<!-- ndf: kind=requirement modality=must refinement=L1 domain=core status=active -->

The core MUST issue no more than two instructions per cycle.

## Retire order {#PIPE-002}
<!-- ndf: kind=requirement modality=must refinement=L1 domain=core status=active -->

The core MUST retire instructions in program order.
"#,
    )
    .unwrap();
    fs::write(
        project.join("ndf.yaml"),
        "format_version: '0.2'\nproject: fixture\nroots: ['docs/**/*.md']\nid_prefixes: [DOC, PIPE]\ndomains: [core]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        project.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    git(&work, &["add", "spec"]);
    git(&work, &["commit", "-qm", "first"]);
    let first = git(&work, &["rev-parse", "HEAD"]);
    let root = project.to_string_lossy().into_owned();
    let output = |name: &str| directory.path().join(name).to_string_lossy().into_owned();
    let checkout = build_data(
        &project,
        &[
            "build",
            "--root",
            &root,
            "--output",
            &output("checkout.sqlite"),
        ],
    );

    // A second commit changes one clause's text, and the work tree another.
    let text = fs::read_to_string(&pipeline).unwrap();
    let edited = text.replacen("MUST", "MUST NOT", 1);
    assert_ne!(edited, text);
    fs::write(&pipeline, &edited).unwrap();
    git(&work, &["commit", "-qam", "second"]);
    let second = git(&work, &["rev-parse", "HEAD"]);
    let uncommitted = format!("{edited}\nAn uncommitted note.\n");
    fs::write(&pipeline, &uncommitted).unwrap();
    let status = git(&work, &["status", "--porcelain"]);

    let at_first = build_data(
        &project,
        &[
            "build",
            "--root",
            &root,
            "--revision",
            "HEAD~1",
            "--output",
            &output("first.sqlite"),
        ],
    );
    let at_second = build_data(
        &project,
        &[
            "build",
            "--root",
            &root,
            "--revision",
            "HEAD",
            "--output",
            &output("second.sqlite"),
        ],
    );

    // The build of a commit is the build of a clean checkout of it, hash and
    // all, and says which commit it was.
    assert_eq!(at_first["revision"], first);
    assert_eq!(at_second["revision"], second);
    assert_eq!(at_first["semantic_hash"], checkout["semantic_hash"]);
    assert_eq!(at_first["node_count"], checkout["node_count"]);
    assert!(checkout.get("revision").is_none());
    // Two revisions diff as the clause that changed between them.
    let (_, diff) = ndf(
        &project,
        &["diff", &output("first.sqlite"), &output("second.sqlite")],
    );
    assert_eq!(
        diff["data"]["modified"].as_array().unwrap().len(),
        1,
        "{diff}"
    );
    assert_eq!(diff["data"]["added"], json!([]));
    // Nothing in the repository moved: not HEAD, not the index, not the
    // uncommitted change.
    assert_eq!(git(&work, &["rev-parse", "HEAD~1"]), first);
    assert_eq!(git(&work, &["status", "--porcelain"]), status);
    assert_eq!(fs::read_to_string(&pipeline).unwrap(), uncommitted);
}

#[test]
fn build_at_a_revision_reads_a_graph_dependency_at_its_locked_commit_and_skips_a_tool() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // The consumer conforms to TLOAD in the dependency's locked commit and
    // also declares a tool-only dependency that is not checked out.
    cross_project_fixture(root, "PTO-INST-TILE-TLOAD");
    let manifest = fs::read_to_string(root.join("ndf.yaml")).unwrap();
    fs::write(
        root.join("ndf.yaml"),
        format!("{manifest}  tool:\n    path: tools/tool\n    graph: false\n"),
    )
    .unwrap();
    let lock = fs::read_to_string(root.join("ndf.lock")).unwrap();
    fs::write(
        root.join("ndf.lock"),
        format!(
            "{lock}  tool:\n    uri: https://example.invalid/tool.git\n    revision: {}\n    path: tools/tool\n",
            "0123456789abcdef".repeat(3)[..40].to_owned()
        ),
    )
    .unwrap();
    repository_at(root);
    git(root, &["add", "docs", "ndf.yaml", "ndf.lock"]);
    git(root, &["commit", "-qm", "consumer"]);
    // The dependency's checkout moves past the locked commit and drops TLOAD.
    let dependency = root.join("deps/pto-spec");
    fs::write(
        dependency.join("asl/contracts.asl"),
        "// NDF-BEGIN: PTO-CONTRACT-001\n// ndf: kind=contract level=L1 layer=architecture status=accepted\n// The released architecture contract is authoritative.\n// NDF-END: PTO-CONTRACT-001\n",
    )
    .unwrap();
    git(&dependency, &["commit", "-qam", "drop TLOAD"]);
    let root_argument = root.to_string_lossy().into_owned();
    let output = root.join("graph.sqlite").to_string_lossy().into_owned();

    // The work tree cannot be built: the dependency is not at its lock.
    let (_, payload) = ndf(
        root,
        &["build", "--root", &root_argument, "--output", &output],
    );
    assert_eq!(payload["ok"], false);
    assert!(
        payload["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("NDF-DEP-003"),
        "{payload}"
    );
    // The commit can: TLOAD is read from the locked commit's objects, the
    // tool is not looked for.
    let data = build_data(
        root,
        &[
            "build",
            "--root",
            &root_argument,
            "--revision",
            "HEAD",
            "--output",
            &output,
        ],
    );
    assert_eq!(data["node_count"], 2, "{data}");
}

#[test]
fn build_at_a_revision_refuses_what_is_not_one() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("repository");
    repository_at(&root);
    fs::write(root.join("README.md"), "Before the project.\n").unwrap();
    git(&root, &["add", "README.md"]);
    git(&root, &["commit", "-qm", "before"]);
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: fixture\nroots: []\nid_prefixes: [REQ]\ndomains: []\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    git(&root, &["add", "ndf.yaml", "ndf.lock"]);
    git(&root, &["commit", "-qm", "project"]);
    let outside = directory.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::copy(root.join("ndf.yaml"), outside.join("ndf.yaml")).unwrap();
    fs::copy(root.join("ndf.lock"), outside.join("ndf.lock")).unwrap();
    let output = directory
        .path()
        .join("graph.sqlite")
        .to_string_lossy()
        .into_owned();

    for (project, revision, code) in [
        (&root, "no-such-revision", "NDF-REV-001"),
        (&root, "--help", "NDF-REV-001"),
        (&root, "HEAD~1", "NDF-REV-002"),
        (&outside, "HEAD", "NDF-REV-001"),
    ] {
        let project_argument = project.to_string_lossy().into_owned();
        let (_, payload) = ndf(
            project,
            &[
                "build",
                "--root",
                &project_argument,
                &format!("--revision={revision}"),
                "--output",
                &output,
            ],
        );
        assert_eq!(payload["ok"], false, "{revision}: {payload}");
        assert!(
            payload["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .starts_with(code),
            "{revision}: {payload}"
        );
    }
}

#[test]
fn diff_of_two_revisions_sees_a_units_code_change_and_not_its_reformatting() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("spec");
    repository_at(&root);
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: pto-spec\nroots: ['*.asl']\nid_prefixes: [PTO]\ndomains: [architecture, state]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    let unit = root.join("counter.asl");
    let first = "// PTO-UNIT: {\"id\":\"PTO-ARCH-COUNTER\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\n// The counter's next value.\npure func CounterNext(value: integer) => integer\nbegin\n    return value + 1;\nend;\n";
    let revisions = [
        first.to_owned(),
        // The code changes.
        first.replace("value + 1", "value + 2"),
        // Only a comment and the layout change.
        first
            .replace("value + 1", "value + 2")
            .replace("The counter's next value.", "The next value, two on.")
            .replace("=> integer\nbegin", "\n    => integer\nbegin"),
    ];
    for (number, text) in revisions.iter().enumerate() {
        fs::write(&unit, text).unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", &format!("revision {number}")]);
    }
    let root_argument = root.to_string_lossy().into_owned();
    let index = |revision: &str| {
        let output = directory
            .path()
            .join(format!("{}.sqlite", revision.replace('~', "-")))
            .to_string_lossy()
            .into_owned();
        build_data(
            &root,
            &[
                "build",
                "--root",
                &root_argument,
                "--revision",
                revision,
                "--output",
                &output,
            ],
        );
        output
    };
    let (first, second, third) = (index("HEAD~2"), index("HEAD~1"), index("HEAD"));
    let changes = |before: &str, after: &str| {
        let (status, payload) = ndf(&root, &["diff", before, after]);
        assert_eq!(status, 0, "{payload}");
        payload["data"].clone()
    };

    let code = changes(&first, &second);
    assert_eq!(code["modified"], json!(["ndf://pto-spec/PTO-ARCH-COUNTER"]));
    assert_eq!(code["added"], json!([]));
    let layout = changes(&second, &third);
    for field in ["added", "removed", "modified", "moved", "superseded"] {
        assert_eq!(layout[field], json!([]), "{field}: {layout}");
    }
}

#[test]
fn diagram_since_an_earlier_revision_marks_what_the_work_tree_changed() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("spec");
    repository_at(&root);
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: pto-spec\nroots: ['*.asl']\nid_prefixes: [PTO]\ndomains: [architecture, state]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    let unit = root.join("counter.asl");
    let text = "// PTO-UNIT: {\"id\":\"PTO-ARCH-COUNTER\",\"surface\":\"arch\",\"classification\":[\"test\"],\"depends_on\":[]}\npure func CounterNext(value: integer) => integer\nbegin\n    return value + 1;\nend;\n";
    fs::write(&unit, text).unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "counter"]);
    let root_argument = root.to_string_lossy().into_owned();
    let before = directory
        .path()
        .join("before.sqlite")
        .to_string_lossy()
        .into_owned();
    build_data(
        &root,
        &[
            "build",
            "--root",
            &root_argument,
            "--revision",
            "HEAD",
            "--output",
            &before,
        ],
    );
    // The work tree changes the unit's code, uncommitted.
    fs::write(&unit, text.replace("value + 1", "value + 2")).unwrap();

    let graph = |arguments: &[&str]| {
        let output = Command::new(assert_cmd::cargo::cargo_bin!("ndf"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let (status, stdout, stderr) = graph(&[
        "diagram",
        "counter.asl",
        "--format",
        "graph",
        "--since",
        &before,
        "--since-label",
        "HEAD",
    ]);
    assert_eq!(status, Some(0), "{stderr}");
    let document: Value = serde_json::from_str(&stdout).unwrap();
    let unit_node = document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "node:scope:root:PTO-ARCH-COUNTER")
        .unwrap();
    assert!(
        unit_node["meta"]["badges"]
            .as_array()
            .unwrap()
            .contains(&json!({ "text": "modified", "tone": "warning" })),
        "{unit_node}"
    );
    assert_eq!(
        document["graph"]["meta"]["facts"],
        json!([{ "label": "Since HEAD", "value": "1 modified" }])
    );

    // A missing index is an error, not a diagram without its marks; a label
    // needs an index.
    let (status, _, stderr) = graph(&[
        "diagram",
        "counter.asl",
        "--format",
        "graph",
        "--since",
        "missing.sqlite",
    ]);
    assert_eq!(status, Some(2));
    assert!(stderr.contains("no index at missing.sqlite"), "{stderr}");
    let (status, _, stderr) = graph(&["diagram", "counter.asl", "--since-label", "v1"]);
    assert_eq!(status, Some(2));
    assert!(stderr.contains("--since"), "{stderr}");
}

#[test]
fn sidecar_takes_a_relative_file_and_refuses_a_missing_value_or_an_ambiguous_deletion() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(
        root.join("ndf.yaml"),
        "format_version: '0.2'\nproject: demo\nroots: ['docs/*.md']\nid_prefixes: [D]\ndomains: [core]\npolicies: {}\ndependencies: {}\n",
    )
    .unwrap();
    fs::write(
        root.join("ndf.lock"),
        "format_version: '0.1'\ndependencies: {}\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    let file = root.join("docs/a.md");
    let original = "---\ndoc_id: DOC-A\nstatus: draft\nauthority: normative\nowner: core\n---\n\n# A\n\n## Ordering {#D-001}\n<!-- ndf: kind=requirement modality=must refinement=L1 domain=core status=draft depends-on=D-002 -->\n\nReads and writes MUST be ordered.\n\n## Ordering buffer {#D-002}\n<!-- ndf: kind=requirement modality=must refinement=L2 domain=core status=draft refines=D-001 -->\n\nA buffer MUST order them.\n";
    fs::write(&file, original).unwrap();
    // Relative to the sidecar's working directory, the project root.
    let request = |op: &str, args: Value| serde_json::json!({ "file": "docs/a.md", "op": format!("ndf.{op}"), "args": args });

    let exported = sidecar(root, request("exportGraph", serde_json::json!({})));
    assert_eq!(exported["status"], "ok", "{exported}");

    // A value that is missing, or none a field holds, is refused; a number
    // is written as text.
    for args in [
        serde_json::json!({ "entity": "D-001", "parameterName": "refinement" }),
        serde_json::json!({ "entity": "D-001", "parameterName": "refinement", "newValue": null }),
    ] {
        let refused = sidecar(root, request("updateNodeParameter", args));
        assert_eq!(refused["diagnostic"]["code"], "parse_error", "{refused}");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), original);

    // The refinement is drawn from D-001 to D-002, and D-001 also depends
    // on D-002: a deletion that names no role takes neither.
    let cut = serde_json::json!({ "from_expr": "D-001", "to_expr": "D-002" });
    let refused = sidecar(root, request("deleteEdge", cut.clone()));
    assert_eq!(refused["diagnostic"]["code"], "ambiguous_edge", "{refused}");
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    let mut named = cut;
    named["role"] = Value::from("refines");
    let deleted = sidecar(root, request("deleteEdge", named));
    assert_eq!(deleted["status"], "ok", "{deleted}");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("status=draft depends-on=D-002 -->"), "{text}");
    assert!(!text.contains("refines=D-001"), "{text}");
}
