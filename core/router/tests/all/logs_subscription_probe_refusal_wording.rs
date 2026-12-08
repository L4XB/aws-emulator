// SPDX-License-Identifier: CC0-1.0

//! WHICH SENTENCE `PutSubscriptionFilter` refuses an undeliverable stream destination with.
//!
//! RULE: the put probes the wiring it is asked to configure by test-delivering one record to
//! `destinationArn` under `roleArn` ("an IAM role that grants CloudWatch Logs permissions to
//! deliver ingested log events to the destination stream"), and refuses every configuration that
//! write is not allowed for with HTTP 400 `InvalidParameterException`, storing nothing. The message
//! states what the probe LEARNED: where the destination's own service JUDGED the write and refused
//! it, the refusal passes that service's authorization answer on — the session the write is made
//! as, the action that service authorizes it under, the destination resource and the rule that
//! withheld it. An IMPLICIT deny is such an answer: a role whose documents mention the write
//! nowhere and a role carrying no permissions document at all both grant it nothing, so both earn
//! the answer that names the action nothing granted. The stream-state sentence is reserved for a
//! destination whose own STREAM could not take the record
//! (`logs_subscription_probe_stream_state_sentence.rs` is that half of the rule's own suite). A
//! configuration the write IS allowed for is stored and reported back.
//!
//! The rows differ along what the rule generalises over: whether the role carries a permissions
//! document at all, WHICH document carries it (an inline policy of the role, a customer-managed
//! policy attached to it), what that document says about the write (an explicit deny of it, another
//! action of the destination's own service, the write on another stream, the write itself), the
//! VENDOR that owns the destination — which decides both the action the role needs and the kind the
//! refusal names — and the log group the filter is configured on, since the sentence is a property
//! of the probe rather than of the group's name.
//!
//! The other half of the rule — which configurations are refused at all, over every form of
//! document and both kinds of governing role — is
//! `logs_subscription_filter_test_delivery_authorization.rs`, whose harness and wordings this suite
//! reuses so the two cannot drift apart.
//!
//! This suite needs CloudWatch Logs, IAM and Kinesis on one engine (CloudWatch Logs reaches IAM and
//! the destination over the in-process callback), which is why it lives here rather than in the
//! CloudWatch Logs crate. Amazon Data Firehose is not mounted: a vendor this emulator does not hold
//! reports nothing about whether its stream exists, so its rows show the probe's own answer alone.

use serde_json::{json, Value};

use super::logs_subscription_filter_test_delivery_authorization::{
    delivery_stream_arn, error_code, identity_policy, policy_arn, role_arn, stream_arn, trust,
    undeliverable, Emulator, FIREHOSE_PUT_RECORD, IDENTITY_POLICY_EXPLICIT_DENY, INVALID_PARAMETER,
    PUT_RECORD,
};

/// The filter every row configures, and the pattern it carries — the empty pattern, which selects
/// every event, the configuration the recorded flows wire a function's log group up with.
const FILTER: &str = "to-stream";
const PATTERN: &str = "";

/// Actions of the destination services OTHER than the write a delivery makes, which a role may hold
/// while holding nothing of that write. Source: the Kinesis and Firehose models' own operation
/// names, published under those services' IAM namespaces.
const KINESIS_DESCRIBE: &str = "kinesis:DescribeStream";
const FIREHOSE_DESCRIBE: &str = "firehose:DescribeDeliveryStream";

/// Which service owns a row's destination: it decides the ARN the filter names, the action its role
/// would need and the kind of stream the refusal names. Source:
/// `PutSubscriptionFilter$destinationArn` — "An Amazon Kinesis data stream", "An Amazon Kinesis
/// Data Firehose delivery stream".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vendor {
    Kinesis,
    Firehose,
}

impl Vendor {
    /// How a refusal names this kind of stream.
    fn kind(self) -> &'static str {
        match self {
            Self::Kinesis => "Kinesis",
            Self::Firehose => "Firehose",
        }
    }

    /// The action this vendor's own service authorizes the write of one record under.
    fn write_action(self) -> &'static str {
        match self {
            Self::Kinesis => PUT_RECORD,
            Self::Firehose => FIREHOSE_PUT_RECORD,
        }
    }

    /// The ARN of this vendor's stream named after a row.
    fn destination(self, name: &str) -> String {
        match self {
            Self::Kinesis => stream_arn(&format!("stream-{name}")),
            Self::Firehose => delivery_stream_arn(&format!("stream-{name}")),
        }
    }
}

