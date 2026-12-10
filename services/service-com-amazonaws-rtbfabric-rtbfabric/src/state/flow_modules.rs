// SPDX-License-Identifier: CC0-1.0

//! The bound on the modules one link's flow holds, and its ONE application.
//!
//! What one link may hold is a property of the LINK rather than of the operation
//! that fills it, so the comparison, the bound and the words the refusal states
//! live here once and both writes that fill a link's flow are held to them: the
//! flow-configuration write ([`modules_in_flows`] counts the modules the stated
//! configuration holds) and the module-flow write
//! ([`accept_link_module_flow`](super::ComAmazonawsRtbfabricRtbfabricState::accept_link_module_flow)).
//! Stated once, the two cannot drift apart in the comparison, in the bound or in
//! the wording — the same reason every other bound of this crate is applied
//! through one named function
//! ([`tag_count_within_quota`](super::tag_count_within_quota) for the per-resource
//! tag bound).
//!
//! Each application measures the flow the CALL states and refuses it BEFORE
//! anything is written, so the store never holds more than this many modules for
//! a link and a refused call leaves the record as it was.

use crate::ops::types::{Flow, FlowPipeline};

/// How many modules one link's flow holds before the write that fills it refuses
/// with the modelled `ServiceQuotaExceededException` (HTTP 402).
///
/// AWS publishes no per-flow module count, so this bound is the emulator's own,
/// for the same reason as [`GATEWAY_QUOTA`](super::GATEWAY_QUOTA): it is what
/// stops one link's stored flow growing without end, while sitting far above any
/// flow an emulator serves. It is checked against the flow the call states,
/// BEFORE that flow is stored, so the store never holds more than this many
/// modules for a link.
pub const FLOW_MODULES_PER_LINK_QUOTA: usize = 100;

/// The one application of [`FLOW_MODULES_PER_LINK_QUOTA`]: `Ok(())` when a flow of
/// `stated` modules is within the bound, otherwise the message the refusal states.
///
/// Called by every write that fills a link's flow, since the bound belongs to the
/// link and not to one operation: the flow-configuration write counts the modules
/// its pipelines hold ([`modules_in_flows`]) and the module-flow write counts the
/// modules it was handed.
pub fn flow_modules_within_quota(stated: usize) -> Result<(), String> {
    if stated > FLOW_MODULES_PER_LINK_QUOTA {
        return Err(format!(
            "this emulator holds a limit of {FLOW_MODULES_PER_LINK_QUOTA} modules in a link's \
             module flow"
        ));
    }
    Ok(())
}

/// How many modules the flow configuration `flows` states in all — what
/// [`flow_modules_within_quota`] holds a flow-configuration write to.
///
/// Every module of every pipeline counts, whichever shape the pipeline has: a
/// sequential pipeline runs the modules it lists, and a phased one runs the
/// modules of each of its phases, so what the link would hold is the modules of
/// all of them together.
pub fn modules_in_flows(flows: &[Flow]) -> usize {
    flows
        .iter()
        .map(|flow| match &flow.pipeline {
            FlowPipeline::Sequential(pipeline) => pipeline.modules.len(),
            FlowPipeline::Phased(pipeline) => {
                pipeline.phases.iter().map(|phase| phase.modules.len()).sum()
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::{flow_modules_within_quota, modules_in_flows, FLOW_MODULES_PER_LINK_QUOTA};
    use crate::ops::types::{
        Flow, FlowModule, FlowPhase, FlowPipeline, PhasedPipeline, SequentialPipeline,
    };

    /// `count` modules of a pipeline, each with the members a module needs to
    /// exist (`smithy_query(query="shape", shape="FlowModule")`).
    fn flow_modules(count: usize) -> Vec<FlowModule> {
        (0..count)
            .map(|at| FlowModule {
                name: format!("Module-{at}"),
                module_version_arn:
                    "arn:aws:rtbfabric:us-east-1::modules/module-observe/versions/2.0.0"
                        .to_string(),
                ..FlowModule::default()
            })
            .collect()
    }

    /// A flow whose modules run one after another.
    fn sequential(count: usize) -> Flow {
        Flow {
            name: "Main".to_string(),
            pipeline: FlowPipeline::Sequential(SequentialPipeline {
                modules: flow_modules(count),
            }),
        }
    }

    /// A flow of `phases` phases, each holding `per_phase` modules.
    fn phased(phases: usize, per_phase: usize) -> Flow {
        Flow {
            name: "Main".to_string(),
            pipeline: FlowPipeline::Phased(PhasedPipeline {
                phases: (0..phases)
                    .map(|_| FlowPhase {
                        modules: flow_modules(per_phase),
                    })
                    .collect(),
            }),
        }
    }

    /// The bound holds at the bound and refuses one module past it, in the one
    /// wording both writes state — the comparison is `>`, so a flow OF the bound
    /// is taken.
    #[test]
    fn a_flow_is_within_the_bound_up_to_it_and_past_it_is_refused() {
        let refusal = format!(
            "this emulator holds a limit of {FLOW_MODULES_PER_LINK_QUOTA} modules in a link's \
             module flow"
        );
        // Each row is how many modules a write states: no module at all, one, the
        // bound itself and each side of it, and far past it.
        for (case, stated, expected) in [
            ("no module at all", 0, Ok(())),
            ("one module", 1, Ok(())),
            (
                "one module short of the bound",
                FLOW_MODULES_PER_LINK_QUOTA - 1,
                Ok(()),
            ),
            ("the bound itself", FLOW_MODULES_PER_LINK_QUOTA, Ok(())),
            (
                "one module past the bound",
                FLOW_MODULES_PER_LINK_QUOTA + 1,
                Err(refusal.clone()),
            ),
            (
                "far past the bound",
                FLOW_MODULES_PER_LINK_QUOTA * 10,
                Err(refusal.clone()),
            ),
        ] {
            let answered = flow_modules_within_quota(stated);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?} for {stated} modules, got {answered:?}"
            );
        }
    }

    /// A flow configuration states the modules of every pipeline it holds,
    /// whichever shape that pipeline has.
    #[test]
    fn a_configurations_modules_are_the_modules_of_its_pipelines() {
        // Each row is a configuration and the modules it states in all. The rows
        // differ in the pipeline's shape, in how many modules and phases it holds
        // and in whether any flow is stated at all.
        for (case, flows, expected) in [
            ("no flow at all", Vec::new(), 0),
            ("a sequential pipeline of one module", vec![sequential(1)], 1),
            (
                "a sequential pipeline of several modules",
                vec![sequential(8)],
                8,
            ),
            ("a phased pipeline of one phase", vec![phased(1, 3)], 3),
            ("a phased pipeline of several phases", vec![phased(8, 8)], 64),
            ("a phase holding no module", vec![phased(2, 0)], 0),
            (
                "a sequential and a phased flow together",
                vec![sequential(2), phased(3, 2)],
                8,
            ),
        ] {
            let counted = modules_in_flows(&flows);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} modules stated, got {counted}"
            );
        }
    }
}
