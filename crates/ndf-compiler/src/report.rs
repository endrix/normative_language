use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::CompilerError;
use crate::index::NdfIndex;
use crate::manifest::ProjectManifest;
use crate::query::query_nodes;

/// Which clauses `ndf report coverage` expects something to verify.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CoveragePolicy {
    /// The refinement of the default population: the active MUST
    /// requirements at this layer.
    pub refinement: String,
    /// `ndf query` expressions whose union is the population instead of the
    /// default one. `None` is the default population.
    pub population: Option<Vec<String>>,
}

impl Default for CoveragePolicy {
    fn default() -> Self {
        Self {
            refinement: "L1".to_owned(),
            population: None,
        }
    }
}

/// PTO-SPEC's readiness rule: every instruction and every model is
/// executable, and each needs a test.
const PTO_EXECUTABLE: &[&str] = &[
    "kind=definition and attributes.pto_entity=instruction",
    "kind=model",
];

impl CoveragePolicy {
    /// A policy built into `ndf`, by name: `pto-executable`.
    pub fn named(name: &str) -> Result<Self, CompilerError> {
        match name {
            "pto-executable" => Ok(Self::with_population(PTO_EXECUTABLE)),
            _ => Err(CompilerError::Contract(format!(
                "unknown coverage policy: {name}"
            ))),
        }
    }

    /// The policy a manifest declares under `policies.coverage`, or the
    /// default one when it declares none.
    ///
    /// `policies.coverage.population` is a non-empty list of `ndf query`
    /// expressions. Any other key under `policies.coverage` is refused, so a
    /// misspelt policy fails instead of silently reporting the default.
    pub fn from_manifest(manifest: &ProjectManifest) -> Result<Self, CompilerError> {
        let Some(coverage) = manifest.policies.get("coverage") else {
            return Ok(Self::default());
        };
        let invalid =
            |detail: &str| CompilerError::Contract(format!("invalid policies.coverage: {detail}"));
        let coverage = coverage
            .as_mapping()
            .ok_or_else(|| invalid("expected a mapping"))?;
        if let Some(key) = coverage
            .keys()
            .find(|key| key.as_str() != Some("population"))
        {
            return Err(invalid(&format!("unknown key {key:?}")));
        }
        let Some(population) = coverage.get("population") else {
            return Ok(Self::default());
        };
        let expressions = population
            .as_sequence()
            .filter(|expressions| !expressions.is_empty())
            .ok_or_else(|| invalid("population must be a non-empty list of query expressions"))?
            .iter()
            .map(|expression| {
                expression
                    .as_str()
                    .ok_or_else(|| invalid("population must be a list of strings"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self::with_population(&expressions))
    }

    fn with_population(expressions: &[&str]) -> Self {
        Self {
            population: Some(expressions.iter().map(|&value| value.to_owned()).collect()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct CoverageReport {
    pub unverified: Vec<String>,
    pub open_items: Vec<String>,
    pub tbd: Vec<String>,
    /// With evidence: the URIs the policy expects something to verify.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub population: Option<Vec<String>>,
    /// With evidence: for each verified URI of the population, what verifies
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_by: Option<BTreeMap<String, Vec<Verifier>>>,
}

/// A node that verifies a clause, and the kind of evidence it is: a test's
/// `test_kind` when it has one, otherwise the node's kind.
#[derive(Debug, Clone, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Verifier {
    pub by: String,
    pub kind: String,
}

/// The coverage report under `policy`. `evidence` adds the `population` and
/// `verified_by` fields; without it the report has exactly its three lists,
/// and under the default policy it is the same report as before policies.
pub fn coverage(
    index: &NdfIndex,
    policy: &CoveragePolicy,
    evidence: bool,
) -> Result<CoverageReport, CompilerError> {
    let uris = index.coverage_uris(&policy.refinement)?;
    if policy.population.is_none() && !evidence {
        return Ok(CoverageReport {
            unverified: uris.unverified,
            open_items: uris.open_items,
            tbd: uris.tbd,
            population: None,
            verified_by: None,
        });
    }
    let population = population(index, policy)?;
    let mut verified_by = BTreeMap::<String, Vec<Verifier>>::new();
    for (target, by, kind) in index.verifiers()? {
        if population.contains(&target) {
            verified_by
                .entry(target)
                .or_default()
                .push(Verifier { by, kind });
        }
    }
    for verifiers in verified_by.values_mut() {
        verifiers.sort();
        verifiers.dedup();
    }
    let unverified = population
        .iter()
        .filter(|uri| !verified_by.contains_key(*uri))
        .cloned()
        .collect();
    Ok(CoverageReport {
        unverified,
        open_items: uris.open_items,
        tbd: uris.tbd,
        population: evidence.then(|| population.into_iter().collect()),
        verified_by: evidence.then_some(verified_by),
    })
}

/// The URIs of the population: the union of the policy's expressions, or
/// the default population written as one.
fn population(
    index: &NdfIndex,
    policy: &CoveragePolicy,
) -> Result<BTreeSet<String>, CompilerError> {
    let default = [format!(
        "kind=requirement and status=active and modality=must and refinement={}",
        policy.refinement
    )];
    let expressions = policy.population.as_deref().unwrap_or(&default);
    let mut population = BTreeSet::new();
    for expression in expressions {
        let nodes = query_nodes(index, expression).map_err(|error| {
            CompilerError::Contract(format!(
                "invalid coverage population expression {expression:?}: {error}"
            ))
        })?;
        population.extend(nodes.into_iter().map(|node| node.id));
    }
    Ok(population)
}
