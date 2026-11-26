# PTO ASL Adapter

The PTO adapter normalizes authored PTO-SPEC ASL metadata into canonical NDF
IR. It indexes identity, provenance, relationships, and release-impact facts;
it does not execute, replace, or duplicate architecture semantics. PTO-SPEC
ASL remains the sole authority for instruction behavior and architectural
state transitions.

## Identity model

| PTO entity | Authored form | Canonical kind | Stable attribute |
| --- | --- | --- | --- |
| ASL unit | `PTO-UNIT` or unit fields in `PTO-INSTRUCTION` | `source` | `pto_entity=unit` |
| Synthetic decoder projection | exact dependency `generated:decoders` | `source` | `pto_entity=synthetic-unit` |
| Architecture state family | `PTO-STATE` | `architecture` | `pto_entity=state` |
| Instruction | `PTO-INSTRUCTION` | `definition` | `pto_entity=instruction` |
| Normative contract | `NDF-BEGIN` region | mapped from `kind` | `pto_kind=<kind>` |
| AVS test | `PTO-TEST` | `test` | `pto_entity=test` |

An instruction file produces both its ASL unit identity and its derived
`PTO-INST-*` instruction identity. A `defined-in` edge links the instruction
to the unit. Consumers conform to instruction, state, or contract identities;
they do not conform to source-unit nodes.

## ASL unit metadata

Concept units use the existing record:

```asl
// PTO-UNIT: {"id":"PTO-ARCH-PROGRAMMING-MODEL-EXECUTION-CONTEXT","surface":"arch","classification":["programming-model","execution-context"],"depends_on":["PTO-ARCH-SYSTEM-REGISTERS-ADDRESSING"]}
```

Instruction records use the same `id`, `surface`, `classification`, and
`depends_on` fields plus `mnemonic`. Classifications are non-empty lowercase
segments. Every dependency must be another `PTO-*` unit except the exact
virtual name `generated:decoders`, which maps to
`PTO-SYNTHETIC-GENERATED-DECODERS`. Unit dependencies produce `depends-on`
edges and are resolved after the complete project has been parsed.

## Architecture state metadata

State is declared beside its owning ASL variables:

```asl
// PTO-STATE: {"id":"PTO-STATE-ARCH-GPR","classification":["scalar","gpr"],"scope":"pe","owner":"PTO-ARCH-PROGRAMMING-MODEL-EXECUTION-CONTEXT","members":["_PEGPRs"],"depends_on":[]}
var _PEGPRs : array [[PTO_PE_COUNT]] of bits(64);
```

The JSON object has exactly these fields:

- `id`: an uppercase `PTO-STATE-*` identity;
- `classification`: a non-empty array of lowercase segments;
- `scope`: `pe`, `bundle`, `core`, `memory-agent`, `acr`, or `system`;
- `owner`: the same-file unit ID;
- `members`: distinct same-file ASL `var` identifiers, assigned to one state
  family in that owner; and
- `depends_on`: other `PTO-STATE-*` identities.

Each state produces `defined-in` from state to unit, reciprocal `owns-state`
from unit to state, and state `depends-on` edges. Metadata contains no
normative prose; the referenced ASL declarations and accepted transitions
remain authoritative.

## Contracts and instruction facets

The adapter enforces PTO's kind/level pairing, registered layers,
`open|accepted` lifecycle, comment-only NDF region bodies, and `[[PTO-*]]`
references. Instruction identity is derived only from `surface` and
`mnemonic`, so moving a source does not change its
`ndf://pto-spec/PTO-INST-*` URI. Indexed instruction facets use this sorted
vocabulary: `architectural-state`, `completion`, `encoding`, `fault`,
`instruction-semantics`, `legality`, and `memory-ordering`. The adapter does
not infer a facet unsupported by metadata.

## Test metadata

An AVS test file carries one record naming what it verifies:

```asl
// PTO-TEST: {"id":"PTO-AVS-AGU-C-LDI-ALIAS-001","source":"asl/scalar/agu/C.LDI.asl","requirements":["PTO-INST-SCALAR-C-LDI"],"kind":"execution","summary":"C.LDI covers absolute and temporary register selector aliases","pass_condition":"the mnemonic-owned semantic assertions hold","related_sources":[]}
```

The JSON object has these fields; others are ignored:

