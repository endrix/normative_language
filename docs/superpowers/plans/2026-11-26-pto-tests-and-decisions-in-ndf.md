# PTO tests and decisions in NDF and ndf-ide — plan

**Status:** in progress since 2026-11-26 (phases 0 and 1 first). Revised the
same day: tests reach the index through an opt-in **discovery switch**
(section 2a), so pto-spec needs no change at any phase.

**Progress (2026-11-26):** phases 0 and 1 are done on `feat/pto-evidence`, and
so are phases 2 and 3 in normative_language. Their ndf-ide tasks (2.3 and 3.4)
wait for your go-ahead. Details in the outcome sections at the end.

**Goal:** ndf-ide shows, for a PTO-SPEC clause, which tests verify it, of
which kind, and which decisions (ADRs) changed it. Its coverage view then
agrees with PTO-SPEC's own readiness report. The Markdown way of writing NDF
behaves exactly as it does today.

**Repositories and baselines**

| Repository | Where | Baseline | Changed by this plan |
| --- | --- | --- | --- |
| normative_language (our fork) | `~/git/normative_language`, remote `fork` = `endrix/normative_language` | `feat/ndf-diagram` at `0654fae`, 17 commits ahead of `origin/main` (PTO-ISA) | yes, on a new branch `feat/pto-evidence` off `feat/ndf-diagram` |
| ndf-ide | `~/git/dataflow/streamblocks/ide/ndf-ide` | `main` at `a269548` | yes, phases 2, 3 and 5 only |
| pto-spec | `~/git/dataflow/chips/pto-spec` | `main` at `a89a53d48` | **no**: read in place through the discovery switch (section 2a) |

---

## 1. What we measured

All numbers come from our fork's release `ndf` binary run on pto-spec at
`a89a53d48`. The index was written outside the repository.

**What ndf sees in pto-spec today**
- **Nodes:** 2,139 in total: 961 `source` (ASL units), 671 `definition`
  (instructions), 470 `requirement` at L1 (contracts), 30 `architecture`
  (state families), 6 `model` at L3 and 1 `architecture` at L2.
- **Edges:** 2,487 `depends-on`, 701 `defined-in`, 33 `references`, 30
  `owns-state`.
- **Missing:** no test nodes, no decision nodes and no `verifies` edges, and
  `modality` is empty on every node.
- **Effect on coverage:** `ndf report coverage` returns three empty lists.
  ndf-ide's population query
  (`kind=requirement and status=active and modality=must and refinement=L1`,
  `src/extension/coverage.ts:45`, the same SQL as `index.rs:330`) matches
  nothing. *Show Coverage* therefore paints nothing on PTO-SPEC.

**Tests that pto-spec has, all authored in its sources**
- **Headers:** each of the 4,548 files under `tests/asl/**/*.asl` has exactly
  one line of the form
  `// PTO-TEST: {"id","source","requirements","kind","summary","pass_condition","related_sources"}`.
- **Links:** the `requirements` lists give 6,275 links, and **every one of
  them resolves to an existing ndf node**: 3,136 requirement, 3,100
  definition, 38 model and 1 architecture. Every `source` path is an existing
  unit node.
- **Kinds:** execution 1,920, boundary 744, fault 650, decode-positive 557,
  static-invariant 411, state-transition 238, ordering 14, atomicity 10,
  decode-negative 4.

**PTO-SPEC's coverage rule, in ndf terms**
- Its readiness report requires every *executable* requirement to have a
  test. It counts 677 executable requirements and 0 uncovered.
- Those 677 are exactly ndf's 671 instruction `definition`s plus the 6 L3
  `model`s.
- The 471 non-executable requirements (470 L1 contracts and 1 L2) are not
  required to have tests. The 213 requirements without tests are all among
  them.

