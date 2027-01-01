// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Timeout` ceiling a function's PLACEMENT carries.
//!
//! The RULE pinned here: **the longest `Timeout` a function may be configured with depends on
//! the compute it runs on — a function carrying a `CapacityProviderConfig` reaches the 5,400
//! seconds the member documents for Lambda Managed Instances, which is also the maximum its
//! `@range(min: 1, max: 5400)` admits, while every other function is held to the 1,800 seconds
//! the same member documents as "the maximum allowed value", and a value past the
//! ceiling that APPLIES is refused with the 400 naming the member and that ceiling, before
//! anything is stored. The delete of a function whose execution environments live on a capacity
//! provider's instances is only ACCEPTED, because releasing them outlives the answer.**
//!
//! Why it matters to a client: a deployment AWS accepts — a long-running function, and a
//! Lambda-managed-instances function running for up to ninety minutes — must be creatable here,
//! and a client told a ceiling that is not AWS's lowers its timeout to a value AWS never asked
//! it to.
//!
//! The rows span what the rule generalises over: the PLACEMENT (a function Lambda places
//! itself and one on a capacity provider's managed instances), the VALUE against the ceiling
//! that placement carries (the modelled floor, a mid-range value, a quarter of an hour and one
//! second past it, one second below the ceiling, the ceiling itself, one second past it, and
//! the maximum the model's own range admits), and the OPERATION that
//! judges it (`CreateFunction`, and `UpdateFunctionConfiguration` on a function whose
//! placement is already stored). Every accepted row is read back through the real
//! `GetFunctionConfiguration`, so a value that was answered but never stored fails here, and
//! every refused row is read back too, so a refusal that stored something fails as well. One
//! suite walks the whole LIFECYCLE of a function inside the ceiling — create, the poll to
//! `Active`, the delete — because a ceiling set too low refuses the create and leaves every
//! later call of that scenario with no function to work on.
//!
//! Nothing here waits: the clock-owed `Pending` -> `Active`, `InProgress` -> `Successful` and
//! teardown moves are brought forward on the stored record, the way
//! `function_lifecycle::make_activation_due` brings the activation forward.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    timeout_over_ceiling_sentence, zip_file, Answer, ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound
/// (`smithy_query(query="operation", operation="CreateCapacityProvider")`).
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// The documented ceiling on the `Timeout` of a function Lambda places itself, in seconds
/// (`smithy_query(query="doc", shape="CreateFunctionRequest", member="Timeout")`: "The default
/// is 3 seconds, and the maximum allowed value is 1,800 seconds").
const STANDARD_CEILING: i64 = 1800;

/// The documented ceiling on the `Timeout` of a function using Lambda Managed Instances, in
/// seconds, which is also the maximum the member's `@range(min: 1, max: 5400)` admits
/// (`smithy_query(query="doc", shape="CreateFunctionRequest", member="Timeout")`: "For
/// functions using Lambda Managed Instances […] a maximum allowed value of 5,400 seconds (90
/// minutes)").
const MANAGED_CEILING: i64 = 5400;

/// The error a value outside the bound its member admits is refused with, the same one the
/// framework's own constraint walk answers.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A well-formed capacity-provider operator role ARN, for the provider the managed rows run on.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The `StateReason` a function placed on a capacity provider's managed instances reports while
/// an accepted delete releases the execution environments it holds on that provider's compute.
///
/// EMULATOR-CHOSEN fixed text, in the form of the reasons beside it: no recording of this
/// service carries the sentence AWS words this phase with, and the model's `StateReasonCode`
/// enum declares no value for it either — so the function reports the PHASE it is in and no
/// code at all, rather than a code naming work it is not doing.
const RELEASING_REASON: &str = "The function's execution environments are being released.";

/// The provider the managed rows name.
const PROVIDER: &str = "timeout-fleet";

