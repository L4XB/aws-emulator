// SPDX-License-Identifier: CC0-1.0

//! The OAuth grant types an app client of this service may be configured for,
//! over the wire through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`), read back through
//! `DescribeUserPoolClient`.
//!
//! The rules under test:
//!
//! * EVERY grant this endpoint ADMITS for `AllowedOAuthFlows` is accepted by the
//!   two operations that configure an app client and round-trips into the
//!   response and into a later read. The admitted set is the one this crate
//!   declares (`crate::ops::types::O_AUTH_FLOW_TYPE_VALUES`, generated beside the
//!   overlay model that restates the enumerated type — see
//!   `smithy-model/LOCAL-ADDITIONS.md`), so no member of it is refused as
//!   unknown.
//! * A value OUTSIDE that set is refused `InvalidParameterException` (HTTP 400)
//!   whose one clause names the list member, quotes the whole list the request
//!   carried and nests the set this endpoint admits — the WHOLE admitted set, in
//!   the order this endpoint states an enumerated type's set in (the shared
//!   derivation `service_common::validation_message::hashed_enum_order`, which
//!   `stated_enum_value_set_order.rs` owns).
//!
//! The rows of each table differ along what the rules generalise over: which
//! grants the list names, how many it names and the order it names them in; and
//! for the refusal, the form of the value outside the set, how many entries the
//! list carried and which operation carried it.
//!
//! Which COMBINATIONS a row may ask for is the rule
//! `app_client_and_pool_configuration.rs` owns over the grants the snapshot
//! declares, and the rows below ask nothing more of the locally declared grant
//! than that rule states for the others: the one documented exclusivity is the
//! machine-to-machine grant's — "to create an app client that generates client
//! credentials grants, you must add `client_credentials` as the only allowed
//! OAuth flow"
//! (`smithy_query(query="doc",shape="CreateUserPoolClientRequest",member="AllowedOAuthFlows")`),
//! so it is the only grant a row names alone of necessity — and a list that
//! merely REPEATS one grant names no second grant, which is what that suite
//! already pins for a repeated `client_credentials`. The model documents no
//! exclusivity between any other pair, so a row naming the assertion grant beside
//! a redirect grant asks for the rule as documented, not for this
//! implementation's shape.

use bytes::Bytes;
use serde_json::{json, Value};
use service_common::validation_message::hashed_enum_order;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::ops::types::O_AUTH_FLOW_TYPE_VALUES;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// A request's SigV4 credential scope is what routes it to this service. The
/// signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The grant whose documentation makes it the only one an app client that uses it
/// may hold: "to create an app client that generates client credentials grants,
/// you must add `client_credentials` as the only allowed OAuth flow"
/// (`smithy_query(query="doc",shape="CreateUserPoolClientRequest",member="AllowedOAuthFlows")`).
const MACHINE_TO_MACHINE_GRANT: &str = "client_credentials";

/// The grant this endpoint admits beside the three the published model snapshot
/// declares: the JWT-bearer assertion grant, declared with them in this crate's
/// overlay model (`smithy-model/LOCAL-ADDITIONS.md`).
const ASSERTION_GRANT: &str = "jwt_bearer";

/// A scope every user pool authorizes without a resource server of its own, so
/// each accepted row can turn the authorization server on.
const STANDARD_SCOPE: &str = "openid";

/// A callback URL the grants that redirect a browser require.
const CALLBACK_URL: &str = "https://example.com/callback";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(engine),
    );
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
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

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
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

/// A created user pool's id.
async fn created_pool(router: &MultiServiceRouter) -> String {
    ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": "oauth-grant-pool" }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// The app client `client_id` names, as `DescribeUserPoolClient` renders it.
async fn described_client(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
) -> Value {
    ok(
        router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await["UserPoolClient"]
        .clone()
}

/// The whole OAuth configuration of an app client allowing `grants`: the
/// authorization server on, a scope it may authorize and a URL to redirect a
/// browser to, so every row is judged by the grant set alone.
fn oauth_configuration(grants: &[&str]) -> Value {
    json!({
        "AllowedOAuthFlows": grants,
        "AllowedOAuthFlowsUserPoolClient": true,
        "AllowedOAuthScopes": [STANDARD_SCOPE],
        "CallbackURLs": [CALLBACK_URL],
    })
}

/// `base` with every member of `extra` added to it.
fn with(base: Value, extra: Value) -> Value {
    let mut merged = base;
    let object = merged.as_object_mut().expect("a JSON object");
    for (name, value) in extra.as_object().expect("a JSON object") {
        object.insert(name.clone(), value.clone());
    }
    merged
}

/// The clause a refusal states at `member` holding `quoted`, over `listed` as the
/// set the element shape admits.
fn element_set_clause(quoted: &str, member: &str, listed: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted}' at '{member}' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must satisfy enum value set: \
         [{listed}]]"
    )
}

