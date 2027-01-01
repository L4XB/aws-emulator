// SPDX-License-Identifier: CC0-1.0

//! APPLYING the repair annotations a build workflow was started with to the policy definition
//! that build produces.
//!
//! One file per concern of this service's store: the annotation SET a workflow holds and the
//! digest that identifies it live in [`super::annotations`], the composition of a build's product
//! out of what it was started on lives in [`super::policy_ingestion`], and what a build PUBLISHES
//! once the corrections have been applied lives with the rest of its result assets
//! ([`super::build_result_assets`]).
//!
//! A repair build is started with "the assets and instructions needed for a policy repair
//! workflow", whose annotations are "specific annotations or modifications to apply during the
//! policy repair process, such as rule corrections or variable updates"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowRepairContent")`), so
//! each annotation is a MODIFICATION of the definition that build emits: the union's own
//! documentation says what each one does — add, update or delete a custom type, a variable or a
//! rule — and they are applied in the order the start stated them, since one annotation may act on
//! what an earlier one added. A correction naming an element the definition does not state, or
//! adding one it already states, changes nothing: the definition says what it said.
//!
//! Four of the thirteen corrections state no edit of the definition's text at all: each asks for
//! policy elements to be DERIVED, by the model Amazon Bedrock performs that derivation with
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotation")`) —
//! `addRuleFromNaturalLanguage` "converting natural language descriptions into formal logical
//! expressions", `ingestContent` "extracting additional rules and concepts",
//! `updateFromRulesFeedback` and `updateFromScenarioFeedback` re-authoring named rules from how
//! they "performed during testing or validation". No language model runs in this emulator and
//! nothing here pretends otherwise, which is the same stance the inference surfaces of
//! `service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice` take: logic nothing derived
//! is not written into a policy definition as though a model had derived it. Those four therefore
//! leave the definition exactly as it stands, and the nine corrections that STATE their edit are
//! applied in full.

use crate::ops::types::{
    AutomatedReasoningPolicyAddRuleMutation, AutomatedReasoningPolicyAddTypeMutation,
    AutomatedReasoningPolicyAddVariableMutation, AutomatedReasoningPolicyAnnotation,
    AutomatedReasoningPolicyBuildLogEntry, AutomatedReasoningPolicyDefinition,
    AutomatedReasoningPolicyDefinitionRule, AutomatedReasoningPolicyDefinitionType,
    AutomatedReasoningPolicyDefinitionTypeValue, AutomatedReasoningPolicyDefinitionVariable,
    AutomatedReasoningPolicyDeleteRuleMutation, AutomatedReasoningPolicyDeleteTypeMutation,
    AutomatedReasoningPolicyDeleteVariableMutation, AutomatedReasoningPolicyMutation,
    AutomatedReasoningPolicyTypeValueAnnotation, AutomatedReasoningPolicyUpdateRuleMutation,
    AutomatedReasoningPolicyUpdateTypeAnnotation, AutomatedReasoningPolicyUpdateTypeMutation,
    AutomatedReasoningPolicyUpdateVariableAnnotation,
    AutomatedReasoningPolicyUpdateVariableMutation,
};

use super::policy_build_log::build_log_entry;
use super::policy_ingestion::{
    minted_rule_id, rule_ids, MAX_DEFINITION_RULES, MAX_DEFINITION_TYPES, MAX_DEFINITION_VARIABLES,
};

/// Apply `annotations` to `definition`, in the order the start stated them, and report the LOG
/// of that work: one entry per correction processed, carrying the mutations it performed
/// ([`super::policy_build_log`]).
pub(super) fn compose_repair_annotations(
    definition: &mut AutomatedReasoningPolicyDefinition,
    annotations: &[AutomatedReasoningPolicyAnnotation],
) -> Vec<AutomatedReasoningPolicyBuildLogEntry> {
    annotations
        .iter()
        .map(|annotation| {
            let mutations = apply_annotation(definition, annotation);
            build_log_entry(annotation, mutations)
        })
        .collect()
}