**Decisions that pto-spec has**
- **Count and format:** 121 ADRs (103 accepted, 9 superseded, 9 draft), stored
  as `docs/status/decisions/ADR-*.md` with a JSON front matter block. The
  fields are `affected_ndf`, `affected_units`, `supersedes`, `superseded_by`,
  `resolves`, `baseline`, `target_releases` and `status`.
- **`affected_ndf`:** 4,276 entries; 4,231 resolve to clauses and 45 do not.
- **`affected_units`:** 5,716 entries; 5,660 resolve to unit (`source`) nodes
  and 56 do not.

**Adding the tests as a root today breaks the build.**
- **The experiment:** on a scratch copy of pto-spec, I added
  `tests/asl/**/*.asl` to `roots`.
- **Result:** `ndf build` fails with 7 errors, all from the 8 test files that
  also carry a `// PTO-UNIT:` record:
  - 6 × `NDF-ASL-006`: classification segments are mnemonics such as `CSEL`
    or `PRF`;
  - 1 × `NDF-ASL-007`: a test unit `depends_on` a clause rather than a unit.
- **PTO-TEST lines:** these are ignored, so the build produces 0 test nodes.
- **Consequence:** pto-spec must not add that root until the adapter handles
  test files.

---

## 2. Constraint: the Markdown path does not move

These rules hold for every task. Section 6 checks them.

1. **`markdown.rs` is not edited.** No task touches the Markdown adapter or the
   Markdown branch of `adapter_for`.
2. **Test and decision handling happens only in PTO adapter code.** PTO-TEST is
   read only from `.asl` files. Decisions are read only through an adapter that
   a manifest names explicitly (phase 4). A Markdown project cannot trigger
   either.
3. **New diagram behaviour is keyed on PTO attributes** (`pto_entity=test`,
   `pto_entity=decision`). Markdown `test` and `verification` clauses keep
   their current rendering. Extending the behaviour to Markdown would be a
   separate decision.
4. **Every generic feature is opt-in.** This covers the coverage policy, the
   `--group` attribute, the change overlay and the manifest `adapters` key.
   When the option is absent, the output is byte-identical to the baseline.
5. **One allowed additive change.** `ndf report coverage` gains new JSON
   fields for every project (phase 2), and nothing existing is renamed or
   removed. This is the only change to Markdown output. Decision **D4** below
   is the switch to refuse it.
6. **Format version stays 0.2, IR schema 0.1, SQLite schema 1.** No
   `NodeKind` variant is added: `test` and `decision` already exist among the
   fourteen kinds. No edge type is added: `verifies`, `affects` and
   `supersedes` already exist.

---

## 2a. The discovery switch

pto-spec's `ndf.yaml` does not list its tests, and this plan does not change
pto-spec. ndf therefore finds the tests itself, but only when asked.

- **Spelling:** `--discover pto-tests` on `ndf build`, `ndf check` and
  `ndf diagram`. Without the flag, these commands behave exactly as today.
- **The rule:** a file is discovered when all of these hold:
  - its path matches `tests/asl/**/*.asl` under the project root;
  - it has a line starting with `// PTO-TEST: `;
  - the declared roots don't already match it.

  Discovered files go through the PTO ASL adapter like any declared source.
- **Why so narrow:** in pto-spec it picks up exactly the 4,548 real tests and
  none of the following:
  - `tests/fixtures/asl-tests/valid/`: a fake unit, requirement and test;
  - `tests/canary/`: deliberately invalid inputs;
  - `tests/config/`: test profiles;
  - the generated `build/decoders.asl`.

  Markdown projects have no `.asl` files, so the switch can't change them.
- **Coverage on top of discovery (phase 2):**
  `ndf report coverage --policy pto-executable` selects pto-spec's readiness
  rule as a named, built-in population: instruction definitions plus L3
  models. The general `policies.coverage` in `ndf.yaml` remains for projects
  that declare their own rule.
