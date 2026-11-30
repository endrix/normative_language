# NDF

NDF is an experimental knowledge compiler for normative engineering documents.
Markdown, ASL, source, test, and evidence files remain Git-tracked sources of
truth; generated indexes are disposable query artifacts.

## Development

NDF requires Rust 1.94.0. The repository is a locked Cargo workspace:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features --locked
cargo build --workspace --release --locked
```

Print the independently versioned public surfaces with:

```bash
scripts/ndf --machine-version
```

`ndf-core` owns canonical identities, graph types, and public version constants.
`ndf-compiler` owns adapters, validation, SQLite materialization, and graph
workflows. `ndf-cli` is the only supported automation interface. NDF ships no
Python package or Python bindings; downstream tools invoke the versioned JSON
CLI from an exact Git pin.

### PTO release impact

Compare two immutable PTO indexes against one consumer index with:

```bash
ndf impact pto-release \
  --before pto-before.sqlite \
  --after pto-after.sqlite \
  --consumer-index davincioo.sqlite \
  --format json
```

The two PTO indexes are authoritative release snapshots. The consumer index is
the authoritative inventory of `conforms-to` relationships and
`expected=absent` `tracks` watches. The command only reads these three indexes;
it does not edit sources, indexes, lock files, or dependency checkouts.

The result is `compatible` when changes do not affect a consumer contract,
`review-required` for moved or superseded targets and newly present watched
identities, and `breaking` when a conformance target is removed or semantically
modified. The report includes direct and transitively related consumers in a
deterministic order so CI and release tooling can compare its JSON byte for
byte.

### Cross-project conformance

Declare an external graph only when document relationships must resolve into
that dependency:

```yaml
dependencies:
  pto-spec:
    path: deps/pto-spec
    graph: true
```

The matching `ndf.lock` entry must name the dependency project and its full
40-character Git commit. NDF verifies that the checkout is exact and clean,
loads its graph read-only, and keeps its nodes out of the consumer index.

Consumer Markdown can then use a stable external URI:

```markdown
<!-- ndf: kind=requirement modality=must refinement=L1 status=active conforms-to=ndf://pto-spec/PTO-INST-TILE-TLOAD -->
```

Use `tracks=ndf://... expected=absent` when a consumer intentionally watches
for an upstream identity that does not exist yet. `NDF-XREF-001` reports an
invalid watch contract, `NDF-XREF-002` a missing conformance target,
`NDF-XREF-003` an undeclared graph namespace, and `NDF-XREF-004` a watched
identity that has appeared.

### Building an earlier revision

`ndf build --revision REV` builds the project as it was at a Git revision (a
tag, a branch, a commit, `HEAD~3`), so two releases can be compared with
`ndf diff` without checking either out:

```bash
ndf build --root . --revision v0.59.0 --output before.sqlite
ndf build --root . --output after.sqlite
ndf diff before.sqlite after.sqlite
```

The project's files are read from the repository's objects into a temporary
directory through a private index file. The repository's index, work tree and
refs are not written, and uncommitted changes play no part, so the index is the
one a clean checkout of that commit builds, semantic hash included. The answer
adds the commit as `revision`. A graph dependency is read at the commit that
revision's `ndf.lock` pins, from the objects of its local checkout, wherever
that checkout's HEAD is now. A tool-only dependency is not read by a build and
an old revision has no checkout of it, so it is not verified: a build at a
revision is not a release build, and the index does not record that it is
not, so keep it out of release inputs. A PTO-SPEC ASL unit carries a
fingerprint of its file's code (`asl_digest`, see `docs/adapters/pto-asl.md`),
so `ndf diff` reports a unit whose code changed as modified. `NDF-REV-001` reports a revision the
repository does not have (or a root outside a work tree), `NDF-REV-002` a
revision at which the project had no `ndf.yaml`, and `NDF-REV-003` a locked
dependency commit its checkout does not have yet.

### Diagrams

`ndf diagram` emits one unit of a project as the graph document a diagram
consumer reads. The unit is a document by default, with its clauses as nodes
and its typed edges as connections:

```bash
ndf diagram docs/pipeline.md --format graph
ndf diagram ndf.yaml --format graph                       # the project: one node per document
ndf diagram docs/pipeline.md --format graph --workflow PIPE-ISSUE-001 --view refines
```

