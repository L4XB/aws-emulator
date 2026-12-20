// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal lists an enumerated type's admissible values in.
//!
//! RULE: a value outside an enumerated type is refused with HTTP 400 and the modelled
//! `BadRequestException`, whose message is the constraint envelope `<n> validation error
//! detected: Value '<supplied>' at '<member path>' failed to satisfy constraint: Member must
//! satisfy enum value set: [<values>]` — and the values are listed in the order the front
//! door's own table of them is walked (ascending bucket of each value's string hash, a
//! shared bucket read from the head it was pushed onto), not in the order the model declares
//! them, not reversed and not sorted.
//!
//! The rows span what the rule generalises over: WHICH enumerated type carries the refused
//! value (five of this service's own, of two, three and two values, declared in orders the
//! table reorders differently — one set whose two values share a bucket and so comes out
//! reversed, one whose listing is neither the declaration order nor its reverse), WHICH
//! binding carried it (an `@httpHeader`, an `@httpQuery`, a body member, and a body member
//! nested inside a list element), and WHICH operation refused it (a delete, a create, a
//! patch and two lists). The declared value sets are the model's
//! (`smithy_query(query="shape",
//! shape="DeletionProtectionCheck,GrowthType,ExperimentDefinitionStatus,ExperimentRunStatus,ReplicateTo,ValidatorType")`)
//! and the bindings are each operation's
//! (`smithy_query(query="operation",
//! operation="DeleteEnvironment,DeleteConfigurationProfile,CreateDeploymentStrategy,UpdateDeploymentStrategy,ListExperimentDefinitions,ListExperimentRuns")`).
//!
//! What a member ADMITS is not under test here: the accepted values are the model's and the
//! suites of each operation cover them. Only the listing order is.

use serde_json::{json, Value};

use super::appconfig_workflow::{json_call, router, send, Answer};

/// The header `DeletionProtectionCheck` binds to on both deletes
/// (`smithy_query(query="operation",operation="DeleteEnvironment")`).
const DELETION_PROTECTION_CHECK: &str = "x-amzn-deletion-protection-check";

/// One request outside an enumerated type's value set, and the clause it must be refused
/// with.
struct Refusal {
    /// What a failing assertion calls this row: the operation and the member.
    case: &'static str,
    method: &'static str,
    uri: String,
    /// The request body, or `Value::Null` for a request that carries none.
    body: Value,
    /// Extra headers the request carries — the deletes bind their enum to one.
    headers: Vec<(&'static str, String)>,
    /// The member path the clause names, as the framework spells it.
    path: &'static str,
    /// The value the request submitted, which the clause echoes.
    supplied: &'static str,
    /// The admissible values in the order this service lists them.
    listed: &'static str,
}

/// Dispatch one row's request.
async fn refuse(router: &smithy_server_runtime::MultiServiceRouter, row: &Refusal) -> Answer {
    if row.headers.is_empty() {
        json_call(router, row.method, &row.uri, &row.body).await
    } else {
        let payload = if row.body.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(&row.body).expect("the test request body must serialize")
        };
        send(
            router,
            row.method,
            &row.uri,
            "application/json",
            payload,
            &row.headers,
        )
        .await
    }
}

/// A `CreateDeploymentStrategy` body whose required members are all inside their modelled
/// bounds, so the only requirement a row breaks is the one it is about
/// (`smithy_query(query="operation",operation="CreateDeploymentStrategy")`: `Name`,
/// `DeploymentDurationInMinutes` and `GrowthFactor` are `@required`).
fn strategy_body(extra: (&str, Value)) -> Value {
    let mut body = json!({
        "Name": "listed-set",
        "DeploymentDurationInMinutes": 10,
        "GrowthFactor": 10,
    });
    body[extra.0] = extra.1;
    body
}