/// The ARN a capacity provider of `name` carries, as the model's `CapacityProviderArn`
/// pattern spells it (`smithy_query(query="shape", shape="CapacityProviderArn")`).
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// The `CapacityProviderConfig` a function on managed instances carries: the structure's one
/// required `LambdaManagedInstancesCapacityProviderConfig`, whose `CapacityProviderArn` is
/// required as well (`smithy_query(query="shape", shape="CapacityProviderConfig")`).
fn capacity_provider_config(name: &str) -> Value {
    json!({
        "LambdaManagedInstancesCapacityProviderConfig": {
            "CapacityProviderArn": provider_arn(name),
            "PerExecutionEnvironmentMaxConcurrency": 16,
            "ExecutionEnvironmentMemoryGiBPerVCpu": 2.0,
        },
    })
}

/// The sentence the service answers a `Timeout` past the ceiling that applies with: the
/// rejected value, the member path and that ceiling, from the shared harness so every suite
/// that drives one past a ceiling reads the same sentence back.
fn refusal(value: i64, ceiling: i64) -> String {
    timeout_over_ceiling_sentence(value, ceiling)
}

/// `CreateCapacityProvider`, stating the required configuration alone.
async fn create_provider(router: &MultiServiceRouter, case: &str, name: &str) {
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
        "case {case:?}: CreateCapacityProvider must answer 202, got {} {}",
        created.status,
        text(&created)
    );
}

/// `GetFunctionConfiguration` on a function's unpublished configuration.
async fn get_configuration(router: &MultiServiceRouter, reference: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{reference}/configuration"),
        &Value::Null,
    )
    .await
}

/// `UpdateFunctionConfiguration` on a function's unpublished configuration.
async fn update_configuration(
    router: &MultiServiceRouter,
    reference: &str,
    patch: &Value,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{reference}/configuration"),
        patch,
    )
    .await
}

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The request body of a `python3.13` Zip create, carrying `timeout` and the placement
/// `provider` names when it names one.
fn create_body(name: &str, timeout: i64, provider: Option<&str>) -> Value {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "index.handler",
        "Timeout": timeout,
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(provider) = provider {
        body["CapacityProviderConfig"] = capacity_provider_config(provider);
    }
    body
}

/// Assert that `answer` is the 400 the constraint channel answers, carrying exactly
/// `sentence`.
fn assert_refused(case: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400, got {} {}",
        answer.status,
        text(answer)
    );
    assert!(
        answer.error_code().contains(VALIDATION_EXCEPTION),
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?} in {}",
        answer.error_code(),
        text(answer)
    );
    let message = answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_default();
    assert_eq!(
        message, sentence,
        "case {case:?}: expected the message {sentence:?}, got {message:?}"
    );
}

/// One row: the placement, the `Timeout` asked for, and the ceiling that applies to it.
struct Row {
    case: &'static str,
    function: &'static str,
    /// The capacity provider the function runs on, and `None` for one Lambda places itself.
    provider: Option<&'static str>,
    timeout: i64,
    /// `None` when the service must accept the row; otherwise the ceiling its refusal names.
    refused_against: Option<i64>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the modelled floor on Lambda's own compute",
            function: "standard-floor",
            provider: None,
            timeout: 1,
            refused_against: None,
        },
        Row {
            case: "a mid-range timeout on Lambda's own compute",
            function: "standard-mid-range",
            provider: None,
            timeout: 300,
            refused_against: None,
        },
        Row {
            case: "a quarter of an hour on Lambda's own compute",
            function: "standard-quarter-hour",
            provider: None,
            timeout: 900,
            refused_against: None,
        },
        Row {
            case: "a timeout past a quarter of an hour on Lambda's own compute",
            function: "standard-past-a-quarter-hour",
            provider: None,
            timeout: 901,
            refused_against: None,
        },
        Row {
            case: "one second below the ceiling on Lambda's own compute",
            function: "standard-below-ceiling",
            provider: None,
            timeout: STANDARD_CEILING - 1,
            refused_against: None,
        },
        Row {
            case: "the documented ceiling on Lambda's own compute",
            function: "standard-ceiling",
            provider: None,
            timeout: STANDARD_CEILING,
            refused_against: None,
        },
        Row {
            case: "one second past the ceiling on Lambda's own compute",
            function: "standard-past-ceiling",
            provider: None,
            timeout: STANDARD_CEILING + 1,
            refused_against: Some(STANDARD_CEILING),
        },
        Row {
            case: "well past the ceiling on Lambda's own compute",
            function: "standard-well-past-ceiling",
            provider: None,
            timeout: 3600,
            refused_against: Some(STANDARD_CEILING),
        },
        Row {
            case: "the modelled maximum on Lambda's own compute",
            function: "standard-modelled-maximum",
            provider: None,
            timeout: MANAGED_CEILING,
            refused_against: Some(STANDARD_CEILING),
        },
        Row {
            case: "the modelled floor on managed instances",
            function: "managed-floor",
            provider: Some(PROVIDER),
            timeout: 1,
            refused_against: None,
        },
        Row {
            case: "the standard ceiling on managed instances",
            function: "managed-standard-ceiling",
            provider: Some(PROVIDER),
            timeout: STANDARD_CEILING,
            refused_against: None,
        },
        Row {
            case: "one second past the standard ceiling on managed instances",
            function: "managed-past-standard-ceiling",
            provider: Some(PROVIDER),
            timeout: STANDARD_CEILING + 1,
            refused_against: None,
        },
        Row {
            case: "the documented ceiling on managed instances",
            function: "managed-ceiling",
            provider: Some(PROVIDER),
            timeout: MANAGED_CEILING,
            refused_against: None,
        },
    ]
}