/// Where a row's permissions document lives, for a row that carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// An inline policy embedded in the role.
    Inline,
    /// A customer-managed policy created and attached to it.
    Attached,
}

/// What a row's put must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Served: the filter is stored and reported back.
    Configured,
    /// Refused with the authorization answer of the destination's own service, closed by IAM's
    /// default deny — nothing readable granted the write.
    AuthorizationNothingAllows,
    /// Refused with that answer closed by the explicit deny that refused it.
    AuthorizationExplicitDeny,
}

/// One row: the documents in force on the delivery role, the destination they are judged against,
/// the log group the filter is configured on, and the answer the put must give.
struct Row {
    case: &'static str,
    /// The row's own suffix: its role, stream and managed policy are all named from it, so no row
    /// collides with another.
    name: &'static str,
    vendor: Vendor,
    /// The log group the filter is put on, which the sentence must not depend on.
    group: &'static str,
    /// The one statement the row's role carries and where it is held, or `None` for a role carrying
    /// no permissions document at all.
    document: Option<(Held, &'static str, &'static str, Resource)>,
    answer: Answer,
}

/// Which resource a row's statement names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resource {
    /// The row's own destination stream.
    OwnStream,
    /// Another stream of this account, which this delivery is not made to.
    AnotherStream,
}

impl Resource {
    fn arn(self, vendor: Vendor, name: &str) -> String {
        match self {
            Self::OwnStream => vendor.destination(name),
            Self::AnotherStream => vendor.destination("elsewhere"),
        }
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The recorded case: a feed role created moments earlier, holding nothing at all, against
        // an existing single-shard stream, for a Lambda function's own log group. A role that
        // states no permissions grants the write nothing, which is what the destination's service
        // answers it with.
        Row {
            case: "a role carrying no permissions document, on a function's log group",
            name: "fresh-no-policy",
            vendor: Vendor::Kinesis,
            group: "/aws/lambda/report-writer",
            document: None,
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "a role carrying no permissions document, on a log group of any other name",
            name: "plain-no-policy",
            vendor: Vendor::Kinesis,
            group: "/aws/emulator/plain",
            document: None,
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "a Firehose destination under a role carrying no permissions document",
            name: "firehose-no-policy",
            vendor: Vendor::Firehose,
            group: "/aws/emulator/firehose-none",
            document: None,
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "an inline policy allowing another action of the destination's own service",
            name: "inline-other-action",
            vendor: Vendor::Kinesis,
            group: "/aws/emulator/inline-other-action",
            document: Some((Held::Inline, "Allow", KINESIS_DESCRIBE, Resource::OwnStream)),
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "an attached managed policy allowing another action of that service",
            name: "managed-other-action",
            vendor: Vendor::Kinesis,
            group: "/aws/emulator/managed-other-action",
            document: Some((Held::Attached, "Allow", KINESIS_DESCRIBE, Resource::OwnStream)),
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "an inline policy allowing the write on ANOTHER stream",
            name: "inline-other-stream",
            vendor: Vendor::Kinesis,
            group: "/aws/emulator/inline-other-stream",
            document: Some((Held::Inline, "Allow", PUT_RECORD, Resource::AnotherStream)),
            answer: Answer::AuthorizationNothingAllows,
        },
        Row {
            case: "an inline policy explicitly denying the write",
            name: "inline-deny",
            vendor: Vendor::Kinesis,
            group: "/aws/emulator/inline-deny",
            document: Some((Held::Inline, "Deny", PUT_RECORD, Resource::OwnStream)),
            answer: Answer::AuthorizationExplicitDeny,
        },
        Row {
            case: "a Firehose destination under a role allowing another action of that service",
            name: "firehose-other-action",
            vendor: Vendor::Firehose,
            group: "/aws/emulator/firehose-other-action",
            document: Some((Held::Inline, "Allow", FIREHOSE_DESCRIBE, Resource::OwnStream)),
            answer: Answer::AuthorizationNothingAllows,
        },
        // The grant a refused client is sent to: the identical configuration, with the write
        // allowed, is stored and read back.
        Row {
            case: "an inline policy allowing the write on the destination stream",
            name: "inline-allow",
            vendor: Vendor::Kinesis,
            group: "/aws/lambda/report-writer-granted",
            document: Some((Held::Inline, "Allow", PUT_RECORD, Resource::OwnStream)),
            answer: Answer::Configured,
        },
    ]
}

