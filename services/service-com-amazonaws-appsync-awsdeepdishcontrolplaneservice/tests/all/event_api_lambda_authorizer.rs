// SPDX-License-Identifier: CC0-1.0

//! An Event API whose authorization providers include `AWS_LAMBDA`, driven end to end over
//! real sockets: the authorizer is created through AWS Lambda's own API, the connection and
//! the subscribe are frames on a WebSocket the client opened on the API's real-time address,
//! and the publish is a POST to the address the API published.
//!
//! The rule these cases assert, one level above the recorded case (one authorizer, one
//! namespace, one subscriber):
//!
//! > For a call of an Event API's data plane whose authorization modes include the provider
//! > `AWS_LAMBDA`, AppSync INVOKES the function that provider's `lambdaAuthorizerConfig`
//! > names, once per call, with an event naming WHICH call it is, and serves the call only
//! > where the function answered `isAuthorized` — so a connection, a subscribe and a publish
//! > presenting one and the same token are decided separately. What the function published
//! > beside that decision is what a channel namespace's handler reads as `ctx.identity`. A
//! > call the authorizer DENIED is refused with AppSync's unauthorized sentence, and a call
//! > whose authorizer AppSync may not invoke — the function's own resource-based policy
//! > granting `appsync.amazonaws.com` no `lambda:InvokeFunction` on it — was never judged, so
//! > it is refused as a bad request and nothing is published.
//!
//! The rows span what the rule generalises over: which operations one token is granted (each
//! of the three alone, two of them together, and none), which call presents it, and whether
//! the authorizer's invocation is granted at all.
//!
//! Two services have to agree for the rule to hold — AWS Lambda runs the authorizer and holds
//! the policy that admits its invocation, and AppSync decides each call from what the function
//! answered — so both are mounted over one engine here, and a row passes only when the frame
//! or the answer really comes back over the socket.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{
    appsync, auth_subprotocols, create_configured_event_api, create_namespace_body, delivered_to,
    exchange, handshake, post_with_fields, ClientSocket, EventApi,
};
use crate::event_api_direct_lambda_broadcast::{
    create_function, emulator_with_lambda, lambda_call,
};

/// The authorizer function every API of this suite names.
const AUTHORIZER: &str = "appsync-event-authorizer";

/// The statement id the invocation grant is written under, and the action and principal it
/// grants: AppSync invokes an authorizer as its own service principal, and "Invoke … requires
/// permission for the `lambda:InvokeFunction` action".
const STATEMENT_ID: &str = "appsync-invoke";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";
const APPSYNC_PRINCIPAL: &str = "appsync.amazonaws.com";

/// The channel namespace every case publishes to, and the channel within it.
const NAMESPACE: &str = "orders";
const CHANNEL: &str = "/orders/eu";

/// The subscription id a subscriber makes its subscription under.
const SUBSCRIPTION_ID: &str = "sub-1";

/// The class and the sentence AppSync refuses an unauthorized call with, and the class it
/// refuses a call whose authorizer it could not ask with.
const UNAUTHORIZED: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "You are not authorized to make this call.";
const BAD_REQUEST: &str = "BadRequestException";

/// The operation names the authorizer's event calls the three calls of this plane by.
const CONNECT_OPERATION: &str = "EVENT_CONNECT";
const SUBSCRIBE_OPERATION: &str = "EVENT_SUBSCRIBE";
const PUBLISH_OPERATION: &str = "EVENT_PUBLISH";

/// The authorizer every case is decided by.
///
/// It answers from the EVENT alone: the token names the operations it is granted, as
/// `granted:<operation>[,<operation>]`, and the function authorizes the call only where the
/// operation its event names is one of them. Beside the decision it publishes what its event
/// said about the call, which is what a namespace's handler then reads as `ctx.identity`.
fn authorizer_source() -> String {
    "def handler(event, context):\n\
     \x20   token = event.get(\"authorizationToken\") or \"\"\n\
     \x20   granted = token.split(\":\")[-1].split(\",\") if \":\" in token else []\n\
     \x20   request = event.get(\"requestContext\") or {}\n\
     \x20   operation = request.get(\"operation\")\n\
     \x20   return {\n\
     \x20       \"isAuthorized\": operation in granted,\n\
     \x20       \"handlerContext\": {\n\
     \x20           \"operation\": operation,\n\
     \x20           \"channel\": request.get(\"channel\"),\n\
     \x20           \"namespace\": request.get(\"channelNamespaceName\"),\n\
     \x20           \"apiId\": request.get(\"apiId\"),\n\
     \x20           \"trace\": (event.get(\"requestHeaders\") or {}).get(\"x-trace\"),\n\
     \x20       },\n\
     \x20   }\n"
        .to_string()
}

