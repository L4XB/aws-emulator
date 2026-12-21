// SPDX-License-Identifier: CC0-1.0

//! WHICH SCHEDULE a customer managed key may be used for: end to end over the wire through
//! the real `MultiServiceRouter`, with Amazon SQS, IAM and KMS mounted beside EventBridge
//! Scheduler on ONE engine — so each key is minted with its own key policy by KMS's own
//! handlers and every write is decided by that policy.
//!
//! RULE: encrypting a schedule's data under the key a write names is a CRYPTOGRAPHIC
//! OPERATION on that key, performed for the schedule the write addresses and under an
//! encryption context naming that schedule
//! ([`state::SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY)),
//! so a write is taken only where the key's own authorities admit that operation for THAT
//! schedule; one they do not is refused 400 `ValidationException` with the sentence this
//! service words for a key it cannot use
//! ([`state::kms_key_refusal`](service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal))
//! and persists nothing. A key policy conditioned on the encryption context therefore
//! confines a key to the schedules it names, and a sibling schedule under the same key is
//! refused.
//!
//! The rows span the class rather than one recorded case: they differ along the FORM of the
//! key policy's condition (an exact ARN comparison, an ARN pattern, a string comparison, a
//! pattern covering every schedule of the account, no condition at all), along whether the
//! policy grants the operations to the caller at all, along the EFFECT of the statement
//! deciding it (allow, explicit deny), and — for every row — along which schedule the write
//! names: the one the policy admits and a sibling of the same key.
//!
//! Whether the key the identifier resolves to EXISTS is [`crate::kms_key_resolution`], and
//! what that key has to BE is [`crate::kms_key_kind_and_state`]; this suite is about what the
//! key may be USED for once it is both.

use serde_json::{json, Value};
use service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal;
use smithy_server_runtime::MultiServiceRouter;
use std::time::Duration;

use crate::kms_key_resolution::{emulator_with_kms, kms};
use crate::schedule_invocation::{
    at_expression_body, bodies_once, given_execution_role_for, given_queue, schedule_read,
    scheduler, seconds_from_now, REGION,
};
use crate::wire_harness::{account_id, error_code, error_message};

/// The group a schedule lands in when a write names none.
const DEFAULT_GROUP: &str = "default";

/// The condition key a key policy confining a key to one schedule is written against: the
/// `kms:EncryptionContext:` family over the entry EventBridge Scheduler's cryptographic
/// operations carry, which is the service's own
/// [`SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY).
const SCHEDULE_ARN_CONDITION_KEY: &str = "kms:EncryptionContext:aws:scheduler:schedule:arn";

/// The error code every write of this service declares for an input it does not admit
/// (`smithy_query(query="operation", operation="CreateSchedule")`: `ValidationException`,
/// `@httpError 400`), which is how EventBridge Scheduler reports a key it cannot use.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// How far ahead the schedules of the TABLE state their one occurrence: far enough that no
/// occurrence falls due while the suite writes and reads them, because what is asserted there
/// is the WRITE.
const OCCURRENCE_IN: u64 = 3_600;

/// The name of the schedule each row's policy is written for, and the name of the SIBLING
/// schedule the same key is then asked for.
const ADMITTED: &str = "kms-use-admitted";
const SIBLING: &str = "kms-use-sibling";

/// A schedule's ARN as every reader of this service reports it, which is the value a key
/// policy's encryption-context condition is written against.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The account's own principal, which is the principal a key policy written for this account
/// names and the principal the suite's requests speak for.
fn account_principal() -> String {
    format!("arn:aws:iam::{}:root", account_id())
}