#[tokio::test]
async fn every_admitted_oauth_grant_is_accepted_and_round_trips() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    // One row per admitted grant, each alone — which is the only configuration
    // the machine-to-machine grant may be in — plus rows that vary how many
    // grants the list names and the order it names them in. `AllowedOAuthFlows`
    // admits at most three entries (`OAuthFlowsType`'s modelled `@length`), so no
    // row names all four.
    let mut rows: Vec<(String, Vec<&str>)> = O_AUTH_FLOW_TYPE_VALUES
        .iter()
        .map(|grant| (format!("the single grant {grant}"), vec![*grant]))
        .collect();
    rows.push((
        "the two grants a browser is redirected through".to_string(),
        vec!["code", "implicit"],
    ));
    rows.push((
        "the same two in the other order".to_string(),
        vec!["implicit", "code"],
    ));
    rows.push((
        "the assertion grant beside a redirect grant".to_string(),
        vec![ASSERTION_GRANT, "code"],
    ));
    rows.push((
        "three grants together".to_string(),
        vec!["code", "implicit", ASSERTION_GRANT],
    ));
    rows.push((
        "the assertion grant repeated".to_string(),
        vec![ASSERTION_GRANT, ASSERTION_GRANT],
    ));

    for (index, (case, grants)) in rows.iter().enumerate() {
        let create = with(
            json!({
                "UserPoolId": user_pool_id,
                "ClientName": format!("oauth-grant-client-{index}"),
                "GenerateSecret": true,
            }),
            oauth_configuration(grants),
        );
        let (status, payload) = call(&router, "CreateUserPoolClient", &create).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateUserPoolClient must answer 200, got {status} with {payload}"
        );
        let created = payload["UserPoolClient"].clone();
        let expected = json!(grants);
        assert_eq!(
            created.get("AllowedOAuthFlows"),
            Some(&expected),
            "case {case:?}: the created client must carry AllowedOAuthFlows {expected}, got {:?}",
            created.get("AllowedOAuthFlows")
        );
        let client_id = created["ClientId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a created client carries a ClientId: {created}")
            })
            .to_string();

        // The configuration the create stored is what a later read renders.
        let described = described_client(&router, &user_pool_id, &client_id).await;
        assert_eq!(
            described.get("AllowedOAuthFlows"),
            Some(&expected),
            "case {case:?}: DescribeUserPoolClient must render AllowedOAuthFlows {expected}, \
             got {:?}",
            described.get("AllowedOAuthFlows")
        );

        // The same set is what an update may store, grant for grant.
        let updated = ok(
            &router,
            "UpdateUserPoolClient",
            &with(
                json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
                oauth_configuration(grants),
            ),
        )
        .await["UserPoolClient"]
            .clone();
        assert_eq!(
            updated.get("AllowedOAuthFlows"),
            Some(&expected),
            "case {case:?}: UpdateUserPoolClient must store AllowedOAuthFlows {expected}, \
             got {:?}",
            updated.get("AllowedOAuthFlows")
        );
    }
}

