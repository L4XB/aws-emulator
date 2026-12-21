// SPDX-License-Identifier: CC0-1.0

//! The DIFFERENTIAL a client observes between the two forms of ONE Secrets Manager reference,
//! carried by the SAME container: a bare secret ARN beside the same ARN with a JSON-key
//! selector written after it. Driven end to end over the wire with AWS Secrets Manager and
//! CloudWatch Logs mounted beside Amazon ECS on ONE shared engine — the document is stored
//! through the owning service's own API, and what the container really saw is read back out of
//! the stream its own log configuration names.
//!
//! RULE: a container definition's `secrets` entries are stored as written and are resolved
//! INDEPENDENTLY of one another before the container exists — `ContainerDefinition$secrets`,
//! "the secrets to pass to the container", each a `Secret { name, valueFrom }` where
//! `valueFrom` is "the secret to expose to the container … the full ARN of the Secrets Manager
//! secret", and "you can also specify a specific JSON key within the secret". So, for one
//! secret holding one document:
//!
//! * every entry's `name` and `valueFrom` come back from `DescribeTaskDefinition` exactly as
//!   registered, whatever selector the reference carries — the stored revision is the
//!   reference, not a normalisation of it;
//! * the entry naming the secret ALONE exposes the whole document, and the entry whose
//!   selector names one key of it exposes only the value that key states, so the two entries
//!   of one container hold different values of the same secret at once;
//! * a task whose references all resolve RUNS and SETTLES: its program is given both values,
//!   writes them to the `awslogs` stream its configuration names, and the task reaches the
//!   terminal `STOPPED` status with `Task$stopCode` `EssentialContainerExited` and its
//!   container's `exitCode`, which is what a client waiting for a task to stop returns on;
//! * a task ONE of whose entries selects a key the document does not state launches nothing,
//!   however many of its other entries resolve: it reaches `STOPPED` with `Task$stopCode`
//!   `TaskFailedToStart`, carries no `startedAt`, its container reports no `exitCode` — nothing
//!   ran to produce one — and the log group its configuration names holds no stream for it;
//! * a selector over a value that is no document of KEYS at all — text that is no JSON, or JSON
//!   that is not an object — takes that same stop, worded for the value no key could be read
//!   out of rather than for a key the document failed to state: there is no key in such a value
//!   for any selector to name;
//! * and the ordering both halves rest on: the task's own start WAITS for that retrieval to
//!   answer, so a refusal that answers after the instant the start was owed at still stops the
//!   task as one that never ran, rather than reaching a task already reported `RUNNING`.
//!
//! The resolving rows differ along what the rule generalises over: WHICH key of the document is
//! selected (the first, the last, the only one), the FORM of the selector (both version
//! positions written empty, none written at all, the staging label of the current version
//! written out), the TYPE of the value it names (text, a number, the empty string), the FORM of
//! the key's own name (one word, a name written with a dot), and the LENGTH of that value
//! against the whole document's — which is the differential itself, read out of the container's
//! own report of both lengths. The refused rows differ along WHY the document states no such
//! key: a name differing from a stated one only in letter case, a name stated only inside
//! another key's nested object, and a name absent from a document stating several others; and,
//! in the second refused table, along WHAT the retrieved value is when it states no key for any
//! selector to name — text that is no JSON at all, a JSON array, a bare JSON string, a JSON
//! number.
//!
//! Nothing asserts on how long anything took, and every clock-owed move is POLLED for until it
//! holds. The one row that reaches into the store does so to put a launch back where it sits
//! between the call that starts its retrieval and the answer — the state the ordering rule is
//! about, which in this process is gone again in microseconds — and reads every verdict back
//! through the API like every other row.
//!
//! This suite is where the whole differential is read: it replaces the router-side suite that
//! read it with ECS, Secrets Manager and CloudWatch Logs mounted together, because those same
//! services are mounted here, beside the crate that owns the behaviour.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    assert_absent, awsvpc_network_configuration, container_of, create_cluster, list, logs, ok,
    poll_until, present_count, seed_awsvpc_subnets, string, ACCOUNT, AWSVPC_START, POLL_INTERVAL,
    SIGNED_REGION,
};

/// The log group every container of this suite delivers to, created through CloudWatch Logs'
/// own API before any task is launched.
const LOG_GROUP: &str = "/emulator/ecs/secret-selector";

