// SPDX-License-Identifier: CC0-1.0

//! The API KEY a WEBSOCKET api's `$connect` route requires when the api reads it off the
//! connection request's AUTHORIZER rather than off the handshake, driven over the wire: a
//! handshake carrying no key field of its own at all, decided by an authorizer FUNCTION that
//! really ran and named the key the connection is metered under.
//!
//! The rule these rows assert, one level above the recorded case (one api, one `REQUEST`
//! authorizer over one query-string parameter, one enabled key a plan meters, one handshake
//! whose authorizer names it and one whose authorizer names a value the account never issued):
//!
//! > A route that requires an API key is served only to a caller whose call presents a value
//! > the account's records ADMIT, and WHERE that value is read from is the api's own
//! > `ApiKeySelectionExpression`: an expression naming a member of what the request's
//! > authorizer published (`$context.authorizer.<member>`) takes the key from THAT authorizer's
//! > answer for THIS call, after it has decided, so a handshake carrying no key field of its
//! > own is admitted — completing the upgrade and metering the connection, which then serves
//! > the api's other routes — exactly when the authorizer named an enabled key the records
//! > associate with the api stage the call addressed, and is refused with the `execute-api`
//! > endpoint's own `403` `{"message":"Forbidden"}` for any other value, the refusal being
//! > per call: the next handshake is decided by its own authorizer answer and its own reading
//! > of the records.
//!
//! `Api$ApiKeySelectionExpression` is "an API key selection expression. Supported only for
//! WebSocket APIs" (`smithy_query(query="doc", shape="Api",
//! member="ApiKeySelectionExpression")`) and `Route$ApiKeyRequired` "specifies whether an API
//! key is required for the route"; `usageIdentifierKey` is the member AWS documents a Lambda
//! `REQUEST` authorizer returning for metering, which is why an expression naming it and an
//! expression naming another member of the context the same authorizer published are driven
//! side by side here. The key, the plan and the mapping between them are the API Gateway
//! control plane's own records (`CreateApiKey`, `CreateUsagePlan` — "used to specify who can
//! access associated API stages" — and `CreateUsagePlanKey`), which is why THAT service is
//! mounted beside this one on one engine: every key a row is metered under is one that service
//! minted and a plan it associated.
//!
//! What is pinned HERE and nowhere else is that whole path end to end on the socket the api
//! announces: `websocket_connect_api_key.rs` drives the api whose expression names a value of
//! the REQUEST (a header the handshake carries), and the pure resolution of each member an
//! expression can name lives in the unit cases of `service::websocket::api_key`. Nothing below
//! is a value this emulator fills in: every row's key is published by a Lambda function that
//! RAN, which is why AWS Lambda is mounted here too.
//!
//! The rows span what that authorizer publishes for the member the expression names: the
//! enabled key a plan meters for this api stage, an enabled key no plan meters, an enabled key
//! metered for ANOTHER stage of the same api, a value no key of the account carries, a member
//! published empty, no such member at all — and the metered key once more, last, so the
//! sequence states that a refusal closed nothing behind it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_backend_dispatch::{control, given_function};
use crate::websocket_transport_data_plane::{
    dial_loopback, exchanged_reply, ClientSocket, ACTION_SELECTION_EXPRESSION,
};

/// The Region every request below is signed for: the one the Lambda harness creates its
/// functions in, so the apis and the functions their routes front live in one Region.
const REGION: &str = "us-east-1";

/// The stage every handshake addresses, and a second stage of the same api — created but never
/// addressed — that a plan can be associated with instead.
const STAGE: &str = "metered";
const OTHER_STAGE: &str = "other";

/// The identity source the authorizer of every api below is configured with: one query-string
/// parameter of the handshake, a spelling `Authorizer$IdentitySource` documents for a WebSocket
/// api ("the identity source can be headers, query string parameters, stage variables, and
/// context parameters").
const IDENTITY_SOURCE: &str = "route.request.querystring.who";

/// The two `ApiKeySelectionExpression`s driven here, both naming a member of what the
/// connection request's authorizer published: the member AWS documents an authorizer returning
/// for metering, and another member of the context that same answer carries.
const USAGE_IDENTIFIER_KEY_EXPRESSION: &str = "$context.authorizer.usageIdentifierKey";
const PUBLISHED_MEMBER_EXPRESSION: &str = "$context.authorizer.meterKey";

