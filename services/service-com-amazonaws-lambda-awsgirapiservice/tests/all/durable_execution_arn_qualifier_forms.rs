// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the QUALIFIER a `DurableExecutionArn` carries, over every operation
//! addressed by one.
//!
//! The rule asserted here, over a table spanning the forms the member admits: **a
//! `DurableExecutionArn` whose function part carries any of the qualifier forms the member's
//! own `@pattern` admits is RESOLVED rather than refused on its form — so an identifier naming
//! a function this account does not hold is answered with the operation's modelled not-found
//! (`404 ResourceNotFoundException`, whose whole `Message` is the missing function's own
//! sentence), and a parameter violation is kept for a value that addresses no execution of this
//! endpoint at all.** The qualifier alternation is the one the model writes
//! (`smithy_query(query="shape",shape="DurableExecutionArn")`): the unpublished version's
//! label, that label's published pointer, or a run of digits spelling a version this endpoint
//! could have MINTED — so no one of them may draw a syntax refusal, and the operations differ
//! in nothing but the resource each reports; a run of digits past every version this service
//! counts in names no version of any function, so it addresses nothing and is the parameter
//! violation it is.
//!
//! The rows differ along what the rule generalises over: the qualifier FORM carried (each
//! branch of the alternation, numbers of one and of several digits, and a run of digits past
//! every version this service counts in), the widths of the execution name and id carried
//! beside it, the operation driven (every one that models the not-found, read and write
//! alike), and whether the function the identifier names is one this emulator holds. A
//! recorded case is one row.
//!
//! Every row drives a real HTTP request through the router, so what is asserted is the wire
//! behaviour — status, error code and message — rather than any handler's internals, and the
//! held execution is read back afterwards to show the refusals resolved nothing.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    ComAmazonawsLambdaAwsgirapiserviceState, DurableExecutionStart,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where `CreateFunction` and `PublishVersion` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The two modelled errors every refusal in this suite carries.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The WHOLE sentence the durable-execution API date answers for a function it cannot
/// resolve: it names the missing resource and nothing of the request.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// The WHOLE sentence this API date answers for an execution a held function does not hold: it
/// names the missing resource and nothing of the handle the caller sent
/// (`crate::state::DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE`).
const EXECUTION_DOES_NOT_EXIST: &str = "Durable Execution does not exist";

/// Every qualifier form the modelled `DurableExecutionArn` admits that names a version this
/// endpoint could have MINTED, read off the alternation in the member's own `@pattern`
/// (`smithy_query(query="shape",shape="DurableExecutionArn")`:
/// `(\$LATEST(?:\.PUBLISHED)?|[0-9]+)`) — the unpublished version's label, that label's
/// published pointer, and a run of digits spelling a number this service counts its published
/// versions in.
const QUALIFIER_FORMS: &[(&str, &str)] = &[
    ("the unpublished version's label", "$LATEST"),
    (
        "the published pointer of the unpublished version",
        "$LATEST.PUBLISHED",
    ),
    ("the first published version number", "1"),
    ("a published version number of several digits", "137"),
    ("a run of digits no version is counted from", "0"),
];

/// A run of digits the pattern admits that spells no version this service could have minted: a
/// qualifier past every number its published versions are counted in, so the handle addresses
/// nothing this endpoint could resolve.
const UNMINTABLE_QUALIFIER: &str = "18446744073709551616";

/// Every operation addressed by a `DurableExecutionArn` that models `ResourceNotFoundException`
/// (`smithy_query(query="operation",operation="GetDurableExecution,GetDurableExecutionHistory,\
/// StopDurableExecution,PauseDurableExecution,ResumeDurableExecution,DeleteDurableExecution")`),
/// so each must report a missing resource as that error rather than as a parameter value.
///
/// `CheckpointDurableExecution` and `GetDurableExecutionState` model no 404 at all and are
/// driven by the suite that covers the token they also take.
const NOT_FOUND_OPERATIONS: &[&str] = &[
    "GetDurableExecution",
    "GetDurableExecutionHistory",
    "StopDurableExecution",
    "PauseDurableExecution",
    "ResumeDurableExecution",
    "DeleteDurableExecution",
];

/// The `message` of a wire error, under either casing this model's error shapes spell it
/// (`InvalidParameterValueException$message`, `ResourceNotFoundException$Message`).
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The body of an answer, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// A `DurableExecutionArn` in a path label that is not greedy: the slashes it carries are
/// percent-encoded exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// A `DurableExecutionArn` of this endpoint's Region and account, composed exactly as the
/// member's pattern lays it out.
fn durable_arn(region: &str, function: &str, qualifier: &str, name: &str, id: &str) -> String {
    format!(
        "arn:aws:lambda:{region}:{ACCOUNT}:function:{function}:{qualifier}\
         /durable-execution/{name}/{id}"
    )
}

