// SPDX-License-Identifier: CC0-1.0

//! WHICH service a schedule's target may belong to.
//!
//! `Target$Arn` is "the Amazon Resource Name (ARN) of the target"
//! (`smithy_query(query="doc", shape="com.amazonaws.scheduler#Target", member="Arn")`), and a
//! schedule's target is one of two things ("EventBridge Scheduler supports templated target
//! that invoke common API operations, as well as universal targets that you can customize to
//! invoke over 6,000 API operations across more than 270 services", `Target`):
//!
//! * a TEMPLATED target, whose ARN names a RESOURCE of one of the services EventBridge
//!   Scheduler publishes a templated target for, each of them one API operation that kind of
//!   resource is invoked by ([`TARGET_SERVICES`]);
//! * a UNIVERSAL target, whose ARN names the CALL itself under this service's own namespace
//!   and carries neither Region nor account ([`super::universal_target`]).
//!
//! An ARN that is neither names a resource of a service this service has no target for, so no
//! occurrence of such a schedule could ever be delivered to anything: the write is refused
//! when it is MADE rather than stored as a schedule that invokes nothing, and the refusal
//! names the service the ARN belongs to — the one thing a caller needs in order to understand
//! that the resource it pointed at is not targetable at all. The sentence is the one the
//! Amazon EventBridge family states for exactly that condition — the kind of target a value
//! resolved to is not one the service delivers to — with the service the ARN names as its only
//! variable part ([`unsupported_target_service`]).
//!
//! One concern, shared by the two operations that WRITE a schedule: both carry `Target`, so an
//! update cannot move a stored schedule onto a target a create would have refused.
//!
//! WHAT the ARN has to be — a well-formed ARN at all — is the rule beside this one
//! ([`super::target_arn`]), which both writing operations apply first; WHICH operation of the
//! named service an occurrence then makes is the invocation's own
//! ([`super::invocation`]), and the parameters a target of each kind may carry are
//! [`super::target_parameters`].

/// The ARN namespaces EventBridge Scheduler publishes a TEMPLATED target for: one entry per
/// service whose templated target type the service documents — Amazon SQS `SendMessage`,
/// Amazon SNS `Publish`, AWS Lambda `Invoke`, Step Functions `StartExecution`, Amazon
/// EventBridge `PutEvents`, Amazon Kinesis `PutRecord`, Firehose `PutRecord`, Amazon ECS
/// `RunTask`, Amazon SageMaker `StartPipelineExecution`, AWS CodeBuild `StartBuild`, AWS
/// CodePipeline `StartPipelineExecution` and Amazon Inspector `StartAssessmentRun` (the
/// templated-target reference of the service's own user guide).
///
/// Each is the ARN NAMESPACE of that service, which is the field a target ARN names its
/// service in and the field the refusal below reports. The ones an occurrence of this
/// emulator INVOKES are taken from the very constants that dispatch it
/// ([`super::invocation`] and the per-kind modules beside it), so the write-time check and
/// the invocation cannot disagree about which service an ARN names; the four left are the
/// services AWS publishes a templated target for and this emulator makes no call for, whose
/// occurrence reports that nothing was attempted ([`super::invocation`]) exactly as it does
/// for an operation of a universal target it cannot place.
///
/// A service outside this set has no templated target of its own, and a call of it is
/// reached by a UNIVERSAL target instead — which is written under this service's own
/// namespace, not under that service's, so this set does not hold one.
const TARGET_SERVICES: [&str; 12] = [
    super::invocation::SQS_ARN_NAMESPACE,
    super::invocation::SNS_ARN_NAMESPACE,
    super::invocation::LAMBDA_ARN_NAMESPACE,
    super::invocation::STATES_ARN_NAMESPACE,
    super::event_bridge_target::EVENTS_ARN_NAMESPACE,
    super::kinesis_stream::KINESIS_ARN_NAMESPACE,
    super::ecs_run_task::ECS_ARN_NAMESPACE,
    super::sagemaker_pipeline::SAGEMAKER_ARN_NAMESPACE,
    // The four this emulator publishes no invocation for, which have no constant of their
    // own anywhere in this crate: AWS CodeBuild, AWS CodePipeline, Firehose and Amazon
    // Inspector.
    "codebuild",
    "codepipeline",
    "firehose",
    "inspector",
];