/// Apply ONE correction to `definition`, as the member of `AutomatedReasoningPolicyAnnotation`
/// it is documents it, and report the MUTATIONS of the definition it performed — none at all
/// where the definition says what it said.
fn apply_annotation(
    definition: &mut AutomatedReasoningPolicyDefinition,
    annotation: &AutomatedReasoningPolicyAnnotation,
) -> Vec<AutomatedReasoningPolicyMutation> {
    match annotation {
        AutomatedReasoningPolicyAnnotation::addType(added) => {
            if declares_type(definition, &added.name) {
                return Vec::new();
            }
            let types = definition.types.get_or_insert_with(Vec::new);
            if types.len() >= MAX_DEFINITION_TYPES {
                return Vec::new();
            }
            let declared = AutomatedReasoningPolicyDefinitionType {
                name: added.name.clone(),
                description: Some(added.description.clone()),
                values: added.values.clone(),
            };
            types.push(declared.clone());
            vec![AutomatedReasoningPolicyMutation::addType(
                AutomatedReasoningPolicyAddTypeMutation { r#type: declared },
            )]
        }
        AutomatedReasoningPolicyAnnotation::updateType(updated) => update_type(definition, updated),
        AutomatedReasoningPolicyAnnotation::deleteType(deleted) => {
            if !declares_type(definition, &deleted.name) {
                return Vec::new();
            }
            if let Some(types) = definition.types.as_mut() {
                types.retain(|declared| declared.name != deleted.name);
            }
            vec![AutomatedReasoningPolicyMutation::deleteType(
                AutomatedReasoningPolicyDeleteTypeMutation {
                    name: deleted.name.clone(),
                },
            )]
        }
        AutomatedReasoningPolicyAnnotation::addVariable(added) => {
            if declares_variable(definition, &added.name) {
                return Vec::new();
            }
            let variables = definition.variables.get_or_insert_with(Vec::new);
            if variables.len() >= MAX_DEFINITION_VARIABLES {
                return Vec::new();
            }
            let variable = AutomatedReasoningPolicyDefinitionVariable {
                name: added.name.clone(),
                r#type: added.r#type.clone(),
                description: added.description.clone(),
            };
            variables.push(variable.clone());
            vec![AutomatedReasoningPolicyMutation::addVariable(
                AutomatedReasoningPolicyAddVariableMutation { variable },
            )]
        }
        AutomatedReasoningPolicyAnnotation::updateVariable(updated) => {
            update_variable(definition, updated)
        }
        AutomatedReasoningPolicyAnnotation::deleteVariable(deleted) => {
            if !declares_variable(definition, &deleted.name) {
                return Vec::new();
            }
            if let Some(variables) = definition.variables.as_mut() {
                variables.retain(|variable| variable.name != deleted.name);
            }
            vec![AutomatedReasoningPolicyMutation::deleteVariable(
                AutomatedReasoningPolicyDeleteVariableMutation {
                    name: deleted.name.clone(),
                },
            )]
        }
        AutomatedReasoningPolicyAnnotation::addRule(added) => {
            if definition
                .rules
                .iter()
                .flatten()
                .any(|rule| rule.expression == added.expression)
            {
                return Vec::new();
            }
            let Some(id) = minted_rule_id(&added.expression, &rule_ids(definition)) else {
                return Vec::new();
            };
            let rules = definition.rules.get_or_insert_with(Vec::new);
            if rules.len() >= MAX_DEFINITION_RULES {
                return Vec::new();
            }
            let rule = AutomatedReasoningPolicyDefinitionRule {
                id,
                expression: added.expression.clone(),
                alternate_expression: None,
            };
            rules.push(rule.clone());
            vec![AutomatedReasoningPolicyMutation::addRule(
                AutomatedReasoningPolicyAddRuleMutation { rule },
            )]
        }
        AutomatedReasoningPolicyAnnotation::updateRule(updated) => {
            let mut performed: Vec<AutomatedReasoningPolicyMutation> = Vec::new();
            for rule in definition.rules.iter_mut().flatten() {
                if rule.id == updated.rule_id {
                    rule.expression = updated.expression.clone();
                    // The human-readable form was the form of the expression this correction
                    // replaced, so it is no longer that rule's: a build states one for every rule
                    // it publishes ([`super::published_build_definition`]).
                    rule.alternate_expression = None;
                    performed.push(AutomatedReasoningPolicyMutation::updateRule(
                        AutomatedReasoningPolicyUpdateRuleMutation { rule: rule.clone() },
                    ));
                }
            }
            performed
        }
        AutomatedReasoningPolicyAnnotation::deleteRule(deleted) => {
            if !definition
                .rules
                .iter()
                .flatten()
                .any(|rule| rule.id == deleted.rule_id)
            {
                return Vec::new();
            }
            if let Some(rules) = definition.rules.as_mut() {
                rules.retain(|rule| rule.id != deleted.rule_id);
            }
            vec![AutomatedReasoningPolicyMutation::deleteRule(
                AutomatedReasoningPolicyDeleteRuleMutation {
                    id: deleted.rule_id.clone(),
                },
            )]
        }
        // The four corrections whose change is DERIVED by a model, as this module's
        // documentation states: nothing here derives policy logic, so the definition is left as
        // it stands rather than carrying elements no derivation produced.
        AutomatedReasoningPolicyAnnotation::addRuleFromNaturalLanguage(_)
        | AutomatedReasoningPolicyAnnotation::ingestContent(_)
        | AutomatedReasoningPolicyAnnotation::updateFromRulesFeedback(_)
        | AutomatedReasoningPolicyAnnotation::updateFromScenarioFeedback(_) => Vec::new(),
    }
}

/// Whether `definition` declares a custom type named `name`.
fn declares_type(definition: &AutomatedReasoningPolicyDefinition, name: &str) -> bool {
    definition
        .types
        .iter()
        .flatten()
        .any(|declared| declared.name == name)
}

/// Whether `definition` declares a variable named `name`.
fn declares_variable(definition: &AutomatedReasoningPolicyDefinition, name: &str) -> bool {
    definition
        .variables
        .iter()
        .flatten()
        .any(|variable| variable.name == name)
}

/// Apply an `updateType` correction: "an operation to modify an existing custom type in the
/// policy, such as changing its name, description, or allowed values".
///
/// A type RENAMED is renamed wherever the definition names it: the variables declared of it are
/// declared of its new name, so the definition's variables go on resolving to a type it declares.
/// An absent member changes nothing — the correction states what it changes — and a correction
/// naming a type the definition does not declare changes nothing at all.
fn update_type(
    definition: &mut AutomatedReasoningPolicyDefinition,
    updated: &AutomatedReasoningPolicyUpdateTypeAnnotation,
) -> Vec<AutomatedReasoningPolicyMutation> {
    // The type's own members first, and the variables declared of it once that borrow is done.
    let (performed, new_name) = {
        let Some(declared) = definition
            .types
            .iter_mut()
            .flatten()
            .find(|declared| declared.name == updated.name)
        else {
            return Vec::new();
        };
        if let Some(description) = updated.description.as_ref() {
            declared.description = Some(description.clone());
        }
        for value in &updated.values {
            apply_type_value(declared, value);
        }
        let renamed = updated.new_name.as_ref().filter(|name| **name != updated.name);
        if let Some(new_name) = renamed {
            declared.name = new_name.clone();
        }
        // A correction that states no member of the type states no change to it, so nothing was
        // mutated however well it named the type.
        let stated = updated.description.is_some() || !updated.values.is_empty() || renamed.is_some();
        (
            stated
                .then(|| {
                    AutomatedReasoningPolicyMutation::updateType(
                        AutomatedReasoningPolicyUpdateTypeMutation {
                            r#type: declared.clone(),
                        },
                    )
                })
                .into_iter()
                .collect::<Vec<AutomatedReasoningPolicyMutation>>(),
            renamed.cloned(),
        )
    };
    if let Some(new_name) = new_name {
        for variable in definition.variables.iter_mut().flatten() {
            if variable.r#type == updated.name {
                variable.r#type = new_name.clone();
            }
        }
    }
    performed
}