/// Create one function and bring it to `Active`, with `extra` members merged into the request.
async fn create_active(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    extra: Value,
) {
    let mut request = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let (Some(members), Some(extra)) = (request.as_object_mut(), extra.as_object()) {
        for (member, value) in extra {
            members.insert(member.clone(), value.clone());
        }
    }
    let created = create_function(router, &request).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        body_of(&created)
    );
    make_activation_due(engine);
}

/// Drive one durable-execution operation on `arn`, each at the method and path the model binds
/// it to.
async fn drive(router: &MultiServiceRouter, operation: &str, arn: &str) -> Answer {
    let path = in_path(arn);
    match operation {
        "GetDurableExecution" => {
            json_call(router, "GET", &format!("{DURABLE_EXECUTIONS_URI}/{path}"), &Value::Null).await
        }
        "GetDurableExecutionHistory" => json_call(
            router,
            "GET",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/history"),
            &Value::Null,
        )
        .await,
        "StopDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/stop"),
            &json!({ "ErrorType": "OperatorStop" }),
        )
        .await,
        "PauseDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/pause"),
            &json!({}),
        )
        .await,
        "ResumeDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/resume"),
            &json!({}),
        )
        .await,
        "DeleteDurableExecution" => json_call(
            router,
            "DELETE",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}"),
            &Value::Null,
        )
        .await,
        other => panic!("the suite drives no operation named {other}"),
    }
}

/// Start one durable execution of `function` under `version`, through the state the `Invoke`
/// handler registers one in, answering the ARN it is addressed by.
fn start_execution_at(
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    version: &str,
    name: &str,
) -> String {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let record = store
        .functions
        .get_mut(function)
        .unwrap_or_else(|| panic!("the store must hold the function {function}"));
    match record.start_durable_execution(name, version, b"{}", SystemTime::now()) {
        DurableExecutionStart::Started(arn) => arn,
        other => panic!("starting the execution {name} must answer its ARN, got {other:?}"),
    }
}

/// RULE: every qualifier form the modelled `DurableExecutionArn` admits is resolved rather than
/// refused on its form, so an identifier naming a function this account does not hold is the
/// modelled not-found of that FUNCTION — the same status, code and sentence for every form and
/// for every operation addressed by the member.
#[tokio::test]
async fn every_modelled_qualifier_form_resolves_to_the_absent_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    // One function this emulator DOES hold, so what the rows below report is the absence of the
    // function each names rather than an empty store.
    create_active(
        &router,
        &engine,
        "qualifier-forms-held",
        json!({ "DurableConfig": { "ExecutionTimeout": 3_600 } }),
    )
    .await;

    for (index, (form, qualifier)) in QUALIFIER_FORMS.iter().enumerate() {
        // The free parts carried beside the qualifier differ per row — the pattern bounds
        // neither by width — so no row's outcome can turn on the shape of the execution it
        // names.
        let name = format!("run-{}", "r".repeat(index + 1));
        let id = format!("{:0>width$}", index, width = index + 8);
        let arn = durable_arn(
            REGION,
            &format!("absent-function-{index}"),
            qualifier,
            &name,
            &id,
        );
        for operation in NOT_FOUND_OPERATIONS {
            let case = format!("{operation} on an ARN qualified by {form}");
            let answer = drive(&router, operation, &arn).await;
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: expected 404, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                answer.error_code().contains(RESOURCE_NOT_FOUND),
                "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {:?}",
                answer.error_code()
            );
            let reported = message(&answer);
            assert_eq!(
                reported, FUNCTION_NOT_FOUND,
                "case {case:?}: expected {FUNCTION_NOT_FOUND:?}, got {reported:?}"
            );
        }
    }

    // …and a run of digits the pattern admits that spells no version this endpoint could have
    // MINTED addresses nothing at all, so it is the parameter violation it is rather than the
    // not-found of a function.
    let unmintable = durable_arn(
        REGION,
        "absent-function-unmintable",
        UNMINTABLE_QUALIFIER,
        "run-unmintable",
        "0123456789abcdef0123456789abcdef",
    );
    for operation in NOT_FOUND_OPERATIONS {
        let case = format!("{operation} on an ARN qualified by a version no mint counts to");
        let answer = drive(&router, operation, &unmintable).await;
        assert_eq!(
            (answer.status, answer.error_code().contains(INVALID_PARAMETER)),
            (400, true),
            "case {case:?}: expected 400 {INVALID_PARAMETER}, got {} {}",
            answer.status,
            body_of(&answer)
        );
        let reported = message(&answer);
        let expected = format!("Invalid durable execution arn: '{unmintable}'");
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the unreadable identifier's own refusal, got {reported:?}"
        );
    }
}

