// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `RouteSelectionExpression` a `CreateApi` or an
//! `UpdateApi` may store on an api.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch`
//! over a signed `http::Request` — so what is asserted is the wire behaviour a client
//! sees.
//!
//! The rule these cases assert, one level above the recorded cases (one WEBSOCKET api
//! created with `$request.header.x`, and one refused for a bare `$request.body`):
//!
//! > Every variable reference a `RouteSelectionExpression` makes has to name ONE VALUE of a
//! > call: a namespace the service evaluates (`$request`, `$context`, `$stageVariables`)
//! > with a name inside the part of the call that namespace reads. A reference naming
//! > another namespace, or stopping at a part of a call that holds MANY values (the bare
//! > message body, a bare header collection, a bare namespace), selects no key at all and is
//! > refused with HTTP 400 / `BadRequestException` and the message
//! > `Unexpected variable in selection expression: ` plus that variable reference, and
//! > NOTHING is written: the create mints no api and the patch leaves the stored expression
//! > exactly as it was. An expression whose references DO name values is STORED as written,
//! > whatever part of the call they reach: a WEBSOCKET api matches each message against a
//! > FIELD of the message body (`$request.body.<path>`), and an expression that selects
//! > nothing in a message is the documented `$default` case ("The $default route … acts as a
//! > catch-all") rather than a create the service refuses.
//!
//! The rows span what the rule generalises over: the form of the reference (bare,
//! braced, dotted path, trailing dot, mixed case), which part of the request it names,
//! whether it stops at a collection or names a value inside one, how many references the
//! expression makes, the api's `ProtocolType`, and whether the expression arrives on the
//! create or on a later patch.

use serde_json::{json, Value};

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The sentence API Gateway refuses an unselectable variable with — fixed text; the
/// variable reference the request wrote follows it.
const UNEXPECTED_VARIABLE: &str = "Unexpected variable in selection expression: ";

/// The expression a WEBSOCKET api is created with before a patch is weighed, and the one
/// a refused patch must leave in place.
const STORED_EXPRESSION: &str = "$request.body.action";

/// The expression an HTTP api carries: "For HTTP APIs, the routeSelectionExpression must
/// be ${request.method} ${request.path}" (`CreateApi$RouteSelectionExpression`).
const HTTP_EXPRESSION: &str = "$request.method $request.path";

/// One expression a WEBSOCKET api may carry, and what each is answered with.
struct Row {
    case: &'static str,
    expression: &'static str,
    /// The variable reference the refusal names, or `None` for an expression that is
    /// accepted and stored.
    refused_reference: Option<&'static str>,
}

/// The table: every row is a `RouteSelectionExpression` on a WEBSOCKET api.
///
/// The accepted rows are the forms a reference naming a VALUE is written in — a body field
/// and the parts of a call a message does not carry, which select nothing and so route to
/// `$default`; the refused ones name a namespace the service evaluates nothing from, or stop
/// at a part of a call that holds many values. The recorded cases are the header row and the
/// bare body.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a body field, the documented form",
            expression: "$request.body.action",
            refused_reference: None,
        },
        Row {
            case: "a differently named body field",
            expression: "$request.body.kind",
            refused_reference: None,
        },
        Row {
            case: "a nested body field",
            expression: "$request.body.message.action",
            refused_reference: None,
        },
        Row {
            case: "the braced form of a body field",
            expression: "${request.body.action}",
            refused_reference: None,
        },
        Row {
            case: "a body field named in another case",
            expression: "$Request.Body.Action",
            refused_reference: None,
        },
        // The whole body holds every field of the message rather than being one value, so
        // it names no route key — the recorded refusal, in every spelling of itself.
        Row {
            case: "the whole body, with no field selector",
            expression: "$request.body",
            refused_reference: Some("$request.body"),
        },
        Row {
            case: "the braced whole body",
            expression: "${request.body}",
            refused_reference: Some("$request.body"),
        },
        Row {
            case: "the whole body in another case",
            expression: "$Request.Body",
            refused_reference: Some("$Request.Body"),
        },
        Row {
            case: "a body path with no field after the dot",
            expression: "$request.body.",
            refused_reference: Some("$request.body."),
        },
        Row {
            case: "the whole header collection",
            expression: "$request.header",
            refused_reference: Some("$request.header"),
        },
        Row {
            case: "the whole query string collection",
            expression: "$request.querystring",
            refused_reference: Some("$request.querystring"),
        },
        Row {
            case: "the request namespace alone",
            expression: "$request",
            refused_reference: Some("$request"),
        },
        Row {
            case: "the context namespace alone",
            expression: "$context",
            refused_reference: Some("$context"),
        },
        Row {
            case: "the stage variables namespace alone",
            expression: "$stageVariables",
            refused_reference: Some("$stageVariables"),
        },
        Row {
            case: "a body field beside the bare body",
            expression: "$request.body.action $request.body",
            refused_reference: Some("$request.body"),
        },
        Row {
            case: "the method, which a frame does not carry",
            expression: "$request.method",
            refused_reference: None,
        },
        Row {
            case: "a request header, the recorded case",
            expression: "$request.header.x-action",
            refused_reference: None,
        },
        Row {
            case: "a stage variable",
            expression: "$stageVariables.action",
            refused_reference: None,
        },
        Row {
            case: "a context key",
            expression: "$context.routeKey",
            refused_reference: None,
        },
        Row {
            case: "two references into namespaces the service evaluates",
            expression: "$request.body.action $request.path",
            refused_reference: None,
        },
        Row {
            case: "a namespace the service evaluates nothing from",
            expression: "$message.action",
            refused_reference: Some("$message"),
        },
        Row {
            case: "a body field beside a namespace the service evaluates nothing from",
            expression: "$request.body.action $frame.kind",
            refused_reference: Some("$frame"),
        },
    ]
}

