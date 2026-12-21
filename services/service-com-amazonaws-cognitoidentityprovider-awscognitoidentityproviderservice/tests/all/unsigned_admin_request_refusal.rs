// SPDX-License-Identifier: CC0-1.0

//! How this endpoint answers a request that presents NO SigV4 credential, driven end to end
//! over the `awsJson1_1` wire with request authentication ON — the configuration the emulator
//! serves traffic in — through the same `MultiServiceRouter` the production router builds.
//!
//! RULE: an operation this service's model requires a signature for, called with no SigV4
//! presentation at all, is refused with the class AWS names for a MISSING credential
//! (`MissingAuthenticationTokenException`) and that class's fixed sentence (`Missing
//! Authentication Token`) — never with the authorization denial `AccessDenied`, which is what
//! a KNOWN principal is answered for an action its policies do not permit. Nothing was
//! presented, so nothing could be resolved and no policy could be read: the answer is the one
//! that sends a client to credential DISCOVERY. The self-service surface is unaffected: the
//! operations the model marks `@optionalAuth` (`smithy_query(query="digest")`) are addressed
//! by an app client id or an access token and are served unsigned.
//!
//! The rows differ along what the rule generalises over: WHICH signed operation is called (an
//! administrative write of one user, an administrative read, a pool create, a pool read, a
//! listing, a tag write) and HOW the request presents itself — no `Authorization` header at
//! all, and a header naming another authentication scheme. The control is the same calls,
//! genuinely signed with the credential this process published, which reach the operation
//! instead.

use std::sync::Arc;

use emulator_server::request_authentication::SigV4Authenticator;
use serde_json::{json, Value};
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// This service's SigV4 signing name and the `X-Amz-Target` prefix a client writes
/// (`smithy_query(query="service_info")`).
const SIGNING_NAME: &str = "cognito-idp";
const TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// The Region every call below is made in, and the regional endpoint host a client addresses.
const REGION: &str = "us-east-1";
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The class and the sentence AWS answers a request that presented no credential at all with.
/// Spelled out here so the wire-visible values are pinned by the test rather than read back
/// out of the code under test.
const MISSING_CREDENTIAL_CLASS: &str = "MissingAuthenticationTokenException";
const MISSING_CREDENTIAL_MESSAGE: &str = "Missing Authentication Token";

/// The authorization denial, which no unsigned row may be answered: it is what a RESOLVED
/// principal gets for an action its policies do not permit, and none of these requests ever
/// named a principal whose policies could be read.
const AUTHORIZATION_DENIAL: &str = "AccessDenied";

/// The status an authentication failure travels with, which is the emulator's front door's
/// own rather than this endpoint's modelled-refusal status: the request never reached an
/// operation.
const REFUSED_STATUS: u16 = 403;

/// A `UserPoolId` nothing created, in the form `UserPoolIdType`'s pattern demands, so a row
/// that is SERVED is answered by the handler rather than refused at the boundary.
const ABSENT_POOL_ID: &str = "us-east-1_absentpool";

/// How a request presents itself.
#[derive(Clone, Copy, Debug)]
enum Presentation {
    /// SigV4-signed with the credential this process published, the way a client signs.
    Signed,
    /// No SigV4 presentation at all: no `Authorization` header.
    Unsigned,
    /// An `Authorization` header naming another authentication scheme, which presents no AWS
    /// signature either.
    AnotherScheme,
}

/// A router serving this service with request authentication ON, beside the account's own
/// published credential — the one credential a signed row is signed with.
fn authenticating_emulator() -> (MultiServiceRouter, (String, String)) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(EmulatedService::new(engine));
    let published = SigV4Authenticator::minted_credentials()
        .expect("turning request authentication on publishes this process's keys");
    (
        router,
        (
            published.access_key_id.clone(),
            published.secret_access_key.clone(),
        ),
    )
}

/// Dispatch `operation` with `body`, presented as `presentation` says, and answer the status
/// with the parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    credential: &(String, String),
    presentation: Presentation,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}/"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"));
    if matches!(presentation, Presentation::AnotherScheme) {
        builder = builder.header("authorization", "Basic YWxpY2U6c2VjcmV0");
    }
    let mut request = builder
        .body(body.to_string().into_bytes())
        .expect("the request is well formed");
    if matches!(presentation, Presentation::Signed) {
        service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            SIGNING_NAME,
            REGION,
            &credential.0,
            &credential.1,
        )
        .await
        .expect("the request signs");
    }
    let (parts, payload) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The exception class a refusal body names, in its `__type` member.
fn error_class(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The SIGNED operations a row calls, each with a request the boundary accepts: one per kind
/// of call the administrative plane makes.
fn signed_operations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "AdminDisableUser",
            json!({ "UserPoolId": ABSENT_POOL_ID, "Username": "alice" }),
        ),
        (
            "AdminGetUser",
            json!({ "UserPoolId": ABSENT_POOL_ID, "Username": "alice" }),
        ),
        ("CreateUserPool", json!({ "PoolName": "unsigned-probe" })),
        (
            "DescribeUserPool",
            json!({ "UserPoolId": ABSENT_POOL_ID }),
        ),
        ("ListUserPools", json!({ "MaxResults": 10 })),
        (
            "TagResource",
            json!({
                "ResourceArn": format!(
                    "arn:aws:cognito-idp:us-east-1:000000000000:userpool/{ABSENT_POOL_ID}"
                ),
                "Tags": { "team": "probe" },
            }),
        ),
    ]
}

