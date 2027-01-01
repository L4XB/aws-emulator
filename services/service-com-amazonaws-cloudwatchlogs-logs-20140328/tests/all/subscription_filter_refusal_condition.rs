// SPDX-License-Identifier: CC0-1.0

//! WHICH of the two refusals `PutSubscriptionFilter` answers a configuration whose TEST RECORD
//! could not be delivered with is decided by the CONDITION that stopped that delivery, and by
//! nothing else — in particular not by the log group the filter is configured on.
//!
//! RULE: the put writes one test record to the destination the configuration names, under the
//! delivery role it names, and refuses the put with `InvalidParameterException` at HTTP 400 —
//! storing no filter — when that record could not be delivered. WHAT the refusal says is the
//! condition the client has to resolve: a destination whose own service reports it in a status
//! other than the one it takes records in earns the stream state to check, because there is a
//! stream to wait for; a write the documents in force withheld from the delivery role earns the
//! authorization failure of that write — the session the role was acted as, the action the
//! destination's own service authorizes the write under, the destination resource, and which of
//! IAM's rules withheld it — because there is a grant to fix. Which condition holds is read off
//! the destination and the documents in force, so the SUBSCRIBING LOG GROUP cannot move a
//! configuration from one class to the other.
//!
//! The rows of the first rule differ along what it generalises over: the condition that stopped
//! the delivery (a destination still being created, a destination ready for records under a role
//! nothing allows the write to) crossed with how the log group is named (under this service's own
//! path, under the path another service's own groups are named with, under a path of two elements,
//! and a flat name carrying no path at all) — a dimension the class must be blind to. Each row then
//! has its configuration served once a document covers the write, so no refusal here is one that
//! could not move.
//!
//! The second rule here is WHAT a document has to cover for that write to be allowed at all: the
//! write is judged against the action the destination's own service authorizes ONE record under and
//! against the destination resource the request named, so a grant of another action of that
//! service, or of that action on another resource, allows it no more than no document at all does,
//! and a statement denying it answers whatever else is in force. Those rows differ along the
//! document's ACTION (the write, its batch sibling, every action of the destination's service,
//! an action of another service), its RESOURCE (the destination, another equally usable stream,
//! every resource), how it is held (inline on the role, or a managed policy attached to it) and
//! its EFFECT.
//!
//! The third rule is that what moves a refused configuration to a served one is the GRANT and
//! nothing else about the documents in force: ONE unchanged configuration, against a destination
//! ready for records throughout, earns that same refusal while its role holds no document at all,
//! while a managed policy granting another action of the destination's service is attached to it,
//! and after that policy is detached again — and is served by the one change that covers the
//! write.
//!
//! The fourth is the other side of the same split: the destination's OWN status is read first and
//! decides on its own, so a destination its owning service reports in any status other than the one
//! it takes records in earns the stream-state sentence even under a role every document in force
//! allows the write to. Those rows differ along the status reported (still being created, its
//! shard count still being changed, ready for records).

use serde_json::{json, Value};

use crate::delivery_identity_authorization::statement;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::{error_code, REGION};
use crate::subscription_fan_out::{stream_arn, Emulator, LOGS_TARGET_PREFIX};
use crate::subscription_filter_delivery_test_sentence::{
    no_identity_policy_allows, policy_arn, reported_filters, role_arn, withheld_sentence,
    DELIVERY_ACTION, IDENTITY_EXPLICIT_DENY, INVALID_PARAMETER, SERVICE_PRINCIPAL, STREAM_CREATING,
    STREAM_STATE_SENTENCE, UNRELATED_ACTION,
};

/// The destination that is READY for records: created, then waited for until it reports the
/// status it takes them in.
const READY_STREAM: &str = "refusal-condition-ready";

/// The destination that is STILL BEING CREATED when every put below reaches it, so no record can
/// be put on it at all.
const PENDING_STREAM: &str = "refusal-condition-creating";

/// The one delivery role every configuration here names, which starts out holding no
/// identity-based policy at all.
const ROLE: &str = "CWLtoKinesis-refusal-condition";

/// The filter name every configuration here carries.
const FILTER: &str = "refusal-condition-filter";