#[tokio::test]
async fn an_out_of_set_value_is_refused_with_the_set_listed_from_its_own_table() {
    let router = router();
    let rows: Vec<Refusal> = vec![
        Refusal {
            case: "DeleteEnvironment's deletion-protection check header",
            method: "DELETE",
            uri: "/applications/an-app/environments/an-env".to_string(),
            body: Value::Null,
            headers: vec![(DELETION_PROTECTION_CHECK, "SKIP".to_string())],
            path: "deletionProtectionCheck",
            supplied: "SKIP",
            listed: "BYPASS, APPLY, ACCOUNT_DEFAULT",
        },
        Refusal {
            case: "DeleteConfigurationProfile's deletion-protection check header",
            method: "DELETE",
            uri: "/applications/an-app/configurationprofiles/a-profile".to_string(),
            body: Value::Null,
            headers: vec![(DELETION_PROTECTION_CHECK, "ALWAYS".to_string())],
            path: "deletionProtectionCheck",
            supplied: "ALWAYS",
            // The same type, so the same listing wherever it is carried.
            listed: "BYPASS, APPLY, ACCOUNT_DEFAULT",
        },
        Refusal {
            case: "CreateDeploymentStrategy's growth type",
            method: "POST",
            uri: "/deploymentstrategies".to_string(),
            body: strategy_body(("GrowthType", json!("QUADRATIC"))),
            headers: Vec::new(),
            path: "growthType",
            supplied: "QUADRATIC",
            // Both values share a bucket, so the chain is read from its head and the
            // later-declared one is listed first.
            listed: "EXPONENTIAL, LINEAR",
        },
        Refusal {
            case: "CreateDeploymentStrategy's replication target",
            method: "POST",
            uri: "/deploymentstrategies".to_string(),
            body: strategy_body(("ReplicateTo", json!("GLOBAL"))),
            headers: Vec::new(),
            path: "replicateTo",
            supplied: "GLOBAL",
            listed: "SSM_DOCUMENT, NONE",
        },
        Refusal {
            case: "UpdateDeploymentStrategy's growth type",
            method: "PATCH",
            // Inside `DeploymentStrategyId`'s pattern, so the only requirement broken is
            // the enum's; the strategy need not exist, since the constraint walk runs
            // before the handler that looks it up.
            uri: "/deploymentstrategies/abc1234".to_string(),
            body: json!({ "GrowthType": "STEPWISE" }),
            headers: Vec::new(),
            path: "growthType",
            supplied: "STEPWISE",
            listed: "EXPONENTIAL, LINEAR",
        },
        Refusal {
            case: "ListExperimentDefinitions' status filter",
            method: "GET",
            uri: "/experimentdefinitions?status=PAUSED".to_string(),
            body: Value::Null,
            headers: Vec::new(),
            path: "status",
            supplied: "PAUSED",
            // Neither the declaration order (ACTIVE, IDLE, ARCHIVED) nor its reverse.
            listed: "ARCHIVED, ACTIVE, IDLE",
        },
        Refusal {
            case: "ListExperimentRuns' status filter",
            method: "GET",
            uri: "/applications/an-app/experimentdefinitions/a-definition/experimentruns\
                  ?status=STOPPED"
                .to_string(),
            body: Value::Null,
            headers: Vec::new(),
            path: "status",
            supplied: "STOPPED",
            listed: "DONE, RUNNING",
        },
    ];

    for row in &rows {
        let refused = refuse(&router, row).await;
        let case = row.case;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected 400, got {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.error_code().contains("BadRequestException"),
            "case {case:?}: expected the modelled BadRequestException, got {:?}",
            refused.error_code()
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must satisfy enum value set: [{}]",
            row.supplied, row.path, row.listed
        );
        let actual = refused.string("Message");
        assert_eq!(
            actual.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE, at DEPTH: a member nested inside a list element is refused with its type's values
/// listed the same way — the order belongs to the enumerated type, not to the binding or the
/// depth the value was carried at.
#[tokio::test]
async fn a_nested_members_value_set_is_listed_the_same_way() {
    let router = router();
    let refused = json_call(
        &router,
        "POST",
        "/applications/an-app/configurationprofiles",
        &json!({
            "Name": "nested",
            "LocationUri": "hosted",
            "Validators": [{ "Type": "XML_SCHEMA", "Content": "{}" }],
        }),
    )
    .await;
    assert_eq!(
        refused.status,
        400,
        "expected 400, got {} / {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
    let message = refused.string("Message").unwrap_or_else(|| {
        panic!(
            "expected a Message, got {}",
            String::from_utf8_lossy(&refused.body)
        )
    });
    assert!(
        message.contains("Member must satisfy enum value set: [LAMBDA, JSON_SCHEMA]"),
        "expected the validator type's values listed [LAMBDA, JSON_SCHEMA], got {message:?}"
    );
    assert!(
        message.contains("Value 'XML_SCHEMA' at 'validators."),
        "expected the clause to echo the submitted value under the validators path, got \
         {message:?}"
    );
}
