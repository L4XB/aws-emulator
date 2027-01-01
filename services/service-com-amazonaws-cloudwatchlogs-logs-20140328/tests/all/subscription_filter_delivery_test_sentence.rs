// SPDX-License-Identifier: CC0-1.0

//! WHICH SENTENCE `PutSubscriptionFilter` refuses a configuration with when the TEST RECORD it
//! writes to the stream its `destinationArn` names cannot be put under the delivery role the
//! configuration carries — end to end on the router this target already assembles for the fan-out
//! ([`crate::subscription_fan_out::Emulator::with_iam`]: CloudWatch Logs beside Kinesis, IAM and
//! CloudWatch on one engine), so the policy set read is the one IAM holds and the stream, with the
//! policy it carries itself, the one Kinesis holds.
//!
//! RULE: the put validates the wiring it configures by writing one test record to the destination
//! under the role the configuration names, and refuses the put with `InvalidParameterException` at
//! HTTP 400 — storing no filter — where nothing in force allows that write. WHAT that refusal SAYS
//! is the record it could not deliver to that kind of stream, closed by the AUTHORIZATION FAILURE
//! of the write: the session the role was acted as, the action the destination's own service
//! authorizes the write under, the destination resource, and which of IAM's rules withheld it. That
//! is a different close from the one a stream that could not take the record at all earns — the
//! stream state to check — because the two are different conditions for the client: a grant to fix
//! against a stream to wait for.
//!
//! The rows differ along what the rule generalises over: what the role's policy set holds (nothing
//! at all, one inline document covering another action of the destination's service, one covering
//! another service entirely, two such documents, a managed policy attached rather than embedded, an
//! explicit deny of the write, an allow of it) and what the destination stream's OWN policy states
//! about the write (nothing, an allow, a deny) — which grants it where the role's permissions state
//! nothing, and which judges it where it denies it, each withheld row naming the rule that withheld
//! it.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::statement;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::error_code;
use crate::subscription_fan_out::{stream_arn, Emulator, LOGS_TARGET_PREFIX};

/// The refusal `PutSubscriptionFilter` models for a parameter specified incorrectly, which is what
/// it refuses a configuration whose test message could not be delivered with.
///
/// `pub(crate)` from here down for the wordings this rule's refusals are built from: the suite
/// about the probe an UPDATE of a stored filter makes
/// (`crate::subscription_filter_probe_on_an_update`) reads the same answers, so this target holds
/// one spelling of them and the two suites cannot drift apart.
pub(crate) const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The action a write to a data stream is authorized under. Source: `PutDestination$roleArn` —
/// "the Amazon Kinesis PutRecord operation on the destination stream" — which is the call
/// `PutSubscriptionFilter$roleArn` grants "permissions to deliver ingested log events to the
/// destination stream".
pub(crate) const DELIVERY_ACTION: &str = "kinesis:PutRecord";

/// The principal a delivery role trusts, as a client writing one for this service spells it.
pub(crate) const SERVICE_PRINCIPAL: &str = "logs.amazonaws.com";

/// The filter name every put here configures.
const FILTER: &str = "delivery-test-filter";

/// An action on the destination's own service that says nothing about the write: a read of the
/// stream rather than a put onto it.
///
/// `pub(crate)` for the suite about the refusal's own condition
/// (`crate::subscription_filter_refusal_condition`), which states the same document: one spelling
/// of "a grant that covers the write nowhere" in this target.
pub(crate) const UNRELATED_ACTION: &str = "kinesis:DescribeStream";

/// A grant on another service entirely, which likewise says nothing about the write.
const OTHER_SERVICE_ACTION: &str = "logs:PutLogEvents";

/// AWS's whole message for a test delivery the STREAM ITSELF could not take: the record the service
/// could not deliver, closed by the stream state to check. Fixed text whose one variable part is
/// the KIND of stream the destination names; it is what a destination the owning service reports in
/// a status other than the one it takes records in earns, and what a role this service cannot assume
/// at all earns, there being no session to name and no document to read in that case.
pub(crate) const STREAM_STATE_SENTENCE: &str = "Could not deliver test message to specified Kinesis \
                                                stream. Check if the given Kinesis stream is in \
                                                ACTIVE state.";

