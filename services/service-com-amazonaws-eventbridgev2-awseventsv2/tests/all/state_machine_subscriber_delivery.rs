// SPDX-License-Identifier: CC0-1.0

//! A subscriber whose target is an AWS Step Functions STATE MACHINE, end to end
//! over the real `MultiServiceRouter` with EventBridge V2, Step Functions and
//! IAM mounted on ONE engine — so every outcome is asserted where a client
//! observes it: in the executions the targeted machine holds.
//!
//! Three rules are asserted, each over a TABLE spanning its class rather than
//! one recorded case:
//!
//! * a subscriber starts ONE EXECUTION of the machine its `InvokeConfiguration`
//!   names per BATCH of the events its filters select, the execution's `input`
//!   being the JSON array of those events as its `Transformer` hands them over —
//!   so a subscriber batching at one starts one execution per published event,
//!   over the one-element array holding it. The rows differ along the
//!   `MaxBatchSize` the subscriber batches at, along how many events one publish
//!   accepts (including a count that does not divide into whole batches) and
//!   along whether a filter withholds some of them;
//! * the execution's own members are what `StepFunctionsParameters` configured,
//!   each "a literal or a JSONata expression" resolved against the event AS
//!   PUBLISHED: the rows differ along whether `Name` is an expression, a literal
//!   or absent, and along a `TraceHeader` that merely EMBEDS an expression in
//!   surrounding text, which is a literal and travels as written;
//! * a delivery is made UNDER the role `InvokeConfiguration$RoleArn` names, so a
//!   role whose documents do not allow the action the configured call performs
//!   starts no execution at all.
//!
//! Nothing here waits on the wall clock: a publish performs the deliveries it
//! has made due before it answers. The waits are for CONDITIONS another service
//! owes — the bus's own provisioning transition and the execution's own outcome
//! — each polled under a generous deadline.

use std::sync::Arc;
use std::time::Instant;

use engine::InMemoryEngine;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::types::{
    BatchConfiguration, CreateSubscriberInput, Filter, FilterConfiguration, InvokeConfiguration,
    PutEventsRequestEntry, StepFunctionsParameters,
};

use crate::sns_subscriber_delivery::{
    authorization, eventsv2_ok, given_active_bus, given_role, publish, ACCOUNT, PATIENCE,
    POLL_INTERVAL, REGION, SERVICE_PRINCIPAL,
};

/// The service principal a state machine's own execution role trusts, as AWS
/// Step Functions is named in a trust document.
const STATES_PRINCIPAL: &str = "states.amazonaws.com";

/// The IAM action the delivery to a state machine performs: the asynchronous
/// start `StepFunctionsParameters$InvocationType` `EVENT` selects.
const START_EXECUTION_ACTION: &str = "states:StartExecution";

/// The `InvocationType` every subscriber below invokes its machine with.
const INVOCATION_TYPE_EVENT: &str = "EVENT";

/// A state machine that hands its input straight back, so an execution's own
/// output is the input the delivery started it with.
const PASS_DEFINITION: &str = r#"{"StartAt":"Echo","States":{"Echo":{"Type":"Pass","End":true}}}"#;

/// The `Source` every event this suite publishes carries.
const SOURCE: &str = "suite.state-machine-target";

/// The `DetailType` every event this suite publishes carries.
const DETAIL_TYPE: &str = "Delivery";

// ---------------------------------------------------------------------------
// The emulator and the wire harness
// ---------------------------------------------------------------------------

/// EventBridge V2, AWS Step Functions and IAM on ONE engine — the shape
/// `core/router/src/lib.rs` mounts them in, which is what makes a handler's
/// in-process callback reach the other services.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(eventsv2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_sfn_awsstepfunctions::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router
}

