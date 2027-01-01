// SPDX-License-Identifier: CC0-1.0

//! The BUILD LOG of an Automated Reasoning policy build workflow: what the build did to the
//! definition it ran on, one entry per correction it processed.
//!
//! One file per concern of this service's store: WHICH correction each annotation makes lives in
//! [`super::policy_repair`], the composition of a build's product out of what it was started on
//! lives in [`super::policy_ingestion`], and the catalogue of everything a completed build
//! published lives with the rest of its result assets ([`super::build_result_assets`]). Here is
//! only the log.
//!
//! A build log is "detailed logging information about the policy build process, including steps
//! taken, decisions made, and any issues encountered"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildLog")`), and each of its
//! entries names "the annotation or operation that was being processed when this log entry was
//! created", the `status` of that step and the "specific build steps that were executed"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildLogEntry")`). So the log of a
//! build is read off the corrections that build applied: one entry per annotation it processed,
//! carrying the annotation itself, whether it was applied, and one build step per MUTATION of the
//! definition it performed.

use crate::ops::types::{
    AutomatedReasoningPolicyAnnotation, AutomatedReasoningPolicyBuildLogEntry,
    AutomatedReasoningPolicyBuildStep, AutomatedReasoningPolicyBuildStepContext,
    AutomatedReasoningPolicyMutation,
};

/// `AutomatedReasoningPolicyAnnotationStatus$APPLIED` — the status of a correction the build
/// carried out (`smithy_query(query="shape",shape="AutomatedReasoningPolicyAnnotationStatus")`).
pub const ANNOTATION_STATUS_APPLIED: &str = "APPLIED";

/// `AutomatedReasoningPolicyAnnotationStatus$FAILED` — the status of a correction the build did
/// NOT carry out: one naming an element the definition does not state, one adding an element it
/// already states, and one whose change only a language model could derive, each of which leaves
/// the definition exactly as it stood ([`super::policy_repair`]).
pub const ANNOTATION_STATUS_FAILED: &str = "FAILED";

/// One entry of a build's log: the `annotation` it processed and the `mutations` of the
/// definition that processing performed.
///
/// A correction that performed no mutation changed nothing, so its step is the one the enum names
/// for a correction that was not applied ([`ANNOTATION_STATUS_FAILED`]); every other one is
/// `APPLIED` and states one build step per mutation it made, whose `context` is that mutation —
/// "indicates that this build step involved modifying the policy structure"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildStepContext")`).
///
/// A step carries NO messages: `messages` are "messages generated during this build step,
/// including informational messages, warnings, and error details"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildStep")`), and applying a
/// correction this service reads generates none — the mutation is the whole of what it did.
#[must_use]
pub fn build_log_entry(
    annotation: &AutomatedReasoningPolicyAnnotation,
    mutations: Vec<AutomatedReasoningPolicyMutation>,
) -> AutomatedReasoningPolicyBuildLogEntry {
    let status = if mutations.is_empty() {
        ANNOTATION_STATUS_FAILED
    } else {
        ANNOTATION_STATUS_APPLIED
    };
    AutomatedReasoningPolicyBuildLogEntry {
        annotation: annotation.clone(),
        status: status.to_string(),
        build_steps: mutations
            .into_iter()
            .map(|mutation| AutomatedReasoningPolicyBuildStep {
                context: AutomatedReasoningPolicyBuildStepContext::Mutation(mutation),
                prior_element: None,
                messages: Vec::new(),
            })
            .collect(),
    }
}
