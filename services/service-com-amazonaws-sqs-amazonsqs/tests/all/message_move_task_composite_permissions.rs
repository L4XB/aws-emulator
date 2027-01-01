// SPDX-License-Identifier: CC0-1.0

//! What a caller has to be permitted before Amazon SQS starts a message movement task for
//! it, asserted end to end over Amazon SQS beside the IAM and STS services the principals
//! are made with, on one engine.
//!
//! The rule under test: a message movement task is a COMPOSITE of what it performs, so
//! `StartMessageMoveTask` is served only to a caller the policies in force permit every one
//! of those actions on the queue it performs it on — starting the task on the source queue,
//! taking each message out of it (`sqs:ReceiveMessage`, `sqs:DeleteMessage`), and delivering
//! it into the destination queue (`sqs:SendMessage`). A caller holding only part of that
//! grant is refused HTTP 403 `AccessDenied` with IAM's own sentence, naming the action and
//! the ARN of the QUEUE whose grant was missing, and no task is recorded at all.
//!
//! The principals are made with IAM's and STS's own operations over the same engine
//! (`CreateUser` + `PutUserPolicy` + `CreateAccessKey`, `CreateRole` + `PutRolePolicy` +
//! `AssumeRole`), so the documents Amazon SQS decides on are the ones those services wrote
//! and the principal a refusal blames is the identity STS reports for the credential that
//! signed. Those two services are mounted beside this one on ONE shared engine by this
//! crate's own [`Emulator`] harness, exactly as `core/router/src/lib.rs` mounts them, which
//! is why the suite lives in this crate rather than in the router's test target: that target
//! links every service crate and every router suite of the workspace, and its compiled code
//! has to stay inside the size ceiling the x86-64 release links under.
//!
//! The rows differ along what the rule generalises over: WHICH of the four (action, queue)
//! pairs the grant withholds, where the grant comes from (the caller's identity-based policy
//! or the destination queue's own `Policy`), the resource the grant is scoped to (each
//! queue's own ARN, every queue of the account, a third queue, every resource), the effect
//! and its order (an `Allow` of everything beside an explicit `Deny` of one action), whether
//! the request NAMES the destination or leaves it blank — redriving back to the queue that
//! drove its messages into the dead-letter queue — and the kind of credential presented (a
//! user's long-term key, an assumed-role session). Each row runs on a FRESH emulator, so one
//! row's documents never decide another row's call.

use serde_json::{json, Value};

use super::queue_policy_authorization::{
    denial, explicit_identity_denial, implicit_denial, policy, trust_policy, Emulator, OWNER_KEY,
    SESSION_NAME,
};
use super::support::{expected_arn, xml_element};

/// How many deliveries drive a message of the source queue into its dead-letter queue, which
/// is what makes the dead-letter queue a source a move may be started on.
const MAX_RECEIVE_COUNT: u32 = 1;

/// The actions a move performs, each on the queue it performs it on. The move's own action
/// and the two that take a message out of the source queue are charged on the SOURCE queue;
/// the send that delivers a moved message is charged on the DESTINATION queue.
const START: &str = "sqs:StartMessageMoveTask";
const RECEIVE: &str = "sqs:ReceiveMessage";
const DELETE: &str = "sqs:DeleteMessage";
const SEND: &str = "sqs:SendMessage";

/// The queues one row's decision is taken about: the dead-letter queue a move reads from,
/// the queue that drives its messages there (which is also the move's destination), and a
/// third queue no row addresses — what a grant scoped elsewhere is written about.
struct Fixture {
    source_arn: String,
    destination_arn: String,
    destination_url: String,
    other_arn: String,
}

