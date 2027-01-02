// SPDX-License-Identifier: CC0-1.0

//! Deploying a configuration whose data lives at a Parameter Store parameter that a CUSTOMER
//! MANAGED KEY seals.
//!
//! RULE: configuration data a customer managed key seals is put in service only by a call that
//! NAMES a key — "AppConfig uses this ID to encrypt the configuration data using a customer
//! managed key" (`smithy_query(query="doc",shape="StartDeploymentRequest",
//! member="KmsKeyIdentifier")`), and the request's own `KmsKeyIdentifier` is the only thing that
//! names one — whichever store holds that data, so a `StartDeployment` naming no key is refused
//! with the operation's `BadRequestException` (HTTP 400) and records nothing, while the same
//! deployment naming a key is not refused for naming none. For a profile on a Parameter Store
//! parameter the sealed data is a `SecureString` version, whose key is the one that version's own
//! `KeyId` resolves to, so only a version held under a key a CUSTOMER manages takes one: a
//! version of any other `ParameterType` is not encrypted at all, and one held under the Amazon
//! Web Services managed key Parameter Store falls back to deploys with no key named.
//!
//! The parameter, its key and the profile are records of this emulator's own services: the
//! parameter is written through Parameter Store's own `PutParameter` and the key made with the
//! key service's own `CreateKey`, so nothing here reaches into another service's store.
//!
//! The rows differ along what the rule generalises over: the `ParameterType` of the deployed
//! version (`String`, `StringList`, `SecureString`), which key it was sealed under (none, the
//! managed key for the service, a customer managed key), which FORM the put named that key by (a
//! key ARN and a bare key id), the shape of the parameter's name (top level and hierarchical) and
//! the spelling the profile's `LocationUri` names the parameter by (the `ssm-parameter://` form
//! and the parameter's ARN).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_environment, create_profile_from,
    instant_deployment_strategy, json_call, Answer, RETRIEVAL_ROLE,
};
use crate::parameter_sourced_configuration_selector::ssm;
use crate::s3_retrieval_role::kms;

/// The Region every call below is signed for, which is where the parameter lives and where its
/// key is resolved: configuration data and the key it is encrypted under live at the same
/// endpoint.
const REGION: &str = "us-east-1";

/// The error code every refusal in this suite carries: the class `StartDeployment` models for a
/// request that cannot be served as sent.
const REFUSAL_CODE: &str = "BadRequestException";

/// The sentence such a refusal carries for configuration data a Parameter Store `SecureString`
/// holds, spelled out here rather than read off the crate so this suite STATES the wording
/// instead of agreeing with it. Fixed text: it states the member the request must carry and the
/// condition that makes it required, and substitutes nothing from the request or from state.
const SECURE_STRING_KEY_REQUIRED: &str =
    "KmsKeyIdentifier required when deploying a SecureString with a customer managed key (CMK)";

/// How a row's put names the customer managed key it seals the value under, which is a property
/// of the identifier rather than of the key: KMS resolves either form to the same key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyForm {
    /// No `KeyId` at all, which for a `SecureString` is the Amazon Web Services managed key
    /// Parameter Store reaches through its own predefined alias.
    None,
    /// The key's full ARN.
    Arn,
    /// The key's bare key id.
    Id,
}

/// How a row's profile spells the parameter its `LocationUri` points at: "specify either the
/// parameter name in the format `ssm-parameter://<parameter name>` or the ARN"
/// (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    Prefixed,
    Arn,
}

/// One row: the parameter version a deployment names, and whether a deployment of it that carries
/// no `KmsKeyIdentifier` is refused.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The name Parameter Store holds the parameter under.
    parameter_name: &'static str,
    /// A `ParameterType` value (`smithy_query(query="shape",shape="ParameterType")` of the
    /// Systems Manager model).
    parameter_type: &'static str,
    /// The value the put stores.
    value: &'static str,
    key: KeyForm,
    spelling: Spelling,
    /// Whether a deployment naming no key must be refused.
    refused: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a String version, which is not encrypted at all",
        parameter_name: "deployment-key-plain",
        parameter_type: "String",
        value: r#"{"limit":5}"#,
        key: KeyForm::None,
        spelling: Spelling::Prefixed,
        refused: false,
    },
    Row {
        case: "a hierarchical StringList version, which is not encrypted at all",
        parameter_name: "/fleet/eu/deployment-key-list",
        parameter_type: "StringList",
        value: "alpha,beta",
        key: KeyForm::None,
        spelling: Spelling::Prefixed,
        refused: false,
    },
    Row {
        case: "a SecureString version under the managed key for the service",
        parameter_name: "deployment-key-managed",
        parameter_type: "SecureString",
        value: r#"{"limit":7}"#,
        key: KeyForm::None,
        spelling: Spelling::Prefixed,
        refused: false,
    },
    Row {
        case: "a SecureString version sealed by a customer managed key named by its ARN",
        parameter_name: "deployment-key-cmk-arn",
        parameter_type: "SecureString",
        value: r#"{"limit":9}"#,
        key: KeyForm::Arn,
        spelling: Spelling::Prefixed,
        refused: true,
    },
    Row {
        case: "a SecureString version sealed by a customer managed key named by its key id",
        parameter_name: "deployment-key-cmk-id",
        parameter_type: "SecureString",
        value: r#"{"limit":11}"#,
        key: KeyForm::Id,
        spelling: Spelling::Prefixed,
        refused: true,
    },
    Row {
        case: "a hierarchical SecureString version, deployed through the parameter's ARN",
        parameter_name: "/fleet/eu/deployment-key-cmk",
        parameter_type: "SecureString",
        value: r#"{"limit":13}"#,
        key: KeyForm::Arn,
        spelling: Spelling::Arn,
        refused: true,
    },
];

