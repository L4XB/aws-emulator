// SPDX-License-Identifier: CC0-1.0

//! The network-migration JOB PROGRESS concern of this service's state: the steps each
//! stage of the pipeline runs, and where one run of a stage has got to.
//!
//! Every stage of the network-migration pipeline runs its OWN work, so every stage has its
//! own step list: a mapping run's steps are not a code-generation run's, and a listing
//! reports the steps of the stage the job it lists belongs to. This module holds those
//! step lists in ONE place and derives a run's progress from them, so no listing carries a
//! step list of its own and no stage is reported with another's.
//!
//! What is STATED here is what the service does — a stage's step names, their order and
//! which of them works on the run's segments — and what is DERIVED is everything about a
//! particular run: which step it has reached, each step's status and the segment counters,
//! all read from the job's own stored instants and record, so no read has to move a step
//! on and two reads at the same instant report the same progress.

use std::borrow::Cow;
use std::time::{Duration, SystemTime};

use super::*;

/// One step of a stage's pipeline: how the service names it, and whether the work it does
/// is work on the run's SEGMENTS — the segment counters are reported on such a step and
/// are absent from every other, so a client can tell "this step does not work on segments"
/// from "it works on none".
#[derive(Debug, Clone)]
pub struct NetworkMigrationJobStep {
    /// How the service names this step in the progress it reports.
    pub name: Cow<'static, str>,
    /// Whether the segment counters belong to this step.
    pub counts_segments: bool,
}

impl NetworkMigrationJobStep {
    /// A step of a stage's fixed step list.
    const fn fixed(name: &'static str, counts_segments: bool) -> Self {
        Self {
            name: Cow::Borrowed(name),
            counts_segments,
        }
    }

    /// A step a stage names after something the run was asked for, such as the output
    /// format a code-generation run generates.
    fn named(name: String, counts_segments: bool) -> Self {
        Self {
            name: Cow::Owned(name),
            counts_segments,
        }
    }
}

/// The steps a MAPPING run is made of, in the order it runs them.
///
/// The names, their order and which of them works on segments are the SERVICE's own, read
/// off the mapping progress its wire carries: the model declares no shape for this member
/// at all (see `crate::ops::types::network_migration_mapping_job_details_types`), so there
/// is nothing to derive them from — a run's steps are what the stage does, not a function
/// of the request. The stage prepares the source network, TRANSLATES its constructs into
/// the run's segments — the one step of this stage that works on them, so the only one the
/// segment counters belong to — links those segments to one another, validates what it
/// linked and saves it.
pub const MAPPING_JOB_STEPS: [NetworkMigrationJobStep; 5] = [
    NetworkMigrationJobStep::fixed("Preparing", false),
    NetworkMigrationJobStep::fixed("Translating", true),
    NetworkMigrationJobStep::fixed("Linking Segments", false),
    NetworkMigrationJobStep::fixed("Validating", false),
    NetworkMigrationJobStep::fixed("Saving", false),
];

/// The steps every CODE-GENERATION run begins with, whatever it generates: the stage
/// prepares, loads the segments the execution's mapping translated — the step the segment
/// counters belong to — and splits them over the code it is about to generate. Read off
/// the code-generation progress this service's wire carries, exactly as
/// [`MAPPING_JOB_STEPS`] is.
const CODE_GENERATION_JOB_LEADING_STEPS: [NetworkMigrationJobStep; 3] = [
    NetworkMigrationJobStep::fixed("Preparing", false),
    NetworkMigrationJobStep::fixed("Loading Segments", true),
    NetworkMigrationJobStep::fixed("Splitting Segments", false),
];

/// How a code-generation run names the three steps it runs FOR ONE output format, each one
/// followed by that format's label ([`code_generation_output_format_label`]), and whether
/// the segment counters belong to it: the run generates the code for the loaded segments,
/// synthesizes it, and saves what it generated.
const CODE_GENERATION_JOB_FORMAT_STEPS: [(&str, bool); 3] = [
    ("Generating", true),
    ("Synthesizing", true),
    ("Saving", false),
];

