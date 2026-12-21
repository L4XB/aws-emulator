// SPDX-License-Identifier: CC0-1.0

//! The security configuration a data quality write may name.
//!
//! RULE: `DataQualitySecurityConfiguration` names "the security configuration created with the
//! data quality encryption option", and the record itself says whether that option is on — its
//! `DataQualityEncryption` carries the mode the account's Data Quality assets are encrypted
//! under — so a write naming a security configuration this account HOLDS whose Data Quality
//! encryption is not on asks for assets encrypted by a configuration that encrypts none, and is
//! refused with the operation's modelled `InvalidInputException` with nothing stored.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: what the named configuration's
//! encryption configuration holds (Data Quality encryption disabled, a Data Quality encryption
//! member that states no mode at all, only Amazon S3 encryption, nothing at all, and the mode
//! that encrypts with a customer-managed key), and which write carries the name — the ruleset
//! create or the rule recommendation run.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The `DataQualityEncryptionMode` that encrypts with a customer-managed key: of the modelled
/// values (`SSE-KMS | DISABLED`, `smithy_query shape=DataQualityEncryptionMode`), the one that
/// names a key.
const DATA_QUALITY_ENCRYPTION_SSE_KMS: &str = "SSE-KMS";

/// A KMS key ARN the encryption configuration may carry: `KmsKeyArn` is held to
/// `^$|arn:aws[a-z0-9-]*:kms:` (`smithy_query shape=DataQualityEncryption`).
const KMS_KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/dq-key";

/// The IAM role a recommendation run names: "An IAM role supplied to encrypt the results of
/// the run."
const ROLE: &str = "arn:aws:iam::000000000000:role/glue-data-quality-role";

/// Register a security configuration under `name` holding `encryption`.
async fn given_security_configuration(
    router: &MultiServiceRouter,
    name: &str,
    encryption: Value,
) {
    ok(
        router,
        "CreateSecurityConfiguration",
        &json!({ "Name": name, "EncryptionConfiguration": encryption }),
    )
    .await;
}

/// A `CreateDataQualityRuleset` body naming `configuration` as the ruleset's security
/// configuration.
fn ruleset_body(name: &str, configuration: Option<&str>) -> Value {
    let mut body = json!({
        "Name": name,
        "Ruleset": "Rules = [ ColumnExists \"id\" ]",
    });
    if let Some(configuration) = configuration {
        body["DataQualitySecurityConfiguration"] = json!(configuration);
    }
    body
}

/// A `StartDataQualityRuleRecommendationRun` body naming `configuration`.
fn recommendation_body(table: &str, configuration: Option<&str>) -> Value {
    let mut body = json!({
        "DataSource": { "GlueTable": { "DatabaseName": "analytics", "TableName": table } },
        "Role": ROLE,
    });
    if let Some(configuration) = configuration {
        body["DataQualitySecurityConfiguration"] = json!(configuration);
    }
    body
}

/// Assert `operation` refused `body` as the service refuses a configuration that encrypts no
/// Data Quality asset.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    configuration: &str,
) {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must refuse with 400, got {status} with {answer}"
    );
    assert!(
        error_code(&answer).ends_with("InvalidInputException"),
        "case {case:?}: expected InvalidInputException, got {}",
        error_code(&answer)
    );
    assert_eq!(
        error_message(&answer),
        messages::data_quality_encryption_not_enabled(configuration),
        "case {case:?}: expected the service's own wording, got {:?}",
        error_message(&answer)
    );
}

