// SPDX-License-Identifier: CC0-1.0

//! What a challenge answer that NAMES a user whose sign-up was never confirmed is refused
//! with, over the wire (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE under test: the CONFIRMATION state of the user a challenge response names — its
//! `ChallengeResponses.USERNAME` entry, the name every challenge response carries
//! (`smithy_query(query="doc",shape="AdminRespondToAuthChallengeRequest",member="ChallengeResponses")`)
//! — decides the response before the `Session` it presents is resolved: a user still owing
//! its confirmation has no sign-in to complete whatever it answers, so the call is refused
//! HTTP 400 with `__type` `UserNotConfirmedException`, `x-amzn-errortype`
//! `UserNotConfirmedException:` and the fixed sentence `User is not confirmed.` — the error
//! this operation models for a user that "isn't confirmed successfully", at HTTP 400, beside
//! the `NotAuthorizedException` the model types 403
//! (`smithy_query(query="operation",operation="AdminRespondToAuthChallenge,RespondToAuthChallenge")`)
//! — and not as anything about the session it carried. It is the refusal a client branches on
//! to resend a confirmation code and finish confirming the account.
//!
//! The rows span what the rule generalises over: which of the two operations answers the
//! challenge, WHICH challenge the response names (the choice-based selection, a new password,
//! a software token's code, an emailed one-time password, a custom challenge and the
//! secure-remote-password claim), WHAT the response presents as its session (one this service
//! issued for ANOTHER user's sign-in, a value it never issued, and none at all where the
//! challenge carries its own continuation), and the FORM of the name the unconfirmed account
//! is held under (plain, email-shaped, carrying non-ASCII letters).
//!
//! Controls close the rule on both sides: the same responses for a user the pool holds as
//! CONFIRMED keep the session's own refusals (a session bound to another sign-in, and a value
//! nothing issued), confirming the very same account turns the same call's answer into the
//! session refusal, the account is still `UNCONFIRMED` after every refusal, and the session
//! those refusals named still answers its own challenge — so nothing a refusal read was moved.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The class and the whole sentence a response naming an account that never confirmed its
/// sign-up is refused with: fixed text that names no value from the request.
const USER_NOT_CONFIRMED: &str = "UserNotConfirmedException";
const USER_NOT_CONFIRMED_MESSAGE: &str = "User is not confirmed.";

/// The refusals the SESSION keeps for a user that may sign in: a session this service issued
/// for another user's sign-in, and a value it never issued at all.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";
const SESSION_NOT_FOR_THIS_REQUEST: &str = "Invalid session for the user.";
const CODE_MISMATCH: &str = "CodeMismatchException";
const SESSION_NEVER_ISSUED: &str = "Invalid code/session provided";

/// A password satisfying a default pool's password policy, used for every account here.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The password a `NEW_PASSWORD_REQUIRED` response chooses, which satisfies it too.
const CHOSEN_PASSWORD: &str = "Ch0senPassw0rd!";

/// A `Session` value nothing handed out, inside `SessionType`'s modelled length (20..4096).
const UNISSUED_SESSION: &str = "an-unissued-session-value-0123456789";

/// The two operations that answer a challenge.
const ADMIN: &str = "AdminRespondToAuthChallenge";
const SELF_SERVICE: &str = "RespondToAuthChallenge";

/// The challenge an administrator-created user owing a password change is served, which is
/// the one the fixture's session is waiting on.
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";

/// The challenge whose response carries its own continuation and presents no session.
const PASSWORD_VERIFIER: &str = "PASSWORD_VERIFIER";

/// The `message` of an error body.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The `UserStatus` the pool reports for `username`.
async fn stored_status(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await["UserStatus"]
        .as_str()
        .unwrap_or("<no UserStatus>")
        .to_string()
}

/// What a session the response presents is: one this service issued for the fixture's OWN
/// sign-in, a value it never issued, or none at all.
#[derive(Clone, Copy)]
enum Presented {
    AnotherSignIn,
    NeverIssued,
    None,
}

/// One row: the operation that answers, the challenge it names, the account it answers for
/// and the session it presents.
struct Row {
    case: &'static str,
    operation: &'static str,
    challenge_name: &'static str,
    username: &'static str,
    presented: Presented,
}

/// The accounts the rows name, each held by the pool as `UNCONFIRMED`: a plain name, an
/// email-shaped one and one carrying non-ASCII letters.
const PLAIN: &str = "unconfirmed-ada";
const EMAIL_SHAPED: &str = "unconfirmed@example.test";
const NON_ASCII: &str = "unconfirmed-zoë";

/// Every unconfirmed account the suite registers.
const UNCONFIRMED: [&str; 3] = [PLAIN, EMAIL_SHAPED, NON_ASCII];

