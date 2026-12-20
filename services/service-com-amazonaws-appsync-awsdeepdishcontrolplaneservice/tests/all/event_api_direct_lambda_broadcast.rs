// SPDX-License-Identifier: CC0-1.0

//! An Event API channel namespace whose `onPublish` handler configuration is a `DIRECT`
//! integration with a Lambda data source, driven end to end over real sockets: the function
//! is created through AWS Lambda's own API, the publish is a POST to the address the API
//! published, and the delivery is read off a WebSocket a subscriber opened on the API's
//! real-time address.
//!
//! The rule these cases assert, one level above the recorded case (one namespace, one
//! `REQUEST_RESPONSE` function rewriting one event, one subscriber):
//!
//! > A channel namespace whose `handlerConfigs.onPublish` carries `behavior: DIRECT` hands the
//! > publish's own context document to the data source `integration.dataSourceName` names and
//! > reads what that data source ANSWERED as the events to publish — for a Lambda data source,
//! > the value the function returned, as the list itself or as the `events` member of the
//! > envelope it answers in. Every event so resulting is then DELIVERED to each subscription
//! > whose channel covers the published channel, as a `data` frame carrying that
//! > subscription's own id and the event as a JSON string, while the publish answers 200 with
//! > the events the namespace accepted. An event the function left out of its answer reaches no
//! > subscriber, an invocation nothing waits on (`integration.lambdaConfig.invokeType: EVENT`)
//! > publishes the events the namespace was given unchanged, and an answer carrying a TOP-LEVEL
//! > error vetoes the whole call: the publish itself is refused and nothing reaches any
//! > subscriber.
//!
//! The rows span what the rule generalises over: the `invokeType` the integration names
//! (`REQUEST_RESPONSE`, `EVENT`, and none at all), how many events one publish carries, whether
//! the function rewrote, filtered or vetoed them, and the channel the subscription names (the
//! published channel, a trailing wildcard, and another channel of the same namespace).
//!
//! Two services have to agree for the rule to hold — AWS Lambda runs the function and AppSync
//! builds the publish document, reads the answer and fans it out — so both are mounted over one
//! engine here, and a row passes only when the frame really arrives on the subscriber's socket.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::io::Write as _;

use crate::event_api_data_plane::{
    appsync, connected, create_event_api, create_namespace_body, delivered_to, exchange, publish,
    quiet, ClientSocket, EventApi,
};

/// The Region every call of this suite is signed for, which is also the Region the function and
/// the API live in.
const REGION: &str = "us-west-2";

/// The data source name the namespaces' handler integrations point at.
const DATA_SOURCE: &str = "onPublishFunction";

/// The function every namespace of this suite is integrated with.
const FUNCTION: &str = "appsync-on-publish";

/// The runtime it is created on, its handler entry point, and the module the package holds that
/// entry point in.
pub(crate) const RUNTIME: &str = "python3.12";
pub(crate) const HANDLER: &str = "index.handler";
const HANDLER_MODULE: &str = "index.py";

/// How long one invocation is given, as the function's own `Timeout`: well past what a run needs
/// on any host, because what is under test is what the handler returned and not how fast an
/// interpreter got through it.
pub(crate) const FUNCTION_TIMEOUT: u64 = 60;

/// A role ARN of the shape `DataSource$serviceRoleArn` carries, and the one the function RUNS
/// as. Neither is held by an IAM this emulator mounts, which withholds nothing: what a row
/// pins is the handler's answer and its delivery, never an authorization decision.
pub(crate) const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/appsync-datasource";