/// The clause an authorization failure of the delivery write states the action and the resource
/// in, which the neighbouring class's sentence says nothing about.
const AUTHORIZATION_CLAUSE: &str = "is not authorized to perform";

/// The status Kinesis reports while a change to a stream is still in flight, beside the one it
/// reports for a stream still being created (`STREAM_CREATING`, read from the sibling suite).
/// Source: Kinesis `StreamDescriptionSummary$StreamStatus` — `CREATING`, `DELETING`, `ACTIVE`,
/// `UPDATING`, where a record is put on a stream in `ACTIVE`, "the stream exists and is ready for
/// read and write operations".
const STREAM_UPDATING: &str = "UPDATING";

/// How the row's log group is NAMED: the dimension the refusal class must be blind to. Every
/// spelling is one a client writes and the operation admits (`PutSubscriptionFilter$logGroupName`,
/// pattern `^[\.\-_/#A-Za-z0-9]+$`).
struct GroupRow {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    group: &'static str,
}

/// The table of log group spellings.
fn group_rows() -> Vec<GroupRow> {
    vec![
        GroupRow {
            case: "a group under this service's own path",
            group: "/aws/emulator/refusal-condition",
        },
        GroupRow {
            case: "a group under the path another service names its own groups with",
            group: "/aws/lambda/refusal-condition-handler",
        },
        GroupRow {
            case: "a group under a path of two elements",
            group: "/ecs/refusal-condition/task",
        },
        GroupRow {
            case: "a flat name carrying no path at all",
            group: "refusal-condition-flat",
        },
    ]
}

/// RULE: each test delivery that could not be made is refused with the condition that stopped it —
/// the stream state to check for a destination that could not take the record, the authorization
/// failure of the write for one the documents in force withheld — whatever the log group the
/// filter is configured on is named, and every such refusal moves once a document covers the
/// write.
#[tokio::test]
async fn the_refusal_states_its_own_condition_whatever_the_group_is_named() {
    let aws = Emulator::with_iam();
    let table = group_rows();

    // Both destinations are created up front, so the status each one is owed is owed to them at
    // once rather than one span after another.
    aws.create_stream("the ready destination", READY_STREAM)
        .await;
    aws.create_stream("the pending destination", PENDING_STREAM)
        .await;
    // The transition the create armed for the pending destination is pushed out of reach, so
    // every put below lands on a stream still being created whatever the host's speed — nothing
    // here waits for time to pass.
    aws.hold_stream_creating("the pending destination", PENDING_STREAM);
    aws.await_active_stream("the ready destination", READY_STREAM)
        .await;
    let summary = aws
        .kinesis(
            "the pending destination",
            "DescribeStreamSummary",
            &json!({"StreamName": PENDING_STREAM}),
        )
        .await;
    assert_eq!(
        summary["StreamDescriptionSummary"]["StreamStatus"].as_str(),
        Some(STREAM_CREATING),
        "case \"the pending destination\": this leg is about a stream still being created, got \
         {summary}"
    );

    // The role: trusted by this service, so it can be taken on at all, holding no identity-based
    // policy whatever — so none of its policies allows the delivery write.
    trusted_role(&aws, "the delivery role", ROLE).await;

    let withheld = withheld_sentence(ROLE, READY_STREAM, &no_identity_policy_allows());

    for row in &table {
        let case = row.case;
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": row.group}))
            .await;

        // Leg one: the destination could not take the record at all, so the client is sent to the
        // stream's state — the authorization failure of a write that was never attempted is no
        // part of it.
        let answered = refused(
            &aws,
            case,
            row.group,
            PENDING_STREAM,
            ROLE,
            STREAM_STATE_SENTENCE,
        )
        .await;
        assert!(
            !answered.contains(AUTHORIZATION_CLAUSE),
            "case {case:?}: a record no stream took is not a write IAM withheld, got {answered:?}"
        );
        assert!(
            !answered.contains(DELIVERY_ACTION),
            "case {case:?}: the stream-state sentence names no action, got {answered:?}"
        );

        // Leg two: the destination takes records and the documents in force withheld the write, so
        // the client is sent to the grant — naming the session, the action, the resource and the
        // rule that withheld it, and NOT the state of a stream that is ready.
        let answered = refused(&aws, case, row.group, READY_STREAM, ROLE, &withheld).await;
        for named in [
            ROLE,
            engine::emulator_account_id(),
            DELIVERY_ACTION,
            stream_arn(READY_STREAM).as_str(),
            "assumed-role",
            AUTHORIZATION_CLAUSE,
        ] {
            assert!(
                answered.contains(named),
                "case {case:?}: the refusal names the withheld write, but carries no {named:?}: \
                 {answered:?}"
            );
        }
        assert!(
            !answered.contains(STREAM_STATE_SENTENCE),
            "case {case:?}: a stream that took the record is not what this refusal is about, got \
             {answered:?}"
        );
    }

    // One document now covers the delivery write on the ready destination, which is what makes
    // every reading above a reading that CAN move.
    aws.iam(
        "the delivery role",
        "PutRolePolicy",
        &[
            ("RoleName", ROLE.to_string()),
            ("PolicyName", "writes-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(READY_STREAM)),
            ),
        ],
    )
    .await;

    for row in &table {
        let case = row.case;
        let (status, answered) = put_as(&aws, row.group, READY_STREAM, ROLE).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a record the destination takes under a role allowed the write is \
             served, got {status} {answered}"
        );
        let reported = reported_filters(&aws, case, row.group).await;
        assert_eq!(
            reported
                .first()
                .and_then(|filter| filter["filterName"].as_str()),
            Some(FILTER),
            "case {case:?}: the served put stores the filter, got {reported:?}"
        );
    }
}

