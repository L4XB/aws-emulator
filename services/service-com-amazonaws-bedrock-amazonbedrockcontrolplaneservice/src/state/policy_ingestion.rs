// SPDX-License-Identifier: CC0-1.0

//! The policy definition a build workflow PRODUCES: the definition the build was started on,
//! with everything that start's own source content asks to be composed — ingested — into it.
//!
//! One file per concern of this service's store: WHICH corrections a repair's annotations make,
//! one annotation at a time, live in [`super::policy_repair`]; how a completed build PUBLISHES the
//! definition, and the reading of that definition's own quality, live with the rest of its result
//! assets ([`super::build_result_assets`]); and the record the definition is held on lives with
//! the rest of the build workflow family ([`super::automated_reasoning_policies`]). Here is only
//! the composition: what a build was given, plus what its content states, is what it produces.
//!
//! The bounds the model puts on a definition's three lists are stated here too, because they are
//! what a composition is held to: a definition composed out of a seed and a set of corrections is
//! still a definition the model admits.

use std::collections::BTreeSet;

use crate::ops::types::{
    AutomatedReasoningPolicyAnnotation, AutomatedReasoningPolicyBuildLogEntry,
    AutomatedReasoningPolicyDefinition,
};

use super::policy_repair::compose_repair_annotations;
use super::projections::policy_definition_content;

/// The most custom types a definition may state: `AutomatedReasoningPolicyDefinition$types` is
/// `@length(min: 0, max: 150)`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), so a composition
/// adds what fits and no more.
pub(super) const MAX_DEFINITION_TYPES: usize = 150;

/// The most variables a definition may state: `AutomatedReasoningPolicyDefinition$variables` is
/// `@length(min: 0, max: 600)`, on the same terms as [`MAX_DEFINITION_TYPES`].
pub(super) const MAX_DEFINITION_VARIABLES: usize = 600;

/// The most rules a definition may state: `AutomatedReasoningPolicyDefinition$rules` is
/// `@length(min: 0, max: 1500)`, on the same terms as [`MAX_DEFINITION_TYPES`].
pub(super) const MAX_DEFINITION_RULES: usize = 1500;

/// How many identifiers are tried for one added rule before it is left unadded: a bound on the
/// search for an id no rule of the definition carries, so composing into a definition that states
/// many rules still costs a bounded number of comparisons.
const MAX_RULE_ID_CANDIDATES: usize = 1000;