/// The statement that keeps a key MANAGEABLE by its account: the administrative actions, with
/// no cryptographic operation among them, so what a row's own statement decides is the use of
/// the key and nothing else. `kms:Put*` is what leaves the caller the path to a subsequent
/// `PutKeyPolicy` that KMS's own policy-lockout check requires of every policy it takes.
fn administration_statement() -> Value {
    json!({
        "Sid": "Enable IAM User Permissions",
        "Effect": "Allow",
        "Principal": {"AWS": account_principal()},
        "Action": [
            "kms:Create*",
            "kms:Describe*",
            "kms:Enable*",
            "kms:Get*",
            "kms:List*",
            "kms:Put*",
            "kms:Revoke*",
            "kms:ScheduleKeyDeletion",
        ],
        "Resource": "*",
    })
}

/// A key policy whose `use_statement` is the only authority over using the key, beside the
/// administrative statement every key keeps.
fn key_policy(use_statement: Option<Value>) -> String {
    let mut statements = vec![administration_statement()];
    statements.extend(use_statement);
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// The statement a key policy grants the schedule encryption operations with — the operations
/// AWS documents a schedule's key needs — scoped by `condition` when one is given and with
/// `effect` deciding them.
fn use_statement(effect: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Sid": "Schedule encryption",
        "Effect": effect,
        "Principal": {"AWS": account_principal()},
        "Action": ["kms:GenerateDataKey", "kms:Decrypt"],
        "Resource": "*",
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// One row: the key policy a key is minted with, and whether a write naming the schedule the
/// policy is written for — and one naming a SIBLING of it — is served.
struct Row {
    case: &'static str,
    /// The key's policy, built from the NAME of the schedule the row's policy is written for.
    policy: fn(&str) -> String,
    /// Whether the write naming that very schedule is served.
    admitted_served: bool,
    /// Whether the write naming a sibling schedule under the same key is served.
    sibling_served: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the policy names this schedule by its ARN",
            policy: |admitted| {
                key_policy(Some(use_statement(
                    "Allow",
                    Some(json!({"ArnEquals": {
                        SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, admitted)
                    }})),
                )))
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            case: "the policy names this schedule by an ARN pattern",
            policy: |admitted| {
                key_policy(Some(use_statement(
                    "Allow",
                    Some(json!({"ArnLike": {
                        SCHEDULE_ARN_CONDITION_KEY:
                            format!(
                                "arn:aws:scheduler:*:{}:schedule/{DEFAULT_GROUP}/{admitted}",
                                account_id()
                            )
                    }})),
                )))
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            case: "the policy compares the context value as a string",
            policy: |admitted| {
                key_policy(Some(use_statement(
                    "Allow",
                    Some(json!({"StringEquals": {
                        SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, admitted)
                    }})),
                )))
            },
            admitted_served: true,
            sibling_served: false,
        },
        Row {
            case: "the policy names every schedule of the account by pattern",
            policy: |_| {
                key_policy(Some(use_statement(
                    "Allow",
                    Some(json!({"ArnLike": {
                        SCHEDULE_ARN_CONDITION_KEY:
                            format!("arn:aws:scheduler:{REGION}:{}:schedule/*/*", account_id())
                    }})),
                )))
            },
            admitted_served: true,
            sibling_served: true,
        },
        Row {
            case: "the policy states no condition at all",
            policy: |_| key_policy(Some(use_statement("Allow", None))),
            admitted_served: true,
            sibling_served: true,
        },
        Row {
            case: "the policy grants the encryption operations to nobody",
            policy: |_| key_policy(None),
            admitted_served: false,
            sibling_served: false,
        },
        Row {
            case: "the policy denies the encryption operations explicitly",
            policy: |_| {
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        administration_statement(),
                        use_statement("Allow", None),
                        use_statement("Deny", None),
                    ],
                })
                .to_string()
            },
            admitted_served: false,
            sibling_served: false,
        },
    ]
}

