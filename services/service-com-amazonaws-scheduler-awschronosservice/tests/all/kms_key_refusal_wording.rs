// SPDX-License-Identifier: CC0-1.0

//! The WORDING of the refusals a write's `KmsKeyArn` is refused with, end to end over the wire
//! through the real `MultiServiceRouter` with KMS, IAM and Amazon SQS mounted beside
//! EventBridge Scheduler on ONE engine — so every key a request names is minted and moved by
//! KMS's own handlers and resolved through them.
//!
//! RULE: a refusal of a write on a fact about the customer managed key it names carries ONE
//! sentence per class of fact, with the identifier the REQUEST stated as its only variable
//! part: a key whose material is a key pair is refused as an asymmetric key, with the service's
//! symmetric-only guidance clause; a key in a `KeyState` that admits no cryptographic use is
//! refused with a single sentence naming that state and NOTHING after it. Each is the service's
//! modelled `ValidationException` at HTTP 400
//! (`smithy_query(query="operation",operation="CreateSchedule,UpdateSchedule")`), and the
//! sentence does not depend on which write, which key family or which state produced it.
//!
//! The sentences are spelled out here, rather than re-asserted from the handler's own helpers,
//! because what is pinned is the text a client matches on. The rows span the class rather than
//! one recorded case: they differ along the key FAMILY the identifier resolves to, the FORM of
//! the identifier (a key ARN, an alias ARN naming the same key), the `KeyState` the key is in,
//! and the WRITE that names it (create, update).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::kms_key_resolution::{emulator_with_kms, kms};
use crate::schedule_invocation::{
    at_expression_body, given_execution_role_for, given_queue, schedule_read, scheduler,
    seconds_from_now, REGION,
};
use crate::wire_harness::{account_id, error_code, error_message};

/// The group a schedule lands in when a write names none.
const DEFAULT_GROUP: &str = "default";

/// The error code every write of this service declares for an input it does not admit
/// (`smithy_query(query="operation", operation="CreateSchedule")`: `ValidationException`,
/// `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// How far ahead the schedules below state their one occurrence: far enough that no occurrence
/// falls due while the suite writes and reads them, because what is asserted here is the WRITE.
const OCCURRENCE_IN: u64 = 3_600;

/// The sentence EventBridge Scheduler states when the key the request named is an ASYMMETRIC
/// key, with the identifier the request stated as its one variable part.
fn asymmetric_sentence(stated: &str) -> String {
    format!(
        "The KMS key {stated} you provided is an asymmetric key. EventBridge Scheduler requires \
         symmetric keys to encrypt and decrypt your data at rest."
    )
}

/// The sentence EventBridge Scheduler states when the key the request named is in a `KeyState`
/// that admits no cryptographic use: the identifier the request stated and that state as its own
/// words, in ONE sentence with nothing after it.
fn key_state_sentence(stated: &str, state_prose: &str) -> String {
    format!("The KMS key {stated} that you provided is {state_prose}.")
}

/// What a write naming the row's key is refused with.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// The asymmetric-key sentence.
    Asymmetric,
    /// The key-state sentence, carrying this state as its own words.
    KeyState(&'static str),
}

/// How the row states the key: by the key's own ARN, or by the ARN of an alias naming it — both
/// forms the modelled `KmsKeyArn` pattern admits (`:(key|alias)\/[0-9a-zA-Z-_]*$`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The key ARN KMS reports the key under.
    KeyArn,
    /// The ARN of an alias pointing at that key.
    AliasArn,
}

/// One row: a key of this family, moved into this state, stated in this form, and the refusal
/// the write naming it carries.
struct Row {
    case: &'static str,
    /// The `KeySpec` the key is minted with.
    key_spec: &'static str,
    /// A `KeyUsage` that spec admits.
    key_usage: &'static str,
    /// The KMS call that moves the key out of `Enabled`, where the row needs one.
    moved_by: Option<&'static str>,
    form: Form,
    refusal: Refusal,
}

/// The classes of refusable key, each under a family the KMS `KeySpec` enum carries and a usage
/// that family admits, and each state a key's owner can move it into through KMS's own API.
///
/// Source for the spec, usage and state names: `smithy_query(query="shape",shape="KeySpec")`,
/// `smithy_query(query="shape",shape="KeyUsageType")` and
/// `smithy_query(query="shape",shape="KeyState")` of the key service's model.
const ROWS: &[Row] = &[
    Row {
        case: "an RSA encryption key pair",
        key_spec: "RSA_2048",
        key_usage: "ENCRYPT_DECRYPT",
        moved_by: None,
        form: Form::KeyArn,
        refusal: Refusal::Asymmetric,
    },
    Row {
        case: "an elliptic-curve signing key pair",
        key_spec: "ECC_NIST_P384",
        key_usage: "SIGN_VERIFY",
        moved_by: None,
        form: Form::KeyArn,
        refusal: Refusal::Asymmetric,
    },
    Row {
        // An RSA pair named through an ALIAS, which is what this row varies: KMS offers the
        // `SM2` spec "in China Regions only"
        // (`smithy_query(query="doc",shape="CreateKeyRequest",member="KeySpec")`), so no key
        // of it exists at the endpoint this suite signs for.
        case: "an asymmetric encryption key pair named through an alias",
        key_spec: "RSA_3072",
        key_usage: "ENCRYPT_DECRYPT",
        moved_by: None,
        form: Form::AliasArn,
        refusal: Refusal::Asymmetric,
    },
    Row {
        case: "a symmetric encryption key its owner disabled",
        key_spec: "SYMMETRIC_DEFAULT",
        key_usage: "ENCRYPT_DECRYPT",
        moved_by: Some("DisableKey"),
        form: Form::KeyArn,
        refusal: Refusal::KeyState("disabled"),
    },
    Row {
        case: "a symmetric encryption key whose deletion is scheduled",
        key_spec: "SYMMETRIC_DEFAULT",
        key_usage: "ENCRYPT_DECRYPT",
        moved_by: Some("ScheduleKeyDeletion"),
        form: Form::KeyArn,
        refusal: Refusal::KeyState("pending deletion"),
    },
    Row {
        case: "a disabled symmetric key named through an alias",
        key_spec: "SYMMETRIC_DEFAULT",
        key_usage: "ENCRYPT_DECRYPT",
        moved_by: Some("DisableKey"),
        form: Form::AliasArn,
        refusal: Refusal::KeyState("disabled"),
    },
];