/// The name of the SESSION CloudWatch Logs writes a subscription delivery under: a role is never
/// acted as directly, so the identity a refusal of that write names is a session of it.
pub(crate) const DELIVERY_SESSION: &str = "CloudWatchLogsSubscriptionDelivery";

/// The clause an identity-based refusal closes with when NO document in force covers the action at
/// all — IAM's default deny, which is what a role carrying no policy for the write falls under.
pub(crate) fn no_identity_policy_allows() -> String {
    format!("because no identity-based policy allows the {DELIVERY_ACTION} action")
}

/// The clause it closes with when a statement on the ROLE denies the write outright.
pub(crate) const IDENTITY_EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// The clause it closes with when the DESTINATION's own policy carried that deny.
pub(crate) const RESOURCE_EXPLICIT_DENY: &str = "with an explicit deny in a resource-based policy";

/// AWS's whole message for a test delivery the documents in force WITHHELD from the delivery role:
/// the record the service could not deliver to that kind of stream, then the authorization failure
/// of the write it attempted — the session the role was acted as, the action the destination's own
/// service authorizes the write under, the destination resource, and `reason`, which of IAM's rules
/// withheld it.
pub(crate) fn withheld_sentence(role: &str, stream: &str, reason: &str) -> String {
    format!(
        "Could not deliver test message to specified Kinesis stream. User: \
         arn:aws:sts::{}:assumed-role/{role}/{DELIVERY_SESSION} is not authorized to perform: \
         {DELIVERY_ACTION} on resource: {} {reason}",
        engine::emulator_account_id(),
        stream_arn(stream),
    )
}

/// The ARN of the delivery role `role` of this account. An IAM ARN carries no Region.
pub(crate) fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", engine::emulator_account_id())
}

/// The ARN of the managed policy `policy` of this account, as IAM publishes one under the default
/// path: `arn:aws:iam::<account>:policy/<name>`.
///
/// `pub(crate)` for the suite about WHAT a grant has to cover for the probe's write
/// (`crate::subscription_filter_refusal_condition`), which attaches one of these to a role too:
/// one spelling of a managed policy's handle in this target.
pub(crate) fn policy_arn(policy: &str) -> String {
    format!(
        "arn:aws:iam::{}:policy/{policy}",
        engine::emulator_account_id()
    )
}

/// The policy a STREAM carries itself, stating `effect` for the delivery role's write on that
/// stream — the document `kinesis:PutResourcePolicy` "attaches [as] a resource-based policy to [a]
/// data stream".
fn stream_policy(effect: &str, role: &str, stream: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": {"AWS": role_arn(role)},
            "Action": DELIVERY_ACTION,
            "Resource": stream_arn(stream),
        }],
    })
    .to_string()
}

/// One identity-based grant a row's role holds: the effect and the fully qualified action.
type Grant = (&'static str, &'static str);

/// The resource a grant is written for: the row's own destination stream where the action is one
/// the destination's service authorizes, and every resource for a grant on another service, whose
/// resources this stream is not one of.
fn grant_document(grant: Grant, stream: &str) -> String {
    let (effect, action) = grant;
    if action.starts_with("kinesis:") {
        statement(effect, action, &stream_arn(stream))
    } else {
        statement(effect, action, "*")
    }
}

/// What the put is answered.
enum Expected {
    /// Served, and the filter reads back.
    Served,
    /// Refused, because nothing in force allows the write — whether the role's policies cover it
    /// nowhere, a statement on the role denies it, or the destination's own policy does. WHICH of
    /// them withheld it is the clause the refusal closes with, so it is a dimension of the ANSWER
    /// as well as of the case.
    Refused,
}

