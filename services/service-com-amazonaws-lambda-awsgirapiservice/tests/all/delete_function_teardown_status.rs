// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH success status `DeleteFunction` answers with, and for the
//! teardown the accepted one reports.
//!
//! The RULE pinned here: `DeleteFunction`'s success status is carried by the one member its
//! output has, `StatusCode`, bound `@httpResponseCode`
//! (`smithy_query(query="operation", operation="DeleteFunction")`), and the model binds no
//! constant code to the operation at all — so the status reports the PATH the delete took. A
//! delete whose work is finished when the call returns answers `204 No Content`; a delete whose
//! teardown outlives the answer is only ACCEPTED, with `202 Accepted`, and the function reports
//! the model's `Deleting` state with the `StateReasonCode` the model declares for that phase
//! (`DrainingDurableExecutions`, from `smithy_query(query="shape", shape="StateReasonCode")`)
//! until its removal falls due. A function configured for durable execution is such a
//! function: `DurableConfig` "Enables durable execution for the function" and states how long
//! its execution history is retained, so the executions it holds and the history they wrote
//! are torn down after the call has answered.
//!
//! The rows span the class rather than the one recorded case: they differ along whether the
//! function is configured for durable execution at all, along WHICH member of `DurableConfig`
//! configures it (its key, its retention period at the published ceiling and its execution
//! timeout at both published bounds, plus a configuration naming no member of its own — the
//! member catalog is `smithy_query(query="shape", shape="DurableConfig")`), along WHEN the
//! configuration arrived (at `CreateFunction` and through a later
//! `UpdateFunctionConfiguration`), along how many versions the function has published, along
//! WHAT the delete removes (the whole function or one published version) and along the
//! documented `FunctionName` form the delete addresses it by.
//!
//! Nothing here waits: the span the removal becomes due after is brought forward on the stored
//! record, the way `function_lifecycle::make_activation_due` brings the activation forward.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The status a delete whose work is COMPLETE answers with.
const NO_CONTENT: u16 = 204;

/// The status a delete that was only ACCEPTED answers with.
const ACCEPTED: u16 = 202;

/// The model's `State` a function reports while an accepted delete is still being torn down.
const DELETING: &str = "Deleting";

/// The model's `StateReasonCode` it carries beside that state.
const DRAINING: &str = "DrainingDurableExecutions";

/// A well-formed customer managed key ARN, for the row that configures durability by naming
/// the key its payload data is encrypted under.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// One row: how the function is configured, what the delete addresses, and the status it must
/// answer.
struct Row {
    case: &'static str,
    function: &'static str,
    /// The `DurableConfig` the CREATE carries, for a row configured for durability from the
    /// start.
    created_durable: Option<Value>,
    /// The `DurableConfig` a later `UpdateFunctionConfiguration` carries, for a row whose
    /// configuration became durable afterwards.
    updated_durable: Option<Value>,
    /// How many versions are published before the delete.
    versions: usize,
    /// The `?Qualifier=` the delete carries, when the row deletes ONE published version.
    qualifier: Option<&'static str>,
    /// How the request addresses the function, built from its name.
    reference: fn(&str) -> String,
    /// The success status this delete must answer with.
    expected: u16,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a function configured for no durable execution, by its bare name",
            function: "teardown-plain",
            created_durable: None,
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: NO_CONTENT,
        },
        Row {
            case: "a function configured for no durable execution that published versions",
            function: "teardown-plain-versions",
            created_durable: None,
            updated_durable: None,
            versions: 2,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: NO_CONTENT,
        },
        Row {
            case: "durable execution configured at the published floor of ExecutionTimeout",
            function: "teardown-durable-floor",
            // `ExecutionTimeout` is `@range(min: 1, max: 31622400)`.
            created_durable: Some(json!({ "ExecutionTimeout": 1 })),
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
            expected: ACCEPTED,
        },
        Row {
            case: "durable execution configured at the published ceiling of ExecutionTimeout",
            function: "teardown-durable-ceiling",
            created_durable: Some(json!({ "ExecutionTimeout": 31_622_400 })),
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| format!("{ACCOUNT}:function:{name}"),
            expected: ACCEPTED,
        },
        Row {
            case: "durable execution configured by its retention period alone",
            function: "teardown-durable-retention",
            // `RetentionPeriodInDays` is `@range(min: 1, max: 90)`.
            created_durable: Some(json!({ "RetentionPeriodInDays": 90 })),
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: ACCEPTED,
        },
        Row {
            case: "durable execution configured by the key its payload data is encrypted under",
            function: "teardown-durable-key",
            created_durable: Some(json!({ "KMSKeyArn": KMS_KEY })),
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: ACCEPTED,
        },
        Row {
            case: "durable execution configured by a DurableConfig naming no member of its own",
            function: "teardown-durable-empty",
            created_durable: Some(json!({})),
            updated_durable: None,
            versions: 0,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: ACCEPTED,
        },
        Row {
            case: "durable execution the function's configuration was UPDATED to carry",
            function: "teardown-durable-updated",
            created_durable: None,
            updated_durable: Some(json!({ "ExecutionTimeout": 900 })),
            versions: 0,
            qualifier: None,
            reference: |name| name.to_string(),
            expected: ACCEPTED,
        },
        Row {
            case: "the whole of a durable function that published versions",
            function: "teardown-durable-versions",
            created_durable: Some(json!({ "ExecutionTimeout": 600 })),
            updated_durable: None,
            versions: 2,
            qualifier: None,
            reference: |name| format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}"),
            expected: ACCEPTED,
        },
        Row {
            case: "one published version of a durable function, by the Qualifier parameter",
            function: "teardown-durable-one-version",
            created_durable: Some(json!({ "ExecutionTimeout": 600 })),
            updated_durable: None,
            versions: 1,
            qualifier: Some("1"),
            // Deleting one version leaves the function, so this delete tears nothing down.
            reference: |name| name.to_string(),
            expected: NO_CONTENT,
        },
    ]
}

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Move every accepted delete's REMOVAL instant into the past, so the next read materialises
/// the removal the clock owes. This is what waiting the teardown out would do, without waiting.
fn make_teardown_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        if function.teardown_due.is_some() {
            function.teardown_due = Some(past);
        }
    }
}

