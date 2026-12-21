// SPDX-License-Identifier: CC0-1.0

//! Failed password attempts LOCK the user out of every password-based sign-in,
//! over the wire through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a user's failed password attempts are BOUNDED, and once
//! they are spent the user is locked out — every password-based sign-in of it is
//! refused `NotAuthorizedException` "Password attempts exceeded" for the lockout
//! window, the CORRECT password included — while an accepted password gives the
//! attempts back. The counter belongs to the user, so it is the same whichever
//! flow presented the password and whichever flow is refused afterwards.
//!
//! The rows differ along what the rule generalises over: the flow that presented
//! the wrong passwords (`InitiateAuth` with `USER_PASSWORD_AUTH`,
//! `AdminInitiateAuth` with `ADMIN_USER_PASSWORD_AUTH`, and the choice-based
//! sign-in's `PASSWORD` answer) and the flow that is refused once the attempts are
//! spent (those three plus the secure-remote-password entry point). The window
//! LIFTING is driven by the clock, so it is pinned by the unit test beside the
//! state it moves rather than by waiting here.
//!
//! Each assertion names its case and reports the value the call actually answered.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service; the
/// signature itself is never checked here.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A password no user of these fixtures holds.
const WRONG_PASSWORD: &str = "Wr0ngPassw0rd!";

/// The user every row signs in as.
const USERNAME: &str = "ada";

/// The sentence a wrong password earns while the user still has attempts left.
const INCORRECT_CREDENTIALS: &str = "Incorrect username or password.";

/// The sentence every password-based sign-in of a locked-out user earns.
const ATTEMPTS_EXCEEDED: &str = "Password attempts exceeded";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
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

/// The `message` member of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool and an app client that enable every password flow these rows drive.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Create [`Fixture`] in a pool named `name`, holding `users` confirmed users with
/// permanent passwords.
async fn fixture(router: &MultiServiceRouter, name: &str, users: &[&str]) -> Fixture {
    // The pool admits the password factor as a first authentication factor, which
    // is what the choice-based sign-in offers; `ESSENTIALS` is the plan that
    // feature needs.
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "UserPoolTier": "ESSENTIALS",
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD"] } },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": "lockout-client",
            "ExplicitAuthFlows": [
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_USER_SRP_AUTH",
                "ALLOW_USER_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    for username in users {
        ok(
            router,
            "AdminCreateUser",
            &json!({ "UserPoolId": &user_pool_id, "Username": username }),
        )
        .await;
        ok(
            router,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": &user_pool_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
    }
    Fixture {
        user_pool_id,
        client_id,
    }
}

/// A password flow a sign-in can be attempted through.
#[derive(Clone, Copy, Debug)]
enum Flow {
    /// `InitiateAuth` with `AuthFlow=USER_PASSWORD_AUTH`: the password travels in
    /// the sign-in request.
    Password,
    /// `AdminInitiateAuth` with `AuthFlow=ADMIN_USER_PASSWORD_AUTH`: the same
    /// credential through the administrative API.
    AdminPassword,
    /// `InitiateAuth` with `AuthFlow=USER_AUTH`, then the `SELECT_CHALLENGE`
    /// response that answers with `PASSWORD`.
    Choice,
    /// `InitiateAuth` with `AuthFlow=USER_SRP_AUTH`: the exchange that would prove
    /// the password, which presents none of its own.
    SecureRemote,
}

impl Flow {
    /// The case label of this flow.
    fn label(self) -> &'static str {
        match self {
            Self::Password => "InitiateAuth USER_PASSWORD_AUTH",
            Self::AdminPassword => "AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH",
            Self::Choice => "the SELECT_CHALLENGE PASSWORD answer",
            Self::SecureRemote => "InitiateAuth USER_SRP_AUTH",
        }
    }

    /// Present `password` for `username` through this flow and answer the status
    /// and body of the call that judged the credential.
    ///
    /// The secure-remote-password flow carries no password at all: what it
    /// presents is the public value that starts the exchange, so the call judged
    /// is the sign-in that would SERVE it.
    async fn present(
        self,
        router: &MultiServiceRouter,
        fixture: &Fixture,
        username: &str,
        password: &str,
    ) -> (u16, Value) {
        match self {
            Self::Password => {
                call(
                    router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": &fixture.client_id,
                        "AuthFlow": "USER_PASSWORD_AUTH",
                        "AuthParameters": { "USERNAME": username, "PASSWORD": password },
                    }),
                )
                .await
            }
            Self::AdminPassword => {
                call(
                    router,
                    "AdminInitiateAuth",
                    &json!({
                        "UserPoolId": &fixture.user_pool_id,
                        "ClientId": &fixture.client_id,
                        "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                        "AuthParameters": { "USERNAME": username, "PASSWORD": password },
                    }),
                )
                .await
            }
            Self::SecureRemote => {
                call(
                    router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": &fixture.client_id,
                        "AuthFlow": "USER_SRP_AUTH",
                        "AuthParameters": {
                            "USERNAME": username,
                            // A public value of the exchange's own group, so the
                            // call is not refused for the value it carries.
                            "SRP_A": SRP_A,
                        },
                    }),
                )
                .await
            }
            Self::Choice => {
                let (status, started) = call(
                    router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": &fixture.client_id,
                        "AuthFlow": "USER_AUTH",
                        "AuthParameters": { "USERNAME": username },
                    }),
                )
                .await;
                // A locked-out user is refused where the password would be
                // judged, which for this flow is the response that answers the
                // choice; the choice itself is served.
                let Some(session) = started["Session"].as_str() else {
                    return (status, started);
                };
                call(
                    router,
                    "RespondToAuthChallenge",
                    &json!({
                        "ClientId": &fixture.client_id,
                        "ChallengeName": "SELECT_CHALLENGE",
                        "Session": session,
                        "ChallengeResponses": {
                            "USERNAME": username,
                            "ANSWER": "PASSWORD",
                            "PASSWORD": password,
                        },
                    }),
                )
                .await
            }
        }
    }
}

