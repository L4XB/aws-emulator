// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the capacity provider a function may be configured to run on.
//!
//! RULE: a `CapacityProviderArn` is a REFERENCE to a capacity provider of this account — the
//! model marks the member as one (`CapacityProviderArn` carries an `arnReference` to
//! `AWS::Lambda::CapacityProvider`) — and a function that names it runs on that provider's
//! compute, so every write that stores the reference RESOLVES it first: a reference this
//! account holds no provider under is refused `ResourceNotFoundException` (HTTP 404) with
//! "Capacity provider not found: <arn>. Check that the ARN is correct and the capacity
//! provider exists in this Region.", and nothing is created or changed — so the function the
//! refused create named does not exist, a second attempt earns the same refusal rather than
//! a name conflict, and a refused update leaves the function configured as it was.
//!
//! The rows differ along what the rule generalises over: whether the account holds a
//! provider under the name the reference carries (never created, created, created and
//! deleted) and which Region, account and partition the reference names — and they are
//! driven through both write paths that accept the member, `CreateFunction` and
//! `UpdateFunctionConfiguration`, with the accepted rows read back through
//! `GetFunctionConfiguration`.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound.
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The provider this account holds in every row below.
const HELD: &str = "held-fleet";

/// The provider a row creates and then deletes.
const DELETED: &str = "retired-fleet";

/// The provider nothing ever creates.
const ABSENT: &str = "absent-fleet";

/// The error the model declares for a reference that resolves to nothing
/// (`smithy_query(query="operation", operation="CreateFunction,UpdateFunctionConfiguration")`:
/// `ResourceNotFoundException`, `httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The class of fault a refusal of a request names, which every error body of this service
/// carries in its `Type` member.
const USER_FAULT: &str = "User";

/// The ARN a capacity provider of `name` carries in this account and Region.
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// The unqualified ARN a function of `name` carries.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// The `CapacityProviderConfig` member that makes a function a Managed Instances one: the
/// model's `CapacityProviderConfig` carries exactly one
/// `LambdaManagedInstancesCapacityProviderConfig`, whose `CapacityProviderArn` is required.
fn capacity_provider_config(reference: &str) -> Value {
    json!({
        "LambdaManagedInstancesCapacityProviderConfig": { "CapacityProviderArn": reference },
    })
}

/// `CreateCapacityProvider`, stating the required configuration alone.
async fn create_provider(router: &MultiServiceRouter, name: &str) {
    let created = json_call(
        router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &json!({
            "CapacityProviderName": name,
            "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
            "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: CreateCapacityProvider {name:?} must answer 202, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
}

/// `DeleteCapacityProvider` on `name`, which takes effect as it answers.
async fn delete_provider(router: &MultiServiceRouter, name: &str) {
    let deleted = json_call(
        router,
        "DELETE",
        &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        deleted.status,
        202,
        "setup: DeleteCapacityProvider {name:?} must answer 202, got {} {}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
}

/// `CreateFunction` for `name`, naming `reference` as its capacity provider when the row
/// states one.
async fn create_managed_function(
    router: &MultiServiceRouter,
    name: &str,
    reference: Option<&str>,
) -> Answer {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(reference) = reference {
        body["CapacityProviderConfig"] = capacity_provider_config(reference);
    }
    create_function(router, &body).await
}

/// `UpdateFunctionConfiguration` on `name`, asking for the capacity provider `reference`.
async fn update_capacity_provider(
    router: &MultiServiceRouter,
    name: &str,
    reference: &str,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "CapacityProviderConfig": capacity_provider_config(reference) }),
    )
    .await
}

/// `GetFunctionConfiguration` on `name`.
async fn get_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// The `Message` member a `ResourceNotFoundException` body carries.
fn message(answer: &Answer) -> Option<String> {
    answer.string("Message").or_else(|| answer.string("message"))
}

/// The provider reference reported for `answer`'s function, or `None` when it names none.
fn reported_reference(answer: &Answer) -> Option<String> {
    answer.json()["CapacityProviderConfig"]["LambdaManagedInstancesCapacityProviderConfig"]
        ["CapacityProviderArn"]
        .as_str()
        .map(str::to_string)
}

/// Assert that `answer` is the not-found refusal of the reference `reference`.
fn assert_absent_provider(case: &str, operation: &str, answer: &Answer, reference: &str) {
    assert_eq!(
        answer.status,
        404,
        "case {case:?}: expected 404 from {operation}, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains(RESOURCE_NOT_FOUND),
        "case {case:?}: expected {RESOURCE_NOT_FOUND} from {operation}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("Type").as_deref(),
        Some(USER_FAULT),
        "case {case:?}: expected the {USER_FAULT} fault class from {operation}, got {}",
        String::from_utf8_lossy(&answer.body)
    );
    let expected = format!(
        "Capacity provider not found: {reference}. Check that the ARN is correct and the \
         capacity provider exists in this Region."
    );
    assert_eq!(
        message(answer).as_deref(),
        Some(expected.as_str()),
        "case {case:?}: expected the message {expected:?} from {operation}, got {}",
        String::from_utf8_lossy(&answer.body)
    );
}

/// Which provider a row's reference is built from.
enum Held {
    /// A provider created in this account and Region.
    Created,
    /// A provider created and then deleted, so the account holds it no longer.
    Deleted,
    /// A provider nothing ever created.
    Never,
}

/// One row: the reference a write offers, how it is built, and whether it resolves.
struct Row {
    case: &'static str,
    held: Held,
    /// The reference, built from the provider the row names.
    reference: fn(&str) -> String,
    resolves: bool,
}

/// The rows. Between them they cover a provider this account holds, one it never held, one
/// it held and deleted, and references naming the right provider name in another Region,
/// another account and another partition.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a provider this account holds",
            held: Held::Created,
            reference: provider_arn,
            resolves: true,
        },
        Row {
            case: "a provider nothing created",
            held: Held::Never,
            reference: provider_arn,
            resolves: false,
        },
        Row {
            case: "a provider this account held and deleted",
            held: Held::Deleted,
            reference: provider_arn,
            resolves: false,
        },
        Row {
            case: "a held provider's name in another Region",
            held: Held::Created,
            reference: |name| format!("arn:aws:lambda:eu-west-2:{ACCOUNT}:capacity-provider:{name}"),
            resolves: false,
        },
        Row {
            case: "a held provider's name under another account",
            held: Held::Created,
            reference: |name| {
                format!("arn:aws:lambda:{REGION}:123456789012:capacity-provider:{name}")
            },
            resolves: false,
        },
        Row {
            case: "a held provider's name in another partition",
            held: Held::Created,
            reference: |name| {
                format!("arn:aws-us-gov:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
            },
            resolves: false,
        },
    ]
}

