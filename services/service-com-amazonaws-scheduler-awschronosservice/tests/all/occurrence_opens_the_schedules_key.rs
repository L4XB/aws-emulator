// SPDX-License-Identifier: CC0-1.0

//! What a schedule sealed under a customer managed key DELIVERS once its occurrence falls
//! due — end to end over the wire through the real `MultiServiceRouter`, with Amazon SQS,
//! IAM and KMS mounted beside EventBridge Scheduler on ONE engine, so every key is minted,
//! moved and re-policied by KMS's own handlers and every occurrence is performed by this
//! service's own clock.
//!
//! RULE: a schedule naming a customer managed key keeps its data SEALED — the write kept
//! only the wrapped data key it drew from that key, under an encryption context whose
//! [`SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY)
//! entry is the schedule's own ARN — so performing one of its occurrences is a
//! cryptographic operation on that key all over again: the key service has to OPEN that
//! data key, under the same context, before anything can be handed to the target. A key
//! the key service still performs that operation on therefore delivers
//! `Target.Input` with the schedule's context attributes substituted, while a key it no
//! longer does — one whose state admits no use of it, one whose authorities no longer
//! reach this schedule — leaves the occurrence with nothing to deliver: a failed
//! invocation, reported to `Target.DeadLetterConfig` under the key service's own code for
//! the operation it refused, with the target receiving nothing.
//!
//! The authority over a key is a LIVE fact, not one settled at the write: what
//! [`crate::context_fenced_key_admits_only_its_own_schedule`] and
//! [`crate::context_fenced_key_named_by_an_alias`] table is which WRITE a key's fence
//! admits; this suite spans the axis neither of them reaches — what becomes of an admitted
//! schedule's OCCURRENCE when the key's own authority changes between the write and the
//! instant the expression names. The rows differ along what happened to the key in that
//! span (nothing, the key disabled, its deletion scheduled, its policy re-fenced around
//! another schedule) and along whether the schedule names a customer managed key at all.
//!
//! Nothing here sleeps for an occurrence or asserts how long anything took: every row
//! states its one occurrence seconds ahead of its own write and then waits for the
//! CONDITION — the payload on the target queue, or the report on the dead-letter queue —
//! with a generous deadline that only bounds how long the suite looks.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::context_fenced_key_admits_only_its_own_schedule::{
    fenced_key_policy, given_key_with_policy, schedule_arn, schedule_arn_condition_key,
    DEFAULT_GROUP,
};
use crate::dead_letter_delivery::{messages_once, PATIENCE};
use crate::kms_key_resolution::{emulator_with_kms, kms};
use crate::schedule_invocation::{
    at_expression_body, bodies_once, given_execution_role_granting, given_queue, peek, scheduler,
    seconds_from_now,
};

/// How far ahead of the clock every row states its one occurrence: enough room for every
/// row's queues, role, key and write, and for the change the row then makes to the key, so
/// the instant is still ahead when the suite starts watching.
const OCCURRENCE_IN: u64 = 15;

/// The payload every row hands its target: the one context attribute naming the schedule
/// whose occurrence this is, which is what a consumer reads the firing schedule off.
const INPUT: &str = r#"{"from":"<aws.scheduler.schedule-arn>"}"#;
/// See [`INPUT`].
const SCHEDULE_ARN_ATTRIBUTE: &str = "<aws.scheduler.schedule-arn>";

/// The members of Amazon SQS's `SendMessage` request a queue target's failed event is
/// reported as: the one carrying the payload the occurrence rendered and never sent
/// (`smithy_query(query="operation", operation="SendMessage")` on Amazon SQS's model).
const MESSAGE_BODY_MEMBER: &str = "MessageBody";
/// See [`MESSAGE_BODY_MEMBER`].
const QUEUE_URL_MEMBER: &str = "QueueUrl";

/// The codes AWS KMS answers a cryptographic operation it will not perform with, as its own
/// model names them (`smithy_query(query="operation", operation="Decrypt")` on the KMS
/// model: `DisabledException`, `KMSInvalidStateException`; `AccessDeniedException` is that
/// service's refusal for an operation no authority in force reaches). They are the codes a
/// report of an occurrence that could not be opened carries, because the report names what
/// the key service answered.
const DISABLED_EXCEPTION: &str = "DisabledException";
/// See [`DISABLED_EXCEPTION`].
const INVALID_STATE_EXCEPTION: &str = "KMSInvalidStateException";
/// See [`DISABLED_EXCEPTION`].
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// How long a key whose deletion a row scheduled waits before KMS removes it: the shortest
/// window that operation admits (`smithy_query(query="shape",
/// shape="ScheduleKeyDeletionRequest", member="PendingWindowInDays")`: `@range(min: 7)`),
/// because what the row is about is the state the key enters at once, not the removal.
const PENDING_WINDOW_IN_DAYS: i32 = 7;