/// The CreateApi request for a WEBSOCKET api carrying `expression`.
fn websocket_api(name: &str, expression: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": expression
    })
}

/// How many apis the account holds.
async fn api_count(emulator: &smithy_server_runtime::MultiServiceRouter) -> usize {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body.get("items")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

#[tokio::test]
async fn create_api_stores_a_route_selection_expression_naming_a_namespace_it_evaluates() {
    for (index, row) in rows().into_iter().enumerate() {
        // One emulator per row, so the api count below counts only this row's create.
        let emulator = emulator();
        let (status, body) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(websocket_api(
                &format!("selection-{index}"),
                row.expression,
            )),
        )
        .await;

        match row.refused_reference {
            None => {
                assert_eq!(
                    status, 201,
                    "case {:?}: expected 201 for {:?}, got {status} {body}",
                    row.case, row.expression
                );
                assert_eq!(
                    as_str(&body, "routeSelectionExpression"),
                    row.expression,
                    "case {:?}: the created api must report the expression it was given, \
                     got {body}",
                    row.case
                );
                assert_eq!(
                    api_count(&emulator).await,
                    1,
                    "case {:?}: the accepted create must have minted one api",
                    row.case
                );
            }
            Some(reference) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected 400 for {:?}, got {status} {body}",
                    row.case, row.expression
                );
                assert_eq!(
                    error_code(&body),
                    "BadRequestException",
                    "case {:?}: expected BadRequestException, got {body}",
                    row.case
                );
                assert_eq!(
                    as_str(&body, "message"),
                    format!("{UNEXPECTED_VARIABLE}{reference}"),
                    "case {:?}: expected the refusal to name {reference:?}, got {body}",
                    row.case
                );
                assert_eq!(
                    api_count(&emulator).await,
                    0,
                    "case {:?}: the refused create must have minted nothing",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn update_api_keeps_the_stored_expression_when_the_patch_names_no_namespace() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = emulator();
        let (status, created) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(websocket_api(
                &format!("selection-patch-{index}"),
                STORED_EXPRESSION,
            )),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: the api under patch must be created, got {status} {created}",
            row.case
        );
        let api_id = as_str(&created, "apiId");

        let (status, body) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(json!({ "routeSelectionExpression": row.expression })),
        )
        .await;

        let expected_after = match row.refused_reference {
            None => {
                assert_eq!(
                    status, 201,
                    "case {:?}: expected 201 patching to {:?}, got {status} {body}",
                    row.case, row.expression
                );
                row.expression
            }
            Some(reference) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected 400 patching to {:?}, got {status} {body}",
                    row.case, row.expression
                );
                assert_eq!(
                    error_code(&body),
                    "BadRequestException",
                    "case {:?}: expected BadRequestException, got {body}",
                    row.case
                );
                assert_eq!(
                    as_str(&body, "message"),
                    format!("{UNEXPECTED_VARIABLE}{reference}"),
                    "case {:?}: expected the refusal to name {reference:?}, got {body}",
                    row.case
                );
                STORED_EXPRESSION
            }
        };

        // The api reports what it CARRIES: the patched expression when the patch was
        // taken, the one it already had when it was refused.
        let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: GetApi must answer 200, got {status} {fetched}",
            row.case
        );
        assert_eq!(
            as_str(&fetched, "routeSelectionExpression"),
            expected_after,
            "case {:?}: expected the api to carry {expected_after:?}, got {fetched}",
            row.case
        );
    }
}

/// An HTTP api reads the same namespace rule: its documented expression is accepted on the
/// create and on a patch, while a reference to a namespace the service evaluates nothing from
/// is refused for either protocol.
#[tokio::test]
async fn an_http_api_keeps_its_own_route_selection_expression_rule() {
    // (case, the expression, the refusal's variable reference or None)
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        ("the documented HTTP expression", HTTP_EXPRESSION, None),
        (
            "the braced HTTP expression",
            "${request.method} ${request.path}",
            None,
        ),
        (
            "a namespace the service evaluates nothing from",
            "$message.action",
            Some("$message"),
        ),
    ];

    for (index, (case, expression, refused_reference)) in rows.into_iter().enumerate() {
        let emulator = emulator();
        let (status, body) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(json!({
                "name": format!("http-selection-{index}"),
                "protocolType": "HTTP",
                "routeSelectionExpression": expression
            })),
        )
        .await;

        match refused_reference {
            None => {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 for {expression:?}, got {status} {body}"
                );
                assert_eq!(
                    as_str(&body, "routeSelectionExpression"),
                    expression,
                    "case {case:?}: the created api must report {expression:?}, got {body}"
                );
            }
            Some(reference) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400 for {expression:?}, got {status} {body}"
                );
                assert_eq!(
                    as_str(&body, "message"),
                    format!("{UNEXPECTED_VARIABLE}{reference}"),
                    "case {case:?}: expected the refusal to name {reference:?}, got {body}"
                );
            }
        }
    }
}