/// A public value of the secure-remote-password group, as a client library sends
/// it: any value the exchange admits, since what these rows measure is the
/// LOCKOUT rather than the exchange.
const SRP_A: &str = "9b1dc5f1d3b2b0a7e4cd3f6f7a1b2c3d4e5f60718293a4b5c6d7e8f901234567";

/// How many wrong passwords a user may present before it is locked out, read from
/// the service's own bound so the table cannot disagree with it.
const MAX_ATTEMPTS: u32 = cognito_idp::state::MAX_PASSWORD_ATTEMPTS;

/// RULE: a user's failed password attempts are bounded; once they are spent every
/// password-based sign-in of that user is refused "Password attempts exceeded",
/// whichever flow presented the failures and whichever flow asks afterwards —
/// with the correct password included.
#[tokio::test]
async fn failed_password_attempts_lock_the_user_out_of_every_password_flow() {
    let router = router();

    // The rows differ along the flow the wrong passwords were presented through:
    // the lockout belongs to the user, not to the flow.
    let presenting = [Flow::Password, Flow::AdminPassword, Flow::Choice];
    for (index, spender) in presenting.into_iter().enumerate() {
        let case = format!("attempts spent through {}", spender.label());
        // One pool per row, so each row counts its own attempts from zero.
        let fixture = fixture(&router, &format!("lockout-pool-{index}"), &[USERNAME]).await;

        // Every attempt before the last is the wrong credential it is; the one
        // that spends the last attempt reports the lockout it entered.
        for attempt in 1..=MAX_ATTEMPTS {
            let (status, payload) = spender
                .present(&router, &fixture, USERNAME, WRONG_PASSWORD)
                .await;
            let expected = if attempt == MAX_ATTEMPTS {
                ATTEMPTS_EXCEEDED
            } else {
                INCORRECT_CREDENTIALS
            };
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "NotAuthorizedException", expected),
                "case {case:?}: wrong password {attempt} must be refused {expected:?}, got \
                 {status} with {payload}"
            );
        }

        // Every password flow of the SAME user is now refused, the correct
        // password included.
        for refused in [
            Flow::Password,
            Flow::AdminPassword,
            Flow::Choice,
            Flow::SecureRemote,
        ] {
            let row = format!("{case} then {} with the right password", refused.label());
            let (status, payload) = refused
                .present(&router, &fixture, USERNAME, GOOD_PASSWORD)
                .await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "NotAuthorizedException", ATTEMPTS_EXCEEDED),
                "case {row:?}: the lockout refuses every password flow, got {status} with \
                 {payload}"
            );
        }
    }
}