/// Create one `python3.12` function, optionally configured for durable execution, and bring it
/// to `Active`.
async fn create(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    durable: Option<&Value>,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(durable) = durable {
        body["DurableConfig"] = durable.clone();
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction must succeed, got {} {}",
        created.status,
        text(&created)
    );
    make_activation_due(engine);
}

/// `GetFunctionConfiguration`, which is how a client polls a function it asked to delete.
async fn read_configuration(
    router: &MultiServiceRouter,
    reference: &str,
    qualifier: Option<&str>,
) -> Answer {
    let query = qualifier.map_or_else(String::new, |value| format!("?Qualifier={value}"));
    let uri = format!("{FUNCTIONS_URI}/{reference}/configuration{query}");
    json_call(router, "GET", &uri, &Value::Null).await
}

/// `PublishVersion` on `function`.
async fn publish_version(router: &MultiServiceRouter, case: &str, function: &str) {
    let answer = json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: PublishVersion must succeed, got {} {}",
        answer.status,
        text(&answer)
    );
}

/// RULE: the success status `DeleteFunction` answers with is the path the delete took — 204 for
/// a delete that is complete when the call returns, 202 for one whose teardown outlives the
/// answer — and the body carries no member either way, every member of this output being bound
/// to the status line.
#[tokio::test]
async fn delete_function_reports_the_path_the_delete_took() {
    for row in rows() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        create(
            &router,
            &engine,
            case,
            row.function,
            row.created_durable.as_ref(),
        )
        .await;

        if let Some(durable) = row.updated_durable.as_ref() {
            let updated = json_call(
                &router,
                "PUT",
                &format!("{FUNCTIONS_URI}/{}/configuration", row.function),
                &json!({ "DurableConfig": durable }),
            )
            .await;
            assert_eq!(
                updated.status,
                200,
                "case {case:?}: UpdateFunctionConfiguration must succeed, got {} {}",
                updated.status,
                text(&updated)
            );
            make_update_due(&engine);
        }
        for _ in 0..row.versions {
            publish_version(&router, case, row.function).await;
            make_update_due(&engine);
        }

        let reference = (row.reference)(row.function);
        let query = row
            .qualifier
            .map_or_else(String::new, |value| format!("?Qualifier={value}"));
        let deleted = json_call(
            &router,
            "DELETE",
            &format!("{FUNCTIONS_URI}/{reference}{query}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            deleted.status,
            row.expected,
            "case {case:?}: DeleteFunction must answer {}, got {} {}",
            row.expected,
            deleted.status,
            text(&deleted)
        );
        let reported = deleted.json();
        let members = reported.as_object().map_or(0, serde_json::Map::len);
        assert_eq!(
            members, 0,
            "case {case:?}: a successful delete reports no member of its own, got {reported}"
        );

        if let Some(version) = row.qualifier {
            let gone = read_configuration(&router, row.function, Some(version)).await;
            assert_eq!(
                gone.status,
                404,
                "case {case:?}: the deleted version must be gone, got {} {}",
                gone.status,
                text(&gone)
            );
            let survives = read_configuration(&router, row.function, None).await;
            assert_eq!(
                survives.status,
                200,
                "case {case:?}: deleting one version must leave the function, got {} {}",
                survives.status,
                text(&survives)
            );
            continue;
        }

        if row.expected == ACCEPTED {
            // The teardown the 202 reports: the function is still there, in the state a client
            // polls, until the clock makes its removal due.
            let draining = read_configuration(&router, row.function, None).await;
            assert_eq!(
                draining.status,
                200,
                "case {case:?}: an accepted delete must leave the function readable, got {} {}",
                draining.status,
                text(&draining)
            );
            assert_eq!(
                draining.string("State").as_deref(),
                Some(DELETING),
                "case {case:?}: expected State {DELETING}, got {}",
                text(&draining)
            );
            assert_eq!(
                draining.string("StateReasonCode").as_deref(),
                Some(DRAINING),
                "case {case:?}: expected StateReasonCode {DRAINING}, got {}",
                text(&draining)
            );
            make_teardown_due(&engine);
        }

        let gone = read_configuration(&router, row.function, None).await;
        assert_eq!(
            gone.status,
            404,
            "case {case:?}: the deleted function must be gone, got {} {}",
            gone.status,
            text(&gone)
        );
        for version in 1..=row.versions {
            let version_gone =
                read_configuration(&router, row.function, Some(&version.to_string())).await;
            assert_eq!(
                version_gone.status,
                404,
                "case {case:?}: version {version} must go with the function, got {} {}",
                version_gone.status,
                text(&version_gone)
            );
        }
    }
}