/// Apply one `AutomatedReasoningPolicyTypeValueAnnotation` — the correction to ONE value of a
/// custom type — to the type it was stated for.
fn apply_type_value(
    declared: &mut AutomatedReasoningPolicyDefinitionType,
    value: &AutomatedReasoningPolicyTypeValueAnnotation,
) {
    match value {
        AutomatedReasoningPolicyTypeValueAnnotation::addTypeValue(added) => {
            if declared.values.iter().any(|held| held.value == added.value) {
                return;
            }
            declared
                .values
                .push(AutomatedReasoningPolicyDefinitionTypeValue {
                    value: added.value.clone(),
                    description: added.description.clone(),
                });
        }
        AutomatedReasoningPolicyTypeValueAnnotation::updateTypeValue(updated) => {
            for held in &mut declared.values {
                if held.value != updated.value {
                    continue;
                }
                if let Some(new_value) = updated.new_value.as_ref() {
                    held.value = new_value.clone();
                }
                if let Some(description) = updated.description.as_ref() {
                    held.description = Some(description.clone());
                }
            }
        }
        AutomatedReasoningPolicyTypeValueAnnotation::deleteTypeValue(deleted) => {
            declared.values.retain(|held| held.value != deleted.value);
        }
    }
}

/// Apply an `updateVariable` correction: "an operation to modify an existing variable in the
/// policy, such as changing its name, type, or description".
///
/// A variable RENAMED is renamed wherever the definition names it: the rules written over it are
/// written over its new name, so a repair that renames a concept leaves every rule about that
/// concept still about it. The rename is read at word boundaries with the maintained
/// regular-expression engine, over the name ESCAPED — the name is text a request carried, so it is
/// matched as the characters it is rather than as a pattern — and the name is bounded by its own
/// member (`@length(1, 64)`) as the corrections one start may carry are by theirs
/// (`AutomatedReasoningPolicyAnnotationList` is `@length(min: 0, max: 10)`).
fn update_variable(
    definition: &mut AutomatedReasoningPolicyDefinition,
    updated: &AutomatedReasoningPolicyUpdateVariableAnnotation,
) -> Vec<AutomatedReasoningPolicyMutation> {
    // The variable's own members first, and the rules written over it once that borrow is done.
    let (performed, new_name) = {
        let Some(variable) = definition
            .variables
            .iter_mut()
            .flatten()
            .find(|variable| variable.name == updated.name)
        else {
            return Vec::new();
        };
        if let Some(description) = updated.description.as_ref() {
            variable.description = description.clone();
        }
        let renamed = updated.new_name.as_ref().filter(|name| **name != updated.name);
        if let Some(new_name) = renamed {
            variable.name = new_name.clone();
        }
        // As with a type's own correction: one stating no member of the variable states no change
        // to it.
        let stated = updated.description.is_some() || renamed.is_some();
        (
            stated
                .then(|| {
                    AutomatedReasoningPolicyMutation::updateVariable(
                        AutomatedReasoningPolicyUpdateVariableMutation {
                            variable: variable.clone(),
                        },
                    )
                })
                .into_iter()
                .collect::<Vec<AutomatedReasoningPolicyMutation>>(),
            renamed.cloned(),
        )
    };
    let Some(new_name) = new_name else {
        return performed;
    };
    let Ok(named) = ::regex::Regex::new(&format!(r"\b{}\b", ::regex::escape(&updated.name))) else {
        return performed;
    };
    for rule in definition.rules.iter_mut().flatten() {
        rule.expression = named
            .replace_all(&rule.expression, new_name.as_str())
            .into_owned();
    }
    performed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AutomatedReasoningPolicyAddVariableAnnotation,
        AutomatedReasoningPolicyDeleteRuleAnnotation,
    };

    /// The definition a repair is applied to: one variable and one rule over it.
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

    /// Each correction a repair carries is applied to the definition it emits: a variable it adds
    /// is declared, a rule it deletes is gone, and a correction naming what is already there adds
    /// no second copy of it.
    #[test]
    fn a_repairs_corrections_are_applied_in_order() {
        let mut definition = seed();
        let added = |name: &str| {
            AutomatedReasoningPolicyAnnotation::addVariable(
                AutomatedReasoningPolicyAddVariableAnnotation {
                    name: name.to_string(),
                    r#type: "bool".to_string(),
                    description: format!("whether {name} applies"),
                },
            )
        };
        compose_repair_annotations(
            &mut definition,
            &[
                added("perk000"),
                added("perk001"),
                added("perk000"),
                AutomatedReasoningPolicyAnnotation::deleteRule(
                    AutomatedReasoningPolicyDeleteRuleAnnotation {
                        rule_id: "GUEST0000001".to_string(),
                    },
                ),
            ],
        );

        let names: Vec<&str> = definition
            .variables
            .iter()
            .flatten()
            .map(|variable| variable.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["guest_count", "perk000", "perk001"],
            "every annotated variable must be declared beside the seed's own, got {names:?}"
        );
        assert_eq!(
            definition.rules.iter().flatten().count(),
            0,
            "the annotated rule must be gone, got {definition:?}"
        );
    }
}