/// One row: what IAM holds for the row's delivery role, what the row's destination stream carries
/// itself, and what the put is then answered.
struct Row {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    /// The grants IAM embeds in the role as inline documents, one document each.
    inline: &'static [Grant],
    /// The grant of a managed policy ATTACHED to the role, where the row attaches one.
    attached: Option<Grant>,
    /// The effect the destination stream's OWN policy states for the write, where the row gives
    /// that stream a policy at all.
    stream_states: Option<&'static str>,
    expected: Expected,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        // The recorded case: a role provisioned with no identity-based policy at all, so none of
        // its policies allows the write.
        Row {
            case: "a delivery role whose policy set is empty",
            inline: &[],
            attached: None,
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role holding one inline document, for another action on the stream",
            inline: &[("Allow", UNRELATED_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role holding one inline document, for another service entirely",
            inline: &[("Allow", OTHER_SERVICE_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role holding two inline documents, neither covering the write",
            inline: &[("Allow", UNRELATED_ACTION), ("Allow", OTHER_SERVICE_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role whose only document is a managed policy for another action",
            inline: &[],
            attached: Some(("Allow", UNRELATED_ACTION)),
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role whose inline document denies the write outright",
            inline: &[("Deny", DELIVERY_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Refused,
        },
        Row {
            case: "an empty policy set, the destination stream's own policy denying the write",
            inline: &[],
            attached: None,
            stream_states: Some("Deny"),
            expected: Expected::Refused,
        },
        Row {
            case: "a delivery role whose inline document allows the write on the destination",
            inline: &[("Allow", DELIVERY_ACTION)],
            attached: None,
            stream_states: None,
            expected: Expected::Served,
        },
        Row {
            case: "an empty policy set, the destination stream's own policy allowing the write",
            inline: &[],
            attached: None,
            stream_states: Some("Allow"),
            expected: Expected::Served,
        },
        Row {
            case: "an inline document for another action, the stream's policy allowing the write",
            inline: &[("Allow", UNRELATED_ACTION)],
            attached: None,
            stream_states: Some("Allow"),
            expected: Expected::Served,
        },
    ]
}

/// The whole message the row expects, and `None` where the put is served: the record the service
/// could not deliver, closed by the rule that withheld the write — a statement on the ROLE denying
/// it, the DESTINATION's own policy denying it, and otherwise no document covering it at all.
fn expected_message(row: &Row, index: usize) -> Option<String> {
    match row.expected {
        Expected::Served => None,
        Expected::Refused => {
            let reason = if row.inline.contains(&("Deny", DELIVERY_ACTION)) {
                IDENTITY_EXPLICIT_DENY.to_string()
            } else if row.stream_states == Some("Deny") {
                RESOURCE_EXPLICIT_DENY.to_string()
            } else {
                no_identity_policy_allows()
            };
            Some(withheld_sentence(
                &role_name(index),
                &stream_name(index),
                &reason,
            ))
        }
    }
}

/// RULE: a test delivery nothing in force allows is refused with the record this service could not
/// deliver to that kind of stream, closed by the authorization failure of the write — the session
/// the delivery role was acted as, the action the destination's service authorizes, the destination
/// resource and the rule that withheld it, however the role's policy set is spelled; a write
/// something in force allows is served and stored.
#[tokio::test]
async fn an_undeliverable_test_record_names_the_write_that_was_withheld() {
    let aws = Emulator::with_iam();
    let table = rows();

    // Every stream is created up front, so the status each one is owed is owed to all of them at
    // once rather than one span after another; each is then waited for where it is used.
    for (index, row) in table.iter().enumerate() {
        aws.create_stream(row.case, &stream_name(index)).await;
    }

    for (index, row) in table.iter().enumerate() {
        let case = row.case;
        let stream = stream_name(index);
        let role = role_name(index);
        let group = group_name(index);
        aws.await_active_stream(case, &stream).await;

        // The role: trusted by this service, so it can be taken on at all, carrying exactly the
        // documents the row names and nothing else.
        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        for (nth, grant) in row.inline.iter().enumerate() {
            aws.iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", format!("inline-{nth}")),
                    ("PolicyDocument", grant_document(*grant, &stream)),
                ],
            )
            .await;
        }
        if let Some(grant) = row.attached {
            let policy = format!("managed-{index}");
            aws.iam(
                case,
                "CreatePolicy",
                &[
                    ("PolicyName", policy.clone()),
                    ("PolicyDocument", grant_document(grant, &stream)),
                ],
            )
            .await;
            aws.iam(
                case,
                "AttachRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyArn", policy_arn(&policy)),
                ],
            )
            .await;
        }
        if let Some(effect) = row.stream_states {
            aws.kinesis(
                case,
                "PutResourcePolicy",
                &json!({
                    "ResourceARN": stream_arn(&stream),
                    "Policy": stream_policy(effect, &role, &stream),
                }),
            )
            .await;
        }

        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;
        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": FILTER,
                    "filterPattern": "",
                    "destinationArn": stream_arn(&stream),
                    "roleArn": role_arn(&role),
                }),
            )
            .await;

        let Some(expected) = expected_message(row, index) else {
            assert_eq!(
                status, 200,
                "case {case:?}: a write the documents in force allow is served, got {status} \
                 {answered}"
            );
            let reported = reported_filters(&aws, case, &group).await;
            assert_eq!(
                reported
                    .first()
                    .and_then(|filter| filter["filterName"].as_str()),
                Some(FILTER),
                "case {case:?}: the served put stores the filter, got {reported:?}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: a write nothing in force allows is refused, got {status} {answered}"
        );
        assert_eq!(
            (
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default()
            ),
            (INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {answered}"
        );
        // The refusal names the write that was withheld, so a client reads the grant to fix out of
        // it: the session the delivery would have been made as (the role's own name in it), the
        // action a grant would have to cover and the destination resource. It is NOT the stream
        // state to check, that being the neighbouring class.
        let answered_message = answered["message"].as_str().unwrap_or_default();
        let destination = stream_arn(&stream);
        let named = [
            role.as_str(),
            engine::emulator_account_id(),
            DELIVERY_ACTION,
            destination.as_str(),
            "assumed-role",
            "is not authorized to perform",
        ];
        for value in named {
            assert!(
                answered_message.contains(value),
                "case {case:?}: the refusal names the withheld write, but carries no {value:?}: \
                 {answered_message:?}"
            );
        }
        assert!(
            !answered_message.contains(STREAM_STATE_SENTENCE),
            "case {case:?}: a stream that took the record is not what this refusal is about: \
             {answered_message:?}"
        );
        let reported = reported_filters(&aws, case, &group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused put stores no filter, got {reported:?}"
        );
    }
}

/// The name of the destination stream the row at `index` delivers to.
fn stream_name(index: usize) -> String {
    format!("delivery-sink-{index}")
}

/// The name of that row's delivery role.
fn role_name(index: usize) -> String {
    format!("CWLtoKinesis-{index}")
}

/// The name of the log group that row's filter is configured on.
fn group_name(index: usize) -> String {
    format!("/aws/emulator/delivery-test-{index}")
}

/// The three states ONE delivery role is taken through below, against one unchanged configuration:
/// what IAM holds for it, and what the identical put is then answered.
const TRANSITION_STREAM: &str = "delivery-sink-transition";
const TRANSITION_ROLE: &str = "CWLtoKinesis-transition";
const TRANSITION_GROUP: &str = "/aws/emulator/delivery-test-transition";

/// RULE: whether a configuration is refused at all is what the documents in force decide, and a
/// refusal names the write they withheld — so one role, one stream and one put answer that same
/// sentence while the role holds no identity-based policy at all and while the one it holds covers
/// the write nowhere, and the configuration is stored once a policy of its covers the write. The
/// stream is the same ready stream throughout, so no answer here can be explained by its state.
#[tokio::test]
async fn one_role_s_permissions_decide_whether_the_same_put_is_refused_at_all() {
    let aws = Emulator::with_iam();
    let case = "one configuration across three states of its delivery role";
    aws.create_stream(case, TRANSITION_STREAM).await;
    aws.await_active_stream(case, TRANSITION_STREAM).await;
    aws.iam(
        case,
        "CreateRole",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(
                    "Allow",
                    "sts:AssumeRole",
                    &format!("\"{SERVICE_PRINCIPAL}\""),
                    "",
                ),
            ),
        ],
    )
    .await;
    aws.logs(
        case,
        "CreateLogGroup",
        &json!({"logGroupName": TRANSITION_GROUP}),
    )
    .await;
    let put = json!({
        "logGroupName": TRANSITION_GROUP,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(TRANSITION_STREAM),
        "roleArn": role_arn(TRANSITION_ROLE),
    });