/// What happens to the row's key between the write that named it and the instant its one
/// occurrence falls due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Authority {
    /// The schedule names no customer managed key at all, so there is nothing to open.
    NoKey,
    /// The key is left exactly as the write found it.
    Unchanged,
    /// The key is DISABLED, which admits no use of it.
    Disabled,
    /// The key's deletion is scheduled, which also admits no use of it.
    PendingDeletion,
    /// The key's policy is replaced by the same fence drawn around ANOTHER schedule, so no
    /// authority in force reaches an operation carrying this schedule's context.
    Refenced,
}

/// One row: what became of the key, and what the occurrence then came to.
struct Row {
    case: &'static str,
    authority: Authority,
    /// The code the key service answered the occurrence's own operation with, which is the
    /// code its report carries — `None` for a row whose occurrence is performed.
    refused_with: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a schedule under no customer managed key",
        authority: Authority::NoKey,
        refused_with: None,
    },
    Row {
        case: "a key whose fence still admits this schedule",
        authority: Authority::Unchanged,
        refused_with: None,
    },
    Row {
        case: "a key disabled after the schedule was written",
        authority: Authority::Disabled,
        refused_with: Some(DISABLED_EXCEPTION),
    },
    Row {
        case: "a key whose deletion was scheduled after the schedule was written",
        authority: Authority::PendingDeletion,
        refused_with: Some(INVALID_STATE_EXCEPTION),
    },
    Row {
        case: "a key re-fenced around another schedule after this one was written",
        authority: Authority::Refenced,
        refused_with: Some(ACCESS_DENIED_EXCEPTION),
    },
];

/// What one row left behind, read once its occurrence has passed.
struct Prepared<'row> {
    row: &'row Row,
    target_url: String,
    dead_letter_url: String,
    schedule_arn: String,
}