/// RULE (the other side of the same reading): a qualified identifier of a function this
/// emulator HOLDS resolves to the execution it addresses — whether the qualifier is the
/// unpublished version's label or a published version number — and only an execution that
/// function does not hold is the not-found of the EXECUTION rather than of the function.
#[tokio::test]
async fn a_qualified_identifier_of_a_held_function_resolves_to_its_execution() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "qualifier-forms-resolved";
    create_active(
        &router,
        &engine,
        function,
        json!({ "DurableConfig": { "ExecutionTimeout": 3_600 } }),
    )
    .await;
    let published = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "PublishVersion must answer 201, got {} {}",
        published.status,
        body_of(&published)
    );
    let version = published
        .string("Version")
        .expect("PublishVersion must report the version it published");
    make_activation_due(&engine);

    // One execution under each qualifier form a RUNNING execution can be addressed by: the
    // unpublished version's own label, and the version just published.
    for (case, qualifier) in [
        ("the unpublished version's label", "$LATEST".to_string()),
        ("the published version number", version.clone()),
    ] {
        let name = format!("live-{}", qualifier.replace(['$', '.'], "-"));
        let handle = start_execution_at(&engine, function, &qualifier, &name);
        assert!(
            handle.contains(&format!(":{qualifier}/durable-execution/")),
            "case {case:?}: the handle must carry the qualifier it was started under, \
             got {handle:?}"
        );

        let read = drive(&router, "GetDurableExecution", &handle).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected 200, got {} {}",
            read.status,
            body_of(&read)
        );
        assert_eq!(
            (read.string("DurableExecutionArn"), read.string("Version")),
            (Some(handle.clone()), Some(qualifier.clone())),
            "case {case:?}: expected the stored handle and version, got {}",
            body_of(&read)
        );
        let history = drive(&router, "GetDurableExecutionHistory", &handle).await;
        assert_eq!(
            history.status,
            200,
            "case {case:?}: the history of a resolvable handle must be served, got {} {}",
            history.status,
            body_of(&history)
        );

        // The same function at the same qualifier, under an execution name nothing started:
        // the function resolves, so what is missing is the EXECUTION and the refusal names that
        // resource and nothing of the request.
        let absent = durable_arn(REGION, function, &qualifier, "no-such-run", "0f1e2d3c");
        let answer = drive(&router, "GetDurableExecution", &absent).await;
        let reported = message(&answer);
        let expected = String::from(EXECUTION_DOES_NOT_EXIST);
        assert_eq!(
            (answer.status, reported.as_str()),
            (404, expected.as_str()),
            "case {case:?}: an absent execution of a held function must name the execution, \
             got {} {}",
            answer.status,
            body_of(&answer)
        );
        assert!(
            answer.error_code().contains(RESOURCE_NOT_FOUND),
            "case {case:?}: expected {RESOURCE_NOT_FOUND}, got {:?}",
            answer.error_code()
        );

        // Nothing above moved the execution the rows were derived from.
        let still = drive(&router, "GetDurableExecution", &handle).await;
        assert_eq!(
            (still.status, still.string("Status")),
            (200, Some("RUNNING".to_string())),
            "case {case:?}: the live execution must still be running, got {} {}",
            still.status,
            body_of(&still)
        );
    }
}

/// RULE (what a parameter violation IS kept for): the 400 belongs to a value that addresses no
/// execution of this endpoint — an ARN of another Region — and it is drawn by that value
/// whatever qualifier form it carries, so no qualifier the member admits is ever the thing
/// refused.
#[tokio::test]
async fn an_identifier_of_another_region_is_the_parameter_violation_whatever_it_is_qualified_by() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "qualifier-forms-foreign";
    create_active(
        &router,
        &engine,
        function,
        json!({ "DurableConfig": { "ExecutionTimeout": 3_600 } }),
    )
    .await;

    // A Region this endpoint does not serve, spelled the way the member's pattern admits.
    let foreign = if REGION == "us-west-2" {
        "us-east-1"
    } else {
        "us-west-2"
    };
    for (form, qualifier) in QUALIFIER_FORMS {
        let arn = durable_arn(foreign, function, qualifier, "foreign-run", "1a2b3c4d");
        for operation in NOT_FOUND_OPERATIONS {
            let case = format!("{operation} on another Region's ARN qualified by {form}");
            let answer = drive(&router, operation, &arn).await;
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected 400, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                answer.error_code().contains(INVALID_PARAMETER),
                "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                answer.error_code()
            );
            let expected = String::from("Invalid Durable Execution ARN");
            let reported = message(&answer);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