    // The answer a write the documents in force withhold earns: the record this service could not
    // deliver, closed by the authorization failure of that write. No document covers it either way
    // below, so both refusals close on IAM's default deny.
    let withheld = withheld_sentence(
        TRANSITION_ROLE,
        TRANSITION_STREAM,
        &no_identity_policy_allows(),
    );
    let withheld = withheld.as_str();

    // One: the role holds no identity-based policy at all, so none of its policies allows the
    // write.
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, withheld),
        "case {case:?}: a role holding no policy earns the fixed sentence, got {status} \
         {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: the refused put stores no filter, got {reported:?}"
    );

    // Two: the role now states permissions — for another action of the destination's own service —
    // which cover the write no more than the empty set did, so the same put earns the same answer.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            ("PolicyName", "reads-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", UNRELATED_ACTION, &stream_arn(TRANSITION_STREAM)),
            ),
        ],
    )
    .await;
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, withheld),
        "case {case:?}: a document that grants the write nothing earns that same answer, got \
         {status} {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: the second refused put stores no filter either, got {reported:?}"
    );

    // Three: those permissions cover the write, so the identical put is served and the filter reads
    // back — which is what makes the two readings above readings that CAN move.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", TRANSITION_ROLE.to_string()),
            ("PolicyName", "writes-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(TRANSITION_STREAM)),
            ),
        ],
    )
    .await;
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the granted put is served, got {status} {answered}"
    );
    let reported = reported_filters(&aws, case, TRANSITION_GROUP).await;
    assert_eq!(
        reported
            .first()
            .and_then(|filter| filter["filterName"].as_str()),
        Some(FILTER),
        "case {case:?}: the served put stores the filter, got {reported:?}"
    );
}

