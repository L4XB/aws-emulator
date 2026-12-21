// SPDX-License-Identifier: CC0-1.0

//! The SELECTIVE EXECUTION slice of a pipeline run: what a run may select, which source run
//! it may reuse, and the step rows it reports for the steps it did not re-run.
//!
//! A selective run performs some of its pipeline's steps and takes the rest from a
//! reference run. `SelectiveExecutionConfig$SourcePipelineExecutionArn` names that run —
//! "used to copy input collaterals needed for the selected steps to run. The execution
//! status of the pipeline can be either `Failed` or `Success`" — and it "is required if the
//! steps you specify for `SelectedSteps` depend on output collaterals from any
//! non-specified pipeline steps"
//! (`smithy_query(query="shape",shape="SelectiveExecutionConfig")`). So this module holds
//! the two admission rules those sentences state, and the projection of the run they admit:
//! every step of the definition is reported, the re-run ones from this run's own dispatch
//! and the others from the source run, tagged with the source they were reused from.

use super::*;

/// The `PipelineExecutionStatus` values a run never leaves — the statuses in which the work
/// it was to perform is over, whatever became of it.
///
/// `smithy_query(query="shape",shape="PipelineExecutionStatus")` names six; the two left
/// out are the ones a run is still moving through (`Executing` and `Stopping`).
pub const PIPELINE_EXECUTION_TERMINAL_STATUSES: [&str; 4] = [
    PIPELINE_EXECUTION_STATUS_SUCCEEDED,
    PIPELINE_EXECUTION_STATUS_FAILED,
    PIPELINE_EXECUTION_STATUS_STOPPED,
    PIPELINE_EXECUTION_STATUS_COMPLETED_WITH_FAILURES,
];

/// Whether a run in `status` can be the SOURCE of a selective run: its outputs are the
/// collaterals the selected steps are handed, so they are only what the source really
/// produced once the source has stopped producing anything
/// ([`PIPELINE_EXECUTION_TERMINAL_STATUSES`]).
#[must_use]
pub fn is_selectable_source_status(status: &str) -> bool {
    PIPELINE_EXECUTION_TERMINAL_STATUSES.contains(&status)
}

/// How SageMaker refuses a selective run whose source has not finished: the source the
/// request named, the status state holds for it, and fixed text for the rest.
#[must_use]
pub fn source_execution_not_selectable(source_arn: &str, status: &str) -> String {
    format!(
        "Source pipeline execution '{source_arn}' with status {status} is not in a valid \
         state for selective execution."
    )
}

/// How SageMaker refuses a selective run that names NO source but selects steps depending on
/// steps it did not select: the member that is missing, the steps the request selected and
/// the steps they depend on that it left out.
///
/// Both lists are rendered the way the service lists step names — in the definition's own
/// declaration order, comma-separated inside brackets — so the caller reads which upstream
/// steps to add, or which source run to name instead.
#[must_use]
pub fn selected_steps_depend_on_unselected(selected: &[String], unselected: &[String]) -> String {
    format!(
        "Invalid SourcePipelineExecutionArn: null. The selected steps [{}] have dependencies \
         on [{}].",
        selected.join(", "),
        unselected.join(", ")
    )
}

/// The steps `selected` depends on that are not themselves selected, in `definition`'s own
/// declaration order — empty when the selection is closed under the dependencies the
/// definition declares.
///
/// Walked transitively: a selected step's dependency that is itself unselected brings its
/// own dependencies with it, because nothing in this run would produce those either. A
/// selection naming a step the definition does not declare contributes no edges, since that
/// is a defect of the selection the start call refuses on its own.
#[must_use]
pub fn unselected_step_dependencies(
    definition: &str,
    selected: &BTreeSet<String>,
) -> Vec<String> {
    let dependencies = pipeline_definition_step_dependencies(definition);
    let mut unselected: BTreeSet<&str> = BTreeSet::new();
    let mut pending: Vec<&str> = selected.iter().map(String::as_str).collect();
    while let Some(step) = pending.pop() {
        let Some(upstream) = dependencies.get(step) else {
            continue;
        };
        for dependency in upstream {
            if selected.contains(dependency) {
                continue;
            }
            if unselected.insert(dependency.as_str()) {
                pending.push(dependency.as_str());
            }
        }
    }
    // Declaration order, which is the order every other listing of one definition's steps
    // is in, so the refusal reads in the order the caller wrote the steps.
    pipeline_definition_step_names(definition)
        .into_iter()
        .filter(|name| unselected.contains(name.as_str()))
        .collect()
}

