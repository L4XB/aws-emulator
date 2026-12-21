// SPDX-License-Identifier: CC0-1.0

//! Which VARIABLES a declared action's configuration may refer to.
//!
//! Split out of [`super`] so one file holds one concern (and so neither file grows past
//! the project's file-length limit); every name stays re-exported from `crate::state`,
//! which is where the handlers reach it. The rule below is applied by the ONE declaration
//! validator every operation that takes a `PipelineDeclaration` runs
//! ([`super::validate_declaration`]), so `CreatePipeline` and `UpdatePipeline` judge a
//! declaration alike.
//!
//! # A reference names a namespace the declaration brings into existence
//!
//! An action's configuration value refers to a variable of its execution as
//! `#{<namespace>.<key>}` ([`super::references`]), and a `#{...}` reference is resolved
//! against the variables the execution carries
//! (`super::PipelineExecutionRecord::resolution_variables`) — which is a set the
//! DECLARATION decides, namespace by namespace:
//!
//! * `variables` holds the pipeline-level variables `PipelineDeclaration$variables`
//!   declares and `StartPipelineExecution` overrides, so that namespace exists for a
//!   declaration that declares one;
//! * the service's own built-ins live under [`super::BUILT_IN_VARIABLE_NAMESPACE`], which
//!   every execution of every pipeline carries without declaring anything;
//! * every other namespace is one an ACTION declares (`ActionDeclaration$namespace`,
//!   "the variable namespace associated with the action — all variables produced as
//!   output by this action fall under this namespace"), and its values are output
//!   variables that action publishes AS IT RUNS, so the namespace exists for the actions
//!   that run AFTER it: those of a later stage, and those of its own stage at a higher
//!   `runOrder` ("the order in which actions are run" within the stage), which is what
//!   the engine resolves such a reference for
//!   (`super::PipelineExecutionRecord::variables_map`).
//!
//! A reference naming anything else names a variable no execution of this pipeline can
//! ever carry — a mistyped namespace, or one declared by an action that runs no earlier —
//! so the action would run with the reference text itself where a value belongs. That is a
//! defect of the ACTION declaration carrying the reference, so it is refused as
//! `InvalidActionDeclarationException` ([`super::DeclarationProblem::Action`]), naming
//! every offending reference by where it was declared: the stage, the action, the
//! configuration key and the reference's own text.
//!
//! Only the KEY is left unjudged: an action publishes its output variables as it runs, so
//! which keys a namespace holds is not a fact the declaration states.

use std::collections::{BTreeMap, BTreeSet};

use super::jobs::MAX_MESSAGE_LENGTH;
use super::references::{referenced_names, VARIABLE_REFERENCE_PREFIX};
use super::{DeclarationProblem, BUILT_IN_VARIABLE_NAMESPACE, VARIABLES_NAMESPACE};
use crate::ops::types::{ActionDeclaration, PipelineDeclaration};

/// ONE configuration value's reference to a namespace the declaration does not bring into
/// existence: where it was declared, and the text that refers to it.
struct UnknownNamespaceReference<'a> {
    /// The stage holding the action whose configuration carries the reference.
    stage: &'a str,
    /// That action's declared name.
    action: &'a str,
    /// The configuration key whose value carries the reference.
    key: &'a str,
    /// The reference's own text, between the `#{` and the `}` that delimit it.
    reference: &'a str,
}

/// The sentence `InvalidActionDeclarationException` opens with for a declaration whose
/// configuration refers to a namespace that does not exist: what a reference has to look
/// like, and that the references listed after it name no namespace.
///
/// Entirely fixed text — the offending references are listed after it, one per line.
const UNKNOWN_NAMESPACE_PREAMBLE: &str =
    "Valid format for a pipeline execution variable reference is a namespace and a key \
     separated by a period (.). The following pipeline execution variables are \
     referencing a namespace that does not exist.";