- **ndf-ide (phase 3):** a setting `ndf.discover` (empty by default) adds the
  flag to its `ndf diagram` and coverage commands. `ndf-sidecar` is left
  without discovery for now, since PTO views are read-only.
- **What it costs:** pto-spec's folder layout is written into ndf, next to
  the PTO adapter that already knows pto-spec's formats. The index then
  depends on a flag that isn't recorded in the repository, so it is an IDE
  convenience and never a release input. The `ndf.yaml` route (section 5)
  stays the long-term one.

---

## 3. Decisions needed from you

| # | Question | Recommendation |
| --- | --- | --- |
| **D1** | 8 test files also declare a `PTO-UNIT` (scaffolding with mnemonic classifications, one depending on a clause). How should they be treated? | **Fold it into the test.** In a file that has a `PTO-TEST`, the `PTO-UNIT` produces no `source` node and no unit validation. Its `depends_on` become `depends-on` edges from the test node, which may target clauses. Alternatives: keep them as units and relax validation, or report them as errors and fix them in pto-spec. |
| **D2** | ADRs are `.md` files, and the extension decides the adapter, so they would reach the Markdown parser. How should they be routed? | **An optional manifest key `adapters: [{glob, adapter}]`.** Absent, dispatch is unchanged. This is a new manifest field in our fork; upstream must accept it before pto-spec can use it. The alternative is to defer ADRs. Sniffing file content inside Markdown dispatch is rejected because it touches the Markdown path. |
| **D3** | `affected_units` names unit (`source`) nodes. The NDF spec says "Consumers MUST target instruction, state, or contract identities, not unit provenance nodes." Should those edges be allowed? | **Allow `affects` from a decision to a unit.** The ADR names the unit, and the spec rule is about conforming downstream projects. Alternatives: expand each unit into its instructions and contracts (larger, and guesses intent), or drop unit targets. |
| **D4** | The coverage report gains new fields for Markdown projects too (additive). Is that acceptable? | **Yes.** The alternative is to put the new fields behind `--evidence` so Markdown output stays byte-identical. |

**Taken so far (2026-11-26):**
- **D1** as recommended, when you said "start it", since phase 1 needs it.
- **D4** the conservative way, when you said "commit and continue" without
  choosing: the new fields need `--evidence`, so a plain `ndf report coverage`
  stays byte-identical and the parity allowlist stays empty. Showing them
  always would be a one-line change if you prefer the recommendation.
- **D2 and D3** stay open until phase 4.