/// How long this suite waits for the created function to become invocable, and how often it
/// looks. Generous: nothing here is asserted about how fast the host reaches that state.
pub(crate) const ACTIVE_WAIT: Duration = Duration::from_secs(120);
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `State` a function reports once it can be invoked (`FunctionConfiguration$State`:
/// "Active" once "the function is ready to be invoked").
pub(crate) const FUNCTION_ACTIVE: &str = "Active";

/// The sentence the function states when it vetoes a whole publish, and the class AppSync
/// reports a veto under (the service's own
/// `service::event_api::publish::HANDLER_VETO_ERROR_TYPE`).
const VETO_SENTENCE: &str = "this namespace refuses the call";
const HANDLER_VETO_ERROR_TYPE: &str = "CustomErrorException";

/// AppSync and AWS Lambda over ONE engine, with CloudWatch beside them for the `AWS/AppSync`
/// series the publish path writes: the invocation AppSync makes for a `DIRECT` integration
/// reaches Lambda's own handler, which runs the function.
pub(crate) fn emulator_with_lambda() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // What a case pins is what the endpoints ANSWER for the material a call presents, never
    // signature verification, which the emulator's front door owns.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The `onPublish` function every namespace here is integrated with.
///
/// It answers from the publish document ALONE — the events it was handed, each with the `id`
/// AppSync minted for it, and `ctx.info`, which names the channel and the namespace — so one
/// package serves every row and what a row asserts is what the function computed from what
/// AppSync handed it: an event marked `veto` refuses the whole call with a top-level error, one
/// marked `drop` is left out of the answer, and every other event is answered rewritten.
fn handler_source() -> String {
    format!(
        "def handler(event, context):\n\
         \x20   events = event.get(\"events\") or []\n\
         \x20   info = event.get(\"info\") or {{}}\n\
         \x20   channel = (info.get(\"channel\") or {{}}).get(\"path\")\n\
         \x20   namespace = (info.get(\"channelNamespace\") or {{}}).get(\"name\")\n\
         \x20   for item in events:\n\
         \x20       if (item.get(\"payload\") or {{}}).get(\"veto\"):\n\
         \x20           return {{\"error\": \"{VETO_SENTENCE}\"}}\n\
         \x20   answered = []\n\
         \x20   for item in events:\n\
         \x20       payload = item.get(\"payload\") or {{}}\n\
         \x20       if payload.get(\"drop\"):\n\
         \x20           continue\n\
         \x20       answered.append({{\n\
         \x20           \"id\": item.get(\"id\"),\n\
         \x20           \"payload\": {{\n\
         \x20               \"rewritten\": True,\n\
         \x20               \"nonce\": payload.get(\"nonce\"),\n\
         \x20               \"channel\": channel,\n\
         \x20               \"namespace\": namespace,\n\
         \x20           }},\n\
         \x20       }})\n\
         \x20   return {{\"events\": answered}}\n"
    )
}

/// What the function answers for an event it rewrote, which is what the subscriber must then
/// receive.
fn rewritten(nonce: &str, channel: &str, namespace: &str) -> Value {
    json!({
        "rewritten": true,
        "nonce": nonce,
        "channel": channel,
        "namespace": namespace,
    })
}

/// A .zip deployment package holding a handler's module, base64-encoded the way
/// `FunctionCode$ZipFile` carries one.
pub(crate) fn package(source: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes are written");
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(buffer.into_inner())
}

/// One AWS Lambda call over the wire that service speaks (`restJson1`), as its status and
/// parsed body.
///
/// Shared with the suite that drives an Event API's own Lambda AUTHORIZER
/// ([`crate::event_api_lambda_authorizer`]), so one client of that service serves both.
pub(crate) async fn lambda_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(&value).expect("the request body serializes"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://lambda.{REGION}.amazonaws.com{path}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{REGION}/lambda/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create the function `name` from `source` and answer the ARN Lambda reports for it, once that
/// service reports it ready to be invoked.
///
/// The provisioning window is owed by the clock, so this LOOKS at the function's own `State`
/// until Lambda reports it rather than sleeping a span on that service's behalf.
pub(crate) async fn create_function(
    router: &MultiServiceRouter,
    name: &str,
    source: &str,
) -> String {
    let (status, created) = lambda_call(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {"ZipFile": package(source)},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateFunction must answer 201, got {status} and {created}"
    );
    let arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateFunction reports no FunctionArn: {created}"))
        .to_string();
    let looks = ACTIVE_WAIT.as_millis() / LOOK_AGAIN.as_millis().max(1);
    let mut last = Value::Null;
    for _ in 0..looks {
        let (_, configuration) = lambda_call(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            None,
        )
        .await;
        if configuration["State"].as_str() == Some(FUNCTION_ACTIVE) {
            return arn;
        }
        last = configuration;
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("setup: Lambda never reported {name} {FUNCTION_ACTIVE}, last read {last}");
}

/// Create the `AWS_LAMBDA` data source every namespace's integration names.
async fn create_lambda_data_source(router: &MultiServiceRouter, api_id: &str, function_arn: &str) {
    let (status, created) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AWS_LAMBDA",
            "serviceRoleArn": ROLE_ARN,
            "lambdaConfig": {"lambdaFunctionArn": function_arn},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateDataSource must answer 200, got {status} and {created}"
    );
}

/// The `handlerConfigs.onPublish` a row configures: `DIRECT` over the suite's data source, with
/// the `lambdaConfig.invokeType` the row names and none at all where it names none.
fn handler_config(invoke_type: Option<&str>) -> Value {
    let mut integration = json!({"dataSourceName": DATA_SOURCE});
    if let Some(invoke_type) = invoke_type {
        integration["lambdaConfig"] = json!({"invokeType": invoke_type});
    }
    json!({"behavior": "DIRECT", "integration": integration})
}

/// One row: the namespace it creates, how that namespace's integration is configured, what is
/// published to it, and what the subscriber must then see.
struct Row {
    case: &'static str,
    namespace: &'static str,
    /// `integration.lambdaConfig.invokeType`, or none at all.
    invoke_type: Option<&'static str>,
    /// The channel the subscription names, which is not always the published one.
    subscribed: &'static str,
    /// The channel the events are published to.
    channel: &'static str,
    /// The events the publish carries.
    events: Vec<Value>,
    outcome: Outcome,
}

/// What a row's publish comes to.
enum Outcome {
    /// The publish is answered 200 accepting `successful` events, and exactly these payloads
    /// reach the subscription, in order.
    Published {
        successful: usize,
        delivered: Vec<Value>,
    },
    /// The function VETOED the call: the publish itself is refused with this status, class and
    /// sentence, and nothing reaches the subscription.
    Vetoed {
        status: u16,
        error_type: &'static str,
        message: &'static str,
    },
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded case: a REQUEST_RESPONSE function rewriting one event",
            namespace: "rewritten",
            invoke_type: Some("REQUEST_RESPONSE"),
            subscribed: "/rewritten/feed",
            channel: "/rewritten/feed",
            events: vec![json!({"nonce": "n1"})],
            outcome: Outcome::Published {
                successful: 1,
                delivered: vec![rewritten("n1", "/rewritten/feed", "rewritten")],
            },
        },
        Row {
            case: "two events, one of which the function left out, under a wildcard subscription",
            namespace: "filtered",
            invoke_type: Some("REQUEST_RESPONSE"),
            subscribed: "/filtered/*",
            channel: "/filtered/hall",
            events: vec![
                json!({"nonce": "n2"}),
                json!({"nonce": "n3", "drop": true}),
            ],
            outcome: Outcome::Published {
                successful: 2,
                delivered: vec![rewritten("n2", "/filtered/hall", "filtered")],
            },
        },
        Row {
            case: "an integration naming no invoke type waits for the function's answer alike",
            namespace: "defaulted",
            invoke_type: None,
            subscribed: "/defaulted/feed",
            channel: "/defaulted/feed",
            events: vec![json!({"nonce": "n4"})],
            outcome: Outcome::Published {
                successful: 1,
                delivered: vec![rewritten("n4", "/defaulted/feed", "defaulted")],
            },
        },
        Row {
            case: "an EVENT invocation nothing waits on broadcasts the events unchanged",
            namespace: "unwaited",
            invoke_type: Some("EVENT"),
            subscribed: "/unwaited/feed",
            channel: "/unwaited/feed",
            events: vec![json!({"nonce": "n5"}), json!({"nonce": "n6"})],
            outcome: Outcome::Published {
                successful: 2,
                delivered: vec![json!({"nonce": "n5"}), json!({"nonce": "n6"})],
            },
        },
        Row {
            case: "a subscription on another channel of the namespace receives nothing",
            namespace: "elsewhere",
            invoke_type: Some("REQUEST_RESPONSE"),
            subscribed: "/elsewhere/one",
            channel: "/elsewhere/two",
            events: vec![json!({"nonce": "n7"})],
            outcome: Outcome::Published {
                successful: 1,
                delivered: Vec::new(),
            },
        },
        Row {
            case: "a top-level error the function returned vetoes the whole publish",
            namespace: "vetoed",
            invoke_type: Some("REQUEST_RESPONSE"),
            subscribed: "/vetoed/feed",
            channel: "/vetoed/feed",
            events: vec![json!({"nonce": "n8", "veto": true})],
            outcome: Outcome::Vetoed {
                status: 403,
                error_type: HANDLER_VETO_ERROR_TYPE,
                message: VETO_SENTENCE,
            },
        },
    ]
}