/// The `awslogs-stream-prefix` every revision below configures, and so the first segment of
/// every stream name its container delivers to.
const STREAM_PREFIX: &str = "ecs";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The environment variable the entry naming the secret ALONE exposes its value under.
const WHOLE: &str = "WHOLE";

/// The environment variable the entry whose selector names ONE key exposes its value under.
const JUST_KEY: &str = "JUST_KEY";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task whose essential container RAN and exited
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated).
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class the agent's account of an execution resource it could not retrieve opens with,
/// spelled out here rather than imported so a wrong wording in the implementation cannot make
/// this suite pass.
const RESOURCE_INITIALIZATION_ERROR: &str = "ResourceInitializationError:";

/// The program EVERY container of this suite runs: one line reporting what each of the two
/// entries exposed and how many characters each value has — the two lengths a client compares
/// to see that the selector narrowed the reference.
const PROGRAM: &str = "echo \"just_key=[$JUST_KEY] just_key_len=${#JUST_KEY} \
                       whole=[$WHOLE] whole_len=${#WHOLE}\"";

/// A router carrying Amazon ECS, AWS Secrets Manager — which holds the document both references
/// name — and CloudWatch Logs, which the container's output is delivered to, over ONE shared
/// engine.
///
/// No IAM store is mounted: WHICH role may retrieve a secret is the subject of
/// `container_secret_injection`, and an account whose IAM holds no record for the role these
/// revisions name shows nothing about that role — which is what leaves every row here turning
/// on the form of its own reference and on nothing else.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // A Fargate task is allocated its own elastic network interface in a subnet of the account,
    // so the placements below resolve against Amazon VPC's records.
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// One Secrets Manager call that must succeed, the way a client makes it: the target prefix and
/// the credential scope are what pick the service out of the router.
async fn secrets_manager(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("secretsmanager.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("secretsmanager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /secretsmanager/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected Secrets Manager {operation} to answer 200, got {status} with \
         {parsed}"
    );
    parsed
}

/// Create the secret `name` holding `document` through Secrets Manager's OWN API, and answer the
/// ARN it allocated — the ARN both `valueFrom` references name it by.
async fn create_secret(
    router: &MultiServiceRouter,
    name: &str,
    document: &str,
    case: &str,
) -> String {
    // A write that stores a value creates a version the caller names, and the modelled
    // `ClientRequestToken` is at least 32 characters long.
    let mut token = format!("{name}-version-");
    while token.len() < 32 {
        token.push('0');
    }
    let created = secrets_manager(
        router,
        "CreateSecret",
        json!({ "Name": name, "SecretString": document, "ClientRequestToken": token }),
        case,
    )
    .await;
    string(&created, "ARN", case)
}

/// Create the log group every container of this suite delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, body) = logs(router, "CreateLogGroup", json!({ "logGroupName": LOG_GROUP })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
}

/// The task execution role every revision below declares. A Fargate revision whose container
/// configures the `awslogs` driver has to name one, and this account's IAM holds no record for
/// THIS one.
fn execution_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/secret-selector-exec")
}

/// The two `secrets` entries one container of this suite takes: the whole document, and the one
/// key `selector` names out of it.
fn secret_entries(secret_arn: &str, selector: &str) -> Value {
    json!([
        { "name": WHOLE, "valueFrom": secret_arn },
        { "name": JUST_KEY, "valueFrom": format!("{secret_arn}{selector}") },
    ])
}

/// Register one Fargate revision of `family` whose single container takes `entries` and reports
/// what it was given, and answer the `secrets` list `DescribeTaskDefinition` reports for it.
async fn register_and_read_back(
    router: &MultiServiceRouter,
    family: &str,
    entries: &Value,
    case: &str,
) -> Value {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": execution_role_arn(),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["sh", "-c", PROGRAM],
                "secrets": entries,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": SIGNED_REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    let containers = list(&described["taskDefinition"], "containerDefinitions", case);
    let container = containers.into_iter().next().unwrap_or_else(|| {
        panic!("case {case:?}: expected the revision's one container, got {described}")
    });
    container["secrets"].clone()
}

/// Launch one standalone Fargate task of `family` in `cluster` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, cluster: &str, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": cluster,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {body}"
    );
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, cluster: &str, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// That same task once it has SETTLED, looked for until it has: where a task is left is the
/// clock's, so this waits for the terminal status rather than for a span.
async fn settled_task(
    router: &MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        &format!("the task to reach {STOPPED}"),
        || describe(router, cluster, task_arn, case),
        |task| task["lastStatus"] == json!(STOPPED),
    )
    .await
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming the driver's own `awslogs-stream-prefix`
/// documentation states. Spelled out here rather than imported.
fn stream_of(task_arn: &str) -> String {
    format!(
        "{STREAM_PREFIX}/{CONTAINER}/{}",
        task_arn.rsplit('/').next().unwrap_or_default()
    )
}

