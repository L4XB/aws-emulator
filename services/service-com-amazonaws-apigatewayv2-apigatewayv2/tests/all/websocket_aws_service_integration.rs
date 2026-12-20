// SPDX-License-Identifier: CC0-1.0

//! A WEBSOCKET route whose `AWS` (non-proxy) integration names an AWS SERVICE ACTION of
//! ANOTHER service, driven over a real connection against the service that owns the resource.
//!
//! The RULE every table below is one slice of: **an `AWS` integration of a WebSocket route
//! whose `IntegrationUri` names an AWS service action — the documented form
//! `arn:aws:apigateway:{region}:{subdomain.service|service}:path|action/{service_api}`,
//! whose Lambda function-invoking action is one case and not the only one — PERFORMS that
//! action against the service that owns it, with the parameters the integration's own request
//! template RENDERED into that api's wire form, under a session of the role its
//! `CredentialsArn` names; what the route answers is that service's own answer document, the
//! refusal it stated included, and never the gateway's own `Internal server error`.**
//!
//! Nothing asserted here is a value this emulator fills in for a route: every message is read
//! back off the queue THAT service holds, every refusal is the one it stated for the call, and
//! the permission-dependent behaviour is decided by the role record IAM holds — which is why
//! Amazon SQS, IAM and the token service are mounted beside this one on one engine.
//!
//! The suites that own the steps BEFORE the integration are not restated here: the handshake's
//! own statuses and the route selection are `websocket_transport_data_plane.rs`, and the
//! request-template and response-template rules of this same integration type are
//! `websocket_non_proxy_integration.rs`.

use std::sync::Arc;
use std::time::Duration;

use futures_util::SinkExt;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio_tungstenite::tungstenite::Message;

use crate::api_lifecycle::REGION;
use crate::websocket_transport_data_plane::{
    create_api, create_integration, create_integration_response, create_route, create_stage,
    exchanged_reply, handshake_at, ClientSocket,
};

/// The stage every case dials.
const STAGE: &str = "prod";

/// The route key every case's frames select.
const ROUTE_KEY: &str = "send";

/// The name of the role an integration names, and of the inline policy its grants are written
/// as.
const ROLE_NAME: &str = "apigatewayv2-websocket-queue";
const INLINE_POLICY: &str = "queue-actions";

/// The IAM actions the rows below grant and withhold (`<arnNamespace>:<OperationName>`).
const SEND_MESSAGE_ACTION: &str = "sqs:SendMessage";
const RECEIVE_MESSAGE_ACTION: &str = "sqs:ReceiveMessage";

/// The sentence the gateway's own frame carries for a call its route produced no reply for —
/// the answer every one of these cases must NOT read.
const INTERNAL_MESSAGE: &str = "Internal server error";

/// How long a poll waits for a condition to hold, and how long one turn of it waits before
/// looking again.
///
/// Generous on purpose: what is waited for is the CONDITION — a message answered off the queue
/// — re-read until it holds, so a slow or loaded host only takes more turns of the loop.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// This service, Amazon SQS, IAM and the token service over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: the action a route's integration performs is
/// dispatched back into this same router, so the queue it sends to is the queue this suite
/// created and the role it is performed under is the record IAM holds.
fn emulator_with_queues() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite signs nothing: the `Authorization` it sends carries only the credential scope,
    // which is where a service reads the Region and the caller's access key id. The
    // INTEGRATION's own call is signed by this emulator, with the session it minted.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
/// request. The signature is never checked here.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLEACCOUNTKEY/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One Amazon SQS call that must be served (`awsJson1_0`, `AmazonSQS.<Operation>`).
async fn sqs(emulator: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).to_string()))
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {operation}, got {status} with {parsed}"
    );
    parsed
}

/// One awsQuery call to IAM that must be served.
async fn iam(emulator: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, String)]) {
    let mut form = ::url::form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-08");
    for (name, value) in params {
        form.append_pair(name, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(bytes::Bytes::from(form.finish()))
        .expect("the test request is well formed");
    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from iam:{action}, got {status} with {answered}"
    );
}

/// The ARN of the role every integration below names.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/{ROLE_NAME}",
        engine::emulator_account_id()
    )
}