/// The step runs a SELECTIVE run REUSES from its source: a row for every step of `declared`
/// it did not select that the source run performed.
///
/// A selective run reports a row for every step of its definition: the selected ones it
/// really re-runs, and the others exactly as the source run performed them — the same status,
/// the same instants and the same outputs — tagged with the source they came from
/// ([`PipelineStepRun::reused_from`]), which is what `SelectiveExecutionResult` reports. A
/// step the source performed nothing for has nothing to reuse, so it contributes no row.
///
/// They are what the selected steps' own dependencies are satisfied by, so the run resolves
/// what it may dispatch against them ([`crate::state::dispatch_pipeline_steps`]).
#[must_use]
pub fn reused_step_runs(
    source: &PipelineExecution,
    declared: &[PipelineStepDeclaration],
    selected: &BTreeSet<String>,
) -> Vec<PipelineStepRun> {
    declared
        .iter()
        .filter(|step| !selected.contains(&step.name))
        .filter_map(|step| {
            let mut reused = source.step_run(&step.name)?.clone();
            reused.reused_from = Some(source.arn.clone());
            Some(reused)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A definition of `steps`, each entry a `(name, dependencies)` pair.
    fn definition(steps: &[(&str, &[&str])]) -> String {
        let steps: Vec<::serde_json::Value> = steps
            .iter()
            .map(|(name, depends_on)| {
                ::serde_json::json!({
                    "Name": name,
                    "Type": "Training",
                    "DependsOn": depends_on,
                })
            })
            .collect();
        ::serde_json::json!({
            "Version": "2020-12-01",
            "Metadata": {},
            "Steps": steps,
        })
        .to_string()
    }

    /// RULE: a selection must be closed under the dependencies the definition declares; the
    /// upstream steps it leaves out are reported in declaration order, transitively.
    #[test]
    fn a_selection_reports_the_upstream_steps_it_leaves_out() {
        let chain = definition(&[
            ("Collect", &[]),
            ("Clean", &["Collect"]),
            ("Publish", &["Clean"]),
        ]);
        let fan_in = definition(&[
            ("Left", &[]),
            ("Right", &[]),
            ("Join", &["Left", "Right"]),
        ]);
        // Rows differ along the shape of the graph, how much of it is selected, and whether
        // the gap is direct or reached through another unselected step.
        let cases: [(&str, &str, &[&str], Vec<&str>); 6] = [
            ("a-step-with-no-upstream", &chain, &["Collect"], vec![]),
            ("a-direct-dependency-left-out", &chain, &["Clean"], vec!["Collect"]),
            ("a-transitive-dependency-left-out", &chain, &["Publish"], vec!["Collect", "Clean"]),
            ("the-whole-chain-selected", &chain, &["Collect", "Clean", "Publish"], vec![]),
            ("both-sides-of-a-fan-in-left-out", &fan_in, &["Join"], vec!["Left", "Right"]),
            ("one-side-of-a-fan-in-selected", &fan_in, &["Left", "Join"], vec!["Right"]),
        ];

        for (case, definition, selected, expected) in cases {
            let selected: BTreeSet<String> =
                selected.iter().map(|step| (*step).to_string()).collect();
            let unselected = unselected_step_dependencies(definition, &selected);
            assert_eq!(
                unselected, expected,
                "case {case}: expected {expected:?}, got {unselected:?}"
            );
        }
    }
}