/// The steps a CODE-GENERATION run generating code in `output_format_types` is made of, in
/// the order it runs them: the stage's own leading steps
/// ([`CODE_GENERATION_JOB_LEADING_STEPS`]), then the three steps it runs for each output
/// format the run was asked for, in the order the run records them.
///
/// A run asked for no output format runs the leading steps alone: there is no format for
/// it to generate, synthesize or save anything in.
pub fn code_generation_job_steps(output_format_types: &[String]) -> Vec<NetworkMigrationJobStep> {
    let mut steps = CODE_GENERATION_JOB_LEADING_STEPS.to_vec();
    for format in output_format_types {
        let label = code_generation_output_format_label(format);
        for (stem, counts_segments) in CODE_GENERATION_JOB_FORMAT_STEPS {
            steps.push(NetworkMigrationJobStep::named(
                format!("{stem} {label}"),
                counts_segments,
            ));
        }
    }
    steps
}

/// How a code-generation step names the output format `output_format_type`: the model's
/// own value with each underscore as a space, which is how the service's step names spell
/// one (`CDK_L1` is generated by a step named `Generating CDK L1`).
///
/// Source of the value list the labels are of:
/// `smithy_query(query="shape",shape="CodeGenerationOutputFormatType")` → `values`
/// (`CDK_L1` | `CDK_L2` | `TERRAFORM` | `LZA`); the rule holds for each of them, so no
/// catalogue of labels is kept beside the model's.
fn code_generation_output_format_label(output_format_type: &str) -> String {
    output_format_type.replace('_', " ")
}

/// Where a run of `steps` that started at `started_at` and is due to have finished at
/// `completes_at` has got to at `now`, reporting the counters of the `segment_count`
/// segments it works on.
///
/// `totalStepCount` is the number of steps this progress carries, so a client reading the
/// count and the list reads one answer. Each step's status is read from the stored instants
/// exactly as the job's own status is — the run's span is divided evenly over its steps —
/// so no read has to move a step on and two reads at the same instant report the same
/// progress.
pub fn network_migration_job_progress(
    steps: &[NetworkMigrationJobStep],
    started_at: SystemTime,
    completes_at: SystemTime,
    segment_count: usize,
    now: SystemTime,
) -> NetworkMigrationJobProgress {
    let count = i32::try_from(segment_count).unwrap_or(i32::MAX);
    let reported: Vec<NetworkMigrationJobProgressStep> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let status = step_status(index, steps.len(), started_at, completes_at, now);
            let counted = step.counts_segments;
            NetworkMigrationJobProgressStep {
                name: Some(step.name.clone().into_owned()),
                status: Some(status.to_string()),
                // The counters belong to the steps that work on the segments; every other
                // step of the run reports its status and nothing about segments.
                total_segment_count: counted.then_some(count),
                // A segment is being worked on while the step that works on it is, and has
                // succeeded once that step has: a step works on the segments together.
                running_segment_count: counted.then_some(
                    if status == NETWORK_MIGRATION_JOB_STATUS_STARTED {
                        count
                    } else {
                        0
                    },
                ),
                succeeded_segment_count: counted.then_some(
                    if status == NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED {
                        count
                    } else {
                        0
                    },
                ),
                // Nothing in a run the emulator carries to its due instant fails.
                failed_segment_count: counted.then_some(0),
            }
        })
        .collect();
    NetworkMigrationJobProgress {
        total_step_count: i32::try_from(reported.len()).ok(),
        steps: Some(reported),
    }
}