#[tokio::test]
async fn a_direct_lambda_on_publish_integration_broadcasts_what_the_function_answered() {
    let router = emulator_with_lambda();
    let function_arn = create_function(&router, FUNCTION, &handler_source()).await;
    let api = create_event_api(&router, "Events_direct_lambda").await;
    create_lambda_data_source(&router, &api.api_id, &function_arn).await;

    for row in rows() {
        let case = row.case;
        create_namespace_body(
            &router,
            &api.api_id,
            json!({
                "name": row.namespace,
                "handlerConfigs": {"onPublish": handler_config(row.invoke_type)},
            }),
        )
        .await;
        let mut socket = subscribed_socket(case, &api, row.subscribed).await;
        let (status, answered) =
            publish(case, &api, row.channel, &row.events, Some(&api.api_key)).await;
        match &row.outcome {
            Outcome::Published {
                successful,
                delivered: expected,
            } => {
                assert_eq!(
                    (
                        status,
                        answered["successful"].as_array().map(Vec::len),
                        answered["failed"].as_array().map(Vec::len),
                    ),
                    (200, Some(*successful), Some(0)),
                    "case {case:?}: expected 200 accepting {successful} event(s) and failing \
                     none, got {status} and {answered}"
                );
                let received =
                    delivered_to(case, &mut socket, SUBSCRIPTION_ID, expected.len()).await;
                assert_eq!(
                    &received, expected,
                    "case {case:?}: expected the events the function answered delivered as \
                     {expected:?}, got {received:?}"
                );
                quiet(
                    case,
                    "no event beyond the ones the function answered",
                    &mut socket,
                )
                .await;
            }
            Outcome::Vetoed {
                status: expected_status,
                error_type,
                message,
            } => {
                assert_eq!(
                    (
                        status,
                        answered["errors"][0]["errorType"].as_str(),
                        answered["errors"][0]["message"].as_str(),
                    ),
                    (*expected_status, Some(*error_type), Some(*message)),
                    "case {case:?}: expected the publish refused under the handler's own veto, \
                     got {status} and {answered}"
                );
                quiet(case, "nothing at all from a vetoed publish", &mut socket).await;
            }
        }
        let _ = socket.close(None).await;
    }
}

/// Open a connection on the API's real-time address and subscribe it to `channel`, having
/// insisted the endpoint admitted both.
async fn subscribed_socket(case: &str, api: &EventApi, channel: &str) -> ClientSocket {
    let mut socket = connected(case, api).await;
    let answered = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": SUBSCRIPTION_ID, "channel": channel}),
    )
    .await;
    assert_eq!(
        answered.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("subscribe_success")),
        "case {case:?}: subscribe must be answered subscribe_success, got {answered:?}"
    );
    socket
}

/// The id every subscription of this suite is made under — the client chooses it, and a `data`
/// frame is addressed by it.
const SUBSCRIPTION_ID: &str = "sub-1";