/// RULE: the lockout belongs to the USER whose password was presented, so another
/// user of the same pool and app client signs in while it holds.
#[tokio::test]
async fn the_lockout_holds_the_user_whose_attempts_were_spent_and_no_other() {
    let router = router();
    let other = "grace";
    let fixture = fixture(&router, "lockout-scope-pool", &[USERNAME, other]).await;

    for attempt in 1..=MAX_ATTEMPTS {
        let (status, payload) = Flow::Password
            .present(&router, &fixture, USERNAME, WRONG_PASSWORD)
            .await;
        assert_eq!(
            status, 400,
            "wrong password {attempt} must be refused, got {status} with {payload}"
        );
    }

    let (status, payload) = Flow::Password
        .present(&router, &fixture, other, GOOD_PASSWORD)
        .await;
    assert_eq!(
        status, 200,
        "another user's sign-in is untouched by the lockout, got {status} with {payload}"
    );
    assert!(
        payload["AuthenticationResult"]["AccessToken"].is_string(),
        "another user's sign-in issues its tokens, got {payload}"
    );
}

/// RULE: an ACCEPTED password gives the attempts back, so failures that are
/// interrupted by a successful sign-in never reach the bound however often they
/// repeat.
#[tokio::test]
async fn an_accepted_password_gives_the_failed_attempts_back() {
    let router = router();
    let fixture = fixture(&router, "lockout-reset-pool", &[USERNAME]).await;

    // Two runs of one-short-of-the-bound failures, each ended by the right
    // password: the second run would cross the bound if the accepted password had
    // not cleared the first.
    for run in 1..=2 {
        for attempt in 1..MAX_ATTEMPTS {
            let (status, payload) = Flow::Password
                .present(&router, &fixture, USERNAME, WRONG_PASSWORD)
                .await;
            assert_eq!(
                (status, error_message(&payload)),
                (400, INCORRECT_CREDENTIALS),
                "run {run}, wrong password {attempt}: expected the wrong-credential refusal, got \
                 {status} with {payload}"
            );
        }
        let (status, payload) = Flow::Password
            .present(&router, &fixture, USERNAME, GOOD_PASSWORD)
            .await;
        assert_eq!(
            status, 200,
            "run {run}: the right password must still sign the user in, got {status} with \
             {payload}"
        );
    }
}

/// RULE: the wrong password is counted where the password is VERIFIED, so a
/// request refused before that — one naming an app client the pool does not hold
/// — spends nothing of the user's attempts.
#[tokio::test]
async fn a_request_refused_before_the_password_is_verified_spends_no_attempt() {
    let router = router();
    let fixture = fixture(&router, "lockout-unverified-pool", &[USERNAME]).await;

    // More refusals than the bound, none of which reaches the credential.
    for attempt in 1..=(MAX_ATTEMPTS + 2) {
        let mut body = Map::new();
        body.insert("ClientId".to_string(), json!("4h1u3qpd4bnmcr8g5gv7tbp6ab"));
        body.insert("AuthFlow".to_string(), json!("USER_PASSWORD_AUTH"));
        body.insert(
            "AuthParameters".to_string(),
            json!({ "USERNAME": USERNAME, "PASSWORD": WRONG_PASSWORD }),
        );
        let (status, payload) = call(&router, "InitiateAuth", &Value::Object(body)).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "ResourceNotFoundException"),
            "attempt {attempt}: a request naming no app client is refused as such, got {status} \
             with {payload}"
        );
    }

    let (status, payload) = Flow::Password
        .present(&router, &fixture, USERNAME, GOOD_PASSWORD)
        .await;
    assert_eq!(
        status, 200,
        "the user's attempts are untouched, so it signs in, got {status} with {payload}"
    );
}
