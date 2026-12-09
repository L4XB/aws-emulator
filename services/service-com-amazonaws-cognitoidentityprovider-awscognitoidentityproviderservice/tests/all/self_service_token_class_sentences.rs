// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence a self-service operation refuses a presented `AccessToken` with, over the
//! classes of token a caller can present.
//!
//! RULE: a self-service operation is authorized "with a signed-in user's access token. It
//! must include the scope aws.cognito.signin.user.admin" (`GetUser` in this service's
//! model), and a presentation that is not one is refused `NotAuthorizedException` worded by
//! what the presented value IS: a live access token of a client-credentials grant — issued
//! to an app client, carrying a resource server's scopes and naming no user — is an access
//! token whose scopes do not cover the call, so the refusal reports the scopes
//! (`Access Token does not have required scopes`); every other presentation is refused as a
//! value that is no usable access token (`Invalid Access Token`). Both sentences are fixed
//! text: neither names the token, the scope it lacks or the scopes it holds.
//!
//! The rows span the classes a presentation falls into — the access token of a sign-in (the
//! served control), the id token and the refresh token of that same sign-in, a value this
//! service never issued, and the machine-to-machine token of an app client of the same pool
//! — and each is presented to a self-service READ and a self-service WRITE, since the
//! classification is the token's and not the operation's.
//!
//! A refused write writes nothing: the stored user still holds the attribute the refused
//! update asked to replace, read back administratively.
//!
//! The harness, the pool fixture and the user fixture are the ones
//! `tests/all/pre_token_generation_overrides.rs` owns and the sibling token suites share.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pre_token_generation_overrides::{
    cognito, grouped_user, ok, pool_with_client, router, GOOD_PASSWORD,
};

/// The error class every refusal of the presented token carries, and the status this
/// service answers it with.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";
const REFUSAL_STATUS: u16 = 400;

/// The two sentences the rule chooses between.
const INVALID_ACCESS_TOKEN: &str = "Invalid Access Token";
const SCOPES_NOT_GRANTED: &str = "Access Token does not have required scopes";

/// A `ClientSecretType`-shaped secret (pattern `^[\w+]+$`, length 24..64) for the
/// machine-to-machine app client this suite grants a token to.
const CLIENT_SECRET: &str = "classsecret0000000000000001";

/// The resource server the machine-to-machine client is authorized for, and its one scope:
/// the scopes such a token carries instead of the self-service one.
const RESOURCE_SERVER: &str = "https://api.example.test";
const RESOURCE_SCOPE: &str = "read";

/// The username the fixtures sign in, and the attribute value a refused write asks for.
const USERNAME: &str = "ada";
const REFUSED_EMAIL: &str = "refused@example.test";

/// The wire error code of an error body: the `__type` without its shape namespace.
fn error_code(payload: &Value) -> &str {
    let raw = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>");
    raw.split('#').next_back().unwrap_or(raw)
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The self-service read and write every row is presented to.
fn self_service_calls(token: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("GetUser", json!({ "AccessToken": token })),
        (
            "UpdateUserAttributes",
            json!({
                "AccessToken": token,
                "UserAttributes": [{ "Name": "email", "Value": REFUSED_EMAIL }],
            }),
        ),
    ]
}

/// The value the stored user holds for `name`, read administratively.
fn attribute(user: &Value, name: &str) -> Option<String> {
    user["UserAttributes"]
        .as_array()?
        .iter()
        .find(|attribute| attribute["Name"].as_str() == Some(name))
        .and_then(|attribute| attribute["Value"].as_str())
        .map(str::to_string)
}

/// Create the machine-to-machine app client of `user_pool_id` and answer the access token a
/// client-credentials grant issues it.
async fn client_credentials_token(router: &MultiServiceRouter, user_pool_id: &str) -> String {
    ok(
        router,
        "CreateResourceServer",
        &json!({
            "UserPoolId": user_pool_id,
            "Identifier": RESOURCE_SERVER,
            "Name": "the suite resource server",
            "Scopes": [{ "ScopeName": RESOURCE_SCOPE, "ScopeDescription": "the read scope" }],
        }),
    )
    .await;
    let granted = format!("{RESOURCE_SERVER}/{RESOURCE_SCOPE}");
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "token-class-m2m",
            "ClientSecret": CLIENT_SECRET,
            "ExplicitAuthFlows": ["ALLOW_CLIENT_TOKEN_AUTH"],
            "AllowedOAuthFlows": ["client_credentials"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "AllowedOAuthScopes": [granted],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    let granted_token = ok(
        router,
        "GetClientToken",
        &json!({ "ClientId": client_id, "Secret": CLIENT_SECRET }),
    )
    .await;
    granted_token["ClientAuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the grant must issue an access token, got {granted_token}"))
        .to_string()
}

/// RULE: the sentence follows the CLASS of the presented token, the same way for a read and
/// for a write, and a refused write leaves the stored user as it was.
#[tokio::test]
async fn the_presented_tokens_class_decides_the_refusal_sentence() {
    let router = router();
    let (user_pool_id, client_id) = pool_with_client(&router, "token-class", json!({})).await;
    grouped_user(&router, &user_pool_id, USERNAME).await;

    let signed_in = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let token = |member: &str| {
        signed_in["AuthenticationResult"][member]
            .as_str()
            .unwrap_or_else(|| panic!("the sign-in must mint {member}, got {signed_in}"))
            .to_string()
    };
    let machine_to_machine = client_credentials_token(&router, &user_pool_id).await;

    // The access token of the sign-in is the one presentation these operations are
    // authorized by, which is the control the refusals below are read against.
    let served = ok(
        &router,
        "GetUser",
        &json!({ "AccessToken": token("AccessToken") }),
    )
    .await;
    assert_eq!(
        served["Username"].as_str(),
        Some(USERNAME),
        "case \"the access token of the sign-in\": the signed-in user's own token must be \
         served, got {served}"
    );

    // Every class that is NOT that token, with the sentence its class earns.
    let rows: [(&str, String, &str); 4] = [
        (
            "the id token of the same sign-in",
            token("IdToken"),
            INVALID_ACCESS_TOKEN,
        ),
        (
            "the refresh token of the same sign-in",
            token("RefreshToken"),
            INVALID_ACCESS_TOKEN,
        ),
        (
            "a value this service never issued",
            "not.a.token".to_string(),
            INVALID_ACCESS_TOKEN,
        ),
        (
            "the machine-to-machine token of an app client of the same pool",
            machine_to_machine,
            SCOPES_NOT_GRANTED,
        ),
    ];

    for (case, presented, expected_message) in rows {
        for (operation, body) in self_service_calls(&presented) {
            let (status, payload) = cognito(&router, operation, &body).await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSAL_STATUS, NOT_AUTHORIZED, expected_message),
                "case {case:?}: {operation} must refuse it with ({REFUSAL_STATUS}, \
                 {NOT_AUTHORIZED:?}, {expected_message:?}), got ({status}, {:?}, {:?}) with \
                 {payload}",
                error_code(&payload),
                error_message(&payload)
            );
        }

        // The refused write reached no stored state: the user still holds the email the
        // fixture created it with.
        let stored = ok(
            &router,
            "AdminGetUser",
            &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
        )
        .await;
        assert_eq!(
            attribute(&stored, "email"),
            Some(format!("{USERNAME}@example.test")),
            "case {case:?}: a refused update must leave the stored email, got {stored}"
        );
    }
}