/// The message route an admitted connection then calls, and the frame a client sends to select
/// it through the api's `RouteSelectionExpression`.
const MESSAGE_ROUTE: &str = "me";
const MESSAGE_FRAME: &str = r#"{"action":"me"}"#;

/// A value no api key of the account carries: the row whose authorizer names a key the account
/// never issued. [`given_keys`] checks no key it created carries it, so the row cannot silently
/// become an admitted one.
const UNISSUED_VALUE: &str = "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

/// The status a completed handshake carries (RFC 6455 §4.1), and the refusal the `execute-api`
/// endpoint answers a call no api key admits with.
const SWITCHING_PROTOCOLS: u16 = 101;
const FORBIDDEN: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The status the gateway answers while it has no decision for the connection request at all —
/// which a loaded host produces transiently while the authorizer function's runtime is
/// starting, so a row expecting another answer offers the handshake again until a decision
/// arrives.
const INTERNAL_SERVER_ERROR: u16 = 500;

/// How long a row keeps offering the handshake, and how often it looks: generous, a wait for a
/// DECISION rather than for a span of the clock, and bounding no behaviour any row asserts on.
const DECISION_WAIT: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// This service, the API Gateway control plane that owns api keys and usage plans, and AWS
/// Lambda, on ONE engine, with request authentication off.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// One control-plane create that must answer `201`.
async fn created(emulator: &MultiServiceRouter, case: &str, what: &str, uri: &str, body: Value) -> Value {
    let (status, answered) = control(emulator, "POST", uri, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: {what} must answer 201, got {status} {answered}"
    );
    answered
}

/// One control-plane read that must answer `200`.
async fn fetched(emulator: &MultiServiceRouter, case: &str, what: &str, uri: &str) -> Value {
    let (status, answered) = control(emulator, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {what} must answer 200, got {status} {answered}"
    );
    answered
}

/// The string member `name` of `document`, or the empty string when it names none.
fn text(document: &Value, name: &str) -> String {
    document
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `AuthorizerUri` of a `REQUEST` authorizer fronted by `function_arn`: "a well-formed
/// Lambda function URI, for example,
/// arn:aws:apigateway:{region}:lambda:path/2015-03-31/functions/{function-arn}/invocations"
/// (`Authorizer$AuthorizerUri`).
fn authorizer_uri(function_arn: &str) -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/invocations"
    )
}

/// The `REQUEST` authorizer's own function: it authorizes every connection request it is given
/// — `execute-api:Invoke` on the ARN THAT EVENT carried — and publishes, for the caller the
/// handshake named, the key `keys` maps that caller to, both as the member AWS documents an
/// answer naming for metering and as a member of the context it publishes.
///
/// A caller `keys` maps nothing for is authorized and publishes NO key at all, which is the row
/// whose api reads a member the answer does not carry.
fn metering_authorizer(keys: &Value) -> String {
    format!(
        "KEYS = {keys}\n\
         \n\
         \n\
         def lambda_handler(event, context):\n\
         \x20   who = (event.get(\"queryStringParameters\") or {{}}).get(\"who\", \"\")\n\
         \x20   decision = {{\n\
         \x20       \"principalId\": who,\n\
         \x20       \"policyDocument\": {{\n\
         \x20           \"Version\": \"2012-10-17\",\n\
         \x20           \"Statement\": [{{\n\
         \x20               \"Action\": \"execute-api:Invoke\",\n\
         \x20               \"Effect\": \"Allow\",\n\
         \x20               \"Resource\": event[\"methodArn\"],\n\
         \x20           }}],\n\
         \x20       }},\n\
         \x20       \"context\": {{\"who\": who}},\n\
         \x20   }}\n\
         \x20   key = KEYS.get(who)\n\
         \x20   if key is not None:\n\
         \x20       decision[\"usageIdentifierKey\"] = key\n\
         \x20       decision[\"context\"][\"meterKey\"] = key\n\
         \x20   return decision\n",
        keys = keys,
    )
}