/// The policy definition a build PRODUCES: the definition it was started on, with the repair
/// corrections that start carried applied to it.
///
/// A build's `sourceContent` is what it is RUN ON, and what it produces is that content built: a
/// build started with repair annotations applies them, since they are "specific annotations or
/// modifications to apply during the policy repair process"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowRepairContent")`), so
/// the definition it emits carries the corrections the start stated ([`super::policy_repair`]).
///
/// A build whose source content states no correction publishes the definition it ran on as it
/// stands — including a build that ran on no definition at all, which publishes none.
#[must_use]
pub fn built_policy_definition(
    annotations: &[AutomatedReasoningPolicyAnnotation],
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> Option<AutomatedReasoningPolicyDefinition> {
    built_policy_definition_and_log(annotations, definition).0
}

/// The definition a build produces ([`built_policy_definition`]) together with the LOG of the
/// work that produced it: one entry per correction the build processed, stating the mutations of
/// the definition it performed ([`super::policy_build_log`]).
///
/// The two are made together because they are two readings of ONE piece of work: a correction
/// recorded as applied is a correction the definition carries, so deriving the log anywhere else
/// could report a step the definition does not show.
#[must_use]
pub fn built_policy_definition_and_log(
    annotations: &[AutomatedReasoningPolicyAnnotation],
    definition: Option<&AutomatedReasoningPolicyDefinition>,
) -> (
    Option<AutomatedReasoningPolicyDefinition>,
    Vec<AutomatedReasoningPolicyBuildLogEntry>,
) {
    if annotations.is_empty() {
        return (definition.cloned(), Vec::new());
    }
    let mut composed = policy_definition_content(definition);
    let log = compose_repair_annotations(&mut composed, annotations);
    // A build that was given no definition and whose corrections added nothing to one has
    // produced none, so it publishes none rather than an empty document.
    if definition.is_none() && !declares_logic(&composed) {
        return (None, log);
    }
    (Some(composed), log)
}

/// Whether `definition` declares anything at all — a custom type, a variable or a rule — which is
/// what makes it a policy definition rather than an empty document
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`).
fn declares_logic(definition: &AutomatedReasoningPolicyDefinition) -> bool {
    definition.types.iter().flatten().count()
        + definition.variables.iter().flatten().count()
        + definition.rules.iter().flatten().count()
        > 0
}

/// The ids of the rules `definition` states, which a freshly minted one is held apart from.
pub(super) fn rule_ids(definition: &AutomatedReasoningPolicyDefinition) -> BTreeSet<String> {
    definition
        .rules
        .iter()
        .flatten()
        .map(|rule| rule.id.clone())
        .collect()
}

/// A fresh `AutomatedReasoningPolicyDefinitionRuleId` for a rule composed INTO a definition, held
/// apart from the ids in `taken`: `^[A-Z][0-9A-Z]{11}$`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`). The rule's
/// expression is the caller's; its identity is this service's to mint, as every other identifier
/// of this family is.
///
/// Derived from the rule's own `expression` rather than minted from a counter, so one correction
/// applied to one definition names the rule it adds the same way however often it is applied. The
/// digest is the SHA-256 of the expression, rendered in upper-case hexadecimal — whose digits are
/// all digits the pattern admits — behind the leading letter the pattern requires, and `None`
/// where no candidate within the bound is an id the definition does not already carry, since a
/// second rule under one id is no definition at all.
pub(super) fn minted_rule_id(expression: &str, taken: &BTreeSet<String>) -> Option<String> {
    use ::sha2::{Digest, Sha256};

    (0..MAX_RULE_ID_CANDIDATES)
        .map(|attempt| {
            let digest = ::hex::encode_upper(Sha256::digest(format!("{attempt}:{expression}")));
            format!("R{}", digest.chars().take(11).collect::<String>())
        })
        .find(|minted| !taken.contains(minted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AutomatedReasoningPolicyAddVariableAnnotation, AutomatedReasoningPolicyDefinitionRule,
        AutomatedReasoningPolicyDefinitionVariable,
    };

    /// The definition a build is started on: one variable and one rule over it.
    fn seed() -> AutomatedReasoningPolicyDefinition {
        AutomatedReasoningPolicyDefinition {
            version: "1".to_string(),
            types: None,
            variables: Some(vec![AutomatedReasoningPolicyDefinitionVariable {
                name: "guest_count".to_string(),
                r#type: "int".to_string(),
                description: "how many guests the booking is for".to_string(),
            }]),
            rules: Some(vec![AutomatedReasoningPolicyDefinitionRule {
                id: "GUEST0000001".to_string(),
                expression: "guest_count <= 4".to_string(),
                alternate_expression: None,
            }]),
        }
    }

    /// One `addVariable` correction, as a repair's annotation list carries it.
    fn added(name: &str) -> AutomatedReasoningPolicyAnnotation {
        AutomatedReasoningPolicyAnnotation::addVariable(
            AutomatedReasoningPolicyAddVariableAnnotation {
                name: name.to_string(),
                r#type: "bool".to_string(),
                description: format!("whether {name} applies"),
            },
        )
    }

    /// A build carrying no correction publishes the definition it was started on, and one
    /// carrying corrections publishes that definition with them applied.
    #[test]
    fn a_build_produces_the_definition_it_ran_on_with_its_corrections() {
        let names = |definition: &AutomatedReasoningPolicyDefinition| {
            definition
                .variables
                .iter()
                .flatten()
                .map(|variable| variable.name.clone())
                .collect::<Vec<String>>()
        };

        let unchanged = built_policy_definition(&[], Some(&seed()))
            .expect("a build started on a definition produces one");
        assert_eq!(
            names(&unchanged),
            vec!["guest_count".to_string()],
            "a build carrying no correction must produce the definition it ran on, got \
             {unchanged:?}"
        );

        let repaired = built_policy_definition(&[added("perk000")], Some(&seed()))
            .expect("a build started on a definition produces one");
        assert_eq!(
            names(&repaired),
            vec!["guest_count".to_string(), "perk000".to_string()],
            "a build must produce the definition it ran on with its corrections applied, got \
             {repaired:?}"
        );
    }

    /// A build given no definition produces one only where its corrections state something: a
    /// build that was given nothing and told to change nothing has produced nothing.
    #[test]
    fn a_build_given_no_definition_produces_one_only_from_its_corrections() {
        assert!(
            built_policy_definition(&[], None).is_none(),
            "a build given no definition and no correction must produce none"
        );
        let composed = built_policy_definition(&[added("perk000")], None)
            .expect("a correction that declares a concept produces a definition");
        assert_eq!(
            composed
                .variables
                .iter()
                .flatten()
                .map(|variable| variable.name.as_str())
                .collect::<Vec<&str>>(),
            vec!["perk000"],
            "the definition a correction produced must declare what it stated, got {composed:?}"
        );
    }

    /// A minted rule id is one the model admits and one the definition does not already carry.
    #[test]
    fn a_minted_rule_id_is_one_the_model_admits_and_nothing_else_carries() {
        let first = minted_rule_id("guest_count >= 1", &BTreeSet::new())
            .expect("an id is minted for a rule a definition does not carry");
        assert!(
            first.len() == 12
                && first.starts_with('R')
                && first
                    .chars()
                    .all(|digit| digit.is_ascii_uppercase() || digit.is_ascii_digit()),
            "a minted id must match ^[A-Z][0-9A-Z]{{11}}$, got {first:?}"
        );
        assert_eq!(
            minted_rule_id("guest_count >= 1", &BTreeSet::new()).as_deref(),
            Some(first.as_str()),
            "one expression must mint one id however often it is composed"
        );
        let taken: BTreeSet<String> = [first.clone()].into_iter().collect();
        let second = minted_rule_id("guest_count >= 1", &taken)
            .expect("a further id is minted where the first is taken");
        assert_ne!(
            second, first,
            "an id the definition already carries must not be minted again, got {second:?}"
        );
    }
}
