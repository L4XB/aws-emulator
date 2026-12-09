// SPDX-License-Identifier: CC0-1.0

//! Which refusal CLASS a configuration that asks DataSync to publish logs with no
//! CloudWatch log group reports.
//!
//! RULE: every client failure of this service is the one modelled `InvalidRequestException`
//! (400), whose `errorCode` and `datasyncErrorCode` members — always the same value — are
//! the only machine-readable discriminator it offers, so each cross-member rule this
//! service refuses reports its OWN class in them rather than one blanket bad-parameter
//! code. The rule that a `LogLevel` other than the `OFF` the member documents as
//! publishing nothing needs a log group in force reports `LogLevelSetWithNoLogGroup`,
//! wherever a set of effective options is resolved — at the create that configures a task,
//! at an update of one, and at the start of a run — and it is reported for that rule only:
//! a contradictory pair of sync options and an unresolvable task keep their own classes.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router. Nothing reaches into the state struct.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// The class a refusal of a configuration that publishes logs with no log group carries, in
/// both code members.
const LOG_LEVEL_SET_WITH_NO_LOG_GROUP: &str = "LogLevelSetWithNoLogGroup";

/// The class a refusal of a contradictory COMBINATION of sync options carries.
const INVALID_SYNC_OPTION: &str = "InvalidSyncOption";

/// The class a refusal naming a task the account does not hold carries.
const SYNC_SET_NOT_FOUND: &str = "SyncSetNotFound";

/// The values `Options$LogLevel` admits, from the model's `LogLevel` enum
/// [OFF, BASIC, TRANSFER]; `OFF` is the one the member documents as "No logs are
/// published", so the others are the ones that need a group.
const LOG_LEVELS: [&str; 3] = ["OFF", "BASIC", "TRANSFER"];

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// A call that must be refused with HTTP 400, the one modelled client error and `class` in
/// BOTH code members; the message is returned for the caller to judge.
async fn refused_class(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    class: &str,
    case: &str,
) -> String {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer 400, got {status} with {parsed}"
    );
    assert!(
        parsed["__type"]
            .as_str()
            .unwrap_or_default()
            .contains("InvalidRequestException"),
        "case {case:?}: expected an InvalidRequestException from {operation}, got {parsed}"
    );
    for member in ["errorCode", "datasyncErrorCode"] {
        assert_eq!(
            parsed[member].as_str(),
            Some(class),
            "case {case:?}: expected {member} {class:?} from {operation}, got {parsed}"
        );
    }
    string(&parsed, "message", case)
}

/// An Amazon S3 transfer location on `bucket`, created and returned by ARN.
async fn given_location(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateLocationS3",
        json!({
            "S3BucketArn": format!("arn:aws:s3:::{bucket}"),
            "S3Config": {
                "BucketAccessRoleArn": format!(
                    "arn:aws:iam::{account}:role/datasync-bucket-access",
                    account = engine::emulator_account_id()
                ),
            },
        }),
        case,
    )
    .await;
    string(&created, "LocationArn", case)
}

/// A task between two fresh locations carrying `members`, created and returned by ARN.
async fn given_task(
    router: &MultiServiceRouter,
    label: &str,
    members: &Value,
    case: &str,
) -> String {
    let source = given_location(router, &format!("{label}-source"), case).await;
    let destination = given_location(router, &format!("{label}-destination"), case).await;
    let mut request = json!({
        "SourceLocationArn": source,
        "DestinationLocationArn": destination,
        "Name": label,
    });
    for (member, value) in members
        .as_object()
        .expect("every case's extra members are an object")
    {
        request[member] = value.clone();
    }
    string(&ok(router, "CreateTask", request, case).await, "TaskArn", case)
}

/// The message the log-group rule is worded with, naming the level that was asked for.
fn log_level_message(level: &str) -> String {
    format!("No LogLevel may be set without a CloudWatch Log Group ARN. LogLevel was set to {level}.")
}

/// A well-formed `TaskArn` this service never minted: the modelled pattern is
/// `…:task/task-[0-9a-f]{17}`, so the id here is 17 of those characters.
fn never_minted_task() -> String {
    format!(
        "arn:aws:datasync:{SIGNED_REGION}:{account}:task/task-0123456789abcdef0",
        account = engine::emulator_account_id()
    )
}