/// RULE: `CreateFunction` admits a `Timeout` up to the ceiling the function's PLACEMENT
/// carries, stores it, and refuses a larger one with the 400 naming the member and that
/// ceiling without creating anything.
#[tokio::test]
async fn create_function_admits_the_timeout_its_placement_allows() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_provider(&router, "the shared provider", PROVIDER).await;

    for row in rows() {
        let case = row.case;
        let body = create_body(row.function, row.timeout, row.provider);
        let answer = create_function(&router, &body).await;

        match row.refused_against {
            None => {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: Timeout {} is inside the ceiling its placement carries, \
                     expected 201, got {} {}",
                    row.timeout,
                    answer.status,
                    text(&answer)
                );
                assert_eq!(
                    answer.json()["Timeout"],
                    json!(row.timeout),
                    "case {case:?}: expected Timeout {} in the answer, got {}",
                    row.timeout,
                    text(&answer)
                );
                // What it stored is what a later read reports, placement included.
                let read = get_configuration(&router, row.function).await;
                assert_eq!(
                    read.status,
                    200,
                    "case {case:?}: expected 200 from GetFunctionConfiguration, got {} {}",
                    read.status,
                    text(&read)
                );
                assert_eq!(
                    read.json()["Timeout"],
                    json!(row.timeout),
                    "case {case:?}: expected Timeout {} to be stored, got {}",
                    row.timeout,
                    text(&read)
                );
                let expected_placement = row.provider.map_or(Value::Null, capacity_provider_config);
                assert_eq!(
                    read.json()["CapacityProviderConfig"],
                    expected_placement,
                    "case {case:?}: expected the placement {expected_placement} to be stored, \
                     got {}",
                    text(&read)
                );
            }
            Some(ceiling) => {
                assert_refused(case, &answer, &refusal(row.timeout, ceiling));
                let read = get_configuration(&router, row.function).await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: a refused CreateFunction must store nothing, got {} {}",
                    read.status,
                    text(&read)
                );
            }
        }
    }
}