/// The rows differ along the operation, the challenge named, the session presented and the
/// form of the unconfirmed account's name.
const ROWS: &[Row] = &[
    Row {
        case: "an administrative answer selecting a challenge, on another sign-in's session",
        operation: ADMIN,
        challenge_name: "SELECT_CHALLENGE",
        username: PLAIN,
        presented: Presented::AnotherSignIn,
    },
    Row {
        case: "an administrative new password, on another sign-in's session",
        operation: ADMIN,
        challenge_name: NEW_PASSWORD_REQUIRED,
        username: EMAIL_SHAPED,
        presented: Presented::AnotherSignIn,
    },
    Row {
        case: "an administrative software-token code, on a session nothing issued",
        operation: ADMIN,
        challenge_name: "SOFTWARE_TOKEN_MFA",
        username: NON_ASCII,
        presented: Presented::NeverIssued,
    },
    Row {
        case: "an administrative custom-challenge answer, on another sign-in's session",
        operation: ADMIN,
        challenge_name: "CUSTOM_CHALLENGE",
        username: NON_ASCII,
        presented: Presented::AnotherSignIn,
    },
    Row {
        case: "an administrative password claim, which presents no session at all",
        operation: ADMIN,
        challenge_name: PASSWORD_VERIFIER,
        username: PLAIN,
        presented: Presented::None,
    },
    Row {
        case: "a self-service answer selecting a challenge, on another sign-in's session",
        operation: SELF_SERVICE,
        challenge_name: "SELECT_CHALLENGE",
        username: EMAIL_SHAPED,
        presented: Presented::AnotherSignIn,
    },
    Row {
        case: "a self-service new password, on another sign-in's session",
        operation: SELF_SERVICE,
        challenge_name: NEW_PASSWORD_REQUIRED,
        username: PLAIN,
        presented: Presented::AnotherSignIn,
    },
    Row {
        case: "a self-service emailed one-time password, on a session nothing issued",
        operation: SELF_SERVICE,
        challenge_name: "EMAIL_OTP",
        username: NON_ASCII,
        presented: Presented::NeverIssued,
    },
    Row {
        case: "a self-service password claim, which presents no session at all",
        operation: SELF_SERVICE,
        challenge_name: PASSWORD_VERIFIER,
        username: EMAIL_SHAPED,
        presented: Presented::None,
    },
];

/// The `ChallengeResponses` a response to `challenge_name` carries for `username`: the claim
/// entries the password-verifier leg asks for ("respond with `PASSWORD_CLAIM_SIGNATURE`,
/// `PASSWORD_CLAIM_SECRET_BLOCK`, and `TIMESTAMP`", `ChallengeResponses` in this service's
/// model), and the answer each other challenge asks for.
fn responses(challenge_name: &str, username: &str) -> Value {
    let mut responses = Map::new();
    responses.insert("USERNAME".to_string(), json!(username));
    match challenge_name {
        PASSWORD_VERIFIER => {
            responses.insert(
                "PASSWORD_CLAIM_SIGNATURE".to_string(),
                json!("c2lnbmF0dXJl"),
            );
            responses.insert(
                "PASSWORD_CLAIM_SECRET_BLOCK".to_string(),
                json!("c2VjcmV0LWJsb2Nr"),
            );
            responses.insert(
                "TIMESTAMP".to_string(),
                json!("Mon Jan 1 00:00:00 UTC 2026"),
            );
        }
        NEW_PASSWORD_REQUIRED => {
            responses.insert("NEW_PASSWORD".to_string(), json!(CHOSEN_PASSWORD));
        }
        "SOFTWARE_TOKEN_MFA" => {
            responses.insert("SOFTWARE_TOKEN_MFA_CODE".to_string(), json!("123456"));
        }
        "EMAIL_OTP" => {
            responses.insert("EMAIL_OTP_CODE".to_string(), json!("123456"));
        }
        "SELECT_CHALLENGE" => {
            responses.insert("ANSWER".to_string(), json!("PASSWORD"));
            responses.insert("PASSWORD".to_string(), json!(GOOD_PASSWORD));
        }
        _ => {
            responses.insert("ANSWER".to_string(), json!("the-answer"));
        }
    }
    Value::Object(responses)
}

/// The request body of a challenge response: the administrative operation names the pool,
/// the self-service one does not.
fn response_body(
    operation: &str,
    user_pool_id: &str,
    client_id: &str,
    challenge_name: &str,
    session: Option<&str>,
    username: &str,
) -> Value {
    let mut body = Map::new();
    if operation == ADMIN {
        body.insert("UserPoolId".to_string(), json!(user_pool_id));
    }
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("ChallengeName".to_string(), json!(challenge_name));
    if let Some(session) = session {
        body.insert("Session".to_string(), json!(session));
    }
    body.insert("ChallengeResponses".to_string(), responses(challenge_name, username));
    Value::Object(body)
}