/// The message `InvalidActionDeclarationException` carries for a declaration referring to
/// namespaces it does not bring into existence: the fixed preamble, then ONE line per
/// offending reference naming where it was declared.
///
/// Each line labels the four values a caller needs to find the reference in its own
/// declaration — the stage, the action, the configuration key and the reference text —
/// each bracketed, and every one of them is read off the declaration rather than chosen
/// here.
///
/// The list is held to the length the member carrying it is modelled for
/// ([`MAX_MESSAGE_LENGTH`]): the lines that fit are named, so a declaration carrying
/// hundreds of bad references cannot grow the refusal past the member that has to carry
/// it.
fn unknown_namespace_message(offenders: &[UnknownNamespaceReference<'_>]) -> String {
    let mut message = UNKNOWN_NAMESPACE_PREAMBLE.to_string();
    for offender in offenders {
        let line = format!(
            "\nStageName=[{}], ActionName=[{}], ActionConfigurationKey=[{}], \
             VariableReferenceText=[{}]",
            offender.stage, offender.action, offender.key, offender.reference
        );
        if message.len() + line.len() > MAX_MESSAGE_LENGTH {
            break;
        }
        message.push_str(&line);
    }
    message
}

/// Refuse a declaration whose action configurations refer to namespaces the declaration
/// does not bring into existence (see this module's note for the rule).
///
/// The walk is one pass over the stages in declaration order, and within a stage over its
/// actions in `runOrder` order, carrying the namespaces the actions that run BEFORE the
/// current ones declare: a reference is judged against exactly the namespaces that have
/// published values by the time its action runs, and a run order's own namespaces are
/// added only once that run order has been judged — so no action can refer to what it or
/// a parallel sibling publishes.
///
/// One action's configuration is a map, whose iteration order comes from a per-process
/// hash seed, so its keys are walked in SORTED order — a declaration is refused with the
/// same message on every call.
pub fn validate_variable_references(
    declaration: &PipelineDeclaration,
) -> Result<(), DeclarationProblem> {
    // The namespaces that exist for every action of this declaration, whichever stage it
    // is in: the service's own built-ins, and the pipeline-level variables when the
    // declaration declares any.
    let mut namespaces: BTreeSet<&str> = BTreeSet::new();
    namespaces.insert(BUILT_IN_VARIABLE_NAMESPACE);
    if declaration
        .variables
        .as_ref()
        .is_some_and(|variables| !variables.is_empty())
    {
        namespaces.insert(VARIABLES_NAMESPACE);
    }

    let mut offenders: Vec<UnknownNamespaceReference<'_>> = Vec::new();
    for stage in &declaration.stages {
        // The stage's actions in the order they RUN, each run order's actions together:
        // the group is what decides which namespaces the next group may refer to.
        let mut by_run_order: BTreeMap<i32, Vec<&ActionDeclaration>> = BTreeMap::new();
        for action in &stage.actions {
            by_run_order
                .entry(super::run_order(action))
                .or_default()
                .push(action);
        }
        for group in by_run_order.values() {
            for action in group {
                let configuration: BTreeMap<&str, &str> = action
                    .configuration
                    .iter()
                    .flatten()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect();
                for (key, value) in configuration {
                    for reference in referenced_names(value, VARIABLE_REFERENCE_PREFIX) {
                        // A reference the declaration spells with no key at all names no
                        // variable of any namespace, and nothing here can say which
                        // namespace it meant: it is left to the action, which sees the
                        // reference text itself.
                        let Some((namespace, _)) = reference.split_once('.') else {
                            continue;
                        };
                        if !namespaces.contains(namespace) {
                            offenders.push(UnknownNamespaceReference {
                                stage: &stage.name,
                                action: &action.name,
                                key,
                                reference,
                            });
                        }
                    }
                }
            }
            // What this run order's actions publish is available to the ones that run
            // after them.
            namespaces.extend(
                group
                    .iter()
                    .filter_map(|action| action.namespace.as_deref())
                    .filter(|namespace| !namespace.is_empty()),
            );
        }
    }

    if offenders.is_empty() {
        return Ok(());
    }
    Err(DeclarationProblem::Action(unknown_namespace_message(
        &offenders,
    )))
}