/// The status the step at `index` of a run of `total` steps carries at `now`: a run whose
/// completion the clock already owes has every step `SUCCEEDED`, and while it is still
/// running its span — from `started_at` to `completes_at`, the instant its work is due to
/// have finished — is divided evenly over its steps, so a step whose share has passed has
/// `SUCCEEDED`, the one whose share `now` falls in is `STARTED`, and a later one is
/// `PENDING`.
fn step_status(
    index: usize,
    total: usize,
    started_at: SystemTime,
    completes_at: SystemTime,
    now: SystemTime,
) -> &'static str {
    if total == 0 || now >= completes_at {
        return NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED;
    }
    let duration = completes_at
        .duration_since(started_at)
        .unwrap_or(Duration::ZERO);
    let share = duration / u32::try_from(total).unwrap_or(u32::MAX);
    let index = u32::try_from(index).unwrap_or(u32::MAX);
    if now >= started_at + share * index.saturating_add(1) {
        NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED
    } else if now >= started_at + share * index {
        NETWORK_MIGRATION_JOB_STATUS_STARTED
    } else {
        NETWORK_MIGRATION_JOB_STATUS_PENDING
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps a code-generation run is made of follow the output formats it was asked
    /// for: the stage's leading steps, then the three steps of each format, named for it.
    #[test]
    fn a_code_generation_runs_steps_follow_the_formats_it_generates() {
        // The rows span what the step list generalises over: how many formats the run
        // generates, and which — the modelled `CodeGenerationOutputFormatType` values
        // (`smithy_query(query="shape",shape="CodeGenerationOutputFormatType")`).
        for (case, formats, expected) in [
            ("no output format", vec![], vec!["Preparing", "Loading Segments", "Splitting Segments"]),
            (
                "one CDK L1 format",
                vec!["CDK_L1".to_string()],
                vec![
                    "Preparing",
                    "Loading Segments",
                    "Splitting Segments",
                    "Generating CDK L1",
                    "Synthesizing CDK L1",
                    "Saving CDK L1",
                ],
            ),
            (
                "two formats, the second a one-word one",
                vec!["CDK_L2".to_string(), "TERRAFORM".to_string()],
                vec![
                    "Preparing",
                    "Loading Segments",
                    "Splitting Segments",
                    "Generating CDK L2",
                    "Synthesizing CDK L2",
                    "Saving CDK L2",
                    "Generating TERRAFORM",
                    "Synthesizing TERRAFORM",
                    "Saving TERRAFORM",
                ],
            ),
        ] {
            let steps = code_generation_job_steps(&formats);
            let names: Vec<&str> = steps.iter().map(|step| step.name.as_ref()).collect();
            assert_eq!(
                names, expected,
                "case {case:?}: the run's steps must be the stage's own, in order, got \
                 {names:?}"
            );
        }
    }

    /// A run's progress reports as many steps as it says it has, and the segment counters
    /// on the steps that work on segments alone.
    #[test]
    fn a_runs_progress_counts_the_steps_it_reports() {
        let started_at = SystemTime::now();
        let duration = Duration::from_secs(3);
        // The rows span the pipelines a job of this service runs, with the step count each
        // is known to have independently of what the progress says.
        for (case, steps, count) in [
            ("a mapping run", MAPPING_JOB_STEPS.to_vec(), 5),
            (
                "a code-generation run of one format",
                code_generation_job_steps(&["LZA".to_string()]),
                6,
            ),
        ] {
            let progress = network_migration_job_progress(
                &steps,
                started_at,
                started_at + duration,
                2,
                started_at + duration,
            );
            let reported = progress.steps.clone().unwrap_or_default();
            assert_eq!(
                (progress.total_step_count, reported.len()),
                (Some(count), count as usize),
                "case {case:?}: the run must report its {count} steps and say so, got \
                 {progress:?}"
            );
            for (step, reported) in steps.iter().zip(reported.iter()) {
                assert_eq!(
                    reported.total_segment_count.is_some(),
                    step.counts_segments,
                    "case {case:?}: the counters belong to the segment steps alone, got \
                     {reported:?}"
                );
                assert_eq!(
                    reported.status.as_deref(),
                    Some(NETWORK_MIGRATION_JOB_STATUS_SUCCEEDED),
                    "case {case:?}: a run the clock carried to its due instant has every \
                     step done, got {reported:?}"
                );
            }
        }
    }
}