/// The function both routes of every api front: it admits the connection request, and answers
/// a message with the principal the connection's own authorizer named — so a reply proves the
/// metered connection really serves the api's other routes.
const ROUTE_HANDLER: &str = "import json\n\
                             \n\
                             \n\
                             def lambda_handler(event, context):\n\
                             \x20   request_context = event.get(\"requestContext\") or {}\n\
                             \x20   if request_context.get(\"routeKey\") == \"$connect\":\n\
                             \x20       return {\"statusCode\": 200}\n\
                             \x20   authorizer = request_context.get(\"authorizer\") or {}\n\
                             \x20   who = authorizer.get(\"principalId\", \"\")\n\
                             \x20   return {\"statusCode\": 200,\n\
                             \x20           \"body\": json.dumps({\"who\": who})}\n";

/// One api key the account holds: the record's own id and the value IT minted.
struct Key {
    id: String,
    value: String,
}

/// Create one ENABLED api key through the service that OWNS api keys, and answer the id and the
/// value it minted — never a value written here.
async fn api_key(emulator: &MultiServiceRouter, case: &str, name: &str) -> Key {
    let created = created(
        emulator,
        case,
        "CreateApiKey",
        "/apikeys",
        json!({ "name": name, "enabled": true }),
    )
    .await;
    let value = text(&created, "value");
    assert!(
        !value.is_empty(),
        "case {case:?}: CreateApiKey must answer the key value it minted, got {created}"
    );
    Key {
        id: text(&created, "id"),
        value,
    }
}

/// Meter `keys` through one usage plan over `api_stages` — the association that admits a key at
/// an api stage: a plan whose `apiStages` name the pair, plus the `UsagePlanKey` mapping each
/// key into it.
async fn metered(
    emulator: &MultiServiceRouter,
    case: &str,
    plan_name: &str,
    api_stages: Value,
    keys: &[&Key],
) {
    let plan = created(
        emulator,
        case,
        "CreateUsagePlan",
        "/usageplans",
        json!({ "name": plan_name, "apiStages": api_stages }),
    )
    .await;
    let plan_id = text(&plan, "id");
    for key in keys {
        created(
            emulator,
            case,
            "CreateUsagePlanKey",
            &format!("/usageplans/{plan_id}/keys"),
            json!({ "keyId": key.id, "keyType": "API_KEY" }),
        )
        .await;
    }
}

/// One api of a case, with the socket its `ApiEndpoint` announces.
struct Deployed {
    api_id: String,
    /// The `host:port` of the api's own socket, read off the announced `ApiEndpoint`, so a row
    /// dials the address the service reported.
    authority: String,
}

/// Create a WEBSOCKET api whose api key is selected by `selection_expression`, with `stages`
/// created on it, and read back the expression the stored api reports.
async fn given_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    selection_expression: &str,
    stages: &[&str],
) -> Deployed {
    let api = created(
        emulator,
        case,
        "CreateApi",
        "/v2/apis",
        json!({
            "name": name,
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": ACTION_SELECTION_EXPRESSION,
            "apiKeySelectionExpression": selection_expression,
        }),
    )
    .await;
    let api_id = text(&api, "apiId");
    let announced = text(&api, "apiEndpoint");
    let authority = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| {
            panic!("case {case:?}: a WEBSOCKET api must announce a wss:// socket, got {announced:?}")
        })
        .to_string();

    let stored = fetched(emulator, case, "GetApi", &format!("/v2/apis/{api_id}")).await;
    assert_eq!(
        text(&stored, "apiKeySelectionExpression"),
        selection_expression,
        "case {case:?}: the stored api must report the key selection expression it was created \
         with, got {stored}"
    );

    for stage in stages {
        created(
            emulator,
            case,
            "CreateStage",
            &format!("/v2/apis/{api_id}/stages"),
            json!({ "stageName": stage }),
        )
        .await;
    }

    Deployed { api_id, authority }
}