/// Mint a key under `policy` and answer its ARN.
async fn given_key_with_policy(router: &MultiServiceRouter, case: &str, policy: &str) -> String {
    let (status, created) = kms(router, REGION, "CreateKey", &json!({ "Policy": policy })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey answered {status} {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string()
}

/// The schedule body a write states: one occurrence `occurrence_in` seconds ahead, the target
/// the suite's role may reach, and the key the row is about.
fn schedule_body(
    target_arn: &str,
    role_arn: &str,
    kms_key_arn: &str,
    occurrence_in: u64,
    payload: &str,
) -> Value {
    json!({
        "ScheduleExpression":
            format!("at({})", at_expression_body(seconds_from_now(occurrence_in))),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "KmsKeyArn": kms_key_arn,
        "Target": { "Arn": target_arn, "RoleArn": role_arn, "Input": payload },
    })
}

/// What one write of the table answered, asserted against what the row's policy admits.
async fn assert_write(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    body: Value,
    key_arn: &str,
    served: bool,
) {
    let (status, answered) = scheduler(router, "POST", &format!("/schedules/{name}"), Some(body)).await;
    let (read_status, read) = schedule_read(router, DEFAULT_GROUP, name).await;
    if served {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create of {name:?} to be served, got {status} {answered}"
        );
        assert_eq!(
            read["KmsKeyArn"].as_str(),
            Some(key_arn),
            "case {case:?}: expected {name:?} to report the key it was written with, got {read}"
        );
    } else {
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (VALIDATION_STATUS, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled refusal for {name:?}, got {status} {answered}"
        );
        assert_eq!(
            error_message(&answered),
            kms_key_refusal(key_arn),
            "case {case:?}: expected the key sentence for {name:?}, got {answered}"
        );
        assert_eq!(
            read_status, 404,
            "case {case:?}: a refused create must store no schedule, got {read_status} {read}"
        );
    }
}

/// Every row: a create is served exactly where the key's own policy admits the encryption
/// operation for the schedule it names, and a sibling schedule under a key confined to another
/// schedule is refused with this service's own sentence and stores nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_is_admitted_by_the_keys_own_policy_for_the_schedule_it_names() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-use-target").await;
    let role = given_execution_role_for(&emulator, "the suite", "kms-use-role", &[&target_arn]).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let admitted = format!("{ADMITTED}-{index}");
        let sibling = format!("{SIBLING}-{index}");
        // Each row mints its own key, whose policy is written for that row's own admitted
        // schedule, so one row's writes never decide another's.
        let key = given_key_with_policy(&emulator, case, &(row.policy)(&admitted)).await;

        for (name, served) in [
            (admitted.as_str(), row.admitted_served),
            (sibling.as_str(), row.sibling_served),
        ] {
            assert_write(
                &emulator,
                case,
                name,
                schedule_body(&target_arn, &role, &key, OCCURRENCE_IN, "{}"),
                &key,
                served,
            )
            .await;
        }
    }
}

/// An update states the schedule's whole configuration, so it is decided by the key it names
/// exactly as a create is: moving a schedule onto a key confined to ANOTHER schedule is
/// refused and leaves the stored key as the last accepted write left it, while naming a key
/// that admits this very schedule is served.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_update_is_admitted_by_the_keys_own_policy_for_the_schedule_it_names() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-update-use-target").await;
    let role =
        given_execution_role_for(&emulator, "the suite", "kms-update-use-role", &[&target_arn]).await;
    let name = "kms-use-updated";
    // One key every schedule may use, which is what the schedules below are created with.
    let open_key = given_key_with_policy(
        &emulator,
        "the suite",
        &key_policy(Some(use_statement("Allow", None))),
    )
    .await;
    // ...and one confined to the schedule this test updates, beside one confined to another
    // schedule entirely.
    let own_key = given_key_with_policy(
        &emulator,
        "the suite",
        &key_policy(Some(use_statement(
            "Allow",
            Some(json!({"ArnEquals": {SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, name)}})),
        ))),
    )
    .await;
    let other_key = given_key_with_policy(
        &emulator,
        "the suite",
        &key_policy(Some(use_statement(
            "Allow",
            Some(json!({"ArnEquals": {
                SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, "kms-use-elsewhere")
            }})),
        ))),
    )
    .await;

    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(&target_arn, &role, &open_key, OCCURRENCE_IN, "{}")),
    )
    .await;
    assert_eq!(
        status, 200,
        "the schedule every row updates: CreateSchedule answered {status} {created}"
    );

    for (case, key, served) in [
        ("a key confined to another schedule", &other_key, false),
        ("a key confined to this schedule", &own_key, true),
    ] {
        let (status, answered) = scheduler(
            &emulator,
            "PUT",
            &format!("/schedules/{name}"),
            Some(schedule_body(&target_arn, &role, key, OCCURRENCE_IN, "{}")),
        )
        .await;
        let (read_status, read) = schedule_read(&emulator, DEFAULT_GROUP, name).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: GetSchedule answered {read_status} {read}"
        );
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the update to be served, got {status} {answered}"
            );
            assert_eq!(
                read["KmsKeyArn"].as_str(),
                Some(key.as_str()),
                "case {case:?}: expected the updated key, got {read}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (VALIDATION_STATUS, VALIDATION_EXCEPTION),
                "case {case:?}: expected the modelled refusal, got {status} {answered}"
            );
            assert_eq!(
                error_message(&answered),
                kms_key_refusal(key),
                "case {case:?}: expected the key sentence, got {answered}"
            );
            assert_eq!(
                read["KmsKeyArn"].as_str(),
                Some(open_key.as_str()),
                "case {case:?}: a refused update must leave the stored key alone, got {read}"
            );
        }
    }
}