/// The provider a row's reference is built from, standing it up (and tearing it down) as
/// the row asks.
async fn given_provider(router: &MultiServiceRouter, held: &Held) -> &'static str {
    match held {
        Held::Created => {
            create_provider(router, HELD).await;
            HELD
        }
        Held::Deleted => {
            create_provider(router, DELETED).await;
            delete_provider(router, DELETED).await;
            DELETED
        }
        Held::Never => ABSENT,
    }
}

#[tokio::test]
async fn a_create_resolves_the_capacity_provider_it_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("capacity-reference-{index}");

        let created = create_managed_function(&router, &name, Some(&reference)).await;
        if row.resolves {
            assert_eq!(
                created.status,
                201,
                "case {case:?}: expected 201 from CreateFunction, got {} {}",
                created.status,
                String::from_utf8_lossy(&created.body)
            );
            make_activation_due(&engine);
            let read = get_configuration(&router, &name).await;
            assert_eq!(
                (read.status, reported_reference(&read)),
                (200, Some(reference.clone())),
                "case {case:?}: expected the stored reference to be reported, got {} {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }

        assert_absent_provider(case, "CreateFunction", &created, &reference);

        // Nothing was created, so the function the refused create named does not exist:
        // the read of it is the not-found of a function, and a second attempt earns the
        // provider refusal again rather than a name conflict.
        let read = get_configuration(&router, &name).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: expected 404 from GetFunctionConfiguration, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            message(&read),
            Some(format!("Function not found: {}", function_arn(&name))),
            "case {case:?}: expected the function not-found sentence, got {}",
            String::from_utf8_lossy(&read.body)
        );
        let retried = create_managed_function(&router, &name, Some(&reference)).await;
        assert_absent_provider(case, "the retried CreateFunction", &retried, &reference);
    }
}

#[tokio::test]
async fn an_update_resolves_the_capacity_provider_it_names() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let provider = given_provider(&router, &row.held).await;
        let reference = (row.reference)(provider);
        let name = format!("capacity-update-{index}");

        // A function that runs on no capacity provider at all, which the update below asks
        // to place on one.
        let created = create_managed_function(&router, &name, None).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected 201 from CreateFunction, got {} {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        make_update_due(&engine);

        let updated = update_capacity_provider(&router, &name, &reference).await;
        if row.resolves {
            assert_eq!(
                updated.status,
                200,
                "case {case:?}: expected 200 from UpdateFunctionConfiguration, got {} {}",
                updated.status,
                String::from_utf8_lossy(&updated.body)
            );
            make_update_due(&engine);
            let read = get_configuration(&router, &name).await;
            assert_eq!(
                (read.status, reported_reference(&read)),
                (200, Some(reference.clone())),
                "case {case:?}: expected the stored reference to be reported, got {} {}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            continue;
        }

        assert_absent_provider(case, "UpdateFunctionConfiguration", &updated, &reference);

        // The refusal changed nothing: the function still runs on no capacity provider.
        let read = get_configuration(&router, &name).await;
        assert_eq!(
            (read.status, reported_reference(&read)),
            (200, None),
            "case {case:?}: expected the refusal to change nothing, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}
