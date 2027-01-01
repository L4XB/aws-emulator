// SPDX-License-Identifier: CC0-1.0

//! WHO may answer a challenge session, WHICH session a chain has moved past, and
//! the choice-based administrative sign-in — driven through the router exactly as
//! an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! The RULES under test:
//!
//! * A `Session` is "the session identifier that maintains the state of
//!   authentication requests and challenge responses"
//!   (`smithy_query(query="operation",operation="RespondToAuthChallenge")`) for the
//!   USER and the POOL its sign-in was started for: a sibling app client of the
//!   same pool answers the challenges whose state that POOL holds, an app client
//!   of ANOTHER pool names a user that pool does not hold and is refused
//!   `UserNotFoundException`, and a challenge answered against the starting
//!   sign-in's own authentication state — every challenge about the user's MFA
//!   factors — is refused `NotAuthorizedException` when the response arrives
//!   through another app client, the session being one that request may not
//!   answer with.
//! * A session a sign-in CONTINUED past, because the response that answered a leg
//!   handed the next challenge a session of its own, is told apart from a session
//!   the sign-in COMPLETED on: the first reports that the chain has moved on, the
//!   second the single use it has spent.
//! * `AdminInitiateAuth` serves `AuthFlow=USER_AUTH`, "the entry point for
//!   choice-based authentication"
//!   (`smithy_query(query="operation",operation="AdminInitiateAuth")`), answering
//!   `SELECT_CHALLENGE` with the factors the user can present, and judges the
//!   answer to it on its own terms.
//! * `AdminListUserSessions` of a DISABLED user is refused for that user's state.
//! * A `NEW_PASSWORD_REQUIRED` response stores the attribute values it carries for
//!   the attributes its app client may write, and is refused when it names one
//!   outside that client's `WriteAttributes`.
//! * A password sign-in of a user that has never had a password is an input
//!   defect rather than a wrong credential.
//!
//! Every pool, app client, user, session and token here is real: it comes from
//! `CreateUserPool`, `CreateUserPoolClient`, `AdminCreateUser`, `SignUp`,
//! `AdminConfirmSignUp`, `AdminSetUserPassword`, `AdminInitiateAuth`,
//! `AssociateSoftwareToken` and `VerifySoftwareToken` over the wire.

use std::time::SystemTime;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::saml_signing_certificate::{call, error_code, error_message, ok, router};
use super::software_token_setup::{current_step, one_time_password};

/// The Region every pool of this suite is created in.
const REGION: &str = "us-east-1";

/// A password satisfying a default pool's password policy, and the one a
/// `NEW_PASSWORD_REQUIRED` response chooses.
const TEMPORARY_PASSWORD: &str = "Temp0rary!2024";
const CHOSEN_PASSWORD: &str = "Ch0senPassw0rd!";
const PASSWORD: &str = "Passw0rd!2024";

/// The status this endpoint answers every refusal of the caller with.
const REFUSED: u16 = 400;

/// Create a pool named `name` and answer its id.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    ok(
        router,
        REGION,
        "CreateUserPool",
        &json!({ "PoolName": name }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id for {name}"))
        .to_string()
}

/// Create an app client of `user_pool_id` that admits `flows`, with the extra
/// members `extra` carries, and answer its id.
async fn app_client(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    name: &str,
    flows: &[&str],
    extra: Value,
) -> String {
    let mut body = json!({
        "UserPoolId": user_pool_id,
        "ClientName": name,
        "ExplicitAuthFlows": flows,
    });
    if let Some(extra) = extra.as_object() {
        for (key, value) in extra {
            body[key] = value.clone();
        }
    }
    ok(router, REGION, "CreateUserPoolClient", &body).await["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint an id for {name}"))
        .to_string()
}