/// The status Kinesis reports for a stream still being created, which is the condition behind the
/// stream-state sentence. Source: Kinesis
/// `StreamDescriptionSummary$StreamStatus` — a record is put on a stream in `ACTIVE`, "the stream
/// exists and is ready for read and write operations".
///
/// `pub(crate)` for the same sibling suite, which reads the same status.
pub(crate) const STREAM_CREATING: &str = "CREATING";

/// What the row's destination stream reports when its put arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stream {
    /// Created, with the transition its create armed held open, so the stream reports `CREATING`
    /// and no record can be put on it.
    BeingCreated,
    /// Waited for until it reports the status it takes records in.
    Ready,
}

/// What the row's delivery role may do on that stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allowed {
    /// No identity-based policy at all, so none of the role's policies allows the write.
    Nothing,
    /// An inline document allowing the record write on the row's own stream.
    TheWrite,
}

/// One row of the second dimension of the rule: the state of the destination stream, what the role
/// may do, and the answer the put owes.
struct StreamRow {
    case: &'static str,
    /// The row's own suffix: its stream, role and log group are named from it, so no row's answer
    /// can be explained by another's state.
    name: &'static str,
    stream: Stream,
    grant: Allowed,
}

impl StreamRow {
    /// The destination stream this row delivers to.
    fn stream(&self) -> String {
        format!("delivery-state-{}", self.name)
    }

    /// The delivery role its put names.
    fn role(&self) -> String {
        format!("CWLtoKinesis-state-{}", self.name)
    }

    /// The whole message this row's put must answer, and `None` where it must be served: the two
    /// conditions carry two different closes, because they are two different things for the client
    /// to resolve.
    fn expected(&self) -> Option<String> {
        match (self.stream, self.grant) {
            // No record was put on the stream at all, whatever the role may do, so the client is
            // sent to the stream's state.
            (Stream::BeingCreated, _) => Some(STREAM_STATE_SENTENCE.to_string()),
            // The record WAS attempted, and the documents in force withheld the write from the
            // role, so the client is sent to the grant.
            (Stream::Ready, Allowed::Nothing) => Some(withheld_sentence(
                &self.role(),
                &self.stream(),
                &no_identity_policy_allows(),
            )),
            (Stream::Ready, Allowed::TheWrite) => None,
        }
    }
}