/// One awsJson1_0 call against AWS Step Functions, requiring a 200.
async fn sfn_ok(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("states.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
        .header("authorization", authorization("states"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: Step Functions {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

// ---------------------------------------------------------------------------
// The resources a row is built from
// ---------------------------------------------------------------------------

/// A STANDARD state machine called `name` that echoes its input; answers the
/// ARN Step Functions holds it under.
async fn given_state_machine(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let role = given_role(
        router,
        case,
        &format!("{name}-execution-role"),
        STATES_PRINCIPAL,
        None,
    )
    .await;
    let created = sfn_ok(
        router,
        case,
        "CreateStateMachine",
        &json!({
            "name": name,
            "definition": PASS_DEFINITION,
            "roleArn": role,
            "type": "STANDARD",
        }),
    )
    .await;
    created["stateMachineArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateStateMachine reported no stateMachineArn in {created}")
        })
        .to_string()
}

/// What one row's subscriber is created with.
struct Wanted<'a> {
    name: &'a str,
    event_bus_arn: &'a str,
    role_arn: &'a str,
    state_machine_arn: &'a str,
    /// The `MaxBatchSize` the subscriber batches at.
    max_batch_size: i32,
    /// The `StepFunctionsParameters$Name` the row configures, if any.
    execution_name: Option<&'a str>,
    /// The `StepFunctionsParameters$TraceHeader` the row configures, if any.
    trace_header: Option<&'a str>,
    /// The pattern of the subscriber's one `DATA`-scoped filter, if any.
    filter: Option<&'a str>,
}

/// The `CreateSubscriberInput` `wanted` describes.
fn create_subscriber(wanted: &Wanted<'_>) -> CreateSubscriberInput {
    CreateSubscriberInput {
        name: wanted.name.to_string(),
        event_bus_arn: wanted.event_bus_arn.to_string(),
        invoke_configuration: InvokeConfiguration {
            role_arn: wanted.role_arn.to_string(),
            target_arn: wanted.state_machine_arn.to_string(),
            step_functions_parameters: Some(StepFunctionsParameters {
                invocation_type: Some(INVOCATION_TYPE_EVENT.to_string()),
                name: wanted.execution_name.map(str::to_string),
                trace_header: wanted.trace_header.map(str::to_string),
                invocation_timeout_seconds: None,
            }),
            ..Default::default()
        },
        batch_configuration: Some(BatchConfiguration {
            max_batch_size: Some(wanted.max_batch_size),
            max_batch_window_in_seconds: Some(0),
        }),
        filter_configuration: wanted.filter.map(|pattern| FilterConfiguration {
            language: None,
            filters: Some(vec![Filter {
                pattern: pattern.to_string(),
                scope: "DATA".to_string(),
            }]),
        }),
        client_token: Some(format!("token-for-{}", wanted.name)),
        ..Default::default()
    }
}

/// A subscriber as `wanted` describes it; answers its ARN.
async fn given_subscriber(router: &MultiServiceRouter, case: &str, wanted: &Wanted<'_>) -> String {
    let created =
        eventsv2_ok::<CreateSubscriber<InMemoryEngine>>(router, &create_subscriber(wanted), case)
            .await;
    created
        .subscriber_arn
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubscriber reported no SubscriberArn"))
}

/// A role allowed `action` on `resource`, trusted by this service.
async fn given_delivery_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    action: &str,
    resource: &str,
) -> String {
    given_role(
        router,
        case,
        name,
        SERVICE_PRINCIPAL,
        Some(json!([{ "Effect": "Allow", "Action": action, "Resource": resource }])),
    )
    .await
}

/// One event entry whose detail carries `kind`, the position it was published at
/// and the name a row's `Name` expression reads.
fn entry(position: usize, kind: &str) -> PutEventsRequestEntry {
    PutEventsRequestEntry {
        source: SOURCE.to_string(),
        detail_type: DETAIL_TYPE.to_string(),
        detail: Some(
            json!({ "kind": kind, "index": position, "runName": format!("run-{position}") })
                .to_string(),
        ),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// What the machine holds afterwards
// ---------------------------------------------------------------------------

/// The executions of `state_machine_arn` once it holds `expected` of them:
/// polled for that CONDITION under a generous deadline, then one more read,
/// which must report the same count — a machine holding more executions than the
/// rule allows is a failure too, and `expected` of 0 is asserted by that read
/// alone.
async fn executions_of(
    router: &MultiServiceRouter,
    case: &str,
    state_machine_arn: &str,
    expected: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let listed = sfn_ok(
            router,
            case,
            "ListExecutions",
            &json!({ "stateMachineArn": state_machine_arn }),
        )
        .await;
        let executions = listed["executions"].as_array().cloned().unwrap_or_default();
        if executions.len() >= expected {
            assert_eq!(
                executions.len(),
                expected,
                "case {case:?}: expected exactly {expected} execution(s), got {executions:?}"
            );
            return executions;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} execution(s) of {state_machine_arn}, got {}",
            executions.len()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The execution at `execution_arn` once its own outcome is settled: polled for
/// that CONDITION, because the status a machine reaches is owed by Step
/// Functions' clock rather than by the delivery.
async fn settled_execution(
    router: &MultiServiceRouter,
    case: &str,
    execution_arn: &str,
) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let described = sfn_ok(
            router,
            case,
            "DescribeExecution",
            &json!({ "executionArn": execution_arn }),
        )
        .await;
        if described["status"] != json!("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution {execution_arn} never left RUNNING, last read \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `input` of `execution` as the document it is.
fn execution_input(case: &str, execution: &Value) -> Value {
    let text = execution["input"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: the execution reports no input: {execution}")
    });
    serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case:?}: the input {text:?} is no document: {error}"))
}

/// The `index` each event of one execution's input carries, in the order the
/// input holds them — the positions the publish gave those events, which is what
/// says WHICH events the batch carried and in which order.
fn batched_positions(case: &str, input: &Value) -> Vec<i64> {
    let events = input.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: an execution's input must be the array of its batch, got {input}")
    });
    events
        .iter()
        .map(|event| {
            assert_eq!(
                (event["source"].as_str(), event["detail-type"].as_str()),
                (Some(SOURCE), Some(DETAIL_TYPE)),
                "case {case:?}: each element must be the event as published, got {event}"
            );
            event["detail"]["index"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: the batched event carries no index: {event}")
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// RULE: one execution per batch, over the array of that batch's events
// ---------------------------------------------------------------------------

/// What one batching row publishes and which batches the machine must then have
/// been started with.
struct Batched {
    case: &'static str,
    /// The `MaxBatchSize` the subscriber batches at.
    max_batch_size: i32,
    /// How many events the publish accepts.
    published: usize,
    /// The subscriber's one `DATA`-scoped filter, when the row states one.
    filter: Option<&'static str>,
    /// The positions each started execution must have been handed, in order.
    batches: &'static [&'static [i64]],
}

#[tokio::test]
async fn a_state_machine_target_starts_one_execution_per_batch() {
    // The rows differ along the batch size, the number of events one publish
    // accepts — including a count that does not divide into whole batches — and
    // whether a filter withholds some of them. Every even position carries the
    // `pick` kind, which is what a row's filter selects on.
    let rows: [Batched; 5] = [
        Batched {
            case: "one event per batch",
            max_batch_size: 1,
            published: 3,
            filter: None,
            batches: &[&[0], &[1], &[2]],
        },
        Batched {
            case: "two events per batch, over a count that leaves a partial one",
            max_batch_size: 2,
            published: 3,
            filter: None,
            batches: &[&[0, 1], &[2]],
        },
        Batched {
            case: "a batch larger than the window, so one execution carries it all",
            max_batch_size: 10,
            published: 4,
            filter: None,
            batches: &[&[0, 1, 2, 3]],
        },
        Batched {
            case: "a filter withholding the events it does not select",
            max_batch_size: 1,
            published: 4,
            filter: Some(r#"{"detail":{"kind":["pick"]}}"#),
            batches: &[&[0], &[2]],
        },
        Batched {
            case: "a filter selecting none of them",
            max_batch_size: 1,
            published: 4,
            filter: Some(r#"{"detail":{"kind":["none-of-them"]}}"#),
            batches: &[],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let machine =
            given_state_machine(&router, case, &format!("batched-machine-{index}")).await;
        let role = given_delivery_role(
            &router,
            case,
            &format!("batched-role-{index}"),
            START_EXECUTION_ACTION,
            &machine,
        )
        .await;
        let bus = given_active_bus(&router, case, &format!("batched-bus-{index}")).await;
        given_subscriber(
            &router,
            case,
            &Wanted {
                name: &format!("batched-{index}"),
                event_bus_arn: &bus,
                role_arn: &role,
                state_machine_arn: &machine,
                max_batch_size: row.max_batch_size,
                execution_name: None,
                trace_header: None,
                filter: row.filter,
            },
        )
        .await;

        let entries: Vec<PutEventsRequestEntry> = (0..row.published)
            .map(|position| {
                entry(position, if position % 2 == 0 { "pick" } else { "skip" })
            })
            .collect();
        let published = publish(&router, case, &bus, entries).await;
        assert_eq!(
            published.len(),
            row.published,
            "case {case:?}: every published entry must report an EventId"
        );

        let executions = executions_of(&router, case, &machine, row.batches.len()).await;
        let mut started: Vec<Vec<i64>> = Vec::new();
        for execution in &executions {
            let arn = execution["executionArn"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a listed execution carries no ARN: {execution}")
            });
            let described = settled_execution(&router, case, arn).await;
            assert_eq!(
                described["stateMachineArn"],
                json!(machine),
                "case {case:?}: the execution must be one of the targeted machine, got \
                 {described}"
            );
            let input = execution_input(case, &described);
            // The machine hands its input straight back, so what it SUCCEEDED
            // with is what the delivery started it over.
            assert_eq!(
                described["status"],
                json!("SUCCEEDED"),
                "case {case:?}: a Pass machine's execution must succeed, got {described}"
            );
            let output: Value = described["output"]
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or(Value::Null);
            assert_eq!(
                output, input,
                "case {case:?}: the echoed output must be the input, got {described}"
            );
            started.push(batched_positions(case, &input));
        }
        started.sort();
        let mut expected: Vec<Vec<i64>> = row
            .batches
            .iter()
            .map(|batch| batch.to_vec())
            .collect();
        expected.sort();
        assert_eq!(
            started, expected,
            "case {case:?}: expected the batches {expected:?}, got {started:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the execution's members are the configured values, read off the event
// ---------------------------------------------------------------------------

/// What one naming row configures and what the started execution must report.
struct Named {
    case: &'static str,
    /// The `StepFunctionsParameters$Name` the row configures.
    execution_name: Option<&'static str>,
    /// The `StepFunctionsParameters$TraceHeader` it configures.
    trace_header: Option<&'static str>,
    /// The `name` the execution must report, when the row pins one.
    expected_name: Option<&'static str>,
}

/// A trace header that merely EMBEDS an expression in surrounding text: a
/// literal, since an expression delimits the WHOLE value, so it travels to the
/// execution as written.
const EMBEDDED_TRACE_HEADER: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Sampled=0;Note=run-{% $events[0].x %}-end";

#[tokio::test]
async fn an_executions_members_are_the_subscribers_configured_values() {
    // The rows differ along whether `Name` is an expression read off the event,
    // a literal or absent, and along a `TraceHeader` that embeds the expression
    // delimiters inside other text.
    let rows: [Named; 4] = [
        Named {
            case: "a name expression read off the event as published",
            execution_name: Some("{% $events.Data.detail.runName %}"),
            trace_header: None,
            expected_name: Some("run-0"),
        },
        Named {
            case: "a name expression that computes its value",
            execution_name: Some("{% 'exec-' & $events.Data.detail.runName %}"),
            trace_header: None,
            expected_name: Some("exec-run-0"),
        },
        Named {
            case: "a literal name",
            execution_name: Some("a-fixed-execution-name"),
            trace_header: None,
            expected_name: Some("a-fixed-execution-name"),
        },
        Named {
            case: "no name at all, and a trace header embedding an expression in text",
            execution_name: None,
            trace_header: Some(EMBEDDED_TRACE_HEADER),
            expected_name: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let machine = given_state_machine(&router, case, &format!("named-machine-{index}")).await;
        let role = given_delivery_role(
            &router,
            case,
            &format!("named-role-{index}"),
            START_EXECUTION_ACTION,
            &machine,
        )
        .await;
        let bus = given_active_bus(&router, case, &format!("named-bus-{index}")).await;
        given_subscriber(
            &router,
            case,
            &Wanted {
                name: &format!("named-{index}"),
                event_bus_arn: &bus,
                role_arn: &role,
                state_machine_arn: &machine,
                max_batch_size: 1,
                execution_name: row.execution_name,
                trace_header: row.trace_header,
                filter: None,
            },
        )
        .await;

        publish(&router, case, &bus, vec![entry(0, "pick")]).await;

        let executions = executions_of(&router, case, &machine, 1).await;
        let arn = executions[0]["executionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the execution carries no ARN"));
        let described = settled_execution(&router, case, arn).await;
        match row.expected_name {
            // "Name for the execution … Accepts JSONata expression": the value
            // the subscriber configured, resolved over the event it delivered.
            Some(expected) => {
                assert_eq!(
                    described["name"],
                    json!(expected),
                    "case {case:?}: expected the execution to be named {expected:?}, got \
                     {described}"
                );
                // "the execution is retrievable at <state machine ARN with
                // :stateMachine: replaced by :execution:>:<name>".
                let addressed = format!(
                    "{}:{expected}",
                    machine.replace(":stateMachine:", ":execution:")
                );
                assert_eq!(
                    arn, addressed,
                    "case {case:?}: the execution must be retrievable at {addressed:?}"
                );
            }
            // A start naming none leaves the name to Step Functions, which mints
            // one: what the rule requires is that the execution IS named.
            None => assert!(
                described["name"].as_str().is_some_and(|name| !name.is_empty()),
                "case {case:?}: an execution started with no name must still be named, got \
                 {described}"
            ),
        }
        match row.trace_header {
            // A literal travels as written, which is what a client reads back
            // off the execution it belongs to.
            Some(configured) => assert_eq!(
                described["traceHeader"],
                json!(configured),
                "case {case:?}: expected the configured trace header, got {described}"
            ),
            None => assert!(
                described["traceHeader"].as_str().is_some(),
                "case {case:?}: every execution belongs to a trace, got {described}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: the role the subscriber delivers under decides the call
// ---------------------------------------------------------------------------

/// What one authorization row's role states and whether the machine is then
/// started.
struct Authorized {
    case: &'static str,
    /// The action the role's one statement allows.
    allowed_action: &'static str,
    /// Whether the resource of that statement is the machine itself.
    on_the_machine: bool,
    /// How many executions the delivery starts.
    started: usize,
}

#[tokio::test]
async fn a_delivery_to_a_state_machine_is_made_under_the_subscribers_role() {
    // The rows differ along what the role's own document states: the action the
    // configured call performs, another service's action, and the right action
    // on another resource.
    let rows: [Authorized; 3] = [
        Authorized {
            case: "a role allowed the start on the machine",
            allowed_action: START_EXECUTION_ACTION,
            on_the_machine: true,
            started: 1,
        },
        Authorized {
            case: "a role allowed another service's action",
            allowed_action: "sqs:SendMessage",
            on_the_machine: true,
            started: 0,
        },
        Authorized {
            case: "a role allowed the start on another resource",
            allowed_action: START_EXECUTION_ACTION,
            on_the_machine: false,
            started: 0,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let case = row.case;
        let machine = given_state_machine(&router, case, &format!("role-machine-{index}")).await;
        let elsewhere = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:another-machine");
        let resource = if row.on_the_machine {
            machine.clone()
        } else {
            elsewhere
        };
        let role = given_delivery_role(
            &router,
            case,
            &format!("role-gate-{index}"),
            row.allowed_action,
            &resource,
        )
        .await;
        let bus = given_active_bus(&router, case, &format!("role-bus-{index}")).await;
        given_subscriber(
            &router,
            case,
            &Wanted {
                name: &format!("role-gate-{index}"),
                event_bus_arn: &bus,
                role_arn: &role,
                state_machine_arn: &machine,
                max_batch_size: 1,
                execution_name: None,
                trace_header: None,
                filter: None,
            },
        )
        .await;

        publish(&router, case, &bus, vec![entry(0, "pick")]).await;
        executions_of(&router, case, &machine, row.started).await;
    }
}