/// AppConfig, Parameter Store and the key service on ONE engine, the way the assembled emulator
/// mounts them: the parameter a profile points at and the key its value is sealed under are
/// records of this emulator's own services.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        engine,
    ));
    router
}

/// Write one version of `row`'s parameter through Parameter Store's own wire, answering the
/// version number it minted.
async fn put_parameter(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    key_arn: &str,
    key_id: &str,
) -> i64 {
    let mut body = json!({
        "Name": row.parameter_name,
        "Type": row.parameter_type,
        "Value": row.value,
    });
    match row.key {
        KeyForm::None => {}
        KeyForm::Arn => body["KeyId"] = Value::from(key_arn),
        KeyForm::Id => body["KeyId"] = Value::from(key_id),
    }
    let answered = ssm(router, "PutParameter", &body).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: PutParameter({:?}) must succeed, got {} / {}",
        row.parameter_name,
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    answered.json()["Version"].as_i64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: PutParameter({:?}) answered no Version: {}",
            row.parameter_name,
            String::from_utf8_lossy(&answered.body)
        )
    })
}

/// Ask for a deployment of `version`, naming `key` when the call names one.
async fn start_deployment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
    strategy: &str,
    version: &str,
    key: Option<&str>,
) -> Answer {
    let mut body = json!({
        "DeploymentStrategyId": strategy,
        "ConfigurationProfileId": profile,
        "ConfigurationVersion": version,
    });
    if let Some(key) = key {
        body["KmsKeyIdentifier"] = Value::from(key);
    }
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &body,
    )
    .await
}

/// The deployment numbers the environment holds, which is what tells a refused deployment from
/// one that was recorded.
async fn deployment_numbers(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
) -> Vec<i64> {
    let listed = json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &Value::Null,
    )
    .await;
    listed.json()["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["DeploymentNumber"].as_i64())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_deployment_of_a_sealed_parameter_version_must_name_the_key() {
    let router = emulator();
    // The customer managed key, made with the key service's own `CreateKey`.
    let (status, created) = kms(&router, "CreateKey", &json!({ "Description": "appconfig" })).await;
    assert_eq!(
        status, 200,
        "setup: CreateKey must succeed, got {status} with {created}"
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateKey answered no Arn: {created}"))
        .to_string();
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateKey answered no KeyId: {created}"))
        .to_string();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let version = put_parameter(&router, case, row, &key_arn, &key_id).await;
        let location_uri = match row.spelling {
            Spelling::Prefixed => format!("ssm-parameter://{}", row.parameter_name),
            Spelling::Arn => format!(
                "arn:aws:ssm:{REGION}:{}:parameter/{}",
                account(),
                row.parameter_name.trim_start_matches('/')
            ),
        };

        let application =
            create_application(&router, &format!("parameter-key-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let strategy =
            instant_deployment_strategy(&router, &format!("instant-parameter-key-{index}")).await;
        let profile = create_profile_from(
            &router,
            &application,
            case,
            &json!({
                "Name": format!("parameter-key-profile-{index}"),
                "LocationUri": location_uri,
                "RetrievalRoleArn": RETRIEVAL_ROLE,
                "Type": "AWS.Freeform",
            }),
        )
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the profile answered no Id"));

        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version.to_string(),
            None,
        )
        .await;

        if !row.refused {
            assert_eq!(
                started.status,
                201,
                "case {case:?}: a deployment naming no key must be accepted, got {} / {}",
                started.status,
                String::from_utf8_lossy(&started.body)
            );
            let numbers = deployment_numbers(&router, &application, &environment).await;
            assert_eq!(
                numbers,
                vec![1],
                "case {case:?}: the accepted deployment must be listed, got {numbers:?}"
            );
            continue;
        }

        assert_eq!(
            started.status,
            400,
            "case {case:?}: the deployment must be refused, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        assert_eq!(
            started.error_code(),
            REFUSAL_CODE,
            "case {case:?}: expected {REFUSAL_CODE}, got {}",
            started.error_code()
        );
        assert_eq!(
            started.string("Message").as_deref(),
            Some(SECURE_STRING_KEY_REQUIRED),
            "case {case:?}: expected {SECURE_STRING_KEY_REQUIRED:?}, got {:?}",
            started.string("Message")
        );
        let numbers = deployment_numbers(&router, &application, &environment).await;
        assert!(
            numbers.is_empty(),
            "case {case:?}: a refused deployment must leave no record, got {numbers:?}"
        );

        // The same deployment NAMING the key is not refused for naming none: the gate is about
        // the request carrying a key, not about the parameter being sealed.
        let named = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version.to_string(),
            Some(&key_arn),
        )
        .await;
        assert_ne!(
            named.string("Message").unwrap_or_default(),
            SECURE_STRING_KEY_REQUIRED,
            "case {case:?}: a deployment that names the key must not be refused for naming none, \
             got {}",
            String::from_utf8_lossy(&named.body)
        );
    }
}