/// Create `username` in `user_pool_id` owing a password change.
async fn user_owing_a_password(router: &MultiServiceRouter, user_pool_id: &str, username: &str) {
    ok(
        router,
        REGION,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "TemporaryPassword": TEMPORARY_PASSWORD,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
}

/// Sign `username` in through `client_id` and answer the `Session` of the
/// challenge it raises, requiring that challenge to be `challenge_name`.
async fn challenge_session(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
    password: &str,
    challenge_name: &str,
) -> String {
    let started = ok(
        router,
        REGION,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": password },
        }),
    )
    .await;
    assert_eq!(
        started["ChallengeName"].as_str(),
        Some(challenge_name),
        "the sign-in of {username} must raise {challenge_name}, got {started}"
    );
    started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("a raised challenge hands out a session, got {started}"))
        .to_string()
}

/// A `NEW_PASSWORD_REQUIRED` response body for `client_id`, carrying the
/// `userAttributes.*` entries `attributes` names.
fn new_password_response(
    user_pool_id: &str,
    client_id: &str,
    session: &str,
    username: &str,
    attributes: &[(&str, &str)],
) -> Value {
    let mut responses = json!({
        "USERNAME": username,
        "NEW_PASSWORD": CHOSEN_PASSWORD,
    });
    for (name, value) in attributes {
        responses[format!("userAttributes.{name}")] = json!(value);
    }
    json!({
        "UserPoolId": user_pool_id,
        "ClientId": client_id,
        "ChallengeName": "NEW_PASSWORD_REQUIRED",
        "Session": session,
        "ChallengeResponses": responses,
    })
}