/// The identifier a row's write states for its key, after minting the key, pointing an alias at
/// it where the row names it that way, and moving it into the state the row is about.
async fn given_row_key(router: &MultiServiceRouter, row: &Row, index: usize) -> String {
    let case = row.case;
    let (status, created) = kms(
        router,
        REGION,
        "CreateKey",
        &json!({ "KeySpec": row.key_spec, "KeyUsage": row.key_usage }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey of a {}/{} key answered {status} {created}",
        row.key_spec, row.key_usage
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no KeyMetadata.Arn in {created}"))
        .to_string();

    let stated = match row.form {
        Form::KeyArn => key_arn.clone(),
        Form::AliasArn => {
            let name = format!("kms-wording-alias-{index}");
            let (status, answered) = kms(
                router,
                REGION,
                "CreateAlias",
                &json!({ "AliasName": format!("alias/{name}"), "TargetKeyId": key_arn }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateAlias answered {status} {answered}"
            );
            format!("arn:aws:kms:{REGION}:{}:alias/{name}", account_id())
        }
    };

    if let Some(operation) = row.moved_by {
        let (status, answered) = kms(router, REGION, operation, &json!({ "KeyId": key_arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} answered {status} {answered}"
        );
    }
    stated
}

/// The schedule body a write states: one occurrence far enough ahead that nothing is invoked
/// while the suite runs, the target the suite's role may reach, and the key the row states.
fn schedule_body(target_arn: &str, role_arn: &str, kms_key_arn: &str) -> Value {
    json!({
        "ScheduleExpression": format!("at({})", at_expression_body(seconds_from_now(OCCURRENCE_IN))),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": {
            "Arn": target_arn,
            "RoleArn": role_arn,
            "Input": "{}",
        },
        "KmsKeyArn": kms_key_arn,
    })
}

/// The sentence the row's refusal class states around the identifier the request stated.
fn expected_sentence(row: &Row, stated: &str) -> String {
    match row.refusal {
        Refusal::Asymmetric => asymmetric_sentence(stated),
        Refusal::KeyState(prose) => key_state_sentence(stated, prose),
    }
}

/// Every row: a `CreateSchedule` naming the row's key is refused 400 `ValidationException` with
/// the sentence its class states — around the identifier the REQUEST stated, whichever form that
/// was — and stores no schedule.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_states_the_sentence_of_the_class_that_refused_it() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-wording-target").await;
    let role =
        given_execution_role_for(&emulator, "the suite", "kms-wording-role", &[&target_arn]).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stated = given_row_key(&emulator, row, index).await;
        let name = format!("kms-wording-create-{index}");
        let (status, answered) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(&target_arn, &role, &stated)),
        )
        .await;

        let expected = expected_sentence(row, &stated);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled refusal, got {status} {answered}"
        );
        let message = error_message(&answered);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let (read_status, read) = schedule_read(&emulator, DEFAULT_GROUP, &name).await;
        assert_eq!(
            read_status, 404,
            "case {case:?}: a refused create must store no schedule, got {read_status} {read}"
        );
    }
}

/// Every row again, through the UPDATE: an update states the schedule's whole configuration, so
/// it is refused with the IDENTICAL sentence as the create, and leaves the stored key as the
/// last accepted write left it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_update_states_the_identical_sentence_as_the_create() {
    let emulator = emulator_with_kms(true);
    let (_, target_arn) = given_queue(&emulator, "the suite", "kms-wording-update-target").await;
    let role = given_execution_role_for(
        &emulator,
        "the suite",
        "kms-wording-update-role",
        &[&target_arn],
    )
    .await;
    // The key the accepted create states: a usable symmetric encryption key, which is the
    // control that what refuses the rows below is the fact each row is about.
    let (status, created) = kms(&emulator, REGION, "CreateKey", &json!({})).await;
    assert_eq!(status, 200, "CreateKey answered {status} {created}");
    let original = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("no KeyMetadata.Arn in {created}"))
        .to_string();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let stated = given_row_key(&emulator, row, 100 + index).await;
        let name = format!("kms-wording-update-{index}");
        let (status, answered) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(&target_arn, &role, &original)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create stating a usable key answered {status} {answered}"
        );

        let (status, answered) = scheduler(
            &emulator,
            "PUT",
            &format!("/schedules/{name}"),
            Some(schedule_body(&target_arn, &role, &stated)),
        )
        .await;
        let expected = expected_sentence(row, &stated);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled refusal, got {status} {answered}"
        );
        let message = error_message(&answered);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let (read_status, read) = schedule_read(&emulator, DEFAULT_GROUP, &name).await;
        assert_eq!(
            (read_status, read["KmsKeyArn"].as_str()),
            (200, Some(original.as_str())),
            "case {case:?}: expected the stored key {original:?}, got {read_status} {read}"
        );
    }
}