/// The three queues of one row, with the dead-letter relationship in place and one message
/// waiting on the dead-letter queue, so a started task has something to move.
async fn fixture(emulator: &Emulator, case: &str, index: usize) -> Fixture {
    let source_name = format!("smmt-dlq-{index}");
    let destination_name = format!("smmt-main-{index}");
    let other_name = format!("smmt-other-{index}");
    let source_url = emulator.queue(case, &source_name).await;
    let destination_url = emulator.queue(case, &destination_name).await;
    emulator.queue(case, &other_name).await;
    let source_arn = expected_arn(&source_name);
    emulator
        .sqs_ok(
            case,
            OWNER_KEY,
            "SetQueueAttributes",
            json!({
                "QueueUrl": destination_url,
                "Attributes": {
                    "RedrivePolicy": json!({
                        "deadLetterTargetArn": source_arn,
                        "maxReceiveCount": MAX_RECEIVE_COUNT,
                    })
                    .to_string(),
                },
            }),
        )
        .await;
    emulator
        .sqs_ok(
            case,
            OWNER_KEY,
            "SendMessage",
            json!({"QueueUrl": source_url, "MessageBody": "dead-lettered"}),
        )
        .await;
    Fixture {
        source_arn,
        destination_arn: expected_arn(&destination_name),
        destination_url,
        other_arn: expected_arn(&other_name),
    }
}

/// A statement about `actions` on `resource`.
fn statement(effect: &str, actions: Value, resource: &str) -> Value {
    json!({"Effect": effect, "Action": actions, "Resource": resource})
}

/// The whole grant a move needs: the move itself and the two actions that take a message out
/// of the source queue, on the source queue; the delivery, on the destination queue.
fn complete_grant(fixture: &Fixture) -> Value {
    policy(json!([
        statement("Allow", json!([START, RECEIVE, DELETE]), &fixture.source_arn),
        statement("Allow", json!(SEND), &fixture.destination_arn),
    ]))
}

/// Which of the two queues an answer names.
#[derive(Debug, Clone, Copy)]
enum Side {
    Source,
    Destination,
}

impl Side {
    /// The ARN of the queue this side stands for in one row's fixture.
    fn arn(self, fixture: &Fixture) -> String {
        match self {
            Self::Source => fixture.source_arn.clone(),
            Self::Destination => fixture.destination_arn.clone(),
        }
    }
}

/// Which document refused the call, which is what the sentence's closing clause states.
#[derive(Debug, Clone, Copy)]
enum Reason {
    /// No document in force allows the action.
    NoIdentityPolicy,
    /// One of the caller's own documents denies it explicitly.
    ExplicitIdentityDeny,
}

/// The refusal a row expects: the action the policies in force withheld, the queue it was
/// withheld on, and which document withheld it.
struct Refusal {
    action: &'static str,
    side: Side,
    reason: Reason,
}

impl Refusal {
    /// The whole sentence this refusal has to carry, as IAM words it — built by the one
    /// writer of that sentence in this crate, so this suite and the queue-policy suite
    /// cannot word it differently.
    fn message(&self, principal: &str, fixture: &Fixture) -> String {
        let action = self.action.to_lowercase();
        let resource = self.side.arn(fixture);
        match self.reason {
            Reason::NoIdentityPolicy => implicit_denial(principal, &action, &resource),
            Reason::ExplicitIdentityDeny => explicit_identity_denial(principal, &action, &resource),
        }
    }
}

/// One row of the table: the documents in force, the form of the request, and what the call
/// must answer.
struct Row {
    case: &'static str,
    /// The identity-based policy the calling principal carries.
    identity: fn(&Fixture) -> Value,
    /// The `Policy` the DESTINATION queue carries, built from the caller's own ARN. `None`
    /// leaves the queue with no document of its own.
    destination_policy: Option<fn(&Fixture, &str) -> Value>,
    /// Whether the request names `DestinationArn`. A blank one redrives the messages back to
    /// the queue that drove them into the dead-letter queue, which is the same queue here.
    names_destination: bool,
    /// Whether the call presents an assumed-role session rather than a user's long-term key.
    session: bool,
    /// `None` when the task is started; otherwise the refusal the call must answer.
    refusal: Option<Refusal>,
}

/// Every message movement task the dead-letter queue `source_arn` holds, read back as the
/// account.
async fn tasks_on(emulator: &Emulator, case: &str, source_arn: &str) -> Vec<Value> {
    let listed = emulator
        .sqs_ok(
            case,
            OWNER_KEY,
            "ListMessageMoveTasks",
            json!({"SourceArn": source_arn}),
        )
        .await;
    listed["Results"].as_array().cloned().unwrap_or_default()
}

