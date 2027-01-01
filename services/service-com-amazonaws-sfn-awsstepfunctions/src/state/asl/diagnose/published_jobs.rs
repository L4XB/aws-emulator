// SPDX-License-Identifier: CC0-1.0

//! Which service integrations the RUN-A-JOB pattern is published for, for [`super`].
//!
//! A `Task` state's `Resource` names the work the task performs, and the suffix after its
//! action names the pattern that work is FINISHED by. The run-a-job pattern is not a
//! property of the pattern alone: it is published per integration, because it is the
//! invoked service's own job-reporting calls that the pattern polls. An integration
//! published WITHOUT it — an invocation that answers in one call, a write that is done when
//! it returns — has no job to wait for, so a `Resource` asking for it there names no work
//! Amazon Web Services would run for any execution's data.
//!
//! That is the same fact, and the same reading, as the one an AWS SDK integration's
//! `<service>:<action>` pair is held to
//! ([`crate::state::integration::names_a_published_sdk_api`]): the catalogue is the
//! service's published one, and a pair outside it is a defect of the submitted document
//! rather than work to report at the state an execution reaches.

/// The `<service>:<action>` pairs AWS publishes the run-a-job pattern for.
///
/// Source: the AWS Step Functions Developer Guide's optimized-integration pages, one per
/// service — the integrations whose page documents the "Run a Job (.sync)" pattern. The
/// pair is written as a `Resource` writes it: the integration's own namespace, and the
/// action in the lower camel case the language spells it in. Every other published
/// integration is request-response, or waits for a callback token, and has no job of its
/// own to poll.
///
/// The list is the PUBLISHED one rather than the integrations this emulator reports a job
/// for ([`crate::state::integration::jobs::RUN_A_JOB`]): what a definition may SAY is the
/// service's fact, and an integration AWS publishes the pattern for is accepted here
/// whether or not this emulator performs its poll — a state machine created with it is
/// what AWS answers.
const PUBLISHED_RUN_A_JOB: &[&str] = &[
    "athena:startQueryExecution",
    "batch:submitJob",
    "bedrock:createModelCustomizationJob",
    "codebuild:startBuild",
    "codebuild:startBuildBatch",
    "databrew:startJobRun",
    "ecs:runTask",
    "eks:createCluster",
    "eks:createNodegroup",
    "eks:deleteCluster",
    "eks:deleteNodegroup",
    "eks:runJob",
    "elasticmapreduce:addStep",
    "elasticmapreduce:createCluster",
    "elasticmapreduce:modifyInstanceFleetByName",
    "elasticmapreduce:modifyInstanceGroupByName",
    "elasticmapreduce:setClusterTerminationProtection",
    "elasticmapreduce:terminateCluster",
    "emr-containers:createVirtualCluster",
    "emr-containers:deleteVirtualCluster",
    "emr-containers:startJobRun",
    "emr-serverless:createApplication",
    "emr-serverless:deleteApplication",
    "emr-serverless:startApplication",
    "emr-serverless:startJobRun",
    "emr-serverless:stopApplication",
    "glue:startJobRun",
    "mediaconvert:createJob",
    "sagemaker:createHyperParameterTuningJob",
    "sagemaker:createLabelingJob",
    "sagemaker:createProcessingJob",
    "sagemaker:createTrainingJob",
    "sagemaker:createTransformJob",
    "states:startExecution",
];

/// Whether `resource` asks for the run-a-job pattern over an integration AWS publishes no
/// job for ([`PUBLISHED_RUN_A_JOB`]).
///
/// Read from the `Resource`'s own text, as every other reading of the pattern it names is
/// ([`crate::state::integration::named_pattern`]): the integration is the kind and the
/// action the text carries ([`crate::state::integration::named_work`]), with the pattern's
/// suffix — its own revision included — taken off, because which revision of the pattern a
/// definition asked for says nothing about whether the integration has a job.
///
/// A `Resource` naming no pattern, or naming the callback pattern, answers `false`: this is
/// the one question about the run-a-job pattern's own catalogue.
pub(super) fn names_an_unpublished_job(resource: &str) -> bool {
    let Some(pattern) = crate::state::integration::named_pattern(resource) else {
        return false;
    };
    if !matches!(
        pattern,
        crate::state::integration::RUN_A_JOB_PATTERN
            | crate::state::integration::RUN_A_JOB_PATTERN_2
    ) {
        return false;
    }
    let (kind, action) = crate::state::integration::named_work(resource);
    let named = action
        .strip_suffix(pattern)
        .and_then(|action| action.strip_suffix('.'))
        .unwrap_or(&action);
    !PUBLISHED_RUN_A_JOB.contains(&format!("{kind}:{named}").as_str())
}