/// RULE: the log-group dependency of `Options$LogLevel` is refused with its own class
/// (`LogLevelSetWithNoLogGroup`) in both code members, wherever a set of effective options
/// is resolved against a log group that is not in force, and the message names the level.
///
/// The rows differ along what the rule generalises over: which operation resolved the
/// options (create, update, start of a run), which publishing level of the modelled enum
/// was asked for, and whether the request that asked for logs could have named a group of
/// its own at all — a run's overrides are judged against the group its TASK holds.
#[tokio::test]
async fn the_log_group_dependency_reports_its_own_refusal_class() {
    let router = service();
    let publishing: Vec<&str> = LOG_LEVELS
        .iter()
        .copied()
        .filter(|level| *level != "OFF")
        .collect();

    // A create of a group-less task, one row per publishing level.
    for level in &publishing {
        let case = &format!("CreateTask with LogLevel {level} and no log group");
        let source = given_location(&router, &format!("create-{level}-source"), case).await;
        let destination =
            given_location(&router, &format!("create-{level}-destination"), case).await;
        let message = refused_class(
            &router,
            "CreateTask",
            json!({
                "SourceLocationArn": source,
                "DestinationLocationArn": destination,
                "Name": format!("create-{level}"),
                "Options": { "LogLevel": level },
            }),
            LOG_LEVEL_SET_WITH_NO_LOG_GROUP,
            case,
        )
        .await;
        assert_eq!(
            message,
            log_level_message(level),
            "case {case:?}: wrong refusal wording, got {message:?}"
        );
    }

    // An update of a group-less task, one row per publishing level, and a run of one whose
    // override asks for logs.
    for level in &publishing {
        let case = &format!("UpdateTask with LogLevel {level} on a group-less task");
        let task_arn = given_task(&router, &format!("update-{level}"), &json!({}), case).await;
        let message = refused_class(
            &router,
            "UpdateTask",
            json!({ "TaskArn": &task_arn, "Options": { "LogLevel": level } }),
            LOG_LEVEL_SET_WITH_NO_LOG_GROUP,
            case,
        )
        .await;
        assert_eq!(
            message,
            log_level_message(level),
            "case {case:?}: wrong refusal wording, got {message:?}"
        );

        let case = &format!("StartTaskExecution overriding LogLevel {level} on a group-less task");
        let message = refused_class(
            &router,
            "StartTaskExecution",
            json!({ "TaskArn": &task_arn, "OverrideOptions": { "LogLevel": level } }),
            LOG_LEVEL_SET_WITH_NO_LOG_GROUP,
            case,
        )
        .await;
        assert_eq!(
            message,
            log_level_message(level),
            "case {case:?}: wrong refusal wording, got {message:?}"
        );
    }

    // A run whose own options carry no level at all, started with an override that asks to
    // publish: the group in force is the one the TASK holds — here none — so the same rule
    // and the same class answer a request that names no group of its own.
    let case = "a run of a group-less task whose override asks to publish";
    let task_arn = given_task(&router, "run-group-less", &json!({}), case).await;
    let message = refused_class(
        &router,
        "StartTaskExecution",
        json!({ "TaskArn": &task_arn, "OverrideOptions": { "LogLevel": "BASIC" } }),
        LOG_LEVEL_SET_WITH_NO_LOG_GROUP,
        case,
    )
    .await;
    assert_eq!(
        message,
        log_level_message("BASIC"),
        "case {case:?}: wrong refusal wording, got {message:?}"
    );
    let listed = ok(
        &router,
        "ListTaskExecutions",
        json!({ "TaskArn": &task_arn }),
        case,
    )
    .await;
    assert_eq!(
        listed["TaskExecutions"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a refused start must leave the task with no run, got {listed}"
    );
}

/// RULE: the log-group class stands for that rule ONLY — every other cross-member rule of
/// the same operation keeps its own class in both code members, so a caller that branches
/// on the code can tell "attach a log group" apart from "these options contradict each
/// other" and from "no such task".
///
/// The rows are one request per rule, each broken on its own, plus the `OFF` level and a
/// publishing level with a group in force, which break no rule at all.
#[tokio::test]
async fn each_cross_member_rule_keeps_its_own_refusal_class() {
    let router = service();

    let case = "a group-less task asked to publish";
    let task_arn = given_task(&router, "classes", &json!({}), case).await;
    refused_class(
        &router,
        "UpdateTask",
        json!({ "TaskArn": &task_arn, "Options": { "LogLevel": "BASIC" } }),
        LOG_LEVEL_SET_WITH_NO_LOG_GROUP,
        case,
    )
    .await;

    let case = "the same task given a contradictory pair of sync options";
    refused_class(
        &router,
        "UpdateTask",
        json!({
            "TaskArn": &task_arn,
            "Options": { "TransferMode": "ALL", "PreserveDeletedFiles": "REMOVE" },
        }),
        INVALID_SYNC_OPTION,
        case,
    )
    .await;

    let case = "a task the account does not hold, asked to publish";
    refused_class(
        &router,
        "UpdateTask",
        json!({ "TaskArn": never_minted_task(), "Options": { "LogLevel": "BASIC" } }),
        SYNC_SET_NOT_FOUND,
        case,
    )
    .await;

    // The rows the rule does not refuse: the level that publishes nothing, and a
    // publishing level with the group the update brings with it.
    let case = "the level that publishes nothing needs no group";
    ok(
        &router,
        "UpdateTask",
        json!({ "TaskArn": &task_arn, "Options": { "LogLevel": "OFF" } }),
        case,
    )
    .await;

    let case = "a publishing level with the group in the same request";
    ok(
        &router,
        "UpdateTask",
        json!({
            "TaskArn": &task_arn,
            "CloudWatchLogGroupArn": format!(
                "arn:aws:logs:{SIGNED_REGION}:{account}:log-group:/aws/datasync:*",
                account = engine::emulator_account_id()
            ),
            "Options": { "LogLevel": "TRANSFER" },
        }),
        case,
    )
    .await;
    let described = ok(&router, "DescribeTask", json!({ "TaskArn": &task_arn }), case).await;
    assert_eq!(
        described["Options"]["LogLevel"].as_str(),
        Some("TRANSFER"),
        "case {case:?}: expected the accepted level to be stored, got {described}"
    );
}