/// The principal a row signs its start with: an IAM user carrying `document` as its inline
/// policy, or a role carrying it, assumed through STS. Answers
/// `(the ARN a refusal blames, the access key id presented)`.
async fn principal(
    emulator: &Emulator,
    case: &str,
    index: usize,
    session: bool,
    document: &Value,
) -> (String, String) {
    if !session {
        return emulator
            .user(case, &format!("smmt-user-{index}"), Some(document), &[])
            .await;
    }
    // The role carries the document BEFORE it is assumed, so the session the start presents
    // is one the policies in force already covered.
    let role_name = format!("smmt-role-{index}");
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                ("AssumeRolePolicyDocument", trust_policy().to_string()),
            ],
        )
        .await;
    let role_arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole answered {created}"));
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role_name.clone()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", document.to_string()),
            ],
        )
        .await;
    let (status, assumed) = emulator
        .query_as(
            OWNER_KEY,
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", role_arn),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AssumeRole to succeed, got {status} {assumed}"
    );
    let arn = xml_element(&assumed, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no Arn: {assumed}"));
    let key = xml_element(&assumed, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no AccessKeyId: {assumed}"));
    (arn, key)
}

/// RULE: `StartMessageMoveTask` is served only to a caller the policies in force permit
/// every action the move performs on the queue it performs it on — the move itself, the
/// receive and the delete on the source queue, and the send on the destination queue — and a
/// caller holding part of that grant is refused `AccessDenied` at HTTP 403, naming the
/// action and the queue whose grant was missing, with no task recorded.
#[tokio::test]
async fn a_move_is_started_only_for_a_caller_permitted_on_both_queues() {
    let rows: &[Row] = &[
        Row {
            case: "every action the move performs, each on the queue it performs it on",
            identity: complete_grant,
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: None,
        },
        Row {
            case: "the same complete grant, with the destination left blank",
            identity: complete_grant,
            destination_policy: None,
            names_destination: false,
            session: false,
            refusal: None,
        },
        Row {
            case: "every action of this service on each of the two queues",
            identity: |fixture| {
                policy(json!([
                    statement("Allow", json!("sqs:*"), &fixture.source_arn),
                    statement("Allow", json!("sqs:*"), &fixture.destination_arn),
                ]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: None,
        },
        Row {
            case: "every action of this service on every resource",
            identity: |_| policy(json!([statement("Allow", json!("sqs:*"), "*")])),
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: None,
        },
        Row {
            case: "the move's own action alone on the source queue",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!(START),
                    &fixture.source_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: RECEIVE,
                side: Side::Source,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "the move and the receive on the source queue, without the delete",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!([START, RECEIVE]),
                    &fixture.source_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: DELETE,
                side: Side::Source,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "every action of this service on the source queue and nothing on the \
                   destination",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!("sqs:*"),
                    &fixture.source_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: SEND,
                side: Side::Destination,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "the source queue's whole grant with the destination left blank, which \
                   redrives into a queue nothing grants",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!("sqs:*"),
                    &fixture.source_arn
                )]))
            },
            destination_policy: None,
            names_destination: false,
            session: false,
            refusal: Some(Refusal {
                action: SEND,
                side: Side::Destination,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "every action of this service on the destination queue alone",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!("sqs:*"),
                    &fixture.destination_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: START,
                side: Side::Source,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "a complete grant written about a third queue",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!([START, RECEIVE, DELETE, SEND]),
                    &fixture.other_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: START,
                side: Side::Source,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "a document that says nothing about this service",
            identity: |_| policy(json!([statement("Allow", json!("s3:*"), "*")])),
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: START,
                side: Side::Source,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "the complete grant with an explicit deny of the delete on the source \
                   queue written after it",
            identity: |fixture| {
                policy(json!([
                    statement("Allow", json!([START, RECEIVE, DELETE]), &fixture.source_arn),
                    statement("Allow", json!(SEND), &fixture.destination_arn),
                    statement("Deny", json!(DELETE), &fixture.source_arn),
                ]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: DELETE,
                side: Side::Source,
                reason: Reason::ExplicitIdentityDeny,
            }),
        },
        Row {
            case: "the complete grant with an explicit deny of the send on the destination \
                   queue written before it",
            identity: |fixture| {
                policy(json!([
                    statement("Deny", json!(SEND), &fixture.destination_arn),
                    statement("Allow", json!("sqs:*"), "*"),
                ]))
            },
            destination_policy: None,
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: SEND,
                side: Side::Destination,
                reason: Reason::ExplicitIdentityDeny,
            }),
        },
        Row {
            case: "the source queue's grant in the identity policy and the destination's in \
                   that queue's own policy",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!([START, RECEIVE, DELETE]),
                    &fixture.source_arn
                )]))
            },
            destination_policy: Some(|fixture, caller| {
                policy(json!([json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": caller},
                    "Action": SEND,
                    "Resource": &fixture.destination_arn,
                })]))
            }),
            names_destination: true,
            session: false,
            refusal: None,
        },
        Row {
            case: "the destination queue's own policy granting the caller another action of \
                   this service",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!([START, RECEIVE, DELETE]),
                    &fixture.source_arn
                )]))
            },
            destination_policy: Some(|fixture, caller| {
                policy(json!([json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": caller},
                    "Action": RECEIVE,
                    "Resource": &fixture.destination_arn,
                })]))
            }),
            names_destination: true,
            session: false,
            refusal: Some(Refusal {
                action: SEND,
                side: Side::Destination,
                reason: Reason::NoIdentityPolicy,
            }),
        },
        Row {
            case: "an assumed-role session holding the complete grant",
            identity: complete_grant,
            destination_policy: None,
            names_destination: true,
            session: true,
            refusal: None,
        },
        Row {
            case: "an assumed-role session granted on the source queue alone",
            identity: |fixture| {
                policy(json!([statement(
                    "Allow",
                    json!("sqs:*"),
                    &fixture.source_arn
                )]))
            },
            destination_policy: None,
            names_destination: true,
            session: true,
            refusal: Some(Refusal {
                action: SEND,
                side: Side::Destination,
                reason: Reason::NoIdentityPolicy,
            }),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let fixture = fixture(&emulator, case, index).await;
        let document = (row.identity)(&fixture);
        let (principal_arn, access_key_id) =
            principal(&emulator, case, index, row.session, &document).await;
        if let Some(destination_policy) = row.destination_policy {
            emulator
                .sqs_ok(
                    case,
                    OWNER_KEY,
                    "SetQueueAttributes",
                    json!({
                        "QueueUrl": fixture.destination_url,
                        "Attributes": {
                            "Policy": destination_policy(&fixture, &principal_arn).to_string(),
                        },
                    }),
                )
                .await;
        }

        let mut request = json!({"SourceArn": fixture.source_arn});
        if row.names_destination {
            request["DestinationArn"] = json!(fixture.destination_arn);
        }
        let reply = emulator
            .sqs(&access_key_id, "StartMessageMoveTask", &request)
            .await;

        let Some(refusal) = &row.refusal else {
            let (status, body) = &reply;
            assert_eq!(
                *status, 200,
                "case {case:?}: expected the move to be started, got {status} with {body}"
            );
            let handle = body["TaskHandle"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a TaskHandle, got {body}"));
            // Read the task back through the service's own reader: a start that answered a
            // handle is a task the store holds, on the queue the request named.
            let tasks = tasks_on(&emulator, case, &fixture.source_arn).await;
            assert_eq!(
                tasks.len(),
                1,
                "case {case:?}: expected exactly the started task, got {tasks:?}"
            );
            assert_eq!(
                tasks[0]["TaskHandle"].as_str(),
                Some(handle),
                "case {case:?}: expected the task the start answered, got {:?}",
                tasks[0]
            );
            assert_eq!(
                tasks[0]["SourceArn"].as_str(),
                Some(fixture.source_arn.as_str()),
                "case {case:?}: expected the task to name the source queue, got {:?}",
                tasks[0]
            );
            continue;
        };

        let sentence = denial(case, reply);
        assert_eq!(
            sentence,
            refusal.message(&principal_arn, &fixture),
            "case {case:?}: expected IAM's sentence about {:?} on the {:?} queue, got \
             {sentence:?}",
            refusal.action,
            refusal.side
        );
        // A refused call records nothing: the store holds no task for that source queue.
        let tasks = tasks_on(&emulator, case, &fixture.source_arn).await;
        assert!(
            tasks.is_empty(),
            "case {case:?}: a refused start records no task, got {tasks:?}"
        );
    }
}