Two smaller defaults, which you can overrule while reading:
- **A test's own unit** (`source`) is recorded as an attribute, not an edge.
- **Unresolved ADR targets:** skipped when the ADR has
  `release_boundary: true` (pto-spec's own rule), otherwise a warning.

---

## 4. Phases

Each phase is independently reviewable. Phases 1 and 2 give ndf-ide
working coverage on PTO-SPEC; the rest builds on them.

### Phase 0 — Safety net (no behaviour change)

- [x] **0.1** Build the baseline binary from `0654fae` into a separate target
      dir (a `git worktree` of the fork at that commit, `cargo build --release
      --locked`), so every later step compares candidate against baseline.
- [x] **0.2** Write `scripts/check-markdown-parity`. For each project in the
      corpus (section 6), it runs both binaries and byte-compares:
      - `build` (semantic hash and node/edge counts);
      - `export`;
      - `check`;
      - `report coverage`;
      - `diagram --format graph` for every document and for `ndf.yaml`, under
        each of `--group none|refinement|domain`.

      It prints the first differing path per project and exits non-zero.
      Differences that a task explicitly allows go in a reviewed allowlist
      file.
- [x] **0.3** Run it at the baseline (candidate = baseline) to prove it is
      deterministic.

**Done when:** the script passes against itself on the whole corpus.

### Phase 1 — Tests in the PTO ASL adapter (normative_language)

- [x] **1.0** The discovery switch (section 2a):
      - `parse_project` takes the discovery options, and the old entry point
        keeps its signature and behaviour;
      - `--discover` goes on `build`, `check` and `diagram`.
- [x] **1.1** `pto_asl.rs`: recognise `// PTO-TEST: {json}` as a fifth PTO
      identity. Emit a `NodeKind::Test` node with:
      - id = `id` and title = `summary`;
      - its span on the header line;
      - status `active`;
      - attributes `pto_entity=test`, `test_kind`, `pass_condition`, `unit`
        (the `source` path) and `related_sources`.
- [x] **1.2** Emit one `verifies` edge from the test to each entry of
      `requirements`. An unresolved entry is reported by the existing
      dangling-reference check, not by a new rule.
- [x] **1.3** Treat a `PTO-UNIT` in a test file as decided in **D1**.
- [x] **1.4** Add a new diagnostic `NDF-ASL-010` for a malformed PTO-TEST: bad
      JSON, a missing or mistyped field, more than one PTO-TEST in a file, or a
      duplicate test id across files.
- [x] **1.5** Extend the fixtures: `tests/fixtures/pto-asl-project` gains a
      `tests/` tree with:
      - a plain test;
      - a test whose `requirements` name both an instruction and a contract;
      - a test with unit scaffolding (D1);
      - an unresolved requirement;
      - a malformed header.

      Add the cases to `crates/ndf-compiler/tests/pto_asl.rs` and regenerate
      the goldens in `tests/golden/`.
- [x] **1.6** Update the documentation:
      - `docs/adapters/pto-asl.md` gains a "Test metadata" section and the new
        diagnostic;
      - in `normative_language.md` (the PTO adapter paragraph), "four
        separately typed identities" becomes five.

**Done when:**
- the cargo gates pass;
- Markdown parity passes, with pto-spec *as committed* also byte-identical,
  since its roots do not include tests;
- on the real pto-spec checkout, `ndf build --discover pto-tests` succeeds
  with 0 errors and produces 4,548 test nodes and 6,275 `verifies` edges, all
  resolved;
- the same build without the flag is byte-identical to the baseline.

### Phase 2 — Coverage that follows the project's rule (normative_language, ndf-ide)

- [x] **2.1** `report.rs` / `index.rs`: read an optional
      `policies.coverage.population` from `ndf.yaml`. It is a list of `ndf
      query` expressions whose union is the population. (`policies` is already
      a free-form mapping in format 0.2, so this is no manifest change.)
      - **When absent:** exactly today's SQL.
      - **Validation:** each expression is checked with the query parser, and
        an invalid one is a diagnostic.
      - **Policy source:** `ndf report coverage` takes `--manifest <ndf.yaml>`
        for this, so the SQLite schema is unchanged.
      - **Named policy:** `--policy pto-executable` selects the built-in PTO
        population (`kind=definition and attributes.pto_entity=instruction`
        plus `kind=model`). This is what ndf-ide uses with the discovery
        switch, since pto-spec's `ndf.yaml` declares no policy.
- [x] **2.2** Add two fields to the report, additively:
      - `population`: the URIs considered;
      - `verified_by`: for each covered URI, a list of `{by, kind}`, where
        `kind` is the test's `test_kind` or else the verifying node's kind.

      The existing `unverified`, `open_items` and `tbd` keep their meaning.
      See **D4** for whether the fields always appear.
- [ ] **2.3** ndf-ide `src/extension/coverage.ts`:
      - take the population from the report when the field is present, and
        fall back to `COVERAGE_POPULATION_QUERY` when it isn't, so an older
        `ndf` still works;
      - pass `--manifest`;
      - show the evidence kinds in the clause's coverage message, for example
        "verified: 3 execution, 1 fault".
- [ ] **2.4** Tests (normative_language side done):
      - a policy fixture in normative_language;
      - in ndf-ide, `test/coverage.test.ts` keeps its picorv32 report fixture
        unchanged and gains a PTO case.

**Done when:**
- picorv32's coverage is identical to the baseline (it has no policy);
- the real pto-spec, built with `--discover pto-tests` and reported with
  `--policy pto-executable`, gives a population of 677 and 0 unverified. That
  agrees with pto-spec's own `release-traceability-readiness.json` summary.

### Phase 3 — Tests in the diagram without drowning it (normative_language, ndf-ide)

Following the precedent of `8e48c49` (a model link that only implements is a
count on its clauses):

- [x] **3.1** `diagram.rs`: a node with `pto_entity=test` whose every edge in
      the current document is a `verifies` into one of the document's clauses
      is folded into those clauses:
      - each clause shows a badge such as `5 tests`;
      - its panel lists the tests under **Verified by**, each with its kind and
        a link to the test's header line.
- [x] **3.2** Test files are not documents. The outline keeps its current
      size; with 4,548 test files it would otherwise exceed `OUTLINE_BUDGET`
      (2000).
- [x] **3.3** `--view verifies` on a clause draws its tests as full nodes (the
      trace is where they appear as nodes). The largest fan-in measured is 45
      tests on one requirement, which is a readable trace.
- [ ] **3.4** ndf-ide:
      - add the `ndf.discover` setting (section 2a);
      - check the badge and the facts with `npm run render` on one instruction
        file of the real pto-spec (e.g. `asl/scalar/agu/C.LDI.asl`);
      - add a transform test.

**Done when:**
- an instruction document shows its clauses with test counts and no test
  boxes;
- the verifies trace shows the tests;
- Markdown parity passes, so Markdown `test` clauses are drawn as before.

### Phase 4 — Decisions (needs D2 and D3)

- [ ] **4.1** `manifest.rs`: optional `adapters: [{glob, adapter}]`. A matching
      glob selects the named adapter, and other paths keep extension dispatch.
      An unknown adapter name is a contract error. Absent, output is
      byte-identical (parity).
- [ ] **4.2** New `adapters/pto_adr.rs`, adapter name `pto-adr`. It reads the
      JSON front matter between the first two `---` lines and emits:
      - a `NodeKind::Decision` node: id, title, status (`accepted`→`active`,
        `superseded`→`superseded`, `draft`→`draft`, `rejected`→`retired`),
        attributes `pto_entity=decision`, `baseline`, `target_releases`,
        `accepted`, `title_zh`;
      - edges: `affects` → `affected_ndf` and `affected_units` (D3), and
        `supersedes` → `supersedes`.

      The body below the front matter is not parsed. The template
      (`0000-template.md`) is excluded by the glob.
- [ ] **4.3** `diagram.rs`: fold decisions the way phase 3 folds tests. Each
      clause or unit shows a badge such as `2 ADR` and a **Decided by** list,
      and `--view affects` gives the trace.
- [ ] **4.4** Fixtures and goldens; a parity check on a Markdown project that
      sets no `adapters` key.

**Done when:** the scratch pto-spec has 121 decision nodes, `affects` edges to
4,231 clauses and 5,660 units, and the unresolved ones handled as the default
in section 3 says.

### Phase 5 — Generic ndf-ide improvements (independent, opt-in)

- [ ] **5.1** `ndf diagram --group attribute:<key>`, for example `surface`
      (arch, block, scalar, tile; ndf stores it on 1,631 pto-spec nodes).
      ndf-ide's `ndf.groupBy` gains that value. On pto-spec the refinement
      ladder has a layer for only 477 of 2,139 nodes, so this is the useful
      grouping there.
- [ ] **5.2** ndf-ide **NDF: Show Changes Since…**. It asks for a commit or
      tag, builds that revision's index from a detached temporary worktree,
      runs the existing `ndf diff BEFORE AFTER`, and paints the results:
      - added, modified and moved clauses are painted through the same overlay
        seam as coverage;
      - removed clauses are listed in the output channel.

      No ndf change is needed.
- [ ] **5.3** ndf-ide **NDF: Go to Clause…**: a quick pick over `ndf query`
      results by ID or title, which opens the clause's document with the
      clause selected.

**Done when:** each feature has its test, and with the option unused, outputs
are byte-identical.

---

## 5. Adoption in PTO-SPEC (not part of this plan's changes)

- **Why pto-spec can't use this yet:** pto-spec pins
  `PTO-ISA/normative_language` as the `tools/ndf` submodule (lock revision
  `ed356980`). It validates with that pinned copy, so nothing in our fork
  reaches pto-spec until upstream merges it.
- **How we use it until then:** the discovery switch (section 2a) on the real
  checkout, for tests and coverage. ADRs (phase 4) need either D2's
  `adapters` key in a scratch copy, or a matching `--discover pto-adrs` if you
  prefer to extend the switch.
- **What adoption takes later:**
  1. an upstream PR from `feat/pto-evidence`;
  2. then a separate pto-spec toolchain PR that bumps `tools/ndf` and adds the
     tests root, `policies.coverage` and `adapters`, following pto-spec's
     `AGENTS.md` (toolchain changes are kept separate from normative ones).

---

## 6. How the Markdown path is checked

**Corpus for `scripts/check-markdown-parity`**
- **normative_language fixtures:** `tests/fixtures/markdown/project`,
  `diagram/project`, `diagram-ladder`, `diagram-implements` and
  `cli-smoke/project`.
- **Real Markdown projects:** `~/git/dataflow/chips/ndfs/{picorv32,gemmini,av1,boomv4}`.
- **ndf-ide:** `examples/smoke`.
- **PTO, unchanged:** `tests/fixtures/pto-asl-project` and pto-spec as
  committed. Run without `--discover`, both must stay identical too. For
  pto-spec the diagram comparison covers a fixed sample of documents, since
  diagramming all 961 under three groupings with two binaries would take
  about half an hour.

**When it runs**
- after every task;
- before every commit;
- in full before the upstream PR.

**What counts as a failure:** any difference outside the allowlist. The
allowlist starts empty and gains entries only for the phase 2 report fields
(if D4 = yes).

**Also run**
- the cargo gates: `fmt --check`, `clippy -D warnings`, `test --workspace
  --all-features --locked`, `build --release --locked`;
- ndf-ide `npm test`, which runs the real `ndf diagram` transform tests, the
  plan-document fixture and the picorv32 coverage mapping.

---

## 7. Risks

- **Divergence from upstream.** Phases 1 and 4 change the PTO adapter's
  contract (a fifth identity, a new manifest key). Until upstream agrees, they
  exist only in our fork, and ndf-ide's PTO features work only on a local
  pto-spec.
- **Generated test headers.** pto-spec's PTO-TEST lines are written by
  `scripts/generate-mnemonic-avs.py`. If that generator changes its JSON
  shape, `NDF-ASL-010` fires. That is the intended loud failure, but it
  couples us to their generator.
- **Index size.** The index grows by about 4,700 nodes and 16,000 edges once
  tests and ADRs are in. The scratch build of today's 2,141 nodes took 0.33 s;
  it should be measured again after phase 4 against the 2 s per-open budget in
  `ndf-ide-plan.md`.
- **ndf-ide.** You asked earlier not to touch it; this plan changes it in
  phases 2, 3 and 5, on a branch, only once you approve.

---

## Phase 0–1 outcome (2026-11-26)

**What was built**
- **Parity script:** `scripts/check-markdown-parity`.
- **Baseline:** a binary from `0654fae`, built outside the repository.
- **The switch:** `Discovery::PtoTests` and `parse_project_with`, with
  `load_project_with` / `load_project_graph_with` and `--discover pto-tests` on
  `build`, `check` and `diagram`.
- **Test records:** the PTO-TEST mapping and its scaffold folding (D1) in
  `pto_asl.rs`, plus `NDF-ASL-010`.
- **Tests:** the fixture `tests/fixtures/pto-asl-tests`, 7 compiler tests and
  1 CLI test.
- **Documentation:** `docs/adapters/pto-asl.md`, and the PTO paragraph in
  `normative_language.md` and `normative_language_cn.md`. The PDFs were not
  regenerated.

**Where this departs from the plan above**
- **Empty requirements are allowed.** 379 of pto-spec's tests list no
  requirement: they cover only their unit. Requiring a non-empty list (my
  first version) rejected them, so it now reads them as test nodes without
  `verifies` edges.
- **Duplicate test ids** are reported by the existing `NDF-ID-001`, and
  unresolved requirements by the existing `NDF-EDGE-001`. `NDF-ASL-010` covers
  only malformed records, a second record or scaffold in one file, and a
  record inside an NDF region.
- **Goldens:** `tests/golden/pto-asl.json` is unchanged, because its fixture
  has no test records.

**Results**
- **Parity:** 663 outputs compared, baseline against candidate without the
  flag; 0 differ. The corpus is the six repository fixtures, picorv32,
  gemmini, av1, boomv4 and ndf-ide's smoke example, plus pto-spec with 20
  sampled documents. boomv4 is an NDF 0.1 manifest that fails to load in both
  binaries, so it only covers the error path.
- **pto-spec at `a89a53d48`, without the flag:** 2,139 nodes, 3,251 edges,
  0 diagnostics, 0.40 s. Unchanged.
- **pto-spec with `--discover pto-tests`:** 6,687 nodes and 9,534 edges, with
  0 diagnostics, in 0.83 s:
  - 4,548 test nodes;
  - 6,275 `verifies` edges, none dangling;
  - 8 `depends-on` edges from the folded scaffolds.

  The working tree is untouched.
- **Gates:** `cargo fmt --check`, `clippy -D warnings`, `cargo test
  --workspace --all-features --locked` and the release build all pass.
- **Not run:** ndf-ide's `npm test`. ndf-ide is untouched; its smoke example is
  in the parity corpus.

## Phase 2 outcome (2026-11-26)

**What was built (normative_language only)**
- **`report.rs`:** a `CoveragePolicy` gains an optional population, read in
  one of three ways:
  - from a manifest's `policies.coverage.population` (`from_manifest`);
  - by name (`named("pto-executable")`);
  - or the default.

  `coverage(index, policy, evidence)` adds `population` and `verified_by` only
  when `evidence` is true.
- **`index.rs`:** one query lists every `verifies` edge with its evidence
  kind: the source's `test_kind`, otherwise its node kind.
- **CLI:** `ndf report coverage` gains `--manifest <ndf.yaml>`, `--policy
  pto-executable` and `--evidence`. `--manifest` and `--policy` conflict.
- **Tests:** `crates/ndf-compiler/tests/report.rs` (4 tests on a hand-built
  index) and one CLI test on `tests/fixtures/pto-asl-tests`.
- **Documentation:** the command table and a paragraph on the population in
  both language versions of the spec, and a paragraph in
  `docs/adapters/pto-asl.md`.

**Where this departs from the plan above**
- **D4 is opt-in.** The fields appear only with `--evidence`; see section 3.
- **An invalid expression fails the report.** The answer is `ok: false` with
  a message naming the expression, rather than a diagnostic, so a broken
  policy can't produce a report. An unknown key under `policies.coverage`
  fails the same way, and so do an empty list or a non-string entry.
- **Relative manifest paths:** `ProjectManifest::load` can't take a bare file
  name, because the empty parent path doesn't canonicalize. The CLI makes the
  path absolute first. `manifest.rs` itself is unchanged.

**Results**
- **Plain report unchanged:** without options it is still byte-identical,
  with 663 parity outputs and 0 differ. picorv32 with `--manifest ndf.yaml`
  (`policies: {}`) also gives the baseline report byte for byte.
- **pto-spec:** built with `--discover pto-tests` and reported with
  `--policy pto-executable --evidence`:
  - population 677 (671 instructions, 6 models), 0 unverified;
  - 677 entries in `verified_by`, the largest being 34 tests on
    `PTO-INST-BLOCK-B-IOT`;
  - evidence kinds: 1,300 execution, 569 boundary, 556 decode-positive,
    495 fault, 128 static-invariant, 75 state-transition, 7 atomicity,
    4 decode-negative and 4 ordering.

  This agrees with `spec/evidence/release-traceability-readiness.json`:
  677 executable requirements, 0 uncovered and 4,548 tests.
- **Gates:** fmt, clippy `-D warnings`, 146 workspace tests and the release
  build all pass.

**Still to do in phase 2:** task 2.3 and the ndf-ide half of 2.4, in ndf-ide on
a branch, once you approve touching it.

## Phase 3 outcome (2026-11-26)

**What was built (normative_language only, `diagram.rs`)**

Every rule below is keyed on `pto_entity=test`.
- **Document view:** a PTO test whose every edge in the document is a
  `verifies` into its clauses is folded, next to the implementer fold of
  `8e48c49`. Each clause gets a badge (`34 tests`) and a `Verified by` fact,
  placed before Trace. The fact opens with the count by kind and lists each
  test as `kind [ID](file#Lline): summary`, linking to the test's own record.
  `fold_implementers` and the new `fold_tests` share `fold_into`, and the
  implementer output is unchanged.
- **Trace view:** a PTO test that isn't a seed is a leaf.
- **Overview and outline:** `DocumentInfo.listed` is false for a file whose
  clauses are all PTO tests. The overview's document nodes and aggregated
  edges, and the outline, skip such files, but they remain documents, so
  opening or navigating to one draws it. The overview's facts count
  Documents and Clauses without them, and add a `Tests` fact when there are
  any.
- **Tests:** a fixture `tests/fixtures/pto-asl-diagram` (widget and gadget
  units, four tests) and 3 tests in `crates/ndf-compiler/tests/diagram.rs`.
- **Documentation:** a paragraph in `docs/adapters/pto-asl.md`.

**Where this departs from the plan above**
- **The trace needed a rule, not just measurement.** Task 3.3 assumed that
  `--view verifies` would show at most 45 tests. But the trace runs breadth
  first and both ways, so through tests that verify several instructions it
  reached 2,047 nodes from B.IOT. A test reached from somewhere else is now a
  leaf, and B.IOT's trace is its 34 tests.
- **Test files stay documents.** Task 3.2 said they are not documents. They
  are hidden from the overview and outline instead, so a test file can still
  be opened, and a trace node can still navigate into it.
- **The Trace fact still lists every edge**, as the implementer fold left it.
  Its in-diagram links to folded tests fall back to the file.

**Results on pto-spec with `--discover pto-tests`**
- **`asl/block/operands/B.IOT.asl`:** 7 nodes and 6 edges, as without
  discovery; before folding it was 78 and 82. `PTO-INST-BLOCK-B-IOT` shows
  `34 tests` ("1 atomicity, 2 boundary, 2 decode-positive, 18 execution,
  7 fault, 4 state-transition"), and `PTO-B-IOT-STREAM-001` shows `42 tests`.
- **The verifies trace of `PTO-INST-BLOCK-B-IOT`:** 35 nodes and 34 edges.
- **Overview:** the hierarchy, nodes and edges are identical to the overview
  without discovery. The facts read Documents 961, Clauses 2,139, Tests 4,548
  and Edges 9,534.
- **Parity:** 663 outputs, 0 differ.

**Still to do in phase 3:** task 3.4 (the ndf-ide `ndf.discover` setting, a
render check and a transform test), once you approve touching ndf-ide.