/// One pool, one app client of it, the account whose sign-in the fixture's session belongs
/// to, and that session.
struct Fixture {
    user_pool_id: String,
    client_id: String,
    signing_in: String,
    session: String,
}

/// The account the fixture signs in, which the pool holds as a user that may sign in: it is
/// created by an administrator, so it owes a password change rather than a confirmation.
const SIGNING_IN: &str = "holder";

/// A pool named for `name` with one app client, the accounts the rows name registered as
/// UNCONFIRMED sign-ups, and a real challenge session of another user's sign-in.
async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": &user_pool_id,
            "ClientName": format!("{name}-client"),
            "ExplicitAuthFlows": [
                "ALLOW_ADMIN_USER_PASSWORD_AUTH",
                "ALLOW_USER_PASSWORD_AUTH",
                "ALLOW_USER_SRP_AUTH",
                "ALLOW_USER_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
            ],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string();
    // The accounts the rows name: a self-service registration leaves each one owing its
    // confirmation, which is the state under test.
    for username in UNCONFIRMED {
        ok(
            router,
            "SignUp",
            &json!({
                "ClientId": &client_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
            }),
        )
        .await;
        assert_eq!(
            stored_status(router, &user_pool_id, username).await,
            "UNCONFIRMED",
            "case {username:?}: a registration leaves the account owing its confirmation"
        );
    }
    // The sign-in whose session the rows present: an administrator-created account owes a
    // password change, so its sign-in is handed a session for that challenge.
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": SIGNING_IN,
            "TemporaryPassword": GOOD_PASSWORD,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    let session = new_password_session(router, &user_pool_id, &client_id, SIGNING_IN).await;
    Fixture {
        user_pool_id,
        client_id,
        signing_in: SIGNING_IN.to_string(),
        session,
    }
}

/// Sign `username` in and answer the `Session` of the `NEW_PASSWORD_REQUIRED` challenge that
/// sign-in is handed.
async fn new_password_session(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> String {
    let started = ok(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    assert_eq!(
        started["ChallengeName"].as_str(),
        Some(NEW_PASSWORD_REQUIRED),
        "the sign-in of a user owing a password change raises its challenge, got {started}"
    );
    started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("a raised challenge hands out a session, got {started}"))
        .to_string()
}

/// The session value a row presents, against the fixture's own.
fn presented_session(presented: Presented, fixture: &Fixture) -> Option<String> {
    match presented {
        Presented::AnotherSignIn => Some(fixture.session.clone()),
        Presented::NeverIssued => Some(UNISSUED_SESSION.to_string()),
        Presented::None => None,
    }
}

/// RULE: a challenge answer naming an account that never confirmed its sign-up is refused as
/// the user that is not confirmed, whichever challenge it names and whatever session it
/// presents.
#[tokio::test]
async fn an_answer_naming_an_unconfirmed_account_reports_the_confirmation_state() {
    let router = router();
    let fixture = fixture(&router, "unconfirmed-answer").await;

    for row in ROWS {
        let case = row.case;
        let session = presented_session(row.presented, &fixture);
        let answered = call(
            &router,
            row.operation,
            &response_body(
                row.operation,
                &fixture.user_pool_id,
                &fixture.client_id,
                row.challenge_name,
                session.as_deref(),
                row.username,
            ),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, USER_NOT_CONFIRMED, USER_NOT_CONFIRMED_MESSAGE),
            "case {case:?}: expected HTTP {REFUSED} {USER_NOT_CONFIRMED} \
             {USER_NOT_CONFIRMED_MESSAGE:?}, got {} with {}",
            answered.status,
            answered.payload
        );
        assert_eq!(
            answered.errortype.as_deref(),
            Some("UserNotConfirmedException:"),
            "case {case:?}: expected {ERRORTYPE} \"UserNotConfirmedException:\", got {:?}",
            answered.errortype
        );
        // The sentence is fixed text: it quotes nothing of the request.
        assert!(
            !message(&answered.payload).contains(row.username),
            "case {case:?}: the refusal must quote no value from the request, got {}",
            answered.payload
        );
    }

    // Nothing a refusal read was moved: every account still owes its confirmation, and the
    // session the rows presented still answers the challenge its own sign-in is waiting on.
    for username in UNCONFIRMED {
        let status = stored_status(&router, &fixture.user_pool_id, username).await;
        assert_eq!(
            status, "UNCONFIRMED",
            "case {username:?}: a refused answer moves the account nowhere, got {status}"
        );
    }
    let completed = ok(
        &router,
        ADMIN,
        &response_body(
            ADMIN,
            &fixture.user_pool_id,
            &fixture.client_id,
            NEW_PASSWORD_REQUIRED,
            Some(&fixture.session),
            &fixture.signing_in,
        ),
    )
    .await;
    assert!(
        completed["AuthenticationResult"]["AccessToken"].is_string(),
        "the session the refusals named still answers its own challenge, got {completed}"
    );
}