/// RULE, end to end at the ceiling: a `Timeout` the member documents as allowed is SERVED, so
/// the whole lifecycle of such a function works — the create answers 201 with that `Timeout`
/// echoed and the function `Pending` while Lambda provisions it, the configuration poll a
/// client then makes reaches `Active`, and the teardown of a function Lambda places itself is
/// finished when its call returns (204), with nothing readable afterwards.
///
/// The rows differ along the `Timeout` the function is created with: a quarter of an hour, one
/// second past it, and the documented ceiling itself — every one of which a client may deploy.
#[tokio::test]
async fn a_function_inside_the_documented_ceiling_is_created_activated_and_deleted() {
    for (case, function, timeout) in [
        ("a quarter of an hour", "lifecycle-quarter-hour", 900),
        ("one second past a quarter of an hour", "lifecycle-past-quarter-hour", 901),
        ("the documented ceiling", "lifecycle-ceiling", STANDARD_CEILING),
    ] {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);

        let created = create_function(&router, &create_body(function, timeout, None)).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: Timeout {timeout} is inside the documented ceiling, expected 201, \
             got {} {}",
            created.status,
            text(&created)
        );
        assert_eq!(
            created.json()["Timeout"],
            json!(timeout),
            "case {case:?}: expected Timeout {timeout} echoed, got {}",
            text(&created)
        );
        assert_eq!(
            (
                created.string("State"),
                created.string("StateReasonCode"),
                created.string("StateReason"),
            ),
            (
                Some("Pending".to_string()),
                Some("Creating".to_string()),
                Some("The function is being created.".to_string()),
            ),
            "case {case:?}: expected a freshly created function to be Pending while it is \
             provisioned, got {}",
            text(&created)
        );

        // The poll a client makes while the function is provisioned. The clock-owed
        // `Pending` -> `Active` move is brought forward on the stored record rather than
        // waited for.
        let pending = get_configuration(&router, function).await;
        assert_eq!(
            (pending.status, pending.string("State")),
            (200, Some("Pending".to_string())),
            "case {case:?}: expected 200 Pending before the activation is due, got {} {}",
            pending.status,
            text(&pending)
        );
        make_activation_due(&engine);
        let active = get_configuration(&router, function).await;
        assert_eq!(
            (
                active.status,
                active.string("State"),
                active.string("LastUpdateStatus"),
                active.json()["Timeout"].as_i64(),
            ),
            (
                200,
                Some("Active".to_string()),
                Some("Successful".to_string()),
                Some(timeout),
            ),
            "case {case:?}: expected the poll to reach Active with Timeout {timeout}, got {} {}",
            active.status,
            text(&active)
        );

        // The teardown of a function Lambda places itself is finished when the call returns.
        let deleted = json_call(
            &router,
            "DELETE",
            &format!("{FUNCTIONS_URI}/{function}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            deleted.status,
            204,
            "case {case:?}: DeleteFunction must answer 204, got {} {}",
            deleted.status,
            text(&deleted)
        );
        let reported = deleted.json();
        let members = reported.as_object().map_or(0, serde_json::Map::len);
        assert_eq!(
            members, 0,
            "case {case:?}: a successful delete reports no member of its own, got {reported}"
        );
        let gone = get_configuration(&router, function).await;
        assert_eq!(
            gone.status,
            404,
            "case {case:?}: the deleted function must be gone, got {} {}",
            gone.status,
            text(&gone)
        );
    }
}

/// RULE, on the UPDATE: the ceiling judged is the one the configuration the update would
/// leave carries — so a function already placed on a capacity provider's managed instances
/// takes a `Timeout` past the standard ceiling even when the request restates no placement of
/// its own, and one Lambda places itself is refused against the standard ceiling.
#[tokio::test]
async fn update_function_configuration_admits_the_timeout_the_stored_placement_allows() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_provider(&router, "the shared provider", PROVIDER).await;

    // (case, the function, the placement it was created with, the Timeout the update asks
    // for, the ceiling its refusal must name)
    type UpdateRow = (&'static str, &'static str, Option<&'static str>, i64, Option<i64>);
    let rows: Vec<UpdateRow> = vec![
        (
            "a managed-instances function raised to the managed ceiling",
            "update-managed-ceiling",
            Some(PROVIDER),
            MANAGED_CEILING,
            None,
        ),
        (
            "a managed-instances function raised past the standard ceiling",
            "update-managed-past-standard",
            Some(PROVIDER),
            STANDARD_CEILING + 1,
            None,
        ),
        (
            "a function on Lambda's own compute raised to the standard ceiling",
            "update-standard-ceiling",
            None,
            STANDARD_CEILING,
            None,
        ),
        (
            "a function on Lambda's own compute raised one second past it",
            "update-standard-past-ceiling",
            None,
            STANDARD_CEILING + 1,
            Some(STANDARD_CEILING),
        ),
        (
            "a function on Lambda's own compute raised to the modelled maximum",
            "update-standard-modelled-maximum",
            None,
            MANAGED_CEILING,
            Some(STANDARD_CEILING),
        ),
    ];

    for (case, function, provider, timeout, refused_against) in rows {
        let created = create_function(&router, &create_body(function, 60, provider)).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: CreateFunction must answer 201, got {} {}",
            created.status,
            text(&created)
        );
        // "During this time, you can't invoke or modify the function" — the function is
        // brought to its settled state first, so no row is answered the creation conflict.
        make_activation_due(&engine);

        // The update states the Timeout ALONE: the placement it is judged against is the one
        // the function already carries.
        let answer = update_configuration(&router, function, &json!({ "Timeout": timeout })).await;

        match refused_against {
            None => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: expected 200, got {} {}",
                    answer.status,
                    text(&answer)
                );
                make_update_due(&engine);
                let read = get_configuration(&router, function).await;
                assert_eq!(
                    read.json()["Timeout"],
                    json!(timeout),
                    "case {case:?}: expected Timeout {timeout} to be stored, got {}",
                    text(&read)
                );
            }
            Some(ceiling) => {
                assert_refused(case, &answer, &refusal(timeout, ceiling));
                let read = get_configuration(&router, function).await;
                assert_eq!(
                    read.json()["Timeout"],
                    json!(60),
                    "case {case:?}: a refused update must leave the created Timeout, got {}",
                    text(&read)
                );
            }
        }
    }
}