/// The BATCH sibling of the write a delivery makes: `PutRecords` writes many records, so it is not
/// the action one record's write is authorized under. Source: `PutDestination$roleArn` — "the
/// Amazon Kinesis PutRecord operation on the destination stream".
const BATCH_SIBLING_ACTION: &str = "kinesis:PutRecords";

/// Every action of the destination's own service, as a policy writes a service-wide grant.
const EVERY_ACTION_OF_THE_SERVICE: &str = "kinesis:*";

/// Every resource, as a policy writes an unscoped grant.
const EVERY_RESOURCE: &str = "*";

/// An action of another service entirely, which says nothing about the write.
const OTHER_SERVICE_ACTION: &str = "s3:GetObject";

/// The destination the second rule's configurations deliver to, and a second, equally usable
/// stream a grant can name instead of it.
const GRANT_DESTINATION: &str = "grant-scope-destination";
const GRANT_ELSEWHERE: &str = "grant-scope-elsewhere";

/// What a row's document states: its effect, its action and the stream its resource names, or
/// [`EVERY_RESOURCE`] where the grant is unscoped.
type Document = (&'static str, &'static str, Option<&'static str>);

/// What the put a row's role is named by earns.
enum Answer {
    /// Served, and the filter reads back.
    Served,
    /// Refused with the authorization failure of the write, closed by `reason`.
    Withheld(&'static str),
}

/// One row of the second rule: what the role holds inline, what is attached to it as a managed
/// policy, and what the put then earns.
struct GrantRow {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    /// The row's own suffix: its role and log group are named from it, so no row's answer can be
    /// explained by another's state.
    name: &'static str,
    inline: Option<Document>,
    attached: Option<Document>,
    answer: Answer,
}

/// The table of documents.
fn grant_rows() -> Vec<GrantRow> {
    vec![
        GrantRow {
            case: "a role holding no document at all",
            name: "nothing",
            inline: None,
            attached: None,
            answer: Answer::Withheld("nothing-allows"),
        },
        GrantRow {
            case: "a grant of the write on another, equally usable stream",
            name: "other-stream",
            inline: Some(("Allow", DELIVERY_ACTION, Some(GRANT_ELSEWHERE))),
            attached: None,
            answer: Answer::Withheld("nothing-allows"),
        },
        GrantRow {
            case: "a grant of the batch sibling of the write on the destination itself",
            name: "batch-sibling",
            inline: Some(("Allow", BATCH_SIBLING_ACTION, Some(GRANT_DESTINATION))),
            attached: None,
            answer: Answer::Withheld("nothing-allows"),
        },
        GrantRow {
            case: "a managed policy covering another service entirely, attached to the role",
            name: "attached-elsewhere",
            inline: None,
            attached: Some(("Allow", OTHER_SERVICE_ACTION, None)),
            answer: Answer::Withheld("nothing-allows"),
        },
        GrantRow {
            case: "a statement denying the write beside an attached policy allowing it",
            name: "denied-and-allowed",
            inline: Some(("Deny", DELIVERY_ACTION, Some(GRANT_DESTINATION))),
            attached: Some(("Allow", DELIVERY_ACTION, Some(GRANT_DESTINATION))),
            answer: Answer::Withheld(IDENTITY_EXPLICIT_DENY),
        },
        GrantRow {
            case: "a grant of the write on the destination the request names",
            name: "the-write",
            inline: Some(("Allow", DELIVERY_ACTION, Some(GRANT_DESTINATION))),
            attached: None,
            answer: Answer::Served,
        },
        GrantRow {
            case: "a grant of every action of the destination's service on every resource",
            name: "everything",
            inline: Some((
                "Allow",
                EVERY_ACTION_OF_THE_SERVICE,
                None,
            )),
            attached: None,
            answer: Answer::Served,
        },
    ]
}

/// The document a row states, as a policy document naming its resource.
fn document(stated: Document) -> String {
    let (effect, action, resource) = stated;
    match resource {
        Some(stream) => statement(effect, action, &stream_arn(stream)),
        None => statement(effect, action, EVERY_RESOURCE),
    }
}

/// RULE: the write the probe makes is judged against the action the destination's own service
/// authorizes one record's write under and against the destination the request named, so a document
/// covering another action, or that action on another resource, leaves the put refused with the
/// authorization failure of the write exactly as no document at all does; a statement denying the
/// write closes that refusal on itself whatever else is in force; and only a document covering the
/// write on that destination serves the put.
#[tokio::test]
async fn a_grant_is_read_against_the_action_and_the_resource_the_write_names() {
    let aws = Emulator::with_iam();
    let table = grant_rows();

    // Both streams are created up front, so the status each is owed is owed to them at once.
    for stream in [GRANT_DESTINATION, GRANT_ELSEWHERE] {
        aws.create_stream("the grant-scope destinations", stream)
            .await;
    }
    for stream in [GRANT_DESTINATION, GRANT_ELSEWHERE] {
        aws.await_active_stream("the grant-scope destinations", stream)
            .await;
    }

    for row in &table {
        let case = row.case;
        let role = format!("CWLtoKinesis-grant-{}", row.name);
        let group = format!("/aws/emulator/grant-scope-{}", row.name);

        trusted_role(&aws, case, &role).await;
        if let Some(stated) = row.inline {
            aws.iam(
                case,
                "PutRolePolicy",
                &[
                    ("RoleName", role.clone()),
                    ("PolicyName", "stated".to_string()),
                    ("PolicyDocument", document(stated)),
                ],
            )
            .await;
        }
        if let Some(stated) = row.attached {
            let policy = format!("grant-scope-{}", row.name);
            aws.iam(
                case,
                "CreatePolicy",
                &[
                    ("PolicyName", policy.clone()),
                    ("PolicyDocument", document(stated)),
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
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        let (status, answered) = put_as(&aws, &group, GRANT_DESTINATION, &role).await;
        match row.answer {
            Answer::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a document covering the write serves the put, got {status} \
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
            }
            Answer::Withheld(reason) => {
                let reason = if reason == "nothing-allows" {
                    no_identity_policy_allows()
                } else {
                    reason.to_string()
                };
                let expected = withheld_sentence(&role, GRANT_DESTINATION, &reason);
                assert_eq!(
                    (
                        status,
                        error_code(&answered).as_str(),
                        answered["message"].as_str().unwrap_or_default()
                    ),
                    (400, INVALID_PARAMETER, expected.as_str()),
                    "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {status} \
                     {answered}"
                );
                let reported = reported_filters(&aws, case, &group).await;
                assert!(
                    reported.is_empty(),
                    "case {case:?}: a refused put stores no filter, got {reported:?}"
                );
            }
        }
    }
}

/// The one configuration the third rule is read over: its destination, role, managed policy and
/// log group are all named from this suffix.
const HELD_DOCUMENT: &str = "attached-then-detached";

/// RULE: a write no document in force allows is refused with the authorization failure of that
/// write however the role's policy set is spelled, so the identical put earns that same refusal
/// before a document is attached to the role, while one granting another action is in force, and
/// after it is detached again; the one change that moves the answer is a document covering the
/// write, which serves the put and stores the configuration it was handed.
#[tokio::test]
async fn attaching_and_detaching_a_document_that_grants_nothing_leaves_the_refusal_where_it_was() {
    let aws = Emulator::with_iam();
    let case = "one configuration across four states of the documents in force on its role";
    let stream = format!("delivery-{HELD_DOCUMENT}");
    let role = format!("CWLtoKinesis-{HELD_DOCUMENT}");
    let group = format!("/aws/emulator/{HELD_DOCUMENT}");

    // The destination takes records before any put below is made, so no answer here can be
    // explained by the state of the stream.
    aws.create_stream(case, &stream).await;
    aws.await_active_stream(case, &stream).await;
    trusted_role(&aws, case, &role).await;
    aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
        .await;

    let withheld = withheld_sentence(&role, &stream, &no_identity_policy_allows());

    // One: the role holds no identity-based policy at all.
    refused(&aws, case, &group, &stream, &role, &withheld).await;

    // Two: a managed policy granting another action of the destination's own service is in force on
    // the role, and grants the write no more than the empty set did.
    aws.iam(
        case,
        "CreatePolicy",
        &[
            ("PolicyName", HELD_DOCUMENT.to_string()),
            (
                "PolicyDocument",
                statement("Allow", UNRELATED_ACTION, &stream_arn(&stream)),
            ),
        ],
    )
    .await;
    aws.iam(
        case,
        "AttachRolePolicy",
        &[
            ("RoleName", role.clone()),
            ("PolicyArn", policy_arn(HELD_DOCUMENT)),
        ],
    )
    .await;
    refused(&aws, case, &group, &stream, &role, &withheld).await;

    // Three: detaching it leaves the policy set empty again, and the identical put earns that same
    // refusal once more.
    aws.iam(
        case,
        "DetachRolePolicy",
        &[
            ("RoleName", role.clone()),
            ("PolicyArn", policy_arn(HELD_DOCUMENT)),
        ],
    )
    .await;
    refused(&aws, case, &group, &stream, &role, &withheld).await;

    // Four: a document covering the write itself, which is the one change that moves the answer.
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
    let (status, answered) = put_as(&aws, &group, &stream, &role).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put is served once the write is granted, got {status} {answered}"
    );
    let reported = reported_filters(&aws, case, &group).await;
    assert_eq!(
        (
            reported.len(),
            reported
                .first()
                .and_then(|filter| filter["destinationArn"].as_str()),
        ),
        (1, Some(stream_arn(&stream).as_str())),
        "case {case:?}: the group holds the configuration the served put carried, got {reported:?}"
    );
}

/// What the row's destination reports when its put arrives: a status other than the one it takes
/// records in, or the one it does. The statuses a deleted destination and one the owning service
/// holds nothing under earn are read by `crate::subscription_filter_missing_stream_refusal`, where
/// the refusal carries that service's own sentence instead.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reported {
    /// Created, with the transition its create armed held open.
    BeingCreated,
    /// Ready, then a change to its shard count accepted and that transition held open.
    BeingChanged,
    /// Waited for until it reports the status it takes records in.
    Ready,
}

impl Reported {
    /// The status the destination's own service reports in this state, for the state this suite
    /// asserts the destination is actually in before it puts.
    fn status(self) -> Option<&'static str> {
        match self {
            Self::BeingCreated => Some(STREAM_CREATING),
            Self::BeingChanged => Some(STREAM_UPDATING),
            Self::Ready => None,
        }
    }
}

/// One row of the destination-status rule: what the destination reports, and its own suffix, from
/// which its stream, role and log group are named.
struct StatusRow {
    case: &'static str,
    name: &'static str,
    reported: Reported,
}

/// The table of reported statuses.
fn status_rows() -> Vec<StatusRow> {
    vec![
        StatusRow {
            case: "a destination still being created",
            name: "creating",
            reported: Reported::BeingCreated,
        },
        StatusRow {
            case: "a destination whose shard count is still being changed",
            name: "updating",
            reported: Reported::BeingChanged,
        },
        StatusRow {
            case: "a destination ready for records",
            name: "ready",
            reported: Reported::Ready,
        },
    ]
}

/// RULE: the destination's OWN status is read first and decides on its own, so a destination whose
/// owning service reports it in any status other than the one it takes records in earns the
/// stream-state sentence even under a role every document in force allows the write to, and only a
/// destination that takes the record is configured.
#[tokio::test]
async fn the_destination_s_own_status_decides_whatever_the_role_is_allowed() {
    let aws = Emulator::with_iam();
    let table = status_rows();

    // Every destination is created up front, so the status each is owed is owed to them at once.
    for row in &table {
        aws.create_stream(row.case, &format!("delivery-status-{}", row.name))
            .await;
    }

    for row in &table {
        let case = row.case;
        let stream = format!("delivery-status-{}", row.name);
        let role = format!("CWLtoKinesis-status-{}", row.name);
        let group = format!("/aws/emulator/delivery-status-{}", row.name);

        match row.reported {
            // The transition the create armed is pushed out of reach, so the put lands on a stream
            // still being created whatever the host's speed.
            Reported::BeingCreated => aws.hold_stream_creating(case, &stream),
            // The stream is ready, a change to it is accepted through its own API, and the
            // transition THAT armed is pushed out of reach the same way.
            Reported::BeingChanged => {
                aws.await_active_stream(case, &stream).await;
                aws.kinesis(
                    case,
                    "UpdateShardCount",
                    &json!({
                        "StreamName": &stream,
                        "TargetShardCount": 2,
                        "ScalingType": "UNIFORM_SCALING",
                    }),
                )
                .await;
                aws.hold_stream_updating(case, &stream);
            }
            Reported::Ready => aws.await_active_stream(case, &stream).await,
        }
        if let Some(expected_status) = row.reported.status() {
            let summary = aws
                .kinesis(case, "DescribeStreamSummary", &json!({"StreamName": &stream}))
                .await;
            assert_eq!(
                summary["StreamDescriptionSummary"]["StreamStatus"].as_str(),
                Some(expected_status),
                "case {case:?}: this row is about a destination reporting {expected_status}, got \
                 {summary}"
            );
        }

        // The role is allowed the write on this row's own destination, so nothing about the
        // documents in force can explain the answer below.
        trusted_role(&aws, case, &role).await;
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
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        if row.reported == Reported::Ready {
            let (status, answered) = put_as(&aws, &group, &stream, &role).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a destination that takes the record under a role allowed the \
                 write is configured, got {status} {answered}"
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
        }
        let answered = refused(
            &aws,
            case,
            &group,
            &stream,
            &role,
            STREAM_STATE_SENTENCE,
        )
        .await;
        assert!(
            !answered.contains(AUTHORIZATION_CLAUSE),
            "case {case:?}: a record no stream took is not a write IAM withheld, got {answered:?}"
        );
    }
}

/// The VENDOR a destination names, as the refusal reports it: the label the undeliverable sentence
/// carries for that kind of stream, the action that vendor's own service authorizes one record's
/// write under, and how its resource ARN is written. Source: `PutSubscriptionFilter$destinationArn`
/// — "An Amazon Kinesis stream", "An Amazon Kinesis Data Firehose delivery stream" — and
/// `PutDestination$roleArn` for the action a record write is authorized under.
struct VendorRow {
    case: &'static str,
    label: &'static str,
    action: &'static str,
    /// The service name and the resource path its ARNs carry.
    service: &'static str,
    resource: &'static str,
}

/// The table of vendors a streaming destination can name.
fn vendor_rows() -> Vec<VendorRow> {
    vec![
        VendorRow {
            case: "a Kinesis data stream destination",
            label: "Kinesis",
            action: "kinesis:PutRecord",
            service: "kinesis",
            resource: "stream/vendor-destination",
        },
        VendorRow {
            case: "a Firehose delivery stream destination",
            label: "Firehose",
            action: "firehose:PutRecord",
            service: "firehose",
            resource: "deliverystream/vendor-destination",
        },
    ]
}

/// The whole message a refusal states for a test delivery the documents in force withheld, for the
/// vendor `label` and the action its service authorizes the write under.
fn withheld_for(label: &str, role: &str, action: &str, destination_arn: &str) -> String {
    format!(
        "Could not deliver test message to specified {label} stream. User: \
         arn:aws:sts::{account}:assumed-role/{role}/CloudWatchLogsSubscriptionDelivery is not \
         authorized to perform: {action} on resource: {destination_arn} because no identity-based \
         policy allows the {action} action",
        account = engine::emulator_account_id(),
    )
}

/// RULE: the destination's VENDOR decides both the action its own service authorizes the test
/// record's write under and the kind of stream the refusal names, so a role no document in force
/// grants that vendor's write to earns the authorization failure of THAT action on THAT resource,
/// and a document granting it serves the put.
#[tokio::test]
async fn the_refusal_names_the_write_action_and_the_kind_the_vendor_owns() {
    let aws = Emulator::with_iam();

    for row in &vendor_rows() {
        let case = row.case;
        let role = format!("CWLtoVendor-{}", row.service);
        let group = format!("/aws/emulator/vendor-{}", row.service);
        let destination = engine::emulator_arn(row.service, REGION, row.resource);
        trusted_role(&aws, case, &role).await;
        // The vendor whose own service this emulator holds answers whether the destination is
        // there, so that row's stream is created and waited for first; a vendor it does not hold
        // answers nothing about the resource, which leaves the documents in force to decide.
        if row.service == KINESIS_SERVICE {
            aws.create_stream(case, VENDOR_STREAM).await;
            aws.await_active_stream(case, VENDOR_STREAM).await;
        }
        aws.logs(case, "CreateLogGroup", &json!({"logGroupName": &group}))
            .await;

        let put = json!({
            "logGroupName": &group,
            "filterName": FILTER,
            "filterPattern": "",
            "destinationArn": &destination,
            "roleArn": role_arn(&role),
        });
        let (status, answered) = aws
            .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
            .await;
        let expected = withheld_for(row.label, &role, row.action, &destination);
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

        // The same configuration once a document grants that vendor's write on that resource.
        aws.iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role.clone()),
                ("PolicyName", "delivery".to_string()),
                ("PolicyDocument", statement("Allow", row.action, &destination)),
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
        let reported = reported_filters(&aws, case, &group).await;
        assert_eq!(
            reported
                .first()
                .and_then(|filter| filter["destinationArn"].as_str()),
            Some(destination.as_str()),
            "case {case:?}: the served put stores the filter it was handed, got {reported:?}"
        );
    }
}