/// One control row: the case, the operation, the challenge named, the account answered for,
/// the session presented and the class and sentence the refusal owes.
struct Control<'a> {
    case: &'a str,
    operation: &'a str,
    challenge_name: &'a str,
    username: &'a str,
    presented: Presented,
    code: &'a str,
    sentence: &'a str,
}

/// The rule's boundary: the CONFIRMATION state of the named account is what this refusal
/// reports. For an account the pool holds as confirmed, the session keeps its own refusals —
/// a session bound to another sign-in, and a value nothing issued — and confirming the very
/// account a refusal named turns the same call's answer into that session refusal.
#[tokio::test]
async fn a_confirmed_account_leaves_the_session_its_own_refusals() {
    let router = router();
    let fixture = fixture(&router, "unconfirmed-answer-control").await;
    // The account that OWES a password change can sign in, so the rows naming it are judged
    // on the session they present rather than on its state.
    let confirmed = fixture.signing_in.clone();
    // A second sign-in of the same account, so the session the control rows present belongs
    // to a sign-in of ANOTHER user than the rows name.
    let another = new_password_session(
        &router,
        &fixture.user_pool_id,
        &fixture.client_id,
        &confirmed,
    )
    .await;

    let rows = [
        Control {
            case: "a confirmed account answering on a session issued for another sign-in",
            operation: ADMIN,
            challenge_name: NEW_PASSWORD_REQUIRED,
            username: PLAIN,
            presented: Presented::AnotherSignIn,
            code: NOT_AUTHORIZED,
            sentence: SESSION_NOT_FOR_THIS_REQUEST,
        },
        Control {
            case: "a confirmed account answering on a session nothing issued",
            operation: ADMIN,
            challenge_name: NEW_PASSWORD_REQUIRED,
            username: PLAIN,
            presented: Presented::NeverIssued,
            code: CODE_MISMATCH,
            sentence: SESSION_NEVER_ISSUED,
        },
        Control {
            case: "a self-service answer for a confirmed account on another sign-in's session",
            operation: SELF_SERVICE,
            challenge_name: NEW_PASSWORD_REQUIRED,
            username: PLAIN,
            presented: Presented::AnotherSignIn,
            code: NOT_AUTHORIZED,
            sentence: SESSION_NOT_FOR_THIS_REQUEST,
        },
    ];

    // The rows name the account the suite CONFIRMS below, so each runs twice: once while it
    // still owes its confirmation, where the confirmation state is reported, and once after
    // `AdminConfirmSignUp`, where the session's own refusal stands again.
    for row in &rows {
        let case = row.case;
        let session = match row.presented {
            Presented::AnotherSignIn => Some(another.clone()),
            Presented::NeverIssued => Some(UNISSUED_SESSION.to_string()),
            Presented::None => None,
        };
        let answered = call(
            &router,
            row.operation,
            &response_body(
                row.operation,
                &fixture.user_pool_id,
                &fixture.client_id,
                row.challenge_name,
                session.as_deref(),
                row.username,
            ),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, USER_NOT_CONFIRMED, USER_NOT_CONFIRMED_MESSAGE),
            "case {case:?}: while the account owes its confirmation, expected HTTP {REFUSED} \
             {USER_NOT_CONFIRMED} {USER_NOT_CONFIRMED_MESSAGE:?}, got {} with {}",
            answered.status,
            answered.payload
        );
    }

    ok(
        &router,
        "AdminConfirmSignUp",
        &json!({ "UserPoolId": &fixture.user_pool_id, "Username": PLAIN }),
    )
    .await;
    let status = stored_status(&router, &fixture.user_pool_id, PLAIN).await;
    assert_eq!(
        status, "CONFIRMED",
        "the confirmation the control needs was applied, got {status}"
    );

    for row in &rows {
        let case = row.case;
        let session = match row.presented {
            Presented::AnotherSignIn => Some(another.clone()),
            Presented::NeverIssued => Some(UNISSUED_SESSION.to_string()),
            Presented::None => None,
        };
        let answered = call(
            &router,
            row.operation,
            &response_body(
                row.operation,
                &fixture.user_pool_id,
                &fixture.client_id,
                row.challenge_name,
                session.as_deref(),
                row.username,
            ),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, row.code, row.sentence),
            "case {case:?}: once the account is confirmed, expected HTTP {REFUSED} {} {:?}, \
             got {} with {}",
            row.code,
            row.sentence,
            answered.status,
            answered.payload
        );
    }
}
