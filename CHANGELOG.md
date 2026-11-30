# Changelog

All notable changes to NDF are documented here.

## Unreleased

### Added

- PTO-SPEC's tests and decisions, read on request. `--discover pto-tests` on
  `ndf build`, `ndf check` and `ndf diagram` reads the AVS test records
  (`tests/asl/**/*.asl` with a `// PTO-TEST:` record) as `test` nodes with a
  `verifies` edge to each identity they name; a `PTO-UNIT` in a test file is
  its scaffolding (`NDF-ASL-010` for a malformed record). `--discover pto-adrs`
  reads the architecture decision records (`docs/status/decisions/ADR-*.md`,
  JSON front matter only) through a `pto-adr` adapter as `decision` nodes with
  `affects` and `supersedes` edges (`NDF-ADR-001`, `NDF-ADR-002`). Without the
  flags a build reads exactly the declared roots. `ndf report coverage` takes
  `--manifest` (the project's `policies.coverage.population`, a list of query
  expressions), `--policy pto-executable` (instructions and models) and
  `--evidence` (`population` and `verified_by`); without them the report is
  unchanged. `ndf diagram` folds a PTO test or ADR that only points at a
  document's clauses into them (`5 tests`, `2 ADRs`, with `Verified by` and
  `Decided by` facts), stops a trace at them, keeps their files out of the
  overview and outline, and offers the `affects` view in a project with ADRs.
  `--group attribute:<key>` groups clauses by an attribute's value.
  `ndf build --revision REV` builds the project as it was at a Git revision,
  read from the repository's objects without touching its index or work tree;
  graph dependencies are read at their locked commits from their checkouts'
  objects, tool-only dependencies are not verified (`NDF-REV-001` to
  `NDF-REV-003`).
- A PTO ASL unit carries `asl_digest`, a SHA-256 of its file's ASL code and
  machine records with comments, layout and the `PTO-REVIEW` record left out
  (units of one file share it), and `ndf diff` reports a unit whose
  fingerprint changed as modified. PTO release
  impact ignores it. The PTO adapter's golden outputs gain the attribute and
  nothing else. To compare a binary from before it with
  `scripts/check-markdown-parity`, pass
  `--allow scripts/parity-allow-asl-digest.txt`.
- An index built with `--revision` or `--discover` records nothing of how it
  was built, so it cannot be told from a release build by reading it: keep it
  out of release inputs.
- `ndf diagram --since INDEX [--since-label TEXT]` marks what changed since an
  earlier index (`ndf diff`'s rules): a badge and a fact on each changed clause,
  a count on each document of the overview, totals and removed clauses in the
  view's facts. Without the flag the diagram is unchanged.
  `scripts/check-markdown-parity` compares two `ndf` binaries on Markdown
  projects byte for byte.
- `ndf diagram` emits one document as a diagram graph document (`--format
  graph` for a diagram consumer, `--format json` for the envelope, `--group
  refinement|domain` for one container per layer or domain), with header
  badges for modality, layer and a non-active status and a facts list per
  clause; the `ndf-sidecar` binary answers a diagram platform's
  `getCapabilities` and `exportGraph` operations over the sidecar protocol.
  `--workflow NAME` names the unit (the project, a document by id or title, a
  clause by id) and `--view TYPE` draws its trace along one edge type through
  the whole project; `ndf diagram ndf.yaml` is the project overview, one node
  per document with the edges between documents added up. Every document
  carries the project outline (`hierarchy`) and its views (`meta.views`); a
  clause outside the document drills into the document that holds it, a
  target in a locked graph dependency is drawn with its source in that
  checkout. A project without dependencies is drawn without an `ndf.lock`.
  A file without a `document` node is named by its stem, or by its path when
  another document, or the project, has that name.
  `ndf-sidecar` edits documents: `createNode`, `renameNode`, `deleteNode`,
  `connect`, `deleteEdge` and `updateNodeParameter`, each computed on the text,
  re-parsed before it is written and refused when the result parses worse,
  with `expectedRevision` conflicts; its capabilities list the edge types as
  `edgeRoles`. `ndf_compiler::edit` holds the text operations and
  `markdown::parse_markdown_text` parses a document from text.
- Standalone Rust 1.94.0 knowledge compiler and versioned JSON CLI.
- Canonical graph IR 0.1 with project-scoped `ndf://` identities.
- Strict Markdown, PTO ASL, repository, test, and evidence adapters.
- Deterministic SQLite schema v1 with semantic build hashes and provenance.
- JSON workflows for build, check, show, trace, coverage, dependency reports,
  semantic diff, export, ID allocation, and safe fixes.
- Exact dependency locking and no-regression diagnostic baselines.
- Read-only graph dependencies plus `conforms-to` and expected-absent `tracks`
  relationships for cross-project contracts.
- Stable PTO instruction identities with indexed encoding, semantics, legality,
  fault, completion, architectural-state, and memory-ordering facets.
- Typed PTO ASL unit provenance, synthetic decoder, and architecture-state
  nodes with complete-project dependency, owner, member, duplicate, and cycle
  validation through diagnostics `NDF-ASL-006` to `NDF-ASL-009`.
- Indexed attribute queries through `ndf query`, including
  `attributes.pto_entity=state`.
- Deterministic PTO release impact analysis and the `ndf impact pto-release`
  command, including complete conformance/watch inventories and transitive
  consumer impact, state-semantic breakage, state-owner moves, and state
  closure expansion review.
- Cross-project diagnostics `NDF-XREF-001` through `NDF-XREF-004` and PTO
  instruction identity collision diagnostic `NDF-ASL-005`.

### Changed

- Replaced the pre-release Python prototype with a Rust-only workspace; Python
  remains available only in Git history as migration evidence.
- NDF format 0.2 separates `kind`, `modality`, `refinement`, `domain`, and
  `status`.
- SQLite is defined as derived, disposable state rather than an authored
  authority.
- Dependency graphs remain separate namespaces and are never merged into a
  consumer index; every graph dependency is loaded only from an exact, clean
  Git revision.

### Compatibility

- DavinciOO format 0.1 metadata is accepted through a diagnostic migration
  adapter.
- PTO-SPEC ASL retains architecture authority and is normalized through the
  PTO adapter.
- NDF has no supported Python package, import API, or PyO3 compatibility layer.
- Format, IR, JSON output, CLI, and plugin surfaces remain experimental.
- This release does not change format 0.2, canonical IR 0.1, JSON envelope
  schema 0.1, SQLite schema v1, or the independently versioned plugin API.