/// Move every accepted delete's REMOVAL instant into the past, so the next read materialises
/// the removal the clock owes. This is what waiting the teardown out would do, without
/// waiting.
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

/// RULE: `DeleteFunction` reports the path the delete took — the delete of a function whose
/// execution environments live on a capacity provider's instances is only ACCEPTED (202),
/// because releasing them outlives the answer, while the delete of a function Lambda places
/// itself is finished when the call returns (204).
#[tokio::test]
async fn deleting_a_function_reports_whether_its_placement_outlives_the_answer() {
    // (case, the function, its placement, the status its delete must answer)
    let rows: Vec<(&str, &str, Option<&str>, u16)> = vec![
        (
            "a function on a capacity provider's managed instances",
            "delete-managed",
            Some(PROVIDER),
            202,
        ),
        (
            "a function Lambda places itself",
            "delete-standard",
            None,
            204,
        ),
    ];

    for (case, function, provider, expected) in rows {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        create_provider(&router, case, PROVIDER).await;
        let created = create_function(&router, &create_body(function, 60, provider)).await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: CreateFunction must answer 201, got {} {}",
            created.status,
            text(&created)
        );
        make_activation_due(&engine);

        let deleted = json_call(
            &router,
            "DELETE",
            &format!("{FUNCTIONS_URI}/{function}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            deleted.status, expected,
            "case {case:?}: DeleteFunction must answer {expected}, got {} {}",
            deleted.status,
            text(&deleted)
        );

        if expected == 202 {
            // The teardown the 202 reports: the function is still there, in the state a
            // client polls, until the clock makes its removal due.
            let releasing = get_configuration(&router, function).await;
            assert_eq!(
                releasing.status,
                200,
                "case {case:?}: an accepted delete must leave the function readable, got {} {}",
                releasing.status,
                text(&releasing)
            );
            assert_eq!(
                releasing.string("State").as_deref(),
                Some("Deleting"),
                "case {case:?}: expected State Deleting, got {}",
                text(&releasing)
            );
            assert_eq!(
                releasing.string("StateReason").as_deref(),
                Some(RELEASING_REASON),
                "case {case:?}: expected the phase to be reported as {RELEASING_REASON:?}, got {}",
                text(&releasing)
            );
            // And no `StateReasonCode` at all: the model's enum
            // (`smithy_query(query="shape", shape="StateReasonCode")`) declares a value for
            // draining a function's durable executions and none for releasing the environments
            // held on a capacity provider's instances, so a code here could only name work this
            // teardown is not doing.
            assert_eq!(
                releasing.string("StateReasonCode"),
                None,
                "case {case:?}: expected no StateReasonCode for a phase the enum carries no \
                 value for, got {}",
                text(&releasing)
            );
            make_teardown_due(&engine);
        }

        let gone = get_configuration(&router, function).await;
        assert_eq!(
            gone.status,
            404,
            "case {case:?}: the deleted function must be gone, got {} {}",
            gone.status,
            text(&gone)
        );
    }
}