/// Every row: an occurrence of a schedule sealed under a customer managed key is performed
/// exactly where the key service still opens that schedule's data key — handing the target
/// `Target.Input` with the schedule's own ARN substituted — and where it no longer does the
/// occurrence delivers nothing and is reported to the schedule's dead-letter queue under
/// the code the key service answered, carrying the payload that never left.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_occurrence_is_performed_only_while_its_key_still_opens_the_schedule() {
    let emulator = emulator_with_kms(true);
    let occurrence = seconds_from_now(OCCURRENCE_IN);

    // Every row is written on ONE emulator, each with its own queues and its own key, so
    // the suite waits for one span of occurrences rather than one per row.
    let mut prepared: Vec<Prepared<'_>> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("key-occurrence-{index}");
        let expected_arn = schedule_arn(DEFAULT_GROUP, &name);
        let (target_url, target_arn) =
            given_queue(&emulator, case, &format!("key-occurrence-target-{index}")).await;
        let (dead_letter_url, dead_letter_arn) =
            given_queue(&emulator, case, &format!("key-occurrence-dlq-{index}")).await;
        // Each row's key is fenced around that row's OWN schedule, so the write is admitted
        // and what the row then changes is the only thing deciding its occurrence.
        let key = match row.authority {
            Authority::NoKey => None,
            _ => Some(
                given_key_with_policy(
                    &emulator,
                    case,
                    &fenced_key_policy(json!({"StringNotEquals": {
                        schedule_arn_condition_key(): expected_arn.clone()
                    }})),
                )
                .await,
            ),
        };
        // The permissions AWS documents for a schedule with an encrypted payload and a
        // queue target: the target's own API, the dead-letter queue's, and the key the
        // schedule's data is read back under.
        let mut grants: Vec<(&str, &str)> = vec![
            ("sqs:SendMessage", target_arn.as_str()),
            ("sqs:SendMessage", dead_letter_arn.as_str()),
        ];
        if let Some(key) = &key {
            grants.push(("kms:Decrypt", key.as_str()));
        }
        let role = given_execution_role_granting(
            &emulator,
            case,
            &format!("key-occurrence-role-{index}"),
            &grants,
        )
        .await;

        let mut body = json!({
            "ScheduleExpression": format!("at({})", at_expression_body(occurrence)),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": "ENABLED",
            "Target": {
                "Arn": target_arn,
                "RoleArn": role,
                "Input": INPUT,
                // An occurrence that cannot be opened is refused by the key service the
                // same way however often it is asked, so the row states no retry and reads
                // the report of its one attempt.
                "RetryPolicy": { "MaximumRetryAttempts": 0 },
                "DeadLetterConfig": { "Arn": dead_letter_arn },
            },
        });
        if let Some(key) = &key {
            body["KmsKeyArn"] = json!(key);
        }
        let (status, created) =
            scheduler(&emulator, "POST", &format!("/schedules/{name}"), Some(body)).await;
        assert_eq!(
            (status, created["ScheduleArn"].as_str()),
            (200, Some(expected_arn.as_str())),
            "case {case:?}: expected the write naming the key's own schedule to be served, \
             got {status} {created}"
        );

        // What the row does to the key AFTER the schedule is stored: the write was admitted
        // under the authority the key held then, and the occurrence is decided by the
        // authority it holds when that occurrence falls due.
        if let Some(key) = &key {
            change_authority(&emulator, case, row.authority, key, &name).await;
        }
        prepared.push(Prepared {
            row,
            target_url,
            dead_letter_url,
            schedule_arn: expected_arn,
        });
    }

    for entry in &prepared {
        let case = entry.row.case;
        let delivered = INPUT.replace(SCHEDULE_ARN_ATTRIBUTE, &entry.schedule_arn);
        match entry.row.refused_with {
            // The key still opens the schedule, so the occurrence reaches the target and
            // nothing is reported as undeliverable.
            None => {
                let bodies = bodies_once(&emulator, &entry.target_url, 1, PATIENCE).await;
                assert_eq!(
                    bodies,
                    vec![delivered.clone()],
                    "case {case:?}: expected the occurrence to hand the target {delivered:?}, \
                     got {bodies:?}"
                );
                let reported = peek(&emulator, &entry.dead_letter_url).await;
                assert!(
                    reported.is_empty(),
                    "case {case:?}: expected nothing to be dead-lettered, got {reported:?}"
                );
            }
            // The key no longer opens it, so there is nothing to hand over: the invocation
            // failed and says why, and the target stays empty.
            Some(code) => {
                let reported = messages_once(&emulator, &entry.dead_letter_url, 1, PATIENCE).await;
                let message = reported.first().unwrap_or_else(|| {
                    panic!("case {case:?}: the occurrence was neither delivered nor reported")
                });
                assert_eq!(
                    attribute(message, "ERROR_CODE").as_deref(),
                    Some(code),
                    "case {case:?}: expected the key service's own code {code:?}, got {message}"
                );
                assert!(
                    attribute(message, "ERROR_MESSAGE").is_some_and(|detail| !detail.is_empty()),
                    "case {case:?}: expected the refusal to be reported, got {message}"
                );
                // The report carries the request the attempt never made, so the payload the
                // occurrence rendered is recoverable from the report alone.
                let document: Value = serde_json::from_str(
                    message["Body"].as_str().unwrap_or_default(),
                )
                .unwrap_or(Value::Null);
                assert_eq!(
                    document,
                    json!({
                        QUEUE_URL_MEMBER: entry.target_url,
                        MESSAGE_BODY_MEMBER: delivered,
                    }),
                    "case {case:?}: expected the undelivered SendMessage request, got {message}"
                );
                let held = peek(&emulator, &entry.target_url).await;
                assert!(
                    held.is_empty(),
                    "case {case:?}: expected the target to hold nothing, got {held:?}"
                );
            }
        }
    }
}

/// Make the row's change to the key it names, through KMS's own handlers.
async fn change_authority(
    router: &MultiServiceRouter,
    case: &str,
    authority: Authority,
    key_arn: &str,
    schedule_name: &str,
) {
    let (operation, body) = match authority {
        // Nothing to do: the row's key is left as the write found it, and a row stating no
        // key has none to change.
        Authority::NoKey | Authority::Unchanged => return,
        Authority::Disabled => ("DisableKey", json!({ "KeyId": key_arn })),
        Authority::PendingDeletion => (
            "ScheduleKeyDeletion",
            json!({ "KeyId": key_arn, "PendingWindowInDays": PENDING_WINDOW_IN_DAYS }),
        ),
        Authority::Refenced => (
            "PutKeyPolicy",
            json!({
                "KeyId": key_arn,
                "PolicyName": "default",
                "Policy": fenced_key_policy(json!({"StringNotEquals": {
                    schedule_arn_condition_key():
                        schedule_arn(DEFAULT_GROUP, &format!("{schedule_name}-other"))
                }})),
            }),
        ),
    };
    let (status, answered) = kms(
        router,
        crate::schedule_invocation::REGION,
        operation,
        &body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} answered {status} {answered}"
    );
}

/// One message attribute's string value, as a client that asked for every attribute reads
/// it.
fn attribute(message: &Value, name: &str) -> Option<String> {
    message["MessageAttributes"][name]["StringValue"]
        .as_str()
        .map(ToString::to_string)
}