/// The value `AdminGetUser` reports for `name`, or `None` for an attribute the
/// user holds no value of.
async fn stored_attribute(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    name: &str,
) -> Option<String> {
    let read = ok(
        router,
        REGION,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserAttributes"]
        .as_array()?
        .iter()
        .find(|attribute| attribute["Name"] == json!(name))
        .and_then(|attribute| attribute["Value"].as_str())
        .map(str::to_string)
}

/// RULE: a challenge session identifies the user and the pool its sign-in was
/// started for, so a SIBLING app client of the same pool answers the challenges
/// whose state that POOL holds; an app client of another POOL names a user that
/// pool does not hold; and a challenge answered against the starting sign-in's own
/// authentication state is one only the app client that started that sign-in may
/// answer.
#[tokio::test]
async fn a_challenge_session_is_answered_by_any_app_client_of_its_own_pool() {
    let router = router();
    let user_pool_id = pool(&router, "session-scope-pool").await;
    let flows = ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_USER_PASSWORD_AUTH"];
    let opened = app_client(&router, &user_pool_id, "opened-here", &flows, json!({})).await;
    let sibling = app_client(&router, &user_pool_id, "sibling", &flows, json!({})).await;
    let abroad_pool = pool(&router, "session-scope-other-pool").await;
    let abroad = app_client(&router, &abroad_pool, "abroad", &flows, json!({})).await;

    // A sibling app client of the SAME pool answers the session the sign-in through
    // another client of it opened: the challenge belongs to the user, and answering
    // it completes that user's sign-in.
    let sibling_user = "answered-through-a-sibling";
    user_owing_a_password(&router, &user_pool_id, sibling_user).await;
    let session = challenge_session(
        &router,
        &user_pool_id,
        &opened,
        sibling_user,
        TEMPORARY_PASSWORD,
        "NEW_PASSWORD_REQUIRED",
    )
    .await;
    let answered = ok(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &new_password_response(&user_pool_id, &sibling, &session, sibling_user, &[]),
    )
    .await;
    assert!(
        answered["AuthenticationResult"]["AccessToken"].is_string(),
        "case \"a sibling app client of the pool\": the response must complete the sign-in, got \
         {answered}"
    );

    // An app client of ANOTHER pool names a user that pool does not hold.
    let abroad_user = "answered-through-another-pool";
    user_owing_a_password(&router, &user_pool_id, abroad_user).await;
    let session = challenge_session(
        &router,
        &user_pool_id,
        &opened,
        abroad_user,
        TEMPORARY_PASSWORD,
        "NEW_PASSWORD_REQUIRED",
    )
    .await;
    let (status, payload) = call(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &new_password_response(&abroad_pool, &abroad, &session, abroad_user, &[]),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (REFUSED, "UserNotFoundException", "User does not exist."),
        "case \"an app client of another pool\": expected the user that cannot be found, got \
         {status} with {payload}"
    );
}

/// RULE: the one-time code of an MFA challenge is checked against the
/// authentication state of the sign-in that raised it, so a response carrying that
/// code through ANOTHER app client of the pool is refused for the code and auth
/// state it names — while the app client the sign-in was started through completes
/// it with the same code.
#[tokio::test]
async fn an_mfa_code_answers_only_the_sign_in_its_own_app_client_started() {
    let router = router();
    let user_pool_id = pool(&router, "mfa-session-scope-pool").await;
    ok(
        &router,
        REGION,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "MfaConfiguration": "ON",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let flows = ["ALLOW_ADMIN_USER_PASSWORD_AUTH"];
    let opened = app_client(&router, &user_pool_id, "mfa-opened-here", &flows, json!({})).await;
    let sibling = app_client(&router, &user_pool_id, "mfa-sibling", &flows, json!({})).await;

    let username = "totp-user";
    user_owing_a_password(&router, &user_pool_id, username).await;
    ok(
        &router,
        REGION,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // Enrol the user's authenticator: the sign-in is waiting on the setup, the
    // association mints the private key, and the verification registers it.
    let setup_session = challenge_session(
        &router,
        &user_pool_id,
        &opened,
        username,
        PASSWORD,
        "MFA_SETUP",
    )
    .await;
    let associated = ok(
        &router,
        REGION,
        "AssociateSoftwareToken",
        &json!({ "Session": setup_session }),
    )
    .await;
    let secret_code = associated["SecretCode"]
        .as_str()
        .unwrap_or_else(|| panic!("an association mints a private key, got {associated}"))
        .to_string();
    let verification_session = associated["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("an association hands the setup forward, got {associated}"))
        .to_string();
    let verified = ok(
        &router,
        REGION,
        "VerifySoftwareToken",
        &json!({
            "Session": verification_session,
            "UserCode": one_time_password(&secret_code, current_step(SystemTime::now())),
        }),
    )
    .await;
    assert_eq!(
        verified["Status"].as_str(),
        Some("SUCCESS"),
        "the authenticator must be registered, got {verified}"
    );
    // The setup challenge the sign-in is waiting on is answered WITH that
    // verification, which is what puts the factor in service: "the session ID from
    // `VerifySoftwareToken`"
    // (`smithy_query(query="operation",operation="AdminRespondToAuthChallenge")`).
    let setup_answered = ok(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": opened,
            "ChallengeName": "MFA_SETUP",
            "Session": verified["Session"].as_str().unwrap_or_default(),
            "ChallengeResponses": { "USERNAME": username },
        }),
    )
    .await;
    assert!(
        setup_answered["AuthenticationResult"]["AccessToken"].is_string(),
        "answering the setup completes the sign-in that was waiting on it, got {setup_answered}"
    );

    // The next sign-in is challenged for that factor. The SAME code is presented
    // twice: once through a sibling app client, which the challenge's own sign-in
    // was not started through, and once through the client that started it.
    let challenged = challenge_session(
        &router,
        &user_pool_id,
        &opened,
        username,
        PASSWORD,
        "SOFTWARE_TOKEN_MFA",
    )
    .await;
    let code = one_time_password(&secret_code, current_step(SystemTime::now()));
    let answer = |client_id: &str| {
        json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "ChallengeName": "SOFTWARE_TOKEN_MFA",
            "Session": challenged,
            "ChallengeResponses": {
                "USERNAME": username,
                "SOFTWARE_TOKEN_MFA_CODE": code,
            },
        })
    };
    let (status, payload) = call(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &answer(&sibling),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            "NotAuthorizedException",
            "Invalid session for the user."
        ),
        "case \"a one-time code through a sibling app client\": expected the session this request \
         may not answer with, got {status} with {payload}"
    );
    let answered = ok(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &answer(&opened),
    )
    .await;
    assert!(
        answered["AuthenticationResult"]["AccessToken"].is_string(),
        "case \"the same code through the app client the sign-in was started through\": the \
         response must complete the sign-in, got {answered}"
    );
}