/// Front the api's `$connect` route with a `REQUEST` authorizer and REQUIRE an api key of it,
/// add the two-way message route beside it, and release a deployment to [`STAGE`].
///
/// Every record the data plane then decides from is read back through its own `Get…` first —
/// the route's `ApiKeyRequired` echo included — so what a handshake is answered from is the
/// stored configuration and not an echo of a create.
async fn given_routes(
    emulator: &MultiServiceRouter,
    case: &str,
    api: &Deployed,
    authorizer_function: &str,
    route_function: &str,
) {
    let api_id = &api.api_id;
    let authorizer = created(
        emulator,
        case,
        "CreateAuthorizer",
        &format!("/v2/apis/{api_id}/authorizers"),
        json!({
            "name": "metering-authorizer",
            "authorizerType": "REQUEST",
            "authorizerUri": authorizer_uri(authorizer_function),
            "identitySource": [IDENTITY_SOURCE],
            // No caching, so every handshake of a row is decided by its own invocation.
            "authorizerResultTtlInSeconds": 0,
        }),
    )
    .await;
    let authorizer_id = text(&authorizer, "authorizerId");

    let integration = created(
        emulator,
        case,
        "CreateIntegration",
        &format!("/v2/apis/{api_id}/integrations"),
        json!({
            "integrationType": "AWS_PROXY",
            "integrationUri": route_function,
            "integrationMethod": "POST",
        }),
    )
    .await;
    let target = format!("integrations/{}", text(&integration, "integrationId"));

    // The `$connect` route: decided by a Lambda authorizer (`CUSTOM` is the
    // `AuthorizationType` "for using a Lambda authorizer") and requiring an api key.
    let connect = created(
        emulator,
        case,
        "CreateRoute",
        &format!("/v2/apis/{api_id}/routes"),
        json!({
            "routeKey": "$connect",
            "target": target,
            "authorizationType": "CUSTOM",
            "authorizerId": authorizer_id,
            "apiKeyRequired": true,
        }),
    )
    .await;
    let stored = fetched(
        emulator,
        case,
        "GetRoute",
        &format!("/v2/apis/{api_id}/routes/{}", text(&connect, "routeId")),
    )
    .await;
    assert_eq!(
        stored.get("apiKeyRequired"),
        Some(&json!(true)),
        "case {case:?}: the stored $connect route must report that it requires an api key, got \
         {stored}"
    );
    assert_eq!(
        stored.get("authorizerId").and_then(Value::as_str),
        Some(authorizer_id.as_str()),
        "case {case:?}: the stored $connect route must name the authorizer that decides it, got \
         {stored}"
    );

    // The message route the admitted connection then calls, made two-way by a route response —
    // "to define a two-way route, create a route response".
    let message_route = created(
        emulator,
        case,
        "CreateRoute",
        &format!("/v2/apis/{api_id}/routes"),
        json!({
            "routeKey": MESSAGE_ROUTE,
            "target": target,
            "routeResponseSelectionExpression": "$default",
        }),
    )
    .await;
    created(
        emulator,
        case,
        "CreateRouteResponse",
        &format!(
            "/v2/apis/{api_id}/routes/{}/routeresponses",
            text(&message_route, "routeId")
        ),
        json!({ "routeResponseKey": "$default" }),
    )
    .await;

    created(
        emulator,
        case,
        "CreateDeployment",
        &format!("/v2/apis/{api_id}/deployments"),
        json!({ "stageName": STAGE }),
    )
    .await;
    let stage = fetched(
        emulator,
        case,
        "GetStage",
        &format!("/v2/apis/{api_id}/stages/{STAGE}"),
    )
    .await;
    assert!(
        !text(&stage, "deploymentId").is_empty(),
        "case {case:?}: the stage must carry the released deployment, got {stage}"
    );
}

/// What offering one opening handshake came to: the socket a completed handshake hands the
/// client, or the status and document the endpoint refused it with.
enum Offered {
    Admitted(Box<ClientSocket>),
    Refused(u16, Value),
}

impl Offered {
    /// The status the answer carried, for a message naming what a row actually saw.
    fn status(&self) -> u16 {
        match self {
            Self::Admitted(_) => SWITCHING_PROTOCOLS,
            Self::Refused(status, _) => *status,
        }
    }
}

/// Offer ONE opening handshake at the api's own announced socket, carrying nothing but the
/// query string that names the caller: no field of the handshake presents an api key.
async fn offer_once(case: &str, api: &Deployed, who: &str) -> Offered {
    let authority = &api.authority;
    let stream = dial_loopback(case, authority).await.unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the announced socket {authority:?} must accept a connection, got \
             {error}"
        )
    });
    let url = format!("ws://{authority}/{STAGE}?who={who}");
    match tokio_tungstenite::client_async(&url, stream).await {
        Ok((socket, response)) => {
            assert_eq!(
                response.status().as_u16(),
                SWITCHING_PROTOCOLS,
                "case {case:?}: a completed handshake must answer 101"
            );
            Offered::Admitted(Box::new(socket))
        }
        Err(tokio_tungstenite::tungstenite::Error::Http(response)) => {
            let status = response.status().as_u16();
            let body = response
                .body()
                .as_ref()
                .and_then(|bytes| serde_json::from_slice(bytes).ok())
                .unwrap_or(Value::Null);
            Offered::Refused(status, body)
        }
        Err(error) => panic!("case {case:?}: the handshake failed before any answer: {error}"),
    }
}