/// The vendor whose own service this target holds, and the stream name both vendors' rows name.
const KINESIS_SERVICE: &str = "kinesis";
const VENDOR_STREAM: &str = "vendor-destination";

/// The destination and role the logical-destination rule below is read over.
const LOGICAL_STREAM: &str = "logical-destination-target";
const LOGICAL_DESTINATION: &str = "to-the-logical-target";
const LOGICAL_ROLE: &str = "CWLtoKinesis-logical";

/// The document that lets the create of that destination validate its target, withdrawn as soon as
/// the destination is there.
const CONFIGURING_POLICY: &str = "configuring";

/// RULE: a filter that names a `PutDestination` logical destination carries no delivery role of its
/// own, so the write the probe makes is the role THAT destination carries ("a role for
/// impersonation, used when delivering log events to the target") and the refusal names that role's
/// session and the PHYSICAL resource the record would be written to; a document granting that role
/// the write serves the put.
#[tokio::test]
async fn a_logical_destination_s_own_role_is_the_one_the_probe_writes_under() {
    let aws = Emulator::with_iam();
    let case = "a filter naming a logical destination, carrying no role of its own";
    let group = "/aws/emulator/logical-destination";

    aws.create_stream(case, LOGICAL_STREAM).await;
    aws.await_active_stream(case, LOGICAL_STREAM).await;
    trusted_role(&aws, case, LOGICAL_ROLE).await;

    // `PutDestination` validates the target it is handed by test-delivering to it under this very
    // role, so the destination is created while a CONFIGURING grant is in force and that grant is
    // withdrawn immediately afterwards: what the filter's own put is then decided by is the
    // documents this case is about.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", LOGICAL_ROLE.to_string()),
            ("PolicyName", CONFIGURING_POLICY.to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(LOGICAL_STREAM)),
            ),
        ],
    )
    .await;

    // The destination carries the role the write is made under, and the access policy that lets
    // this account subscribe a filter against it.
    let created = aws
        .logs(
            case,
            "PutDestination",
            &json!({
                "destinationName": LOGICAL_DESTINATION,
                "targetArn": stream_arn(LOGICAL_STREAM),
                "roleArn": role_arn(LOGICAL_ROLE),
            }),
        )
        .await;
    let destination_arn = created["destination"]["arn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: PutDestination reports the destination's arn, got {created}")
        })
        .to_string();
    let access_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowThisAccountToSubscribe",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": "logs:PutSubscriptionFilter",
            "Resource": destination_arn,
        }],
    })
    .to_string();
    aws.logs(
        case,
        "PutDestinationPolicy",
        &json!({"destinationName": LOGICAL_DESTINATION, "accessPolicy": access_policy}),
    )
    .await;
    aws.iam(
        case,
        "DeleteRolePolicy",
        &[
            ("RoleName", LOGICAL_ROLE.to_string()),
            ("PolicyName", CONFIGURING_POLICY.to_string()),
        ],
    )
    .await;
    aws.logs(case, "CreateLogGroup", &json!({"logGroupName": group}))
        .await;

    let put = json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": &destination_arn,
    });
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    let expected = withheld_sentence(LOGICAL_ROLE, LOGICAL_STREAM, &no_identity_policy_allows());
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, expected.as_str()),
        "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {status} {answered}"
    );
    let reported = reported_filters(&aws, case, group).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: a refused put stores no filter, got {reported:?}"
    );

    // The destination's own role is granted the write on the target it resolves to, and the
    // identical put is served.
    aws.iam(
        case,
        "PutRolePolicy",
        &[
            ("RoleName", LOGICAL_ROLE.to_string()),
            ("PolicyName", "delivery".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(LOGICAL_STREAM)),
            ),
        ],
    )
    .await;
    let (status, answered) = aws
        .call("logs", LOGS_TARGET_PREFIX, "PutSubscriptionFilter", &put)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the put is served once the destination's own role may write, got {status} \
         {answered}"
    );
    let reported = reported_filters(&aws, case, group).await;
    assert_eq!(
        reported
            .first()
            .and_then(|filter| filter["destinationArn"].as_str()),
        Some(destination_arn.as_str()),
        "case {case:?}: the served put stores the logical destination it was handed, got \
         {reported:?}"
    );
}