/// RULE: every signed operation of this service refuses an unsigned call with the
/// missing-credential class and its fixed sentence, whichever way the request fails to present
/// a credential — and the same call signed with this process's credential reaches the
/// operation instead, so the refusal is the presentation's and not the operation's.
#[tokio::test]
async fn an_unsigned_call_to_a_signed_operation_names_the_missing_credential() {
    let (router, credential) = authenticating_emulator();

    for (operation, body) in signed_operations() {
        for presentation in [Presentation::Unsigned, Presentation::AnotherScheme] {
            let case = format!("{operation} {presentation:?}");
            let (status, payload) =
                call(&router, &credential, presentation, operation, &body).await;
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?}: an authentication failure is HTTP {REFUSED_STATUS}, got {status} \
                 with {payload}"
            );
            assert_eq!(
                (
                    error_class(&payload).as_str(),
                    payload["message"].as_str().unwrap_or_default()
                ),
                (MISSING_CREDENTIAL_CLASS, MISSING_CREDENTIAL_MESSAGE),
                "case {case:?}: expected {MISSING_CREDENTIAL_CLASS} with AWS's own wording, got \
                 {status} with {payload}"
            );
            assert_ne!(
                error_class(&payload).as_str(),
                AUTHORIZATION_DENIAL,
                "case {case:?}: an authentication failure must not be answered as an \
                 authorization denial, got {status} with {payload}"
            );
        }

        // The control: the same call, genuinely signed, is answered by the operation — so
        // every row above was refused for what it presented and not because the operation
        // refuses everything.
        let (status, payload) =
            call(&router, &credential, Presentation::Signed, operation, &body).await;
        assert_ne!(
            error_class(&payload).as_str(),
            MISSING_CREDENTIAL_CLASS,
            "case {operation:?} signed: a signed call must not be told its credential is \
             missing, got {status} with {payload}"
        );
        assert_ne!(
            error_class(&payload).as_str(),
            AUTHORIZATION_DENIAL,
            "case {operation:?} signed: a signed call must not be refused authentication, got \
             {status} with {payload}"
        );
        assert_ne!(
            status, REFUSED_STATUS,
            "case {operation:?} signed: a signed call must not be refused at the front door, got \
             {payload}"
        );
    }
}

/// RULE, the other half: an operation the model marks `@optionalAuth` is addressed by an app
/// client id or an access token rather than by a SigV4 principal, so an unsigned call to one
/// is answered by the operation — never told a credential is missing.
#[tokio::test]
async fn the_self_service_surface_is_served_unsigned() {
    let (router, credential) = authenticating_emulator();

    // A pool and an app client to address, created with the one credential this process
    // published — the signed half of the API, which the rows below do not use.
    let created = call(
        &router,
        &credential,
        Presentation::Signed,
        "CreateUserPool",
        &json!({ "PoolName": "self-service" }),
    )
    .await;
    let user_pool_id = created.1["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a signed CreateUserPool mints a pool id: {:?}", created))
        .to_string();
    let client = call(
        &router,
        &credential,
        Presentation::Signed,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "app",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client.1["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a signed CreateUserPoolClient mints a client id: {:?}", client))
        .to_string();

    // (case, the anonymous operation, its request) — each addressed by the app client or by a
    // token rather than by a signed principal.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a sign-up on that app client",
            "SignUp",
            json!({
                "ClientId": &client_id,
                "Username": "selfservice",
                "Password": "Passw0rd!2024",
                "UserAttributes": [{ "Name": "email", "Value": "selfservice@example.com" }],
            }),
        ),
        (
            "a sign-in on that app client",
            "InitiateAuth",
            json!({
                "ClientId": &client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": "selfservice", "PASSWORD": "Passw0rd!2024" },
            }),
        ),
        (
            "a read of the user behind an access token",
            "GetUser",
            json!({ "AccessToken": "not.an.access.token" }),
        ),
    ];

    for (case, operation, body) in rows {
        for presentation in [Presentation::Unsigned, Presentation::AnotherScheme] {
            let (status, payload) =
                call(&router, &credential, presentation, operation, &body).await;
            assert_ne!(
                error_class(&payload).as_str(),
                MISSING_CREDENTIAL_CLASS,
                "case {case:?} {presentation:?}: a self-service operation must never report a \
                 missing credential, got {status} with {payload}"
            );
            assert_ne!(
                error_class(&payload).as_str(),
                AUTHORIZATION_DENIAL,
                "case {case:?} {presentation:?}: a self-service operation must not refuse \
                 authentication, got {status} with {payload}"
            );
            assert_ne!(
                status, REFUSED_STATUS,
                "case {case:?} {presentation:?}: a self-service operation must not be refused at \
                 the front door, got {payload}"
            );
        }
    }
}