/// The messages one task's stream holds, oldest first — none for a stream nothing has been
/// delivered to, which a read of an unknown stream answers as well.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream_of(task_arn),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The messages a read of the whole GROUP finds for one task's stream — the read a client makes
/// when it holds the group and the task rather than the stream's own name.
async fn filtered(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "FilterLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamNames": [stream_of(task_arn)],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected FilterLogEvents to answer 200, got {status} with {body}"
    );
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The streams the log group holds for one task's container — none for a task whose container
/// never started.
async fn streams_of(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "DescribeLogStreams",
        json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": stream_of(task_arn) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeLogStreams to answer 200, got {status} with {body}"
    );
    body["logStreams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the resolving table: the document the secret holds, the selector the `JUST_KEY`
/// entry writes after the ARN, and the value that selector names.
struct Row {
    case: &'static str,
    /// The document, as `CreateSecret` stored it.
    document: &'static str,
    /// What is written after the secret's ARN: the JSON key and the version positions.
    selector: &'static str,
    /// The value the container's process is given under [`JUST_KEY`].
    selected: &'static str,
}

const RESOLVING: &[Row] = &[
    Row {
        case: "the last key of a two-key document, both version positions written empty",
        document: "{\"USERNAME\":\"admin\",\"PASSWORD\":\"only-this\"}",
        selector: ":PASSWORD::",
        selected: "only-this",
    },
    Row {
        case: "the first key of the same document, no version positions written at all",
        document: "{\"USERNAME\":\"admin\",\"PASSWORD\":\"only-this\"}",
        selector: ":USERNAME",
        selected: "admin",
    },
    Row {
        case: "the only key of the document, beside the staging label of the current version",
        document: "{\"PASSWORD\":\"staged-secret\"}",
        selector: ":PASSWORD:AWSCURRENT:",
        selected: "staged-secret",
    },
    Row {
        case: "a key whose value is a number, as the document writes it",
        document: "{\"HOST\":\"db.internal\",\"PORT\":5432}",
        selector: ":PORT::",
        selected: "5432",
    },
    Row {
        case: "a key whose value is the longest the document states",
        document: "{\"A\":\"a\",\"B\":\"bb\",\"PASSWORD\":\"a-considerably-longer-password\"}",
        selector: ":PASSWORD::",
        selected: "a-considerably-longer-password",
    },
    Row {
        case: "a key the document states the EMPTY string for, beside a key it states a value for",
        document: "{\"PASSWORD\":\"\",\"USERNAME\":\"admin\"}",
        selector: ":PASSWORD::",
        selected: "",
    },
    Row {
        case: "a key whose name is written with a dot rather than as one word",
        document: "{\"USERNAME\":\"admin\",\"db.password\":\"dotted\"}",
        selector: ":db.password::",
        selected: "dotted",
    },
];

impl Row {
    /// The one line this row's container writes: the value its selector names and that value's
    /// length, then the whole document and its own.
    fn expected_line(&self) -> String {
        format!(
            "just_key=[{}] just_key_len={} whole=[{}] whole_len={}",
            self.selected,
            self.selected.chars().count(),
            self.document,
            self.document.chars().count()
        )
    }
}

/// RULE, the resolving half: both entries of one container resolve out of the same secret — the
/// bare reference to the whole document, the selecting one to that one key's value — the
/// revision reports both references back as registered, and the task RUNS and SETTLES.
#[tokio::test]
async fn both_references_of_one_container_resolve_and_the_task_settles() {
    let (router, _engine) = emulator();
    let cluster = "secretselector";
    create_cluster(&router, cluster, "resolving selectors").await;
    create_log_group(&router, "resolving selectors").await;

    // Every row's task is launched FIRST and polled afterwards: the runs happen in parallel in
    // the one emulator, so the suite waits for the longest of them rather than for their sum.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for (index, row) in RESOLVING.iter().enumerate() {
        let case = row.case;
        let secret_arn =
            create_secret(&router, &format!("selector-{index}"), row.document, case).await;
        let entries = secret_entries(&secret_arn, row.selector);
        let family = format!("selector{index}");
        let read_back = register_and_read_back(&router, &family, &entries, case).await;
        // Byte for byte: the stored revision carries the references as the client wrote them,
        // selector and all.
        assert_eq!(
            read_back, entries,
            "case {case:?}: expected DescribeTaskDefinition to report the registered secrets \
             {entries}, got {read_back}"
        );
        launched.push((row, run_task(&router, cluster, &family, case).await));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let task = settled_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            string(&task, "stopCode", case),
            ESSENTIAL_CONTAINER_EXITED,
            "case {case:?}: expected the stop of a task that RAN, got {task}"
        );
        let container = container_of(&task, CONTAINER, case);
        let exit_code = present_count(&container, "exitCode", case);
        assert_eq!(
            exit_code,
            Some(0),
            "case {case:?}: expected the container's program to end successfully, got \
             {exit_code:?} in {task}"
        );

        // What the process really held, read out of the stream its configuration names.
        let lines = poll_until(
            case,
            &format!("the line the container writes to be delivered to {}", stream_of(task_arn)),
            || async { json!(delivered(&router, task_arn).await) },
            |read| read.as_array().is_some_and(|lines| !lines.is_empty()),
        )
        .await;
        let lines: Vec<String> = lines
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|line| line.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            lines,
            vec![row.expected_line()],
            "case {case:?}: expected the container to report {:?}, got {lines:?}",
            row.expected_line()
        );
        // The same line is what a read of the whole GROUP finds for that stream, which is how a
        // client holding the group and the task reaches it.
        let found = filtered(&router, task_arn, case).await;
        assert_eq!(
            found, lines,
            "case {case:?}: expected the group read to find what the stream holds, got {found:?}"
        );
    }
}