/// Create the delivery role `role`, trusted by this service so it can be taken on at all, holding
/// no permissions document of its own.
async fn trusted_role(aws: &Emulator, case: &str, role: &str) {
    aws.iam(
        case,
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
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
}

/// The put of this suite's configuration on `group`, delivering to `stream` under `role`.
async fn put_as(aws: &Emulator, group: &str, stream: &str, role: &str) -> (u16, Value) {
    aws.call(
        "logs",
        LOGS_TARGET_PREFIX,
        "PutSubscriptionFilter",
        &json!({
            "logGroupName": group,
            "filterName": FILTER,
            "filterPattern": "",
            "destinationArn": stream_arn(stream),
            "roleArn": role_arn(role),
        }),
    )
    .await
}

/// That put, refused with `expected` and storing nothing. Answers the message it was refused with,
/// for the caller's own assertions about what that message names.
async fn refused(
    aws: &Emulator,
    case: &str,
    group: &str,
    stream: &str,
    role: &str,
    expected: &str,
) -> String {
    let (status, answered) = put_as(aws, group, stream, role).await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            answered["message"].as_str().unwrap_or_default()
        ),
        (400, INVALID_PARAMETER, expected),
        "case {case:?}: expected ({INVALID_PARAMETER}, {expected:?}), got {status} {answered}"
    );
    let reported = reported_filters(aws, case, group).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: a refused put stores no filter, got {reported:?}"
    );
    answered["message"].as_str().unwrap_or_default().to_string()
}