/// The whole message a row's refusal must carry.
fn expected_message(row: &Row, destination: &str) -> String {
    match row.answer {
        Answer::Configured => unreachable!("a served row is asserted against the stored filter"),
        Answer::AuthorizationNothingAllows => undeliverable(
            row.vendor.kind(),
            row.name,
            row.vendor.write_action(),
            destination,
            &format!(
                "because no identity-based policy allows the {} action",
                row.vendor.write_action()
            ),
        ),
        Answer::AuthorizationExplicitDeny => undeliverable(
            row.vendor.kind(),
            row.name,
            row.vendor.write_action(),
            destination,
            IDENTITY_POLICY_EXPLICIT_DENY,
        ),
    }
}

#[tokio::test]
async fn the_probe_states_the_authorization_answer_of_the_service_that_judged_the_write() {
    let aws = Emulator::new();
    let rows = rows();

    // Every row's own role, destination and log group, before anything is put. The Kinesis streams
    // are CREATED first and waited for afterwards, so the one span their creates armed covers them
    // all; each wait ends as soon as the stream itself reports it can take a record.
    for row in &rows {
        let case = row.case;
        let role = row.name.to_string();
        if row.vendor == Vendor::Kinesis {
            aws.kinesis_ok(
                case,
                "CreateStream",
                &json!({"StreamName": format!("stream-{}", row.name), "ShardCount": 1}),
            )
            .await;
        }
        aws.iam_ok(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                ("AssumeRolePolicyDocument", trust()),
            ],
        )
        .await;
        if let Some((held, effect, action, resource)) = row.document {
            let document = identity_policy(&[(effect, action, resource.arn(row.vendor, row.name))]);
            match held {
                Held::Inline => {
                    aws.iam_ok(
                        case,
                        "PutRolePolicy",
                        &[
                            ("RoleName", role.clone()),
                            ("PolicyName", "delivery".to_string()),
                            ("PolicyDocument", document),
                        ],
                    )
                    .await;
                }
                Held::Attached => {
                    aws.iam_ok(
                        case,
                        "CreatePolicy",
                        &[("PolicyName", role.clone()), ("PolicyDocument", document)],
                    )
                    .await;
                    aws.iam_ok(
                        case,
                        "AttachRolePolicy",
                        &[("RoleName", role.clone()), ("PolicyArn", policy_arn(&role))],
                    )
                    .await;
                }
            }
        }
        aws.logs_ok(case, "CreateLogGroup", &json!({"logGroupName": row.group}))
            .await;
    }
    for row in &rows {
        if row.vendor == Vendor::Kinesis {
            let reported = aws
                .await_active_stream(row.case, &format!("stream-{}", row.name))
                .await;
            assert_eq!(
                reported,
                row.vendor.destination(row.name),
                "case {:?}: the stream's own ARN is derived from its name, got {reported}",
                row.case
            );
        }
    }

    for row in &rows {
        let case = row.case;
        let destination = row.vendor.destination(row.name);
        let put = json!({
            "logGroupName": row.group,
            "filterName": FILTER,
            "filterPattern": PATTERN,
            "destinationArn": &destination,
            "roleArn": role_arn(row.name),
        });
        let (status, body) = aws.logs("PutSubscriptionFilter", &put).await;

        if row.answer == Answer::Configured {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the put to be served, got {status} {body}"
            );
            let held = aws.held_filters(case, row.group).await;
            assert_eq!(
                (
                    held.len(),
                    held.first()
                        .and_then(|filter| filter["filterName"].as_str()),
                    held.first()
                        .and_then(|filter| filter["destinationArn"].as_str()),
                ),
                (1, Some(FILTER), Some(destination.as_str())),
                "case {case:?}: the group holds the filter the put configured, got {held:?}"
            );
            continue;
        }

        let expected = expected_message(row, &destination);
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["message"].as_str().unwrap_or_default(),
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, got {status} {body}"
        );
        let held: Vec<Value> = aws.held_filters(case, row.group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused put stores no filter, got {held:?}"
        );
    }
}
