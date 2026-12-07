// SPDX-License-Identifier: CC0-1.0

//! An authorization answer needs a document IN FORCE AT THE PROBE, not one the role once carried.
//!
//! RULE: `PutSubscriptionFilter` probes the wiring it configures by test-delivering one record to
//! `destinationArn` under `roleArn`, and the refusal of a configuration that write is not allowed
//! for carries the destination service's own authorization answer only where a permissions document
//! IN FORCE on the delivery role decided the write. "In force" is a property of the role's policy
//! set AS THE PUT READS IT: a document attached to the role decides the write while it is attached
//! and decides nothing once it is gone, so the same role, the same stream and the same request earn
//! the authorization answer while the document is in force and this service's own stream-state
//! sentence — the answer nothing judged, which a grant resolves — before it is attached and after
//! it is taken away again.
//!
//! The steps differ along the one dimension the rule turns on, the policy set in force at the
//! probe: empty, then holding a customer-managed document that grants another action of the
//! destination's own service, then empty again because that document was detached. Nothing else
//! about the configuration moves between them — the stream is created and waited for before the
//! first put and the role, the group and the request are the same each time — so the sentence can
//! only have followed what was in force.
//!
//! This suite needs CloudWatch Logs, IAM and Kinesis on one engine (CloudWatch Logs reaches IAM and
//! the destination over the in-process callback), which is why it lives here rather than in the
//! CloudWatch Logs crate. Its harness and its two wordings are
//! `logs_subscription_filter_test_delivery_authorization.rs`'s, so the suites of this rule cannot
//! drift apart. WHICH refusal each form of document earns is graded by
//! `logs_subscription_probe_refusal_wording.rs`, and that a grant resolves the stream-state refusal
//! by `logs_subscription_probe_refusal_resolved_by_a_grant.rs`; this suite grades that taking the
//! document away takes the authorization answer with it.

use serde_json::json;

use super::logs_subscription_filter_test_delivery_authorization::{
    error_code, identity_policy, no_identity_policy_allows, not_deliverable_stream_state,
    policy_arn, role_arn, stream_arn, trust, undeliverable, Emulator, INVALID_PARAMETER, PUT_RECORD,
};

/// The case every assertion below names: one configuration, read three times.
const CASE: &str = "one configuration, before a document is attached to its role, while it is in \
                    force, and after it is detached";

/// The row's stream, role, managed policy and log group, all named from one suffix.
const NAME: &str = "attached-then-detached";

/// The filter the configuration names, and the pattern it carries.
const FILTER: &str = "to-stream";
const PATTERN: &str = "";

/// An action of the destination's own service OTHER than the write a delivery makes: a document
/// granting it is in force and still grants the write nothing. Source: the Kinesis model's own
/// operation name, published under that service's IAM namespace.
const KINESIS_DESCRIBE: &str = "kinesis:DescribeStream";

/// RULE: the authorization answer is carried only while a document is in force on the role; the
/// same put earns the stream-state sentence before the document is attached and once it is
/// detached again, and no refusal stores a filter.
#[tokio::test]
async fn an_authorization_answer_lasts_only_as_long_as_the_document_in_force() {
    let aws = Emulator::new();
    let stream = format!("stream-{NAME}");
    let group = format!("/aws/emulator/{NAME}");

    // The destination exists and can take a record before any put is made, so nothing below can be
    // explained by the state of the stream.
    aws.kinesis_ok(
        CASE,
        "CreateStream",
        &json!({"StreamName": &stream, "ShardCount": 1}),
    )
    .await;
    let destination = aws.await_active_stream(CASE, &stream).await;
    assert_eq!(
        destination,
        stream_arn(&stream),
        "case {CASE:?}: the stream's own ARN is derived from its name, got {destination}"
    );

    aws.iam_ok(
        CASE,
        "CreateRole",
        &[
            ("RoleName", NAME.to_string()),
            ("AssumeRolePolicyDocument", trust()),
        ],
    )
    .await;
    aws.logs_ok(CASE, "CreateLogGroup", &json!({"logGroupName": &group}))
        .await;

    let put = json!({
        "logGroupName": &group,
        "filterName": FILTER,
        "filterPattern": PATTERN,
        "destinationArn": &destination,
        "roleArn": role_arn(NAME),
    });

    // Nothing is in force yet, so nothing judged the test delivery.
    refused_with(
        &aws,
        "before any document is attached",
        &put,
        &group,
        &not_deliverable_stream_state("Kinesis"),
    )
    .await;

    // A customer-managed document, granting another action of that service, is created and
    // attached: it is now the authority on what the role may do, and it grants the write nothing.
    aws.iam_ok(
        CASE,
        "CreatePolicy",
        &[
            ("PolicyName", NAME.to_string()),
            (
                "PolicyDocument",
                identity_policy(&[("Allow", KINESIS_DESCRIBE, destination.clone())]),
            ),
        ],
    )
    .await;
    aws.iam_ok(
        CASE,
        "AttachRolePolicy",
        &[
            ("RoleName", NAME.to_string()),
            ("PolicyArn", policy_arn(NAME)),
        ],
    )
    .await;
    refused_with(
        &aws,
        "while the attached document is in force",
        &put,
        &group,
        &undeliverable(
            "Kinesis",
            NAME,
            PUT_RECORD,
            &destination,
            &no_identity_policy_allows(PUT_RECORD),
        ),
    )
    .await;

    // Detaching it leaves the policy set empty again, so there is nothing to have judged the write
    // and no authorization answer to state: the identical put is back to the stream-state sentence.
    aws.iam_ok(
        CASE,
        "DetachRolePolicy",
        &[
            ("RoleName", NAME.to_string()),
            ("PolicyArn", policy_arn(NAME)),
        ],
    )
    .await;
    refused_with(
        &aws,
        "after the document is detached again",
        &put,
        &group,
        &not_deliverable_stream_state("Kinesis"),
    )
    .await;
}

/// Send `put` and require it to be refused 400 `InvalidParameterException` with exactly `expected`,
/// storing no filter on `group`. `step` names which reading of the one configuration this is.
async fn refused_with(
    aws: &Emulator,
    step: &str,
    put: &serde_json::Value,
    group: &str,
    expected: &str,
) {
    let (status, body) = aws.logs("PutSubscriptionFilter", put).await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            body["message"].as_str().unwrap_or_default(),
        ),
        (400, INVALID_PARAMETER, expected),
        "case {CASE:?} ({step}): expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
    );
    let held = aws.held_filters(CASE, group).await;
    assert!(
        held.is_empty(),
        "case {CASE:?} ({step}): a refused put stores no filter, got {held:?}"
    );
}
