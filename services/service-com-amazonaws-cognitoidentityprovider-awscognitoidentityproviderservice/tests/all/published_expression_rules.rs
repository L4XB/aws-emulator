// SPDX-License-Identifier: CC0-1.0

//! The expressions and bounds this endpoint PUBLISHES for a member, over the wire, driven
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a member this API publishes a rule of its own for is DECIDED by
//! that published rule and not by the one the model declares for its target shape, and the
//! clause a refusal states quotes the published rule.** Two members of this model are such
//! members, and each is one in BOTH directions:
//!
//! * a PASSWORD. `PasswordType` is `@pattern ^[\S]+$`
//!   (`smithy_query(query="shape",shape="PasswordType")`) while Amazon Cognito publishes
//!   `^[\S]+.*[\S]+$` — so whitespace INSIDE a password is admitted (the password is stored,
//!   signs in, and the space counts toward the policy's symbol requirement) and whitespace at
//!   either END is refused;
//! * an ATTRIBUTE NAME. `AttributeNameType` is
//!   `@pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ]+$` while the model's own account of what
//!   this endpoint holds such a name to is the narrower `[\p{L}\p{M}\p{S}\p{N}\p{P}]+` — "in
//!   some older user pools, the regex pattern for acceptable values of this parameter is
//!   `[\p{L}\p{M}\p{S}\p{N}\p{P}]+`" (`AttributeType.Name` in this service's model) — so a
//!   name carrying whitespace is refused, and every clause about an attribute name quotes
//!   that narrower expression.
//!
//! The rows span what the rule generalises over: which member carries the value (`Password`,
//! `ProposedPassword`, `TemporaryPassword`; an attribute `Name` inside a list element and the
//! element of each attribute-NAME list), which operation carries it, which whitespace
//! character and at which position, and the boundary in each direction — a value the
//! published rule admits is SERVED and a value it refuses is refused with the published rule
//! quoted.
//!
//! The pools, app clients and users are all real: they come from `CreateUserPool`,
//! `CreateUserPoolClient`, `AdminCreateUser` and `AdminSetUserPassword`, and a stored
//! password is read back by signing in through `InitiateAuth`, the only reader of one this
//! API has.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to this service.
/// The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own endpoint, which an app-client call is addressed to.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The expression Amazon Cognito publishes for a member carrying a password, which a clause
/// about one quotes.
const PASSWORD_EXPRESSION: &str = r"^[\S]+.*[\S]+$";