/// The encryption configurations a data quality write may not name, and the one it may.
///
/// (case, the encryption configuration the record holds, whether a write naming it is served)
fn rows() -> Vec<(&'static str, Value, bool)> {
    vec![
        (
            "Data Quality encryption disabled",
            json!({
                "DataQualityEncryption": { "DataQualityEncryptionMode": "DISABLED" },
            }),
            false,
        ),
        (
            "a Data Quality encryption member stating no mode",
            json!({ "DataQualityEncryption": { "KmsKeyArn": KMS_KEY_ARN } }),
            false,
        ),
        (
            "only Amazon S3 encryption",
            json!({ "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }] }),
            false,
        ),
        ("no encryption at all", json!({}), false),
        (
            "Data Quality encryption with a customer-managed key",
            json!({
                "DataQualityEncryption": {
                    "DataQualityEncryptionMode": DATA_QUALITY_ENCRYPTION_SSE_KMS,
                    "KmsKeyArn": KMS_KEY_ARN,
                },
            }),
            true,
        ),
        (
            "Data Quality encryption beside Amazon S3 encryption",
            json!({
                "S3Encryption": [{ "S3EncryptionMode": "SSE-S3" }],
                "DataQualityEncryption": {
                    "DataQualityEncryptionMode": DATA_QUALITY_ENCRYPTION_SSE_KMS,
                    "KmsKeyArn": KMS_KEY_ARN,
                },
            }),
            true,
        ),
    ]
}

/// A ruleset create naming a configuration that encrypts no Data Quality asset registers
/// nothing; one naming a configuration that does is stored and read back.
#[tokio::test]
async fn a_ruleset_create_names_a_configuration_that_encrypts_its_assets() {
    let router = emulator();

    for (index, (case, encryption, served)) in rows().into_iter().enumerate() {
        let configuration = format!("dq-config-{index}");
        given_security_configuration(&router, &configuration, encryption).await;
        let ruleset = format!("dq-ruleset-{index}");
        let body = ruleset_body(&ruleset, Some(&configuration));

        if !served {
            assert_refused(
                &router,
                case,
                "CreateDataQualityRuleset",
                &body,
                &configuration,
            )
            .await;
            let (status, answer) =
                call(&router, "GetDataQualityRuleset", &json!({ "Name": &ruleset })).await;
            assert_eq!(
                status, 400,
                "case {case:?}: the refused create registered nothing, got {status} with \
                 {answer}"
            );
            continue;
        }

        ok(&router, "CreateDataQualityRuleset", &body).await;
        let read = ok(
            &router,
            "GetDataQualityRuleset",
            &json!({ "Name": &ruleset }),
        )
        .await;
        assert_eq!(
            read.get("DataQualitySecurityConfiguration")
                .and_then(Value::as_str),
            Some(configuration.as_str()),
            "case {case:?}: the create must store the configuration it was sent, got {read}"
        );
    }
}

/// The same rule on the other write whose member names a configuration created with the data
/// quality encryption option: the rule recommendation run.
#[tokio::test]
async fn a_recommendation_run_names_a_configuration_that_encrypts_its_results() {
    let router = emulator();

    for (index, (case, encryption, served)) in rows().into_iter().enumerate() {
        let configuration = format!("dq-run-config-{index}");
        given_security_configuration(&router, &configuration, encryption).await;
        let table = format!("recommended_table_{index}");
        let body = recommendation_body(&table, Some(&configuration));

        if !served {
            assert_refused(
                &router,
                case,
                "StartDataQualityRuleRecommendationRun",
                &body,
                &configuration,
            )
            .await;
            continue;
        }

        let started = ok(&router, "StartDataQualityRuleRecommendationRun", &body).await;
        assert!(
            started.get("RunId").and_then(Value::as_str).is_some(),
            "case {case:?}: the start must answer a RunId, got {started}"
        );
    }
}

/// A name this account holds NO security configuration under says nothing about encryption, so
/// it is not what this rule refuses: both writes are served.
#[tokio::test]
async fn a_configuration_this_account_does_not_hold_is_not_refused_by_this_rule() {
    let router = emulator();

    ok(
        &router,
        "CreateDataQualityRuleset",
        &ruleset_body("unregistered-config-ruleset", Some("never-registered")),
    )
    .await;
    let started = ok(
        &router,
        "StartDataQualityRuleRecommendationRun",
        &recommendation_body("unregistered_config_table", Some("never-registered")),
    )
    .await;
    assert!(
        started.get("RunId").and_then(Value::as_str).is_some(),
        "case {:?}: the start must answer a RunId, got {started}",
        "a configuration this account does not hold"
    );

    // And a write naming no configuration at all is served too.
    ok(
        &router,
        "CreateDataQualityRuleset",
        &ruleset_body("no-config-ruleset", None),
    )
    .await;
}