/// RULE, over the window the accepted delete opens: while the teardown runs the function is
/// still the account's — it is listed and read in `Deleting`, it cannot be invoked and its name
/// cannot be taken — and a repeat of the delete joins that teardown instead of restarting it;
/// once the removal falls due the function is gone and the name is free.
#[tokio::test]
async fn an_accepted_delete_drains_before_the_function_and_its_name_are_gone() {
    let case = "the draining window";
    let function = "teardown-window";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create(
        &router,
        &engine,
        case,
        function,
        Some(&json!({ "ExecutionTimeout": 60, "RetentionPeriodInDays": 1 })),
    )
    .await;

    let deleted = json_call(
        &router,
        "DELETE",
        &format!("{FUNCTIONS_URI}/{function}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        deleted.status,
        ACCEPTED,
        "case {case:?}: the delete of a durable function must be accepted with {ACCEPTED}, got \
         {} {}",
        deleted.status,
        text(&deleted)
    );

    // Read: the function reports the phase it is in, with a reason of its own.
    let draining = read_configuration(&router, function, None).await;
    assert_eq!(
        draining.string("State").as_deref(),
        Some(DELETING),
        "case {case:?}: expected State {DELETING}, got {}",
        text(&draining)
    );
    assert_eq!(
        draining.string("StateReasonCode").as_deref(),
        Some(DRAINING),
        "case {case:?}: expected StateReasonCode {DRAINING}, got {}",
        text(&draining)
    );
    assert!(
        draining
            .string("StateReason")
            .is_some_and(|reason| !reason.is_empty()),
        "case {case:?}: a function being torn down must report why, got {}",
        text(&draining)
    );

    // Listed: a client that polls the listing still finds it, in that same state.
    let listed = json_call(&router, "GET", FUNCTIONS_URI, &Value::Null).await;
    let names: Vec<String> = listed
        .json()
        .get("Functions")
        .and_then(Value::as_array)
        .map(|functions| {
            functions
                .iter()
                .filter_map(|entry| entry.get("FunctionName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        names.iter().any(|name| name == function),
        "case {case:?}: the function must still be listed while it drains, got {names:?}"
    );

    // Not invocable: the state is not `Active`, so a run of it is refused on that state.
    let invoked = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({}),
    )
    .await;
    assert_eq!(
        invoked.status,
        409,
        "case {case:?}: a function being torn down cannot be invoked, got {} {}",
        invoked.status,
        text(&invoked)
    );
    assert!(
        text(&invoked).contains(DELETING),
        "case {case:?}: the refusal must name the state the function is in, got {}",
        text(&invoked)
    );

    // Its name is not free yet.
    let retaken = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        retaken.status,
        409,
        "case {case:?}: the name of a function being torn down cannot be taken, got {} {}",
        retaken.status,
        text(&retaken)
    );

    // A repeat of the delete JOINS the teardown: it is accepted again, and the instant the
    // removal is due at is the one the first delete set — so the clock still finishes it.
    let again = json_call(
        &router,
        "DELETE",
        &format!("{FUNCTIONS_URI}/{function}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        again.status,
        ACCEPTED,
        "case {case:?}: a repeated delete must be accepted too, got {} {}",
        again.status,
        text(&again)
    );

    make_teardown_due(&engine);

    let gone = read_configuration(&router, function, None).await;
    assert_eq!(
        gone.status,
        404,
        "case {case:?}: the torn-down function must be gone, got {} {}",
        gone.status,
        text(&gone)
    );
    let listed_after = json_call(&router, "GET", FUNCTIONS_URI, &Value::Null).await;
    let names_after: Vec<String> = listed_after
        .json()
        .get("Functions")
        .and_then(Value::as_array)
        .map(|functions| {
            functions
                .iter()
                .filter_map(|entry| entry.get("FunctionName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names_after.iter().any(|name| name == function),
        "case {case:?}: the torn-down function must not be listed, got {names_after:?}"
    );
    let recreated = create_function(
        &router,
        &json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        recreated.status,
        201,
        "case {case:?}: the name must be free once the teardown finished, got {} {}",
        recreated.status,
        text(&recreated)
    );
}