/// The expression Amazon Cognito publishes for a member naming a user attribute.
const ATTRIBUTE_NAME_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body. A `signed`
/// call carries a credential scope, as the SDK sends every administrative operation; an
/// unsigned one is addressed to the emulator's own address, which is how an app client's own
/// code calls the operations the model marks `@optionalAuth`.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    let host = if signed { ENDPOINT_HOST } else { EMULATOR_HOST };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    if signed {
        request = request.header("authorization", AUTHORIZATION);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call the signed `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = dispatch(router, operation, body, true).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool whose password policy is `policy` (the pool default when `None`), its app client
/// and one user: the fixture every row below drives.
struct Fixture {
    user_pool_id: String,
    client_id: String,
    username: String,
}

/// Create that fixture under `name`.
async fn fixture(router: &MultiServiceRouter, name: &str, policy: Option<Value>) -> Fixture {
    let mut pool = json!({ "PoolName": name });
    if let (Some(target), Some(policy)) = (pool.as_object_mut(), policy) {
        target.insert("Policies".to_string(), json!({ "PasswordPolicy": policy }));
    }
    let created = ok(router, "CreateUserPool", &pool).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "published-expression-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {client}"))
        .to_string();
    let username = "jane.doe".to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    Fixture {
        user_pool_id,
        client_id,
        username,
    }
}

/// Sign `username` in with `password` and return the status and body `InitiateAuth` answered.
async fn sign_in(
    router: &MultiServiceRouter,
    client_id: &str,
    username: &str,
    password: &str,
) -> (u16, Value) {
    dispatch(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": password },
        }),
        false,
    )
    .await
}

/// The whole clause a refusal of one broken constraint states, with no value between its
/// halves — the form a clause about a member the model MARKS takes.
fn one_withheld_clause(path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

#[tokio::test]
async fn whitespace_inside_a_password_is_stored_and_signs_in() {
    let router = router();
    let fixture = fixture(&router, "inner-whitespace-pool", None).await;

    // The rows differ along the whitespace character inside the password and where inside it
    // sits: one space, a space in another position, a tab, and two runs of whitespace. Each
    // is a password the published expression admits, so each is stored and signs its user in.
    for (case, password) in [
        ("one inner space", "Zt6!mRq2 Hw"),
        ("an inner space early in the value", "Z t6!mRq2Hw"),
        ("an inner tab", "Zt6!mRq2\tHw"),
        ("two inner runs of whitespace", "Zt6! mRq2\tHw"),
    ] {
        ok(
            &router,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "Password": password,
                "Permanent": true,
            }),
        )
        .await;
        let (status, payload) =
            sign_in(&router, &fixture.client_id, &fixture.username, password).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stored password must sign its user in, got {status} with \
             {payload}"
        );
        assert!(
            payload["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: the sign-in reports the tokens it minted, got {payload}"
        );
    }
}

#[tokio::test]
async fn an_inner_space_counts_toward_the_symbol_requirement() {
    let router = router();
    // A policy that REQUIRES a symbol and nothing else above the floor, so the only thing a
    // row turns on is whether the space it carries is read as one.
    let fixture = fixture(
        &router,
        "symbol-policy-pool",
        Some(json!({
            "MinimumLength": 8,
            "RequireUppercase": false,
            "RequireLowercase": false,
            "RequireNumbers": false,
            "RequireSymbols": true,
        })),
    )
    .await;

    // The password's only non-alphanumeric character is the space, so it conforms only if a
    // space is a symbol.
    let spaced = "Passw0rd 2024x";
    ok(
        &router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "Username": fixture.username,
            "Password": spaced,
            "Permanent": true,
        }),
    )
    .await;
    let (status, payload) = sign_in(&router, &fixture.client_id, &fixture.username, spaced).await;
    assert_eq!(
        status, 200,
        "a password whose only symbol is a space conforms to a symbol-requiring policy, got \
         {status} with {payload}"
    );

    // The boundary: a password with no symbol at all, inner space included, misses the
    // policy — so the requirement is reachable rather than satisfied by everything.
    let (status, payload) = dispatch(
        &router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "Username": fixture.username,
            "Password": "Passw0rd2024x",
            "Permanent": true,
        }),
        true,
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "InvalidPasswordException"),
        "a password with no symbol misses the policy, got {status} with {payload}"
    );
    assert_eq!(
        error_message(&payload),
        "Password does not conform to policy: Password must have symbol characters",
        "the refusal names the requirement the password missed, got {payload}"
    );
}

#[tokio::test]
async fn whitespace_at_an_end_of_a_password_is_refused_with_the_published_expression() {
    let router = router();
    let fixture = fixture(&router, "edge-whitespace-pool", None).await;
    let token = "eyJhbGciOiJSUzI1NiIs.eyJzdWIiOiJqYW5lIn0.c2lnbmF0dXJl";

    // The rows span the whitespace character and the end it sits at, the member carrying the
    // password and the operation carrying that member. Every row states the clause with NO
    // value, the member being one the model marks.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a leading space on an administrative set",
            "AdminSetUserPassword",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "Password": " riverstone1",
            }),
            "password",
        ),
        (
            "a trailing space on an administrative set",
            "AdminSetUserPassword",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "Password": "riverstone1 ",
            }),
            "password",
        ),
        (
            "a leading tab on an administrative set",
            "AdminSetUserPassword",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "Password": "\triverstone1",
            }),
            "password",
        ),
        (
            "a trailing tab on a self-service change",
            "ChangePassword",
            json!({
                "AccessToken": token,
                "ProposedPassword": "riverstone1\t",
            }),
            "proposedPassword",
        ),
        (
            "whitespace at both ends of a temporary password",
            "AdminCreateUser",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "edge.whitespace",
                "TemporaryPassword": " riverstone1 ",
            }),
            "temporaryPassword",
        ),
        (
            "whitespace alone, which neither expression admits",
            "AdminSetUserPassword",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "Password": "   ",
            }),
            "password",
        ),
    ];

    let expected_requirement = must_match(PASSWORD_EXPRESSION);
    for (case, operation, body, path) in rows {
        let (status, payload) = dispatch(&router, operation, &body, true).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let expected = one_withheld_clause(path, &expected_requirement);
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn an_attribute_name_is_decided_by_the_published_expression() {
    let router = router();
    let fixture = fixture(&router, "attribute-name-pool", None).await;

    // The rows span the position an attribute name sits at — the `Name` of one pair inside a
    // list of pairs, and the element of each list of attribute NAMES — the operation carrying
    // it, and the character the published expression excludes that the modelled text admits
    // (a space, a tab, a newline) beside one both exclude (a format character).
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a space in the name of a submitted pair",
            "AdminCreateUser",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "spaced.attribute",
                "UserAttributes": [{ "Name": "given name", "Value": "Jane" }],
            }),
            format!(
                "1 validation error detected: Value 'given name' at \
                 'userAttributes.1.member.name' failed to satisfy constraint: {}",
                must_match(ATTRIBUTE_NAME_EXPRESSION)
            ),
        ),
        (
            "a format character in the name of a submitted pair, which the modelled text \
             excludes too",
            "AdminCreateUser",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": "format.attribute",
                "UserAttributes": [{ "Name": "name\u{200b}", "Value": "Jane" }],
            }),
            format!(
                "1 validation error detected: Value 'name\u{200b}' at \
                 'userAttributes.1.member.name' failed to satisfy constraint: {}",
                must_match(ATTRIBUTE_NAME_EXPRESSION)
            ),
        ),
        (
            "a tab in a name an attribute deletion names",
            "AdminDeleteUserAttributes",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "Username": fixture.username,
                "UserAttributeNames": ["custom:ti\ter"],
            }),
            format!(
                "1 validation error detected: Value '[custom:ti\ter]' at \
                 'userAttributeNames' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length less than or equal to 32, Member must \
                 have length greater than or equal to 1, {}]",
                must_match(ATTRIBUTE_NAME_EXPRESSION)
            ),
        ),
        (
            "a newline in a name a user search asks for",
            "ListUsers",
            json!({
                "UserPoolId": fixture.user_pool_id,
                "AttributesToGet": ["given\nname"],
            }),
            format!(
                "1 validation error detected: Value '[given\nname]' at 'attributesToGet' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member must \
                 have length less than or equal to 32, Member must have length greater than \
                 or equal to 1, {}]",
                must_match(ATTRIBUTE_NAME_EXPRESSION)
            ),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, payload) = dispatch(&router, operation, &body, true).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The boundary: a name the published expression admits is SERVED, so the narrower
    // expression refuses what it excludes and nothing more. `custom:department` is a name
    // this pool's schema does not declare, which is a refusal of the attribute rather than of
    // its form — so what this row asserts is that no clause about the member is stated.
    let (status, payload) = dispatch(
        &router,
        "AdminDeleteUserAttributes",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "Username": fixture.username,
            "UserAttributeNames": ["custom:department"],
        }),
        true,
    )
    .await;
    assert!(
        !error_message(&payload).contains("userAttributeNames"),
        "a name the published expression admits earns no clause about the member, got \
         {status} with {payload}"
    );
}