/// [`offer_once`], offered again while the gateway is still answering its own `500` because it
/// has no decision for the connection request yet — what a loaded host produces transiently
/// while the authorizer function's runtime is starting. The wait is for that DECISION, and
/// nothing asserts on the clock.
async fn offered(case: &str, api: &Deployed, who: &str) -> Offered {
    let deadline = Instant::now() + DECISION_WAIT;
    loop {
        let answer = offer_once(case, api, who).await;
        if answer.status() != INTERNAL_SERVER_ERROR || Instant::now() >= deadline {
            return answer;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Offer the handshake and assert the api ADMITTED it, answering the socket it handed back.
async fn admitted(case: &str, api: &Deployed, who: &str) -> ClientSocket {
    match offered(case, api, who).await {
        Offered::Admitted(socket) => *socket,
        Offered::Refused(status, body) => panic!(
            "case {case:?}: the key this connection request's authorizer published admits the \
             call, so the handshake must be completed, got {status} {body}"
        ),
    }
}

/// Offer the handshake and assert it was REFUSED as the `execute-api` endpoint refuses a call
/// no api key admits: `403` and the fixed sentence, with nothing upgraded.
async fn refused(case: &str, api: &Deployed, who: &str) {
    match offered(case, api, who).await {
        Offered::Admitted(_) => panic!(
            "case {case:?}: no enabled api key of this api stage carries the value this \
             connection request's authorizer published, so the handshake must be refused, got \
             {SWITCHING_PROTOCOLS}"
        ),
        Offered::Refused(status, body) => {
            assert_eq!(
                status, FORBIDDEN,
                "case {case:?}: expected the endpoint's refusal of a call no api key admits, got \
                 {status} {body}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str),
                Some(FORBIDDEN_MESSAGE),
                "case {case:?}: expected the fixed sentence {FORBIDDEN_MESSAGE:?}, got {body}"
            );
        }
    }
}

/// The callers the authorizer publishes a key for, and the ones it publishes none for: the
/// names the rows address the stage under.
const METERED_CALLER: &str = "member";
const UNMETERED_CALLER: &str = "unmetered";
const ELSEWHERE_CALLER: &str = "elsewhere";
const UNISSUED_CALLER: &str = "stranger";
const EMPTY_CALLER: &str = "blank";
const SILENT_CALLER: &str = "silent";

/// Every api key a row's authorizer can name, and what the records hold about each.
struct Keys {
    /// The enabled key a plan meters for the api stage every row addresses.
    metered: Key,
    /// An enabled key no usage plan meters at all.
    unmetered: Key,
    /// An enabled key a plan meters for ANOTHER stage of the same api.
    elsewhere: Key,
}

/// Create the three keys above through the service that owns them, with the associations that
/// tell them apart, for the api stages `metered_stages` names.
async fn given_keys(
    emulator: &MultiServiceRouter,
    case: &str,
    metered_stages: Value,
    elsewhere_stages: Value,
) -> Keys {
    let keys = Keys {
        metered: api_key(emulator, case, "metered-key").await,
        unmetered: api_key(emulator, case, "unmetered-key").await,
        elsewhere: api_key(emulator, case, "other-stage-key").await,
    };
    for key in [&keys.metered, &keys.unmetered, &keys.elsewhere] {
        assert_ne!(
            key.value, UNISSUED_VALUE,
            "case {case:?}: the value no key is meant to carry must be one no minted key \
             carries"
        );
    }
    metered(
        emulator,
        case,
        "plan-for-the-addressed-stages",
        metered_stages,
        &[&keys.metered],
    )
    .await;
    metered(
        emulator,
        case,
        "plan-for-another-stage",
        elsewhere_stages,
        &[&keys.elsewhere],
    )
    .await;
    keys
}

/// What the authorizer publishes for each caller: the keys above by the name the handshake
/// addresses them under, a value the account never issued, and an empty one. A caller named
/// nowhere here is published no key at all.
fn published_keys(keys: &Keys) -> Value {
    json!({
        METERED_CALLER: keys.metered.value,
        UNMETERED_CALLER: keys.unmetered.value,
        ELSEWHERE_CALLER: keys.elsewhere.value,
        UNISSUED_CALLER: UNISSUED_VALUE,
        EMPTY_CALLER: "",
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_keyless_connect_is_metered_under_the_key_its_authorizer_published() {
    let case = "a $connect route metered by the key its authorizer published";
    let (emulator, engine) = emulator();

    // Two apis, one per spelling of an expression that reads the authorizer: the member AWS
    // documents an answer naming for metering, and another member of the context that same
    // answer carries. Both are fronted by the SAME authorizer and the same route function, so
    // what tells them apart is the expression alone.
    let documented = given_api(
        &emulator,
        case,
        "metered-by-the-usage-identifier-key",
        USAGE_IDENTIFIER_KEY_EXPRESSION,
        &[STAGE, OTHER_STAGE],
    )
    .await;
    let published = given_api(
        &emulator,
        case,
        "metered-by-a-published-member",
        PUBLISHED_MEMBER_EXPRESSION,
        &[STAGE],
    )
    .await;

    let keys = given_keys(
        &emulator,
        case,
        json!([
            { "apiId": documented.api_id, "stage": STAGE },
            { "apiId": published.api_id, "stage": STAGE },
        ]),
        json!([{ "apiId": documented.api_id, "stage": OTHER_STAGE }]),
    )
    .await;

    let authorizer_function = given_function(
        &emulator,
        &engine,
        case,
        "metering-connect-authorizer",
        &metering_authorizer(&published_keys(&keys)),
    )
    .await;
    let route_function = given_function(
        &emulator,
        &engine,
        case,
        "metered-socket-routes",
        ROUTE_HANDLER,
    )
    .await;
    for api in [&documented, &published] {
        given_routes(&emulator, case, api, &authorizer_function, &route_function).await;
    }

    // The rows span what the authorizer publishes for the member the api's expression names.
    // The metered caller comes first and LAST: the closing row is what states that a refusal
    // decided only its own handshake.
    let rows: &[(&str, &str, bool)] = &[
        (
            "the enabled key a plan meters for the addressed api stage",
            METERED_CALLER,
            true,
        ),
        (
            "a value no api key of the account carries",
            UNISSUED_CALLER,
            false,
        ),
        ("an enabled key no usage plan meters", UNMETERED_CALLER, false),
        (
            "an enabled key metered for another stage of this api",
            ELSEWHERE_CALLER,
            false,
        ),
        ("the member published empty", EMPTY_CALLER, false),
        ("no such member published at all", SILENT_CALLER, false),
        (
            "the metered key once more, after every refusal above",
            METERED_CALLER,
            true,
        ),
    ];
    for (row, who, admit) in rows {
        if *admit {
            // A completed handshake is read as the `101` the client library verified; dropping
            // the socket closes the connection.
            drop(admitted(row, &documented, who).await);
        } else {
            refused(row, &documented, who).await;
        }
    }

    // The same reading, for an api whose expression names another member of the context the
    // authorizer published: the key is that member's value, and nothing about the handshake
    // changed.
    drop(admitted("the published member naming the metered key", &published, METERED_CALLER).await);
    refused(
        "the published member naming a value no api key carries",
        &published,
        UNISSUED_CALLER,
    )
    .await;

    // An admitted connection is a METERED connection that then serves the api's other routes:
    // the message route answers with the principal the connection's own authorizer named.
    let mut socket = admitted("the metered connection's own messages", &documented, METERED_CALLER).await;
    let reply = exchanged_reply(case, &mut socket, MESSAGE_FRAME).await;
    let answered: Value = serde_json::from_str(&reply)
        .unwrap_or_else(|error| panic!("case {case:?}: expected JSON, got {reply:?}: {error}"));
    assert_eq!(
        answered,
        json!({ "who": METERED_CALLER }),
        "case {case:?}: the metered connection must be served the {MESSAGE_ROUTE:?} route's own \
         reply, got {answered}"
    );
}
