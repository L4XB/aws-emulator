// SPDX-License-Identifier: CC0-1.0

//! The SPELLING the event a `REQUEST` authorizer is handed names a request's header lines by,
//! when the api's own records name one of them.
//!
//! RULE: API Gateway reports a header line under the name the REQUEST SENT IT — it
//! canonicalises nothing, as its own documented example of a `REQUEST` authorizer's input shows
//! by naming `HeaderAuth1` beside `Accept` — and the transport this emulator is reached over
//! folds every field name to lower case, so the spelling has to be reconstructed from the api's
//! own records: a header an `Authorizer$identitySource` (or a `Method`'s or an `Integration`'s
//! request parameters) names in a `method.request.header.{name}` expression is reported under
//! exactly the spelling that expression declares — the documented example declares
//! `method.request.header.HeaderAuth1` for the very header its event reports as `HeaderAuth1` —
//! and a header the api names nowhere keeps the canonical HTTP spelling. So a function that
//! looks its identity source up by the name the api declares, as a handler written against AWS
//! does, finds the value the client presented, and the ALLOW it then returns is served by the
//! method's integration rather than refused.
//!
//! The rows differ along what the rule generalises over: the spelling the api declares the
//! header in — one lower-case token, two lower-case tokens, the canonical form, a middle token
//! in upper case (a spelling no capitalisation rule produces) and the documented example's own
//! mixed-case single token — plus a row presenting a value the function does not admit, which
//! is the one answer that IS the identity-based-policy refusal. Every row also sends a header
//! the api names nowhere, which keeps the canonical spelling.
//!
//! Only a suite mounting both services can pin this: the event is API Gateway's and the function
//! that reports it back is AWS Lambda's.

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_binary_media_types::{
    apigw, dispatch, emulator, lambda, member, package, wait_until_active, Answer,
    FUNCTION_TIMEOUT, HANDLER, REGION, ROLE, STAGE,
};

/// The function every authorizer of this api names.
const FUNCTION: &str = "declared-request-header-names";

/// The value the function admits, and one it does not.
const ADMITTED: &str = "let-me-in";
const REFUSED: &str = "keep-me-out";

/// The header carrying the spelling a row expects its identity source to be reported under. The
/// function finds this one case-insensitively, because it is the row's own instruction rather
/// than the header under test.
const EXPECTED_HEADER: &str = "x-expect";

/// A header every request sends that the api names NOWHERE, so nothing declares its spelling:
/// the name the client wrote, and the canonical reconstruction it keeps.
const UNDECLARED_SENT: &str = "x-extra";
const UNDECLARED_REPORTED: &str = "X-Extra";

/// The status the integration serves an admitted call with, and the one an authorizer's deny
/// earns.
const SERVED: u16 = 200;
const DENIED: u16 = 403;

/// The body a call the authorizer's own policy DENIES is answered with: the gateway's wording
/// for that class, all of it fixed text, terminated by the one LF the endpoint ends a body it
/// rendered itself with.
const DENIED_BODY: &str = "{\"Message\":\"User is not authorized to access this resource with an \
                           explicit deny in an identity-based policy\"}\n";

/// The authorizer's function. It looks its identity source up by the EXACT name the row expects
/// — the lookup a handler written against AWS performs, with no case folding of its own — and
/// allows only the value it admits, publishing the names the event's `headers` map carried so a
/// served call reports them back.
const HANDLER_SOURCE: &str = r#"
def _scan(headers, name):
    for key, value in headers.items():
        if key.lower() == name:
            return value
    return None


def lambda_handler(event, context):
    headers = event["headers"]
    expected = _scan(headers, "x-expect")
    presented = headers.get(expected)
    effect = "Allow" if presented == "let-me-in" else "Deny"
    return {
        "principalId": "declared-caller",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }
            ],
        },
        "context": {
            "names": ",".join(sorted(headers)),
        },
    }
"#;

/// The integration's response template: it reports back the names the event carried, so a served
/// call shows which spellings the authorizer was handed.
const RESPONSE_TEMPLATE: &str = "{\"names\":\"$context.authorizer.names\"}";

/// One row: the spelling the api DECLARES the identity header in, the value the request presents
/// there, and whether the function therefore admits the call.
struct Row {
    case: &'static str,
    /// The header name the authorizer's `identitySource` declares, which is the spelling the
    /// event must report it under.
    declared: &'static str,
    /// The value the request carries at that header.
    presented: &'static str,
    /// Whether the function finds the admitted value under the declared name, so the method's
    /// integration serves the call.
    served: bool,
    /// The path part the row's own method sits on.
    path_part: &'static str,
}