/// The table: the two states the destination can be in crossed with the two things the role can be
/// allowed, so whether a put is served or refused is read off both dimensions rather than one.
fn stream_rows() -> Vec<StreamRow> {
    vec![
        StreamRow {
            case: "a stream still being created, under a role allowed nothing",
            name: "creating-ungranted",
            stream: Stream::BeingCreated,
            grant: Allowed::Nothing,
        },
        StreamRow {
            case: "a stream still being created, under a role allowed the write",
            name: "creating-granted",
            stream: Stream::BeingCreated,
            grant: Allowed::TheWrite,
        },
        StreamRow {
            case: "a ready stream, under a role allowed nothing",
            name: "ready-ungranted",
            stream: Stream::Ready,
            grant: Allowed::Nothing,
        },
        StreamRow {
            case: "a ready stream, under a role allowed the write",
            name: "ready-granted",
            stream: Stream::Ready,
            grant: Allowed::TheWrite,
        },
    ]
}

/// RULE: each test delivery this service could not make is refused with the condition that stopped
/// it — a stream the owning service reports in a status other than the one it takes records in is
/// answered with the stream state to check, and a write the documents in force withheld from the
/// delivery role with the authorization failure of that write — and only a stream that takes the
/// record under a role allowed the write is served.
#[tokio::test]
async fn each_undeliverable_test_record_earns_the_sentence_of_its_own_condition() {
    let aws = Emulator::with_iam();
    let table = stream_rows();

    for row in &table {
        let case = row.case;
        let stream = row.stream();
        let role = row.role();
        let group = format!("/aws/emulator/delivery-state-{}", row.name);

        aws.create_stream(case, &stream).await;
        match row.stream {
            // The transition the create armed is pushed out of reach, so the put below lands on a
            // stream still being created whatever the host's speed — no case here waits for time to
            // pass.
            Stream::BeingCreated => {
                aws.hold_stream_creating(case, &stream);
                let summary = aws
                    .kinesis(case, "DescribeStreamSummary", &json!({"StreamName": &stream}))
                    .await;
                assert_eq!(
                    summary["StreamDescriptionSummary"]["StreamStatus"].as_str(),
                    Some(STREAM_CREATING),
                    "case {case:?}: this row is about a stream still being created, got {summary}"
                );
            }
            Stream::Ready => aws.await_active_stream(case, &stream).await,
        }

        aws.iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role.clone()),
                (
                    "AssumeRolePolicyDocument",
                    trust(
                        "Allow",
                        "sts:AssumeRole",
                        &format!("\"{SERVICE_PRINCIPAL}\""),
                        "",
                    ),
                ),
            ],
        )
        .await;
        if row.grant == Allowed::TheWrite {
            aws.iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", "delivery".to_string()),
                    (
                        "PolicyDocument",
                        statement("Allow", DELIVERY_ACTION, &stream_arn(&stream)),
                    ),
                ],
            )
            .await;
        }
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &json!({
                    "logGroupName": &group,
                    "filterName": FILTER,
                    "filterPattern": "",
                    "destinationArn": stream_arn(&stream),
                    "roleArn": role_arn(&role),
                }),
            )
            .await;

        let Some(expected) = row.expected() else {
            assert_eq!(
                status, 200,
                "case {case:?}: a record the stream takes under a role allowed the write is \
                 served, got {status} {answered}"
            );
            let reported = reported_filters(&aws, case, &group).await;
            assert_eq!(
                reported
                    .first()
                    .and_then(|filter| filter["filterName"].as_str()),
                Some(FILTER),
                "case {case:?}: the served put stores the filter, got {reported:?}"
            );
            continue;
        };
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default()
            ),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {status} {answered}"
        );
        let reported = reported_filters(&aws, case, &group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused put stores no filter, got {reported:?}"
        );
    }
}

/// The filters the service reports for `group`.
///
/// `pub(crate)` for the same sibling suite, so both read a group's configured filters the one way.
pub(crate) async fn reported_filters(aws: &Emulator, case: &str, group: &str) -> Vec<Value> {
    let page = aws
        .logs(
            case,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": group}),
        )
        .await;
    page["subscriptionFilters"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeSubscriptionFilters reports a list, got {page}")
        })
}