/// One row of the refused table: a document, and the key a selector names that it does not
/// state.
struct Missing {
    case: &'static str,
    /// The document, as `CreateSecret` stored it.
    document: &'static str,
    /// The JSON key the selector names.
    key: &'static str,
}

const ABSENT_KEYS: &[Missing] = &[
    Missing {
        case: "a key differing from a stated one only in letter case",
        document: "{\"PASSWORD\":\"only-this\"}",
        key: "password",
    },
    Missing {
        case: "a key stated only inside another key's nested object",
        document: "{\"db\":{\"PASSWORD\":\"nested\"}}",
        key: "PASSWORD",
    },
    Missing {
        case: "a key absent from a document stating several others",
        document: "{\"USERNAME\":\"admin\",\"HOST\":\"db.internal\",\"PORT\":5432}",
        key: "PASSWORD",
    },
];

/// RULE, the other half: one entry that resolves to nothing stops the task before any container
/// of it exists, however many of its sibling entries resolve — the bare reference beside it
/// resolves and still nothing runs.
#[tokio::test]
async fn an_absent_json_key_stops_the_task_before_its_container_runs() {
    let (router, _engine) = emulator();
    let cluster = "absentkey";
    create_cluster(&router, cluster, "absent json keys").await;
    create_log_group(&router, "absent json keys").await;

    let mut launched: Vec<(&Missing, String, String)> = Vec::new();
    for (index, row) in ABSENT_KEYS.iter().enumerate() {
        let case = row.case;
        let secret_arn =
            create_secret(&router, &format!("absent-{index}"), row.document, case).await;
        let entries = secret_entries(&secret_arn, &format!(":{}::", row.key));
        let family = format!("absent{index}");
        let read_back = register_and_read_back(&router, &family, &entries, case).await;
        assert_eq!(
            read_back, entries,
            "case {case:?}: expected DescribeTaskDefinition to report the registered secrets \
             {entries}, got {read_back}"
        );
        let task_arn = run_task(&router, cluster, &family, case).await;
        launched.push((row, secret_arn, task_arn));
    }

    for (row, secret_arn, task_arn) in &launched {
        let case = row.case;
        let task = settled_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            string(&task, "stopCode", case),
            TASK_FAILED_TO_START,
            "case {case:?}: expected the stop of a task that never ran, got {task}"
        );
        let reason = string(&task, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {case:?}: expected a reason opening {RESOURCE_INITIALIZATION_ERROR:?}, got \
             {reason:?}"
        );
        // An operator can act on it: the account names the key that was selected and the secret
        // it was selected out of.
        let clause = format!("json key {} not found in secret: {secret_arn}", row.key);
        assert!(
            reason.contains(&clause),
            "case {case:?}: expected the reason to state {clause:?}, got {reason:?}"
        );
        // A task that never started carries no startedAt and no container status: nothing ran,
        // so there is nothing for either to report.
        assert_absent(&task, "startedAt", case);
        let container = container_of(&task, CONTAINER, case);
        let exit_code = present_count(&container, "exitCode", case);
        assert_eq!(
            exit_code, None,
            "case {case:?}: a container that never ran reports no exitCode, got {exit_code:?} in \
             {task}"
        );
        let streams = streams_of(&router, task_arn, case).await;
        assert!(
            streams.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, the group \
             held {streams:?}"
        );
    }
}