/// The rows. The declared spelling is what varies, and the last row varies the value presented
/// instead, which is the one refusal this class of authorizer produces.
const ROWS: &[Row] = &[
    Row {
        case: "two lower-case tokens",
        declared: "x-key",
        presented: ADMITTED,
        served: true,
        path_part: "lower-two",
    },
    Row {
        case: "one lower-case token",
        declared: "token",
        presented: ADMITTED,
        served: true,
        path_part: "lower-one",
    },
    Row {
        case: "the canonical spelling",
        declared: "X-Client-Id",
        presented: ADMITTED,
        served: true,
        path_part: "canonical",
    },
    Row {
        case: "a middle token in upper case",
        declared: "X-API-Token",
        presented: ADMITTED,
        served: true,
        path_part: "upper-middle",
    },
    Row {
        // The spelling AWS's own documented example of a REQUEST authorizer's input carries.
        case: "a mixed-case single token",
        declared: "HeaderAuth1",
        presented: ADMITTED,
        served: true,
        path_part: "mixed-one",
    },
    Row {
        case: "a declared header presenting a value the function does not admit",
        declared: "x-key",
        presented: REFUSED,
        served: false,
        path_part: "denied",
    },
];

/// RULE: the event names a header the api declares under exactly the declared spelling, so the
/// function's own exact lookup finds the presented value and its ALLOW is served; a header the
/// api names nowhere keeps the canonical spelling; and only a DENY earns the identity-based
/// policy refusal.
#[tokio::test]
async fn a_declared_identity_header_is_named_as_the_api_declares_it() {
    let router = emulator();
    let function_arn = created_function(&router).await;
    let api = gated_api(&router, &function_arn).await;

    for row in ROWS {
        let answered = dispatch(
            &router,
            "GET",
            &format!("{api}.execute-api.{REGION}.amazonaws.com"),
            &format!("/{STAGE}/{}", row.path_part),
            &[
                (row.declared, row.presented),
                (EXPECTED_HEADER, row.declared),
                (UNDECLARED_SENT, "extra-value"),
            ],
            Bytes::new(),
        )
        .await;
        let case = row.case;
        if !row.served {
            assert_eq!(
                answered.status,
                DENIED,
                "case {case:?}: expected HTTP {DENIED}, got {} with {:?}",
                answered.status,
                answered.text()
            );
            assert_eq!(
                answered.text(),
                DENIED_BODY,
                "case {case:?}: expected the identity-based-policy refusal, got {:?}",
                answered.text()
            );
            continue;
        }
        assert_eq!(
            answered.status,
            SERVED,
            "case {case:?}: expected the integration's own HTTP {SERVED} for the value the \
             function admits under {:?}, got {} with {:?}",
            row.declared,
            answered.status,
            answered.text()
        );
        let reported = answered.json();
        let names = reported
            .get("names")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let carried = |name: &str| names.split(',').any(|reported| reported == name);
        assert!(
            carried(row.declared),
            "case {case:?}: expected the event's \"headers\" to name the declared header as \
             {:?}, got {names:?}",
            row.declared
        );
        assert!(
            carried(UNDECLARED_REPORTED),
            "case {case:?}: expected a header the api names nowhere to keep the canonical \
             spelling {UNDECLARED_REPORTED:?}, got {names:?}"
        );
    }
}

/// Create the authorizers' function from its own package, wait for Lambda to report it `Active`
/// and grant API Gateway the invocation of it.
async fn created_function(router: &MultiServiceRouter) -> String {
    let created = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup CreateFunction: expected HTTP 201 from Lambda, got {} with {:?}",
        created.status,
        created.text()
    );
    let arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(router, FUNCTION).await;
    let granted: Answer = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigw-declared-header-names",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission: expected HTTP 201 from Lambda, got {} with {:?}",
        granted.status,
        granted.text()
    );
    arn
}

/// Stand the api up: one `REQUEST` authorizer per row, each declaring that row's own spelling of
/// its identity header, each guarding a `CUSTOM` method of its own behind a `MOCK` integration
/// that reports what the authorizer published — and the deployment that mints the stage.
async fn gated_api(router: &MultiServiceRouter, function_arn: &str) -> String {
    let created = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "declared-request-header-names" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");
    for row in ROWS {
        let authorizer = apigw(
            router,
            "CreateAuthorizer",
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(json!({
                "name": format!("gate-{}", row.path_part),
                "type": "REQUEST",
                "identitySource": format!("method.request.header.{}", row.declared),
                "authorizerUri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     {function_arn}/invocations"
                ),
                // Nothing is HELD, so every row's own request reaches the function.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await;
        let authorizer = member("CreateAuthorizer", &authorizer, "id");
        let resource = apigw(
            router,
            "CreateResource",
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": row.path_part })),
            201,
        )
        .await;
        let resource = member("CreateResource", &resource, "id");
        let method = format!("/restapis/{api}/resources/{resource}/methods/GET");
        apigw(
            router,
            "PutMethod",
            "PUT",
            &method,
            Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
            201,
        )
        .await;
        apigw(
            router,
            "PutIntegration",
            "PUT",
            &format!("{method}/integration"),
            Some(json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
            })),
            201,
        )
        .await;
        apigw(
            router,
            "PutMethodResponse",
            "PUT",
            &format!("{method}/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            router,
            "PutIntegrationResponse",
            "PUT",
            &format!("{method}/integration/responses/200"),
            Some(json!({
                "statusCode": "200",
                "selectionPattern": "",
                "responseTemplates": { "application/json": RESPONSE_TEMPLATE },
            })),
            201,
        )
        .await;
    }
    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
    api
}