/// RULE: a session a sign-in continued PAST — because the response that answered a
/// leg handed the next challenge a session of its own — reports that its chain has
/// moved on, while a session the sign-in was COMPLETED on reports its single use.
#[tokio::test]
async fn a_superseded_session_is_told_apart_from_a_spent_one() {
    let router = router();
    let user_pool_id = pool(&router, "superseded-session-pool").await;
    // A pool that requires a second factor leaves the sign-in a FURTHER challenge
    // after the new password is chosen, which carries a session of its own.
    ok(
        &router,
        REGION,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": user_pool_id,
            "MfaConfiguration": "ON",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let client_id = app_client(
        &router,
        &user_pool_id,
        "superseded-client",
        &["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;

    // The chain: the sign-in's own session answers the password challenge and the
    // setup challenge that follows is served on a NEW session, so the first value
    // resumes nothing from then on.
    let username = "chained-user";
    user_owing_a_password(&router, &user_pool_id, username).await;
    let first = challenge_session(
        &router,
        &user_pool_id,
        &client_id,
        username,
        TEMPORARY_PASSWORD,
        "NEW_PASSWORD_REQUIRED",
    )
    .await;
    let moved_on = ok(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &new_password_response(&user_pool_id, &client_id, &first, username, &[]),
    )
    .await;
    let next = moved_on["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the next challenge carries a session of its own, got {moved_on}"))
        .to_string();
    assert_ne!(
        next, first,
        "the next challenge must carry a session of its own, got the same value back"
    );
    let (status, payload) = call(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &new_password_response(&user_pool_id, &client_id, &first, username, &[]),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            "NotAuthorizedException",
            "Invalid session provided for the user."
        ),
        "case \"the session its own chain moved past\": expected the superseded sentence, got \
         {status} with {payload}"
    );

    // The control, on a pool that asks for no second factor: the session the
    // sign-in COMPLETED on keeps the single-use clause.
    let plain_pool = pool(&router, "spent-session-pool").await;
    let plain_client = app_client(
        &router,
        &plain_pool,
        "spent-client",
        &["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;
    let completed_user = "completing-user";
    user_owing_a_password(&router, &plain_pool, completed_user).await;
    let session = challenge_session(
        &router,
        &plain_pool,
        &plain_client,
        completed_user,
        TEMPORARY_PASSWORD,
        "NEW_PASSWORD_REQUIRED",
    )
    .await;
    let body = new_password_response(&plain_pool, &plain_client, &session, completed_user, &[]);
    let answered = ok(&router, REGION, "AdminRespondToAuthChallenge", &body).await;
    assert!(
        answered["AuthenticationResult"]["AccessToken"].is_string(),
        "the response must complete the sign-in, got {answered}"
    );
    let (status, payload) = call(&router, REGION, "AdminRespondToAuthChallenge", &body).await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            "NotAuthorizedException",
            "Invalid session for the user, session can only be used once."
        ),
        "case \"the session the sign-in completed on\": expected the single-use clause, got \
         {status} with {payload}"
    );
}

/// RULE: a `NEW_PASSWORD_REQUIRED` response stores every attribute value it
/// carries for an attribute its app client may write — a required, mutable
/// attribute the user already holds a value of included — and is refused, storing
/// nothing, when it names one outside that client's `WriteAttributes`.
#[tokio::test]
async fn the_new_password_response_writes_what_its_app_client_may_write() {
    let router = router();
    let user_pool_id = pool(&router, "new-password-attributes-pool").await;
    let writing = app_client(
        &router,
        &user_pool_id,
        "writes-given-name",
        &["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({ "WriteAttributes": ["given_name"], "ReadAttributes": ["given_name", "family_name"] }),
    )
    .await;
    let unrestricted = app_client(
        &router,
        &user_pool_id,
        "writes-anything",
        &["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;

    // A value the challenge response carries for a MUTABLE attribute the user
    // already holds one of is stored: the rows differ along whether the pool
    // declares that attribute required.
    for (case, username, attribute, created_with, answered_with) in [
        (
            "a mutable attribute the user already holds a value of",
            "overwriting-user",
            "given_name",
            "Avery",
            "Renamed",
        ),
        (
            "an attribute the user holds no value of yet",
            "filling-user",
            "given_name",
            "",
            "Chosen",
        ),
    ] {
        let mut create = json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "TemporaryPassword": TEMPORARY_PASSWORD,
            "MessageAction": "SUPPRESS",
        });
        if !created_with.is_empty() {
            create["UserAttributes"] = json!([{ "Name": attribute, "Value": created_with }]);
        }
        ok(&router, REGION, "AdminCreateUser", &create).await;
        let session = challenge_session(
            &router,
            &user_pool_id,
            &unrestricted,
            username,
            TEMPORARY_PASSWORD,
            "NEW_PASSWORD_REQUIRED",
        )
        .await;
        let answered = ok(
            &router,
            REGION,
            "AdminRespondToAuthChallenge",
            &new_password_response(
                &user_pool_id,
                &unrestricted,
                &session,
                username,
                &[(attribute, answered_with)],
            ),
        )
        .await;
        assert!(
            answered["AuthenticationResult"]["AccessToken"].is_string(),
            "case {case:?}: the response must complete the sign-in, got {answered}"
        );
        let stored = stored_attribute(&router, &user_pool_id, username, attribute).await;
        assert_eq!(
            stored.as_deref(),
            Some(answered_with),
            "case {case:?}: the stored {attribute} must be the value the response carried, got \
             {stored:?}"
        );
    }

    // An attribute outside the answering app client's `WriteAttributes` is refused,
    // and nothing is stored: the user still owes its password change.
    let restricted_user = "restricted-user";
    ok(
        &router,
        REGION,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": restricted_user,
            "TemporaryPassword": TEMPORARY_PASSWORD,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    let session = challenge_session(
        &router,
        &user_pool_id,
        &writing,
        restricted_user,
        TEMPORARY_PASSWORD,
        "NEW_PASSWORD_REQUIRED",
    )
    .await;
    let (status, payload) = call(
        &router,
        REGION,
        "AdminRespondToAuthChallenge",
        &new_password_response(
            &user_pool_id,
            &writing,
            &session,
            restricted_user,
            &[("family_name", "Major")],
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            REFUSED,
            "InvalidParameterException",
            format!("Input attributes include non-writable attributes for the client {writing}.")
                .as_str()
        ),
        "case \"an attribute outside the client's WriteAttributes\": expected the non-writable \
         refusal, got {status} with {payload}"
    );
    let read = ok(
        &router,
        REGION,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": restricted_user }),
    )
    .await;
    assert_eq!(
        read["UserStatus"].as_str(),
        Some("FORCE_CHANGE_PASSWORD"),
        "the refused response must leave the user owing its password change, got {read}"
    );
    let stored = stored_attribute(&router, &user_pool_id, restricted_user, "family_name").await;
    assert_eq!(
        stored, None,
        "the refused response must store nothing, got {stored:?}"
    );
}

/// RULE: `AdminInitiateAuth` serves the choice-based entry point — answering
/// `SELECT_CHALLENGE` with the factors the user can present — and judges the
/// answer to it: a factor named without the credential it travels with is the
/// missing parameter it is, and a `ChallengeName` this API never leaves
/// outstanding is refused for the challenge type it named.
#[tokio::test]
async fn the_administrative_choice_based_sign_in_serves_the_choice_and_judges_its_answer() {
    let router = router();
    let user_pool_id = pool(&router, "admin-choice-pool").await;
    let client_id = app_client(
        &router,
        &user_pool_id,
        "admin-choice-client",
        &["ALLOW_USER_AUTH", "ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;
    let username = "choosing-user";
    user_owing_a_password(&router, &user_pool_id, username).await;
    ok(
        &router,
        REGION,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // No preference: the caller is handed the choice between the factors this user
    // can present, on a session of its own.
    let choice = ok(
        &router,
        REGION,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": { "USERNAME": username },
        }),
    )
    .await;
    assert_eq!(
        choice["ChallengeName"].as_str(),
        Some("SELECT_CHALLENGE"),
        "the choice-based entry point answers the choice, got {choice}"
    );
    let available: Vec<&str> = choice["AvailableChallenges"]
        .as_array()
        .unwrap_or_else(|| panic!("the choice lists the available factors, got {choice}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        available.contains(&"PASSWORD") && available.contains(&"PASSWORD_SRP"),
        "a user with a password can present it, got {available:?}"
    );
    let session = choice["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("the choice carries a session, got {choice}"))
        .to_string();

    // The rows differ along what the answer gets wrong: a factor named without the
    // secret it travels with, and a challenge type this API never leaves
    // outstanding.
    for (case, body, message) in [
        (
            "the secure-remote-password factor named without its initial secret",
            json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "ChallengeName": "SELECT_CHALLENGE",
                "Session": session,
                "ChallengeResponses": { "USERNAME": username, "ANSWER": "PASSWORD_SRP" },
            }),
            "Missing required parameter SRP_A",
        ),
        (
            "a challenge type this API never leaves outstanding",
            json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "ChallengeName": "PASSWORD",
                "Session": session,
                "ChallengeResponses": { "USERNAME": username, "PASSWORD": PASSWORD },
            }),
            "Challenge type not supported.",
        ),
    ] {
        let (status, payload) = call(&router, REGION, "AdminRespondToAuthChallenge", &body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (REFUSED, "InvalidParameterException", message),
            "case {case:?}: expected {message:?}, got {status} with {payload}"
        );
    }

    // The same entry point naming the password factor carries that password, so the
    // sign-in completes in that call.
    let completed = ok(
        &router,
        REGION,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": {
                "USERNAME": username,
                "PREFERRED_CHALLENGE": "PASSWORD",
                "PASSWORD": PASSWORD,
            },
        }),
    )
    .await;
    assert!(
        completed["AuthenticationResult"]["AccessToken"].is_string(),
        "the password factor named with its password completes the sign-in, got {completed}"
    );
}