/// How this service states that the ARN names a resource of a service it has no target for:
/// fixed text around the ONE variable part, the service the value's own namespace field
/// states, which is what makes the target unsupported.
fn unsupported_target_service(service: &str) -> String {
    format!("{service} is not a supported service for a target.")
}

/// Refuse a `Target$Arn` naming a resource of a service a schedule has no target for; `None`
/// for a templated target of one of [`TARGET_SERVICES`], for a universal target, and for a
/// value that is no ARN at all — whose own refusal is the ARN's form
/// ([`super::target_arn::target_arn_violation`]), which both writing operations apply first.
pub(crate) fn target_service_violation(target_arn: &str) -> Option<String> {
    let parsed = ::service_common::arn::parse(target_arn)?;
    if super::universal_target::names_universal_target(&parsed) {
        return None;
    }
    (!TARGET_SERVICES.contains(&parsed.vendor)).then(|| unsupported_target_service(parsed.vendor))
}

#[cfg(test)]
mod tests {
    //! The rule this module owns, over the services a target ARN may name rather than the one
    //! a report cited. The same rule is driven through real requests, on both operations that
    //! write a schedule, in `tests/all/universal_target_written_form.rs`.

    use super::*;

    /// A target names a resource of a service this service has a templated target for, or the
    /// call a universal target names: the rows differ along the service, along the partition,
    /// Region and account, and along the form of the resource field.
    #[test]
    fn a_target_names_a_service_a_schedule_has_a_target_for() {
        // (case, the Target.Arn, whether the write is refused)
        let rows: [(&str, &str, bool); 14] = [
            ("a queue", "arn:aws:sqs:eu-west-2:000000000000:orders", false),
            (
                "a function, whose resource field carries a colon",
                "arn:aws:lambda:us-east-1:000000000000:function:nightly",
                false,
            ),
            (
                "a stream, whose resource field carries a slash",
                "arn:aws:kinesis:us-east-1:000000000000:stream/events",
                false,
            ),
            (
                "a build project, whose templated target this service publishes",
                "arn:aws:codebuild:us-east-1:000000000000:project/nightly",
                false,
            ),
            (
                "a resource of another partition and account",
                "arn:aws-cn:sns:cn-north-1:111122223333:orders",
                false,
            ),
            (
                "a universal target, which names a call",
                "arn:aws:scheduler:::aws-sdk:sqs:sendMessage",
                false,
            ),
            (
                "a universal target of a service with no templated target at all",
                "arn:aws:scheduler:::aws-sdk:cloudfront:createInvalidation",
                false,
            ),
            (
                // The universal form is Region-less, so one carrying a Region names no call:
                // what it then names is a resource of THIS service, which is no target.
                "a universal target ARN carrying a Region",
                "arn:aws:scheduler:us-west-2::aws-sdk:sqs:sendMessage",
                true,
            ),
            (
                "a universal target ARN carrying an account",
                "arn:aws:scheduler::000000000000:aws-sdk:sqs:sendMessage",
                true,
            ),
            (
                "a schedule of this very service",
                "arn:aws:scheduler:eu-west-2:000000000000:schedule/default/nightly",
                true,
            ),
            (
                "a bucket, which no templated target names",
                "arn:aws:s3:::reports",
                true,
            ),
            (
                "a table, which no templated target names",
                "arn:aws:dynamodb:eu-west-2:000000000000:table/orders",
                true,
            ),
            (
                "a role, which is no target of anything",
                "arn:aws:iam::000000000000:role/r",
                true,
            ),
            (
                // A value that is no ARN names no service: its own refusal is the ARN's form.
                "a value that is no ARN",
                "orders",
                false,
            ),
        ];

        for (case, arn, refused) in rows {
            let violation = target_service_violation(arn);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {case:?}: expected refused={refused} for {arn:?}, got {violation:?}"
            );
            // The refusal names the service the value's own namespace field states, and
            // nothing else of the value.
            if let Some(message) = violation {
                let service = arn.split(':').nth(2).unwrap_or_default();
                assert_eq!(
                    message,
                    unsupported_target_service(service),
                    "case {case:?}: expected the refusal to name the service {service:?}, got \
                     {message:?}"
                );
            }
        }
    }
}