/// One row of the second refused table: a value the secret holds that is no document of KEYS,
/// so no selector written after the ARN names anything in it.
struct NoKeys {
    case: &'static str,
    /// The value, as `CreateSecret` stored it.
    held: &'static str,
}

/// Values a selector can read no key out of, whichever key it names: the first is no JSON at all,
/// and each of the others is JSON that states no keys because it is not an object.
const NO_KEYS: &[NoKeys] = &[
    NoKeys {
        case: "text that is no JSON at all",
        held: "plain-text-password",
    },
    NoKeys {
        case: "a JSON array",
        held: "[\"admin\",\"only-this\"]",
    },
    NoKeys {
        case: "a bare JSON string",
        held: "\"only-this\"",
    },
    NoKeys {
        case: "a JSON number",
        held: "5432",
    },
];

/// The key every row of [`NO_KEYS`] selects — a name such a value could state only if it stated
/// keys at all.
const SELECTED_KEY: &str = "PASSWORD";

/// RULE, the same refusal for the other reason a selector resolves to nothing: a retrieved value
/// that is no document of keys states none for any selector, so the launch is refused for the
/// VALUE it could read no key out of rather than for a key a document failed to state — and the
/// task takes the stop of one that never ran, exactly as an absent key does.
#[tokio::test]
async fn a_value_that_states_no_keys_stops_the_task_before_its_container_runs() {
    let (router, _engine) = emulator();
    let cluster = "nokeys";
    create_cluster(&router, cluster, "values stating no keys").await;
    create_log_group(&router, "values stating no keys").await;

    let mut launched: Vec<(&NoKeys, String, String)> = Vec::new();
    for (index, row) in NO_KEYS.iter().enumerate() {
        let case = row.case;
        let secret_arn = create_secret(&router, &format!("nokeys-{index}"), row.held, case).await;
        let entries = secret_entries(&secret_arn, &format!(":{SELECTED_KEY}::"));
        let family = format!("nokeys{index}");
        let read_back = register_and_read_back(&router, &family, &entries, case).await;
        assert_eq!(
            read_back, entries,
            "case {case:?}: expected DescribeTaskDefinition to report the registered secrets \
             {entries}, got {read_back}"
        );
        let task_arn = run_task(&router, cluster, &family, case).await;
        launched.push((row, secret_arn, task_arn));
    }

    for (row, secret_arn, task_arn) in &launched {
        let case = row.case;
        let task = settled_task(&router, cluster, task_arn, case).await;
        assert_eq!(
            string(&task, "stopCode", case),
            TASK_FAILED_TO_START,
            "case {case:?}: expected the stop of a task that never ran, got {task}"
        );
        let reason = string(&task, "stoppedReason", case);
        assert!(
            reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
            "case {case:?}: expected a reason opening {RESOURCE_INITIALIZATION_ERROR:?}, got \
             {reason:?}"
        );
        // The account names the VALUE the key was to be read out of, by the secret it was
        // retrieved from — not a key, because a value stating no keys states no particular one.
        let clause = format!("Invalid JSON format for secret {secret_arn}");
        assert!(
            reason.contains(&clause),
            "case {case:?}: expected the reason to state {clause:?}, got {reason:?}"
        );
        assert!(
            !reason.contains("json key"),
            "case {case:?}: expected no account of a missing key for a value stating none, got \
             {reason:?}"
        );
        // Nothing ran: no start, no exit status, and no stream for a container that never was.
        assert_absent(&task, "startedAt", case);
        let container = container_of(&task, CONTAINER, case);
        let exit_code = present_count(&container, "exitCode", case);
        assert_eq!(
            exit_code, None,
            "case {case:?}: a container that never ran reports no exitCode, got {exit_code:?} in \
             {task}"
        );
        let streams = streams_of(&router, task_arn, case).await;
        assert!(
            streams.is_empty(),
            "case {case:?}: nothing is delivered for a container that never started, the group \
             held {streams:?}"
        );
    }
}