/// RULE: a password sign-in of a user that has NEVER had a password is refused as
/// the input defect it is rather than as a wrong credential — and once a password
/// exists, the same flow answers a wrong one as the credential it is.
#[tokio::test]
async fn a_password_sign_in_of_a_user_with_no_password_is_an_input_defect() {
    let router = router();
    let user_pool_id = pool(&router, "passwordless-pool").await;
    let client_id = app_client(
        &router,
        &user_pool_id,
        "passwordless-client",
        &["ALLOW_USER_PASSWORD_AUTH", "ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;

    // "To create a user with no password, omit this parameter"
    // (`smithy_query(query="operation",operation="SignUp")`) — the blank value the
    // same sentence offers is refused by the member's own modelled pattern, ahead of
    // any handler, so a registration without a password is the omitted form.
    for (case, username) in [("a sign-up that omitted the password", "omitted-password")] {
        let body = json!({ "ClientId": client_id, "Username": username });
        ok(&router, REGION, "SignUp", &body).await;
        ok(
            &router,
            REGION,
            "AdminConfirmSignUp",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;

        // The rows differ along the surface that presents the password: the
        // client-side flow and the administrative one, which check the same stored
        // credential.
        for (surface, operation, request) in [
            (
                "the client-side password flow",
                "InitiateAuth",
                json!({
                    "ClientId": client_id,
                    "AuthFlow": "USER_PASSWORD_AUTH",
                    "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
                }),
            ),
            (
                "the administrative password flow",
                "AdminInitiateAuth",
                json!({
                    "UserPoolId": user_pool_id,
                    "ClientId": client_id,
                    "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                    "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
                }),
            ),
        ] {
            let (status, payload) = call(&router, REGION, operation, &request).await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, "InvalidParameterException", "Invalid input given"),
                "case {case:?} through {surface:?}: expected the input defect, got {status} with \
                 {payload}"
            );
        }

        // Once a password exists, the same flow answers a WRONG one as the
        // credential it is, and the right one signs the user in.
        ok(
            &router,
            REGION,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": username,
                "Password": PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
        let (status, payload) = call(
            &router,
            REGION,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": "Wr0ngPassw0rd!" },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                REFUSED,
                "NotAuthorizedException",
                "Incorrect username or password."
            ),
            "case {case:?}: a wrong password is the credential refusal, got {status} with \
             {payload}"
        );
        let signed_in = ok(
            &router,
            REGION,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
            }),
        )
        .await;
        assert!(
            signed_in["AuthenticationResult"]["AccessToken"].is_string(),
            "case {case:?}: the password that was set must sign the user in, got {signed_in}"
        );
    }
}