/// The namespace's own `onPublish` handler: it publishes each event with what the authorizer
/// published about the caller, so what reaches a subscriber SHOWS the authorizer's answer.
const IDENTITY_HANDLER: &str = "export function onPublish(ctx) {\n  \
     return ctx.events.map((e) => ({id: e.id, payload: {nonce: e.payload.nonce, \
     identity: ctx.identity}}))\n}";

/// A token granting `operations`, in the form [`authorizer_source`] reads.
fn token(operations: &[&str]) -> String {
    format!("granted:{}", operations.join(","))
}

/// The `eventConfig` of an API every one of whose calls is decided by the authorizer
/// `authorizer_arn` names.
fn lambda_event_config(authorizer_arn: &str) -> Value {
    let modes = json!([{"authType": "AWS_LAMBDA"}]);
    json!({
        "authProviders": [{
            "authType": "AWS_LAMBDA",
            "lambdaAuthorizerConfig": {"authorizerUri": authorizer_arn},
        }],
        "connectionAuthModes": modes,
        "defaultPublishAuthModes": modes,
        "defaultSubscribeAuthModes": modes,
    })
}

/// Grant `appsync.amazonaws.com` the invocation of the authorizer, as a client does beside
/// creating the API: "Grants a principal permission to use a function" (`AddPermission`).
async fn grant_the_invocation(router: &MultiServiceRouter, api_arn: &str) {
    let (status, granted) = lambda_call(
        router,
        "POST",
        &format!("/2015-03-31/functions/{AUTHORIZER}/policy"),
        Some(json!({
            "StatementId": STATEMENT_ID,
            "Action": INVOKE_ACTION,
            "Principal": APPSYNC_PRINCIPAL,
            "SourceArn": api_arn,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: AddPermission must answer 201, got {status} with {granted}"
    );
}

/// Take that grant away again, which is what leaves AppSync unable to invoke the authorizer.
async fn revoke_the_invocation(router: &MultiServiceRouter) {
    let (status, answered) = lambda_call(
        router,
        "DELETE",
        &format!("/2015-03-31/functions/{AUTHORIZER}/policy/{STATEMENT_ID}"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "setup: RemovePermission must answer 204, got {status} with {answered}"
    );
}

/// What one case's setup hands it: the emulator, the API and the ARN the API is named by.
struct Arranged {
    router: MultiServiceRouter,
    api: EventApi,
    api_arn: String,
}

/// Create the authorizer, an Event API decided by it, the namespace every case publishes to,
/// and the grant that lets AppSync invoke it.
async fn arranged(name: &str) -> Arranged {
    let router = emulator_with_lambda();
    let authorizer_arn = create_function(&router, AUTHORIZER, &authorizer_source()).await;
    let api =
        create_configured_event_api(&router, name, lambda_event_config(&authorizer_arn)).await;
    // The ARN the API publishes for itself, which is the resource an invocation made on its
    // behalf is narrowed to.
    let (status, read) = appsync(&router, "GET", &format!("/v2/apis/{}", api.api_id), None).await;
    assert_eq!(status, 200, "setup: GetApi must answer 200, got {read}");
    let api_arn = read["api"]["apiArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: GetApi reports no apiArn: {read}"))
        .to_string();
    grant_the_invocation(&router, &api_arn).await;
    create_namespace_body(
        &router,
        &api.api_id,
        json!({"name": NAMESPACE, "codeHandlers": IDENTITY_HANDLER}),
    )
    .await;
    Arranged {
        router,
        api,
        api_arn,
    }
}

/// Open a real-time connection presenting `token` and answer the frame its `connection_init`
/// was answered with, with the socket it is on.
async fn connection_init(case: &str, api: &EventApi, token: &str) -> (ClientSocket, Value) {
    let mut socket = handshake(
        case,
        api,
        "/event/realtime",
        &auth_subprotocols(&json!({"host": api.http, "authorization": token})),
    )
    .await
    .unwrap_or_else(|status| {
        panic!("case {case:?}: the opening handshake must complete, got {status}")
    });
    let answered = exchange(case, &mut socket, &json!({"type": "connection_init"}))
        .await
        .unwrap_or_else(|| panic!("case {case:?}: a connection_init must be answered"));
    (socket, answered)
}

/// Publish one event to [`CHANNEL`] presenting `token`.
async fn publish_with(case: &str, api: &EventApi, token: &str, nonce: &str) -> (u16, Value) {
    post_with_fields(
        case,
        api,
        "/event",
        "POST",
        &json!({
            "channel": CHANNEL,
            "events": [json!({"nonce": nonce}).to_string()],
        }),
        &[("authorization", token), ("x-trace", nonce)],
    )
    .await
}

/// The `(errorType, message)` pairs one refusal states, in the order it states them.
fn errors(document: &Value) -> Vec<(Option<String>, Option<String>)> {
    document["errors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["errorType"].as_str().map(str::to_string),
                entry["message"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// The refusal every call the authorizer DENIED carries: the class, and AppSync's own sentence
/// for a call it judged and refused.
fn denied() -> Vec<(Option<String>, Option<String>)> {
    vec![(
        Some(UNAUTHORIZED.to_string()),
        Some(UNAUTHORIZED_MESSAGE.to_string()),
    )]
}

#[tokio::test]
async fn an_event_apis_lambda_authorizer_decides_each_call_of_the_plane_on_its_own() {
    let Arranged {
        router: _router,
        api,
        ..
    } = arranged("Events_authorizer_per_call").await;

    // The rows span which operations one token is granted: each of the three alone, two of
    // them together, and none at all — and each row presents its token on ALL THREE calls, so
    // what a row pins is that the decision follows the operation and not the token.
    let rows: &[(&str, Vec<&str>)] = &[
        ("a token granted the connection alone", vec![CONNECT_OPERATION]),
        ("a token granted the subscribe alone", vec![SUBSCRIBE_OPERATION]),
        ("a token granted the publish alone", vec![PUBLISH_OPERATION]),
        (
            "a token granted the connection and the subscribe",
            vec![CONNECT_OPERATION, SUBSCRIBE_OPERATION],
        ),
        (
            "a token granted every call",
            vec![CONNECT_OPERATION, SUBSCRIBE_OPERATION, PUBLISH_OPERATION],
        ),
        ("a token granted nothing at all", Vec::new()),
    ];
    for (case, granted) in rows {
        let token = token(granted);
        let connects = granted.contains(&CONNECT_OPERATION);
        let subscribes = granted.contains(&SUBSCRIBE_OPERATION);
        let publishes = granted.contains(&PUBLISH_OPERATION);

        // The connection: acked where the authorizer admitted the connect, and ended with the
        // conversation's own refusal where it denied one.
        let (mut socket, answered) = connection_init(case, &api, &token).await;
        if connects {
            assert_eq!(
                answered["type"].as_str(),
                Some("connection_ack"),
                "case {case:?}: an admitted connection is acked, got {answered}"
            );
        } else {
            assert_eq!(
                (answered["type"].as_str(), errors(&answered)),
                (Some("connection_error"), denied()),
                "case {case:?}: a denied connection is refused, got {answered}"
            );
        }

        // The subscribe, on a connection that was acked: the authorizer decides it for itself.
        if connects {
            let answered = exchange(
                case,
                &mut socket,
                &json!({"type": "subscribe", "id": SUBSCRIPTION_ID, "channel": CHANNEL}),
            )
            .await
            .unwrap_or_else(|| panic!("case {case:?}: a subscribe must be answered"));
            if subscribes {
                assert_eq!(
                    answered["type"].as_str(),
                    Some("subscribe_success"),
                    "case {case:?}: an admitted subscribe is recorded, got {answered}"
                );
            } else {
                assert_eq!(
                    (answered["type"].as_str(), errors(&answered)),
                    (Some("subscribe_error"), denied()),
                    "case {case:?}: a denied subscribe is refused, got {answered}"
                );
            }
        }
        let _ = socket.close(None).await;

        // The publish, over the API's own HTTP endpoint.
        let (status, answered) = publish_with(case, &api, &token, "n").await;
        if publishes {
            assert_eq!(
                (status, answered["successful"].as_array().map(Vec::len)),
                (200, Some(1)),
                "case {case:?}: an admitted publish is accepted, got {status} with {answered}"
            );
        } else {
            assert_eq!(
                (status, errors(&answered)),
                (401, denied()),
                "case {case:?}: a denied publish is refused, got {status} with {answered}"
            );
        }
    }
}

#[tokio::test]
async fn what_the_authorizer_published_reaches_the_namespaces_handler_as_its_identity() {
    let Arranged {
        router: _router,
        api,
        ..
    } = arranged("Events_authorizer_identity").await;
    let case = "a publish admitted by the authorizer";
    let token = token(&[CONNECT_OPERATION, SUBSCRIBE_OPERATION, PUBLISH_OPERATION]);

    let (mut socket, answered) = connection_init(case, &api, &token).await;
    assert_eq!(
        answered["type"].as_str(),
        Some("connection_ack"),
        "case {case:?}: the connection must be acked, got {answered}"
    );
    let subscribed = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": SUBSCRIPTION_ID, "channel": CHANNEL}),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: a subscribe must be answered"));
    assert_eq!(
        subscribed["type"].as_str(),
        Some("subscribe_success"),
        "case {case:?}: the subscribe must be recorded, got {subscribed}"
    );

    let (status, answered) = publish_with(case, &api, &token, "n1").await;
    assert_eq!(
        (status, answered["successful"].as_array().map(Vec::len)),
        (200, Some(1)),
        "case {case:?}: the publish must be accepted, got {status} with {answered}"
    );
    let delivered = delivered_to(case, &mut socket, SUBSCRIPTION_ID, 1).await;
    // What the authorizer published about THIS publish, read off the event the subscriber
    // received: the handler put `ctx.identity` into the payload, so a frame carrying it proves
    // the authorizer's own answer reached the namespace's code.
    let expected = json!([{
        "nonce": "n1",
        "identity": {
            "handlerContext": {
                "operation": PUBLISH_OPERATION,
                "channel": CHANNEL,
                "namespace": NAMESPACE,
                "apiId": api.api_id,
                "trace": "n1",
            },
        },
    }]);
    assert_eq!(
        json!(delivered),
        expected,
        "case {case:?}: expected the authorizer's published context delivered as {expected}, \
         got {delivered:?}"
    );
    let _ = socket.close(None).await;
}

#[tokio::test]
async fn a_call_whose_authorizer_appsync_may_not_invoke_is_refused_as_a_bad_request() {
    let Arranged {
        router,
        api,
        api_arn,
    } = arranged("Events_authorizer_ungranted").await;
    let token = token(&[CONNECT_OPERATION, PUBLISH_OPERATION]);

    // With the grant in place the authorizer decides the publish, which is the control this
    // case's refusal is told apart from.
    let case = "the authorizer AppSync may invoke";
    let (status, answered) = publish_with(case, &api, &token, "granted").await;
    assert_eq!(
        (status, answered["successful"].as_array().map(Vec::len)),
        (200, Some(1)),
        "case {case:?}: the publish must be accepted, got {status} with {answered}"
    );

    // The grant is taken away, and nothing else changes: the policy is read from AWS Lambda
    // itself on the next call.
    revoke_the_invocation(&router).await;
    let case = "the same authorizer, with the invoke permission taken away";
    let (status, answered) = publish_with(case, &api, &token, "revoked").await;
    assert_eq!(
        (status, errors(&answered)),
        (400, vec![(Some(BAD_REQUEST.to_string()), None)]),
        "case {case:?}: a publish whose authorizer cannot be invoked is refused with the class \
         alone, got {status} with {answered}"
    );

    // And the connection it would have decided is ended rather than acked.
    let (mut socket, answered) = connection_init(case, &api, &token).await;
    assert_eq!(
        (answered["type"].as_str(), errors(&answered)),
        (Some("connection_error"), vec![(Some(BAD_REQUEST.to_string()), None)]),
        "case {case:?}: a connection whose authorizer cannot be invoked is refused, got \
         {answered}"
    );
    let _ = socket.close(None).await;

    // Granting it again admits the very same call, so nothing of the refusal was remembered.
    grant_the_invocation(&router, &api_arn).await;
    let case = "the grant written again";
    let (status, answered) = publish_with(case, &api, &token, "regranted").await;
    assert_eq!(
        (status, answered["successful"].as_array().map(Vec::len)),
        (200, Some(1)),
        "case {case:?}: the publish must be accepted again, got {status} with {answered}"
    );
}