/// The role an integration's `CredentialsArn` names, trusted by API Gateway and carrying
/// `statements` as its inline identity policy — written with IAM's own operations, so the role
/// a session is minted of is the record `iam:CreateRole` wrote.
async fn role(emulator: &MultiServiceRouter, case: &str, statements: Option<Value>) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "apigateway.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        emulator,
        case,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    if let Some(statements) = statements {
        granted(emulator, case, statements).await;
    }
    role_arn()
}

/// Write `statements` as that role's inline identity policy, which is how a grant is ADDED to
/// a role that already exists.
async fn granted(emulator: &MultiServiceRouter, case: &str, statements: Value) {
    let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    iam(
        emulator,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE_NAME.to_string()),
            ("PolicyName", INLINE_POLICY.to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
}

/// A statement granting `actions` on `resource` alone, which is what scopes a role's
/// permission to ONE queue.
fn grant_on(actions: &[&str], resource: &str) -> Value {
    json!([{ "Effect": "Allow", "Action": actions, "Resource": resource }])
}

/// A queue of this account, created through the service that owns queues; answers
/// `(url, arn)`.
async fn queue(emulator: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(emulator, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        emulator,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}

/// The messages on `url` right now, read through that service's own `ReceiveMessage` — with
/// the long poll a consumer of a queue reads one with, which is how the recorded client reads
/// this queue.
async fn received(emulator: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let answered = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": 2 }),
    )
    .await;
    answered["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The body of the first message that arrives on `url`, re-read until one does or
/// [`POLL_DEADLINE`] passes.
///
/// The wait is for the CONDITION — a message answered off the queue — and nothing asserts on
/// the clock, so a loaded host only takes more turns of the loop.
async fn delivered(emulator: &MultiServiceRouter, case: &str, url: &str) -> String {
    let mut waited = Duration::ZERO;
    loop {
        let messages = received(emulator, case, url).await;
        if let Some(body) = messages.first().and_then(|message| message["Body"].as_str()) {
            return body.to_string();
        }
        assert!(
            waited < POLL_DEADLINE,
            "case {case:?}: expected a message on {url:?}, and none arrived"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
        waited += POLL_INTERVAL;
    }
}

/// The `IntegrationUri` of an integration naming a queue action in the `path` form: that
/// api's own REST path for a queue, `path/{account-id}/{queue-name}`.
fn queue_path_uri(name: &str) -> String {
    format!(
        "arn:aws:apigateway:{REGION}:sqs:path/{}/{name}",
        engine::emulator_account_id()
    )
}

/// An `AWS` (non-proxy) integration over `uri`, rendering `template` for every call and
/// performed under the role `credentials_arn` names.
fn aws_integration(uri: &str, template: &str, credentials_arn: &str) -> Value {
    json!({
        "integrationType": "AWS",
        "integrationUri": uri,
        "integrationMethod": "POST",
        "credentialsArn": credentials_arn,
        "requestTemplates": { "application/json": template }
    })
}

/// One api serving [`ROUTE_KEY`] with `integration` on a deployed [`STAGE`]. A `two_way` route
/// gets a route response — "to define a two-way route, create a route response" — and an
/// integration response that selects every status the call can produce, so what the client
/// reads back is the document the service answered.
///
/// Answers the `host:port` of the socket the api announces.
async fn given_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    integration: Value,
    two_way: bool,
) -> String {
    let api = create_api(emulator, case, name).await;
    let integration_id = create_integration(emulator, case, &api.api_id, integration).await;
    if two_way {
        create_integration_response(
            emulator,
            case,
            &api.api_id,
            &integration_id,
            json!({ "integrationResponseKey": "$default" }),
        )
        .await;
    }
    create_route(emulator, case, &api.api_id, ROUTE_KEY, &integration_id, two_way).await;
    create_stage(emulator, case, &api.api_id, STAGE, true).await;
    api.authority
}

/// The reply frame as the DOCUMENT it is: a client of such a route parses one wire whether
/// its call was served or refused, which is what this suite reads every answer through.
fn document(case: &str, reply: &str) -> Value {
    serde_json::from_str(reply).unwrap_or_else(|error| {
        panic!("case {case:?}: the reply must be the document the service answered, got {reply:?}: {error}")
    })
}

/// Dial `authority`'s stage, as a WebSocket client library does.
async fn connected(case: &str, authority: &str) -> ClientSocket {
    handshake_at(case, authority, &format!("/{STAGE}"))
        .await
        .unwrap_or_else(|status| {
            panic!("case {case:?}: the handshake must be completed, got {status}")
        })
}

/// RULE: the action the rendered form names is PERFORMED against the service that owns the
/// resource, and a TWO-WAY route reads that service's own answer document back.
///
/// The rows differ along what the rule generalises over: which FORM of the `IntegrationUri`
/// names the call (`path/{account-id}/{queue-name}`, `path/{queue-name}` alone, and
/// `action/{ActionName}` with the queue rendered into the request instead), which ACTION it
/// names, whether the action's own answer carries a result at all, and what the MESSAGE the
/// frame carries is made of.
#[tokio::test]
async fn an_aws_service_integration_performs_the_action_the_rendered_form_names() {
    /// One case: what a failing assertion calls it, the queue its api addresses, the URI form,
    /// the request template, and the element the answer the client reads must carry.
    struct Row {
        case: &'static str,
        name: &'static str,
        /// The `IntegrationUri`, as a function of the queue's own name.
        uri: fn(&str) -> String,
        /// The request template, as a function of `(the url CreateQueue handed back, the
        /// queue's own `{account}/{name}` pair)`.
        template: fn(&str, &str) -> String,
        answered: &'static str,
        /// The message the frame carries, and `None` for a row whose action sends none.
        message: Option<&'static str>,
    }
    let path = |name: &str| format!("{}/{name}", engine::emulator_account_id());
    /// The template every row that SENDS the frame's message renders: the action, and the
    /// message read out of the frame and encoded as that wire form carries a value.
    const SEND_TEMPLATE: &str =
        "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))";
    let rows: &[Row] = &[
        Row {
            case: "the path form naming the account and the queue",
            name: "path-form",
            uri: queue_path_uri,
            template: |_url, _pair| SEND_TEMPLATE.to_string(),
            answered: "SendMessageResponse",
            message: Some("hello from the socket"),
        },
        Row {
            case: "the path form naming the queue alone",
            name: "bare-path-form",
            uri: |name| format!("arn:aws:apigateway:{REGION}:sqs:path/{name}"),
            template: |_url, _pair| SEND_TEMPLATE.to_string(),
            answered: "SendMessageResponse",
            message: Some("a second queue, a second socket"),
        },
        Row {
            case: "the action form with the queue's own pair rendered into the request",
            name: "action-form",
            uri: |_name| format!("arn:aws:apigateway:{REGION}:sqs:action/SendMessage"),
            template: |_url, pair| format!("QueueUrl={pair}&{SEND_TEMPLATE}"),
            answered: "SendMessageResponse",
            message: Some("named in the request"),
        },
        Row {
            case: "the action form with the url CreateQueue handed back rendered into the request",
            name: "announced-url-form",
            uri: |_name| format!("arn:aws:apigateway:{REGION}:sqs:action/SendMessage"),
            template: |url, _pair| format!("QueueUrl={url}&{SEND_TEMPLATE}"),
            answered: "SendMessageResponse",
            message: Some("named by the url the create handed back"),
        },
        Row {
            case: "a message carrying the characters the form encoding exists for",
            name: "encoded-form",
            uri: queue_path_uri,
            template: |_url, _pair| SEND_TEMPLATE.to_string(),
            answered: "SendMessageResponse",
            message: Some("a b&c=d+e%f"),
        },
        Row {
            case: "an action whose own output declares no member",
            name: "purge-form",
            uri: queue_path_uri,
            template: |_url, _pair| "Action=PurgeQueue".to_string(),
            answered: "PurgeQueueResponse",
            message: None,
        },
    ];
    for row in rows {
        let case = row.case;
        let emulator = emulator_with_queues();
        let (url, arn) = queue(&emulator, case, row.name).await;
        // Every action of the queue, scoped to this queue alone: which action each row
        // performs is the row's, and the grant is not what any row here tests.
        let credentials = role(&emulator, case, Some(grant_on(&["sqs:*"], &arn))).await;
        let template = (row.template)(&url, &path(row.name));
        let authority = given_api(
            &emulator,
            case,
            row.name,
            aws_integration(&(row.uri)(row.name), &template, &credentials),
            true,
        )
        .await;
        let mut socket = connected(case, &authority).await;
        let frame = json!({
            "action": ROUTE_KEY,
            "message": row.message.unwrap_or_default(),
        })
        .to_string();
        let reply = exchanged_reply(case, &mut socket, &frame).await;
        assert!(
            !reply.contains(INTERNAL_MESSAGE),
            "case {case:?}: expected the service's own answer, got the gateway's own frame \
             {reply:?}"
        );
        let answered = document(case, &reply);
        let result = &answered[row.answered];
        assert!(
            result.is_object(),
            "case {case:?}: expected the answer to carry {:?}, got {answered}",
            row.answered
        );
        let Some(message) = row.message else {
            continue;
        };
        let body = delivered(&emulator, case, &url).await;
        assert_eq!(
            body, message,
            "case {case:?}: expected the frame's message on {url:?}, got {body:?}"
        );
        // The id of the message the queue really took, as the service's own answer named it:
        // it is how a two-way client correlates the message it just sent.
        let named = result["SendMessageResult"]["MessageId"].as_str();
        assert!(
            named.is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected the answer to name the MessageId, got {answered}"
        );
    }
}

/// RULE: the call is made under a SESSION OF THE ROLE the integration names, so a role that
/// does not hold the action's permission performs nothing and the route answers THAT SERVICE'S
/// own refusal — and a grant added to the role takes effect on the next frame.
#[tokio::test]
async fn a_queue_action_is_refused_until_the_role_holds_its_grant() {
    let case = "a send withheld until the role is granted it";
    let emulator = emulator_with_queues();
    let (url, arn) = queue(&emulator, case, "grant-dependent").await;
    // The role starts holding a grant for ANOTHER action on the same queue, so what decides
    // the call is the action's own permission and not the existence of a policy.
    let credentials = role(
        &emulator,
        case,
        Some(grant_on(&[RECEIVE_MESSAGE_ACTION], &arn)),
    )
    .await;
    let authority = given_api(
        &emulator,
        case,
        "grant-dependent",
        aws_integration(
            &queue_path_uri("grant-dependent"),
            "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))",
            &credentials,
        ),
        true,
    )
    .await;
    let mut socket = connected(case, &authority).await;
    let frame = json!({ "action": ROUTE_KEY, "message": "withheld" }).to_string();
    let refused = exchanged_reply(case, &mut socket, &frame).await;
    assert!(
        !refused.contains(INTERNAL_MESSAGE),
        "case {case:?}: expected the queue api's own refusal, got the gateway's own frame \
         {refused:?}"
    );
    // The CLASS that service states for a call the caller may not make, read off the document
    // it answers a fault in.
    let stated = document(case, &refused);
    assert_eq!(
        stated["Error"]["Code"].as_str(),
        Some("AccessDenied"),
        "case {case:?}: expected the queue api's own refusal, got {stated}"
    );
    // The refused call was MADE and answered before the frame was, so the queue is empty now
    // rather than eventually: nothing was sent to it.
    let waiting = received(&emulator, case, &url).await;
    assert!(
        waiting.is_empty(),
        "case {case:?}: expected nothing on the queue before the grant, got {waiting:?}"
    );
    // The grant is added to the role IAM holds, and the withheld route delivers.
    granted(
        &emulator,
        case,
        grant_on(&[RECEIVE_MESSAGE_ACTION, SEND_MESSAGE_ACTION], &arn),
    )
    .await;
    let granted_frame = json!({ "action": ROUTE_KEY, "message": "granted" }).to_string();
    let served = document(case, &exchanged_reply(case, &mut socket, &granted_frame).await);
    let named = served["SendMessageResponse"]["SendMessageResult"]["MessageId"].as_str();
    assert!(
        named.is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the send's own result once the grant was added, got {served}"
    );
    let body = delivered(&emulator, case, &url).await;
    assert_eq!(
        body, "granted",
        "case {case:?}: expected the granted frame's message on the queue, got {body:?}"
    );
}

/// RULE: a call the service REFUSED is that service's refusal RELAYED — its own class and its
/// own sentence — and never the gateway's `Internal server error`, which is what a client
/// tells its own bad request from a gateway fault by.
#[tokio::test]
async fn a_call_the_queue_api_refused_relays_that_services_own_fault() {
    /// One case: the request template the api renders, the frame sent, and the class and the
    /// value the sentence the service stated must name.
    struct Row {
        case: &'static str,
        name: &'static str,
        template: &'static str,
        frame: Value,
        code: &'static str,
        names: &'static str,
    }
    // Rows differ along WHICH fault the call carries: a frame carrying nothing for the member
    // the template reads onto a required parameter, and a parameter value that api will not
    // take.
    let rows: &[Row] = &[
        Row {
            case: "a frame carrying no message body",
            name: "no-body",
            template: "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))",
            frame: json!({ "action": ROUTE_KEY }),
            code: "MissingParameter",
            names: "MessageBody",
        },
        Row {
            case: "a read asking for more messages than the parameter admits",
            name: "too-many",
            // "Valid values: 1 to 10" (`ReceiveMessageRequest$MaxNumberOfMessages`), so 11 is
            // one past the published maximum.
            template: "Action=ReceiveMessage&MaxNumberOfMessages=11",
            frame: json!({ "action": ROUTE_KEY }),
            code: "InvalidParameterValue",
            names: "MaxNumberOfMessages",
        },
    ];
    for row in rows {
        let case = row.case;
        let emulator = emulator_with_queues();
        let (_url, arn) = queue(&emulator, case, row.name).await;
        let credentials = role(&emulator, case, Some(grant_on(&["sqs:*"], &arn))).await;
        let authority = given_api(
            &emulator,
            case,
            row.name,
            aws_integration(&queue_path_uri(row.name), row.template, &credentials),
            true,
        )
        .await;
        let mut socket = connected(case, &authority).await;
        let reply = exchanged_reply(case, &mut socket, &row.frame.to_string()).await;
        assert!(
            !reply.contains(INTERNAL_MESSAGE),
            "case {case:?}: expected the queue api's own fault, got the gateway's own frame \
             {reply:?}"
        );
        // The class and the sentence that service stated, read off the document it answers a
        // fault in: neither of them is this gateway's wording.
        let stated = document(case, &reply);
        assert_eq!(
            stated["Error"]["Code"].as_str(),
            Some(row.code),
            "case {case:?}: expected the fault class {:?}, got {stated}",
            row.code
        );
        let sentence = stated["Error"]["Message"].as_str().unwrap_or_default();
        assert!(
            sentence.contains(row.names),
            "case {case:?}: expected the sentence to name {:?}, got {sentence:?}",
            row.names
        );
    }
}

/// RULE, on the leg that sends nothing back: a ONE-WAY route (one declaring no route response)
/// still PERFORMS its integration, so the frame reaches the queue even though the client reads
/// nothing.
///
/// The rows differ along how the CONFIGURATION states the call — which key the template is
/// written under and how the integration selects it, the pass-through behaviour beside it, the
/// header the integration maps onto the request, and which route key the frame selects — all of
/// which the AWS recipe for wiring a route to a queue varies and none of which changes what the
/// queue receives.
#[tokio::test]
async fn a_one_way_route_performs_the_action_and_answers_nothing() {
    /// One case: the queue its api addresses, the integration as the configuration states it
    /// (as a function of the URI and the role), the frame sent, and the body the queue owes.
    struct Row {
        case: &'static str,
        name: &'static str,
        integration: fn(&str, &str) -> Value,
        frame: Value,
        body: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "the template keyed by the frame's own content type",
            name: "one-way",
            integration: |uri, credentials| {
                aws_integration(
                    uri,
                    "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))",
                    credentials,
                )
            },
            frame: json!({ "action": ROUTE_KEY, "message": "one way" }),
            body: "one way",
        },
        Row {
            case: "the template keyed by the escaped catch-all the console writes",
            name: "escaped-key",
            integration: |uri, credentials| {
                json!({
                    "integrationType": "AWS",
                    "integrationUri": uri,
                    "integrationMethod": "POST",
                    "credentialsArn": credentials,
                    "templateSelectionExpression": r"\$default",
                    "passthroughBehavior": "NEVER",
                    "requestTemplates": {
                        "$default":
                            "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))"
                    }
                })
            },
            frame: json!({ "action": ROUTE_KEY, "message": "keyed by the catch-all" }),
            body: "keyed by the catch-all",
        },
        Row {
            case: "the integration also mapping the media type onto the request",
            name: "mapped-header",
            integration: |uri, credentials| {
                json!({
                    "integrationType": "AWS",
                    "integrationUri": uri,
                    "integrationMethod": "POST",
                    "credentialsArn": credentials,
                    "requestParameters": {
                        "integration.request.header.Content-Type":
                            "'application/x-www-form-urlencoded'"
                    },
                    "requestTemplates": {
                        "application/json":
                            "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))"
                    }
                })
            },
            frame: json!({ "action": ROUTE_KEY, "message": "a mapped media type" }),
            body: "a mapped media type",
        },
        Row {
            case: "the whole frame rendered as the message, unencoded",
            name: "raw-frame",
            integration: |uri, credentials| {
                aws_integration(uri, "Action=SendMessage&MessageBody=$input.body", credentials)
            },
            frame: json!({ "action": ROUTE_KEY, "message": "the frame itself" }),
            body: r#"{"action":"send","message":"the frame itself"}"#,
        },
        Row {
            case: "a message attribute rendered beside the body",
            name: "with-attribute",
            integration: |uri, credentials| {
                // The form that api's query interface spells one entry of `MessageAttributes`
                // in: the name, and the members of its value under `.Value.`.
                aws_integration(
                    uri,
                    "Action=SendMessage&MessageBody=$util.urlEncode($input.path('$.message'))\
                     &MessageAttribute.1.Name=routeKey\
                     &MessageAttribute.1.Value.DataType=String\
                     &MessageAttribute.1.Value.StringValue=$util.urlEncode($context.routeKey)",
                    credentials,
                )
            },
            frame: json!({ "action": ROUTE_KEY, "message": "beside an attribute" }),
            body: "beside an attribute",
        },
    ];
    for row in rows {
        let case = row.case;
        let emulator = emulator_with_queues();
        let (url, arn) = queue(&emulator, case, row.name).await;
        let credentials = role(&emulator, case, Some(grant_on(&[SEND_MESSAGE_ACTION], &arn))).await;
        let authority = given_api(
            &emulator,
            case,
            row.name,
            (row.integration)(&queue_path_uri(row.name), &credentials),
            false,
        )
        .await;
        let mut socket = connected(case, &authority).await;
        socket
            .send(Message::Text(row.frame.to_string().into()))
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must be sent, got {error}"));
        let body = delivered(&emulator, case, &url).await;
        assert_eq!(
            body, row.body,
            "case {case:?}: expected the frame's message on {url:?}, got {body:?}"
        );
    }
}