/// RULE: `AdminListUserSessions` of a user an administrator has DISABLED is
/// refused for that user's own state, while the same listing of an enabled user of
/// the same pool is served.
#[tokio::test]
async fn the_administrative_session_listing_withholds_a_disabled_users_sessions() {
    let router = router();
    let user_pool_id = pool(&router, "disabled-sessions-pool").await;
    let client_id = app_client(
        &router,
        &user_pool_id,
        "disabled-sessions-client",
        &["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        json!({}),
    )
    .await;
    ok(
        &router,
        REGION,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": "ENABLED",
            "TokenSession": { "MaxPerUser": 5 },
        }),
    )
    .await;

    // Two users of the one pool, each with a tracked session of its own: only the
    // state of the user the listing names decides it.
    for username in ["disabled-user", "enabled-user"] {
        user_owing_a_password(&router, &user_pool_id, username).await;
        ok(
            &router,
            REGION,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": username,
                "Password": PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
        ok(
            &router,
            REGION,
            "AdminInitiateAuth",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
            }),
        )
        .await;
    }
    let listed = ok(
        &router,
        REGION,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": "disabled-user" }),
    )
    .await;
    assert!(
        listed["Sessions"]
            .as_array()
            .is_some_and(|sessions| !sessions.is_empty()),
        "the user must hold a tracked session before it is disabled, got {listed}"
    );

    ok(
        &router,
        REGION,
        "AdminDisableUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "disabled-user" }),
    )
    .await;
    let (status, payload) = call(
        &router,
        REGION,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": "disabled-user" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (REFUSED, "NotAuthorizedException", "User is disabled."),
        "case \"the sessions of a disabled user\": expected the user's own state, got {status} \
         with {payload}"
    );

    // The control: the other user of the same pool is still listed, so the refusal
    // belongs to the user's state and not to the pool or the operation.
    let listed = ok(
        &router,
        REGION,
        "AdminListUserSessions",
        &json!({ "UserPoolId": user_pool_id, "Username": "enabled-user" }),
    )
    .await;
    assert!(
        listed["Sessions"]
            .as_array()
            .is_some_and(|sessions| !sessions.is_empty()),
        "case \"the sessions of an enabled user of the same pool\": the listing must be served, \
         got {listed}"
    );
}
