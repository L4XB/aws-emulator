// SPDX-License-Identifier: CC0-1.0

//! The definitions `CreateMLTransform` will not register.
//!
//! Three readings of one create, each refused with the operation's modelled
//! `InvalidInputException` and registering nothing:
//!
//! 1. RULE: "MaxCapacity is a mutually exclusive option with NumberOfWorkers and WorkerType"
//!    (`CreateMLTransform$MaxCapacity`) — the DPU figure and the worker configuration are two
//!    spellings of one capacity, so a create naming both sizes the transform twice over.
//! 2. RULE: the `Parameters` are "conditionally dependent on the transform type", and a
//!    find-matches transform is defined by the parameters of that algorithm and identifies its
//!    rows by "a column that uniquely identifies rows in the source table"
//!    (`FindMatchesParameters$PrimaryKeyColumnName`), so a create carrying no find-matches
//!    parameters, and one whose find-matches parameters name no such column, each define no
//!    such transform — and the service states the two as its own refusal.
//! 3. RULE: a transform's task runs read the user data it learns from, and "imported labels and
//!    trained transforms can now be encrypted using a customer provided KMS key"
//!    (`TransformEncryption`), so a security configuration this account holds that names no KMS
//!    key encrypts nothing of them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what each rule generalises over: which worker member accompanies the
//! DPU figure and how many do; which part of the find-matches parameters is missing; and what
//! the named security configuration's encryption settings hold.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::ml_transforms::{create_body, ROLE, TRANSFORM_TYPE};
use crate::wire::{call, emulator, error_code, error_message, ok};

/// A KMS key ARN a security configuration may carry: `KmsKeyArn` is held to
/// `^$|arn:aws[a-z0-9-]*:kms:` (`smithy_query shape=S3Encryption`).
const KMS_KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/ml-key";

/// Assert that the create of `name` carrying `extra` is refused as this service refuses a
/// definition it will not register, and that nothing was registered under that name.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    extra: Value,
    expected: &str,
) {
    let (status, answer) = call(router, "CreateMLTransform", &create_body(name, extra)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the create must be refused with 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("InvalidInputException"),
        "case {case:?}: expected InvalidInputException, got {}",
        error_code(&answer)
    );
    assert_eq!(
        error_message(&answer),
        expected,
        "case {case:?}: expected the service's own wording, got {:?}",
        error_message(&answer)
    );
    // Nothing was registered, so the name is still free: a create of it now succeeds.
    ok(
        router,
        "CreateMLTransform",
        &create_body(&format!("{name}-after"), Value::Null),
    )
    .await;
}

/// A create naming its capacity both ways is refused; one naming it either way alone is
/// registered.
#[tokio::test]
async fn a_create_sizes_the_transform_one_way_only() {
    let router = emulator();

    // (case, the capacity members the create carries)
    let refused: &[(&str, Value)] = &[
        (
            "a DPU figure beside a worker type and a count",
            json!({ "MaxCapacity": 10.0, "WorkerType": "G.1X", "NumberOfWorkers": 2 }),
        ),
        (
            "a DPU figure beside a worker type alone",
            json!({ "MaxCapacity": 10.0, "WorkerType": "G.2X" }),
        ),
        (
            "a DPU figure beside a worker count alone",
            json!({ "MaxCapacity": 48.0, "NumberOfWorkers": 17 }),
        ),
        (
            "a DPU figure beside a worker type the model gives no figure for",
            json!({ "MaxCapacity": 12.0, "WorkerType": "Standard", "NumberOfWorkers": 2 }),
        ),
    ];
    for (index, (case, capacity)) in refused.iter().enumerate() {
        assert_refused(
            &router,
            case,
            &format!("two-capacities-{index}"),
            capacity.clone(),
            messages::TRANSFORM_MAX_CAPACITY_EXCLUDES_WORKERS,
        )
        .await;
    }

    let served: &[(&str, Value)] = &[
        ("a DPU figure alone", json!({ "MaxCapacity": 24.0 })),
        (
            "a worker type and a count",
            json!({ "WorkerType": "G.1X", "NumberOfWorkers": 3 }),
        ),
        ("no capacity at all", json!({})),
    ];
    for (index, (case, capacity)) in served.iter().enumerate() {
        let name = format!("one-capacity-{index}");
        let created = ok(
            &router,
            "CreateMLTransform",
            &create_body(&name, capacity.clone()),
        )
        .await;
        assert!(
            created.get("TransformId").and_then(Value::as_str).is_some(),
            "case {case:?}: the create must answer a TransformId, got {created}"
        );
    }
}