#[tokio::test]
async fn a_grant_outside_the_admitted_set_is_refused_quoting_that_set() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    // One app client already configured, so the refusals can be driven through
    // the update path as well as the create path.
    let stored = ok(
        &router,
        "CreateUserPoolClient",
        &with(
            json!({
                "UserPoolId": user_pool_id,
                "ClientName": "stored-oauth-client",
                "GenerateSecret": true,
            }),
            oauth_configuration(&["code"]),
        ),
    )
    .await["UserPoolClient"]
        .clone();
    let stored_client_id = stored["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();

    // The rows differ along the form of the value no admitted grant matches — a
    // grant of the OAuth framework this endpoint does not generate, a near miss
    // of an admitted one, the wrong case, an empty value, a grant named by its
    // full URN — and along how many entries the list carried.
    let rows: &[(&str, Vec<&str>)] = &[
        ("a grant this endpoint does not generate", vec!["password"]),
        ("a near miss of an admitted grant", vec!["client_credential"]),
        ("an admitted grant upper-cased", vec!["CODE"]),
        ("an empty value", vec![""]),
        (
            "the assertion grant named by its URN",
            vec!["urn:ietf:params:oauth:grant-type:jwt-bearer"],
        ),
        (
            "an admitted grant beside one outside the set",
            vec!["code", "device_code"],
        ),
    ];

    // The set the clause nests: the whole admitted set, in the order this
    // endpoint states an enumerated type's set in.
    let listed = hashed_enum_order(O_AUTH_FLOW_TYPE_VALUES).join(", ");

    for (index, (case, grants)) in rows.iter().enumerate() {
        let quoted = format!("[{}]", grants.join(", "));
        let expected_message = element_set_clause(&quoted, "allowedOAuthFlows", &listed);

        for (operation, request) in [
            (
                "CreateUserPoolClient",
                with(
                    json!({
                        "UserPoolId": user_pool_id,
                        "ClientName": format!("refused-grant-client-{index}"),
                    }),
                    oauth_configuration(grants),
                ),
            ),
            (
                "UpdateUserPoolClient",
                with(
                    json!({ "UserPoolId": user_pool_id, "ClientId": stored_client_id }),
                    oauth_configuration(grants),
                ),
            ),
        ] {
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&payload)),
                (400, "InvalidParameterException"),
                "case {case:?}: {operation} must refuse a grant outside the admitted set, \
                 got {status} with {payload}"
            );
            assert_eq!(
                error_message(&payload),
                expected_message,
                "case {case:?}: {operation} must state the clause {expected_message:?}, got {:?}",
                error_message(&payload)
            );
        }

        // A refused write stored nothing: the app client still holds the grant it
        // was created with.
        let described = described_client(&router, &user_pool_id, &stored_client_id).await;
        assert_eq!(
            described.get("AllowedOAuthFlows"),
            Some(&json!(["code"])),
            "case {case:?}: the refused update must leave the stored grants alone, got {:?}",
            described.get("AllowedOAuthFlows")
        );
    }
}

#[tokio::test]
async fn the_admitted_grant_set_is_the_set_a_refusal_states() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    // The set a refusal states, read back out of the clause it nested it in.
    let (_, payload) = call(
        &router,
        "CreateUserPoolClient",
        &with(
            json!({
                "UserPoolId": user_pool_id,
                "ClientName": "stated-grant-set",
            }),
            oauth_configuration(&["not_a_grant"]),
        ),
    )
    .await;
    let message = error_message(&payload);
    let stated: Vec<&str> = message
        .split_once("enum value set: [")
        .and_then(|(_, tail)| tail.split_once(']'))
        .map(|(set, _)| set.split(", ").collect())
        .unwrap_or_else(|| panic!("the refusal must nest an enum value set, got {message:?}"));

    // The set the refusal states holds exactly the grants this endpoint admits —
    // none dropped, none invented and none repeated — so a caller reading it
    // learns the set that the two write paths accept.
    let mut sorted_stated = stated.clone();
    sorted_stated.sort_unstable();
    let mut sorted_admitted: Vec<&str> = O_AUTH_FLOW_TYPE_VALUES.to_vec();
    sorted_admitted.sort_unstable();
    assert_eq!(
        sorted_stated, sorted_admitted,
        "the stated set must hold the admitted grants, got {stated:?}"
    );

    // Each admitted grant the recorded refusal names, named here so the set can
    // never silently shrink back to the published snapshot's three: the
    // machine-to-machine grant and the assertion grant are both in it.
    for grant in [MACHINE_TO_MACHINE_GRANT, ASSERTION_GRANT] {
        assert!(
            stated.contains(&grant),
            "the stated set must name {grant}, got {stated:?}"
        );
    }
}