/// Put the retrieval of this task's execution resources back to OUTSTANDING, where it sits
/// between the call that starts it and the answer the owning service gives.
///
/// The retrieval is a call to another emulated service, which in this process answers in
/// microseconds — far inside the span the task's start is owed at — so the state the rule is
/// about is restored here rather than waited for. The answer that already arrived is waited for
/// FIRST and only then put back: a launch flipped while that answer is still in flight would
/// simply be overwritten by it.
async fn hold_the_retrieval_outstanding(
    engine: &engine::InMemoryEngine,
    task_arn: &str,
    case: &str,
) {
    poll_until(
        case,
        "the retrieval this launch started to answer",
        || async {
            let state = service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::service_state(engine)
                .unwrap_or_else(|| panic!("case {case:?}: the engine carries the Amazon ECS store"));
            let mut store = state.lock();
            let task = store
                .tasks
                .get_mut(task_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the placed task"));
            if !task.secrets_retrieval_settled {
                return json!(false);
            }
            task.secrets_retrieval_settled = false;
            task.launch_failure = None;
            json!(true)
        },
        |answered| answered == &json!(true),
    )
    .await;
}

/// RULE, the ordering the two halves above depend on: the values a task's containers take are
/// retrieved BEFORE any container of it is created, so the task's own start WAITS for that
/// retrieval to answer — and a refusal that answers after the instant the start was owed at
/// still stops the task, as the stop of a task that never ran.
///
/// What this pins beside the tables above, which prove the same stop for a retrieval that
/// answers at once: the answer arrives off the call that started it, so a launch whose start
/// fell due while the retrieval was outstanding must not have been started by the clock in the
/// meantime — a task that HAD started would keep running with no verdict at all for whatever is
/// waiting on it, because this refusal is a stop only a task that has not started takes.
#[tokio::test]
async fn a_tasks_start_waits_for_the_retrieval_of_its_execution_resources() {
    let case = "a retrieval that answers after the start was owed";
    let (router, engine) = emulator();
    let cluster = "outstanding";
    create_cluster(&router, cluster, case).await;
    create_log_group(&router, case).await;
    let secret_arn = create_secret(
        &router,
        "outstanding-credentials",
        "{\"PASSWORD\":\"only-this\"}",
        case,
    )
    .await;
    let family = "outstanding";
    let entries = secret_entries(&secret_arn, ":PASSWORD::");
    register_and_read_back(&router, family, &entries, case).await;
    let task_arn = run_task(&router, cluster, family, case).await;
    hold_the_retrieval_outstanding(&engine, &task_arn, case).await;

    // While it is outstanding the clock withholds the start, however often it is looked at past
    // the instant that start was owed at ([`AWSVPC_START`] covers every step of it).
    let looking_until = std::time::Instant::now() + AWSVPC_START * 3;
    while std::time::Instant::now() < looking_until {
        let task = describe(&router, cluster, &task_arn, case).await;
        assert_absent(&task, "startedAt", case);
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The answer, a refusal of the one value the launch could not produce: the task stops as a
    // task that never ran, carrying the reason that answer brought.
    let failure = format!(
        "ResourceInitializationError: unable to pull secrets or registry auth: execution \
         resource retrieval failed: unable to retrieve secret from asm: json key PASSWORD not \
         found in secret: {secret_arn}"
    );
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::service_state(&*engine)
        .unwrap_or_else(|| panic!("case {case:?}: the engine carries the Amazon ECS store"))
        .lock()
        .answer_outstanding_secret_retrieval(&task_arn, Some(failure.clone()));

    let task = settled_task(&router, cluster, &task_arn, case).await;
    assert_absent(&task, "startedAt", case);
    assert_eq!(
        string(&task, "stopCode", case),
        TASK_FAILED_TO_START,
        "case {case:?}: expected the stop of a task that never ran, got {task}"
    );
    assert_eq!(
        string(&task, "stoppedReason", case),
        failure,
        "case {case:?}: expected the reason the answer carried, got {task}"
    );
    let container = container_of(&task, CONTAINER, case);
    assert_eq!(
        present_count(&container, "exitCode", case),
        None,
        "case {case:?}: a container that never ran reports no exitCode, got {task}"
    );
    let streams = streams_of(&router, &task_arn, case).await;
    assert!(
        streams.is_empty(),
        "case {case:?}: nothing is delivered for a container that never started, the group held \
         {streams:?}"
    );
}