/// A find-matches create that names no column to identify rows by is refused.
#[tokio::test]
async fn a_find_matches_create_names_the_column_that_identifies_its_rows() {
    let router = emulator();

    // (case, the `Parameters` the create carries, the sentence it earns)
    let refused: &[(&str, Value, &str)] = &[
        (
            "no find-matches parameters at all",
            json!({ "TransformType": TRANSFORM_TYPE }),
            messages::FIND_MATCHES_PARAMETERS_NOT_SET,
        ),
        (
            "find-matches parameters naming nothing",
            json!({ "TransformType": TRANSFORM_TYPE, "FindMatchesParameters": {} }),
            messages::FIND_MATCHES_NEEDS_A_PRIMARY_KEY_COLUMN,
        ),
        (
            "find-matches parameters tuning the tradeoffs alone",
            json!({
                "TransformType": TRANSFORM_TYPE,
                "FindMatchesParameters": {
                    "PrecisionRecallTradeoff": 0.75,
                    "AccuracyCostTradeoff": 0.5,
                    "EnforceProvidedLabels": true,
                },
            }),
            messages::FIND_MATCHES_NEEDS_A_PRIMARY_KEY_COLUMN,
        ),
    ];
    for (index, (case, parameters, expected)) in refused.iter().enumerate() {
        assert_refused(
            &router,
            case,
            &format!("no-key-column-{index}"),
            json!({ "Parameters": parameters }),
            expected,
        )
        .await;
    }

    // And a create naming the key column, with or without the tradeoffs beside it, is served.
    let served: &[(&str, Value)] = &[
        (
            "the key column alone",
            json!({ "PrimaryKeyColumnName": "customer_id" }),
        ),
        (
            "the key column beside the tradeoffs",
            json!({
                "PrimaryKeyColumnName": "customer_id",
                "PrecisionRecallTradeoff": 0.8,
            }),
        ),
    ];
    for (index, (case, found)) in served.iter().enumerate() {
        let created = ok(
            &router,
            "CreateMLTransform",
            &create_body(
                &format!("key-column-{index}"),
                json!({
                    "Parameters": {
                        "TransformType": TRANSFORM_TYPE,
                        "FindMatchesParameters": found,
                    },
                }),
            ),
        )
        .await;
        assert!(
            created.get("TransformId").and_then(Value::as_str).is_some(),
            "case {case:?}: the create must answer a TransformId, got {created}"
        );
    }
}

/// A create naming a task-run security configuration this account holds that carries no KMS
/// key is refused; one carrying a key, in any of the settings an encryption configuration
/// holds, is registered.
#[tokio::test]
async fn a_create_names_a_task_run_security_configuration_that_holds_a_key() {
    let router = emulator();

    // (case, the encryption configuration the named record holds, whether the create is served)
    let rows: &[(&str, Value, bool)] = &[
        (
            "an encryption configuration naming no key at all",
            json!({ "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }] }),
            false,
        ),
        (
            "an encryption configuration whose key is the empty value its pattern admits",
            json!({ "S3Encryption": [{ "S3EncryptionMode": "SSE-KMS", "KmsKeyArn": "" }] }),
            false,
        ),
        ("an encryption configuration holding nothing", json!({}), false),
        (
            "a key on the Amazon S3 settings",
            json!({
                "S3Encryption": [{ "S3EncryptionMode": "SSE-KMS", "KmsKeyArn": KMS_KEY_ARN }],
            }),
            true,
        ),
        (
            "a key on the job bookmark settings",
            json!({
                "JobBookmarksEncryption": {
                    "JobBookmarksEncryptionMode": "CSE-KMS",
                    "KmsKeyArn": KMS_KEY_ARN,
                },
            }),
            true,
        ),
    ];

    for (index, (case, encryption, served)) in rows.iter().enumerate() {
        let configuration = format!("ml-security-{index}");
        ok(
            &router,
            "CreateSecurityConfiguration",
            &json!({ "Name": &configuration, "EncryptionConfiguration": encryption }),
        )
        .await;
        let extra = json!({
            "TransformEncryption": { "TaskRunSecurityConfigurationName": &configuration },
        });
        let name = format!("encrypted-transform-{index}");

        if !served {
            assert_refused(
                &router,
                case,
                &name,
                extra,
                &messages::task_run_security_configuration_without_a_key(&configuration),
            )
            .await;
            continue;
        }

        let created = ok(&router, "CreateMLTransform", &create_body(&name, extra)).await;
        assert!(
            created.get("TransformId").and_then(Value::as_str).is_some(),
            "case {case:?}: the create must answer a TransformId, got {created}"
        );
    }

    // A name this account holds NO security configuration under says nothing about a key, so
    // it is not what this rule refuses.
    let created = ok(
        &router,
        "CreateMLTransform",
        &create_body(
            "unregistered-security",
            json!({
                "Role": ROLE,
                "TransformEncryption": {
                    "TaskRunSecurityConfigurationName": "never-registered",
                },
            }),
        ),
    )
    .await;
    assert!(
        created.get("TransformId").and_then(Value::as_str).is_some(),
        "case {:?}: the create must answer a TransformId, got {created}",
        "a configuration this account does not hold"
    );
}