- `id`: an uppercase `PTO-*` identity, the test node's;
- `source`: the path of the ASL unit the test exercises, kept as the
  attribute `unit`;
- `requirements`: an array of `PTO-*` identities, each producing a `verifies`
  edge from the test. It may be empty: such a test covers only its unit;
- `kind`: the test's kind (`execution`, `boundary`, `fault`, …), kept as the
  attribute `test_kind`;
- `summary`: the node's title;
- `pass_condition`: the node's body; and
- `related_sources`: an array of paths, kept comma-joined as the attribute
  `related_sources` when it is not empty.

A `PTO-UNIT` record in a file that has a `PTO-TEST` record is the test's own
scaffolding, not an ASL unit: it produces no `source` node and is not
validated as a unit (its classification may name mnemonics and it may depend
on a clause). Its `id` is kept as the test's attribute `scaffold_unit`, and
each of its `depends_on` entries becomes a `depends-on` edge from the test. A
file holds at most one test record and one scaffold.

PTO-SPEC's `ndf.yaml` does not list its test tree, so `ndf build`, `ndf check`,
and `ndf diagram` read it only when asked with `--discover pto-tests`: the
files under the project's `tests/asl/` that end in `.asl` and carry a
`PTO-TEST` record, unless the declared roots already match them. Nothing else
under `tests/` (fixtures, canaries, configuration) is read. Without the flag a
build reads exactly the declared roots; an index built with it is a
convenience for tools such as an IDE and is not a release input.

PTO-SPEC calls an instruction or a model executable and requires a test for
each. `ndf report coverage --policy pto-executable` reports that population:
`kind=definition and attributes.pto_entity=instruction`, plus `kind=model`.
With `--evidence` it lists each one's tests by `test_kind`. On an index built
with `--discover pto-tests` this matches PTO-SPEC's own
`release-traceability-readiness.json` (677 executable, 0 uncovered at
`a89a53d48`).

In `ndf diagram` a test is evidence for the clauses it verifies, drawn on
them rather than beside them:
- **Document diagrams:** a test whose every edge there is a `verifies` into
  the document's clauses is folded into them. Each clause counts its tests
  among its badges (`5 tests`) and lists them in a `Verified by` fact. The
  list is counted by kind (`18 execution, 7 fault`), and each test links to
  its record. A test with any other edge there, such as a scaffold's
  `depends-on`, is drawn as a node.
- **`--view verifies`:** a clause's trace draws its tests and stops at them.
  It doesn't follow a test to the other clauses it verifies, and their tests
  in turn.
- **Overview and outline:** files that hold only tests are still documents,
  drawn when opened or navigated to, but the project overview and outline
  don't list them. The overview counts them in a `Tests` fact.

A test clause of a Markdown document is drawn as before.

## Diagnostics

| Code | Failure |
| --- | --- |
| `NDF-ASL-001`–`NDF-ASL-004` | Existing NDF region and instruction metadata errors |
| `NDF-ASL-005` | Colliding derived instruction identity |
| `NDF-ASL-006` | Invalid or duplicate ASL unit metadata |
| `NDF-ASL-007` | Unresolved or cyclic ASL unit dependency |
| `NDF-ASL-008` | Invalid or duplicate state metadata |
| `NDF-ASL-009` | Invalid state owner, member, dependency, or cycle |
| `NDF-ASL-010` | Invalid test record or scaffold, more than one in a file, or a test record inside an NDF region |

A duplicate test identity is `NDF-ID-001`, and a requirement no node answers
is `NDF-EDGE-001`, as for any other source.

Project validation is deterministic and emits at most one dependency/cycle
diagnostic per invalid source node. File traversal order cannot change the
canonical graph.

## Query and release impact

After `ndf build`, state families are directly queryable:

```bash
ndf query --index graph.sqlite \
  --expression "kind=architecture and attributes.pto_entity=state" \
  --format json
```

Attribute filters use `attributes.<key>=<value>` and unknown top-level fields
fail closed. PTO release impact treats state `scope`, `members`,
`classification`, kind, status, or body changes as breaking for conforming
consumers. A source or unit-owner-only move requires review. Adding only
`PTO-STATE-*` references to `PTO-ARCH-STATE-CLOSURE-001` requires review;
removing a closure reference is breaking.