`--group refinement` (or `domain`, or `attribute:<key>`) puts the unit's
clauses into one container per layer, domain or value of the attribute
(`attribute:surface` groups PTO-SPEC's clauses by surface); the default,
`none`, draws them flat. Each clause carries
badges for its modality, its layer and a status other than active, and a
`facts` list with its canonical fields and body for a panel to show. A clause
the document refers to but does not own is drawn once at its edge, external,
and drills into the document that holds it; a target in a locked graph
dependency is drawn as the clause it is, with its source in that checkout,
and a target nothing resolves is a blackbox.

`--workflow NAME` names the unit instead: the project (its id), a document
(its id or title) or a clause (its id). `--view TYPE` draws a trace of the
unit along one edge type (`refines`, `verifies`, `depends-on`) through the
whole project, both ways, instead of its structure. The project overview,
`ndf diagram ndf.yaml`, draws one node per document with the edges between
documents added up by type. Every document carries the outline of the project
(`hierarchy`: the project at the root, one child per document) and the views
it offers (`meta.views`), so a consumer lists the documents and offers the
traces without a second export.

`--since INDEX` marks what changed since an earlier index, typically
`ndf build --revision REV` built with the same `--discover`:

```bash
ndf build --root . --revision v0.59.0 --output before.sqlite
ndf diagram docs/pipeline.md --format graph --since before.sqlite --since-label v0.59.0
```

The project as it is now is compared with the index by `ndf diff`'s rules. A
changed clause gets a badge (`added`, `modified`, `moved`, `superseded`, or
`relinked` when only its edges changed) and a `Since v0.59.0` fact saying what
changed (`text`, `ASL code`, `from a.md:3`). In the overview each document
counts its changes. The view's facts add them up, for the document or the whole
project, and list the removed clauses, which cannot be drawn. Without
`--since-label` the marks name the commit the index records.

`--format graph` prints the bare document for a consumer such as the
[Dialogram](https://github.com/endrix) `ndf-ide` shell, which parses stdout as
is; `--format json` wraps it in the usual envelope. The command finds the
project from the file, parses and validates it the way `check` does, and exits
with status 2 only when the file is in no NDF project at all or names a unit
the project does not have. A project that fails to load yields a partial
document carrying the reason; a project that declares no dependencies needs no
`ndf.lock` to be drawn.

`ndf-sidecar`, built beside `ndf`, speaks the sidecar protocol a diagram
consumer expects. Its queries are `getCapabilities`, `exportGraph` (with
`args.group`, `args.workflow` and `args.view`), `listTaskTypes` (the clause
kinds), `listWorkflowTypes`, `listWorkflowInstances` and `listInstanceNames`.
Its mutations edit the text of the document that owns the file: `createNode`
appends a clause of `type` titled `name` with an allocated id (`params.prefix`
or `params.id` choose it; otherwise the prefix the document uses most), a
`tbd` modality for a normative kind and `draft` status; `renameNode` retitles a
heading; `deleteNode` removes a clause and is refused while any edge of the
project targets it; `connect` and `deleteEdge` add and remove an entry of
`role` (default `references`) in the source clause's metadata comment;
`updateNodeParameter` sets a canonical or attribute field. A clause is named
by its id or its title. Every mutation is computed on the text, re-parsed with
the parser `check` uses, and refused with the file untouched when the result
parses worse than the original (`invalid_result`); a mutation with
`args.expectedRevision` is refused when the file changed
(`concurrent_source_modification`). `getCapabilities` lists the edge types as
`edgeRoles`, for a consumer that asks which type a connection should be.

## Documentation

- [English specification](normative_language.md)
- [Chinese specification](normative_language_cn.md)
- [Format 0.1 to 0.2 migration](docs/format/migration-v0.1-to-v0.2.md)
- [PTO ASL adapter](docs/adapters/pto-asl.md)

Format 0.2, canonical IR 0.1, JSON output schema 0.1, CLI spelling, and the
plugin API are experimental. Downstream repositories consume NDF from an exact
Git commit recorded in `ndf.lock`; CI must not fetch an unpinned branch.
This cross-project release keeps format 0.2, canonical IR 0.1, JSON envelope
schema 0.1, SQLite schema v1, and the plugin API version unchanged.