/// How far ahead the schedule that is INVOKED states its occurrence, and how long the suite
/// watches the target for it: the instant is a few seconds out and the wait is generous, so
/// what is asserted is that the occurrence arrives at all rather than how fast the host runs.
const INVOKED_OCCURRENCE_IN: u64 = 4;
const DELIVERY_PATIENCE: Duration = Duration::from_secs(60);

/// A schedule a key's policy admits is not merely stored: it is INVOKED, so the occurrence of
/// a schedule encrypted under a key confined to that very schedule reaches its target.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_schedule_the_key_admits_still_invokes_its_target() {
    let emulator = emulator_with_kms(true);
    let (queue_url, target_arn) = given_queue(&emulator, "the suite", "kms-use-invoked-target").await;
    let role =
        given_execution_role_for(&emulator, "the suite", "kms-use-invoked-role", &[&target_arn]).await;
    let name = "kms-use-invoked";
    let key = given_key_with_policy(
        &emulator,
        "the suite",
        &key_policy(Some(use_statement(
            "Allow",
            Some(json!({"ArnEquals": {SCHEDULE_ARN_CONDITION_KEY: schedule_arn(DEFAULT_GROUP, name)}})),
        ))),
    )
    .await;

    let payload = r#"{"encrypted":"under its own key"}"#;
    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{name}"),
        Some(schedule_body(
            &target_arn,
            &role,
            &key,
            INVOKED_OCCURRENCE_IN,
            payload,
        )),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSchedule answered {status} {created}"
    );

    let bodies = bodies_once(&emulator, &queue_url, 1, DELIVERY_PATIENCE).await;
    assert_eq!(
        bodies,
        vec![payload.to_string()],
        "expected the occurrence of a schedule its key admits to reach the queue, got {bodies:?}"
    );
}

/// With no KMS to ask, nothing is established about what the key admits — so no write is
/// refused on it. A refusal has to be grounded in what KMS answered, never assumed from
/// silence.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_no_kms_to_ask_a_key_admits_every_schedule() {
    let emulator = emulator_with_kms(false);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-use-silent-target").await;
    let role =
        given_execution_role_for(&emulator, "the suite", "kms-use-silent-role", &[&target_arn]).await;
    let key = format!(
        "arn:aws:kms:{REGION}:{}:key/55555555-5555-4555-8555-555555555555",
        account_id()
    );

    for name in ["kms-use-unasked-one", "kms-use-unasked-two"] {
        assert_write(
            &emulator,
            "no KMS to ask",
            name,
            schedule_body(&target_arn, &role, &key, OCCURRENCE_IN, "{}"),
            &key,
            true,
        )
        .await;
    }
}
