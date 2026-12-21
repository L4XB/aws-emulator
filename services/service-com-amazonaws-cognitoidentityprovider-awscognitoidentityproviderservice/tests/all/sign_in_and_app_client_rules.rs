// SPDX-License-Identifier: CC0-1.0

//! Four sign-in and app-client rules this API enforces when a request reaches it,
//! driven over the wire exactly as an SDK drives them (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rules under test:
//!
//! * **a registration writes only attributes the app client is granted**:
//!   `WriteAttributes` is "the list of user attributes that you want your app
//!   client to have write access to"
//!   (`smithy_query(query="doc",shape="CreateUserPoolClientRequest",member="WriteAttributes")`),
//!   so a `SignUp` naming an attribute outside the list the client holds is
//!   refused `NotAuthorizedException` and creates no user, while a client holding
//!   no list narrows nothing;
//! * **an unverified replacement TOTP secret is no sign-in factor**:
//!   `AssociateSoftwareToken` "returns a unique generated shared secret key code"
//!   and `VerifySoftwareToken` is what "marks the user's software token MFA status
//!   as verified" (this service's model), so a code from a second, unverified
//!   secret is refused at the `SOFTWARE_TOKEN_MFA` challenge while the previously
//!   verified secret stays in force;
//! * **a first authentication factor whose challenge DELIVERS a message needs a
//!   delivery path for it**: a pool that names no `SmsConfiguration` — "the user
//!   pool configuration for delivery of SMS messages" (this service's model) —
//!   cannot present `SMS_OTP`, so the factor is neither offered in
//!   `AvailableChallenges` nor accepted as a selection, however the pool's
//!   `SignInPolicy` lists it;
//! * **an outstanding choice-based sign-in needs the app client to STILL enable
//!   it**: every challenge of that flow is one `ALLOW_USER_AUTH` enables — it "can
//!   do username-password and secure remote password (SRP) authentication without
//!   other `ExplicitAuthFlows` permitting them"
//!   (`smithy_query(query="doc",shape="CreateUserPoolClientRequest",member="ExplicitAuthFlows")`)
//!   — so an app client that no longer holds it answers none of them, whichever
//!   other flows it lists.
//!
//! Each rule is asserted over a set of inputs — the attribute a registration
//! names, the secret a code is read from, the SMS delivery path the pool holds and
//! the flows a client is left with — and every assertion names its case and
//! reports the value the call actually answered.

use std::time::SystemTime;

use serde_json::{json, Map, Value};

use super::software_token_setup::{
    app_client, current_step, dispatch, emulator, error_code, error_message, ok, ok_self_service,
    one_time_password, pool, Emulator, GOOD_PASSWORD,
};

/// The user these fixtures sign in as.
const USERNAME: &str = "ada";

/// The sentence a write of an attribute the app client is not granted earns.
const UNAUTHORIZED_ATTRIBUTE_WRITE: &str = "A client attempted to write unauthorized attribute";

/// The sentence a selection outside the factors offered for this user and pool
/// earns.
const SELECTED_CHALLENGE_UNAVAILABLE: &str = "The selected challenge is not available.";

/// The `ChallengeNameType` a choice-based sign-in opens with.
const SELECT_CHALLENGE: &str = "SELECT_CHALLENGE";

/// An Amazon SNS caller a pool publishes its SMS messages as, which is what
/// `SmsConfiguration` names: a role of THIS account, since a pool can only hand
/// Amazon Cognito a role its own account holds.
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

// ---------------------------------------------------------------------------
// A registration writes only attributes the app client is granted
// ---------------------------------------------------------------------------

/// RULE: `SignUp` may name only attributes the app client's `WriteAttributes`
/// grant; one outside the list is refused and creates no user.
#[tokio::test]
async fn a_registration_naming_an_attribute_the_client_may_not_write_creates_no_user() {
    let emulator = emulator();
    let user_pool_id = pool(
        &emulator,
        "sign-up-grants-pool",
        json!({
            "Schema": [
                { "Name": "nickname", "AttributeDataType": "String", "Mutable": true },
                {
                    "Name": "loyalty",
                    "AttributeDataType": "String",
                    "Mutable": true,
                    "DeveloperOnlyAttribute": false,
                },
            ],
        }),
    )
    .await;
    // One client granted two attributes, and one granted nothing in particular.
    let granted = app_client(
        &emulator,
        &user_pool_id,
        "granted-client",
        json!({ "WriteAttributes": ["email", "nickname"] }),
    )
    .await;
    let ungranted = app_client(&emulator, &user_pool_id, "ungranted-client", json!({})).await;

    // The rows span the attribute the registration names: one in the grant, the
    // other one in it, a standard attribute outside it, and a custom attribute of
    // the pool's own schema outside it.
    let rows: [(&str, &str, &str, bool); 5] = [
        ("an attribute in the grant", "email", "ada@example.com", true),
        ("the other attribute in the grant", "nickname", "Ada", true),
        (
            "a standard attribute outside the grant",
            "family_name",
            "Lovelace",
            false,
        ),
        (
            "another standard attribute outside the grant",
            "phone_number",
            "+15550100",
            false,
        ),
        (
            "a custom attribute of the pool outside the grant",
            "custom:loyalty",
            "gold",
            false,
        ),
    ];
    for (index, (case, attribute, value, granted_attribute)) in rows.into_iter().enumerate() {
        let username = format!("granted-{index}");
        let (status, payload) = dispatch(
            &emulator,
            "SignUp",
            &json!({
                "ClientId": &granted,
                "Username": &username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [{ "Name": attribute, "Value": value }],
            }),
            false,
        )
        .await;

        let read = dispatch(
            &emulator,
            "AdminGetUser",
            &json!({ "UserPoolId": &user_pool_id, "Username": &username }),
            true,
        )
        .await;
        if granted_attribute {
            assert_eq!(
                status, 200,
                "case {case:?}: a granted attribute registers the user, got {status} with \
                 {payload}"
            );
            assert_eq!(
                read.0, 200,
                "case {case:?}: the registered user must read back, got {} with {}",
                read.0, read.1
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "NotAuthorizedException",
                UNAUTHORIZED_ATTRIBUTE_WRITE
            ),
            "case {case:?}: expected the unauthorized-write refusal, got {status} with {payload}"
        );
        assert_eq!(
            (read.0, error_code(&read.1)),
            (400, "UserNotFoundException"),
            "case {case:?}: a refused registration creates no user, got {} with {}",
            read.0,
            read.1
        );
    }

    // A client that holds NO `WriteAttributes` narrows nothing, so the same
    // attribute the granted client was refused for registers through it.
    let (status, payload) = dispatch(
        &emulator,
        "SignUp",
        &json!({
            "ClientId": &ungranted,
            "Username": "ungranted-user",
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "family_name", "Value": "Lovelace" }],
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "a client holding no write-attribute list narrows nothing, got {status} with {payload}"
    );
}

// ---------------------------------------------------------------------------
// An unverified replacement TOTP secret is no sign-in factor
// ---------------------------------------------------------------------------

/// RULE: a second software-token secret only becomes a sign-in factor once
/// `VerifySoftwareToken` confirms it; until then a code from it is refused at the
/// `SOFTWARE_TOKEN_MFA` challenge and the verified secret stays in force.
#[tokio::test]
async fn an_unverified_second_software_token_secret_signs_nobody_in() {
    let emulator = emulator();
    let user_pool_id = pool(&emulator, "second-secret-pool", json!({})).await;
    ok(
        &emulator,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let client_id = app_client(&emulator, &user_pool_id, "second-secret-client", json!({})).await;
    ok(
        &emulator,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        &emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // The first sign-in completes — no factor is activated yet — and its token is
    // what enrols the authenticator.
    let signed_in = ok_self_service(
        &emulator,
        "InitiateAuth",
        &sign_in_body(&client_id, USERNAME),
    )
    .await;
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a sign-in with no factor activated issues a token: {signed_in}"))
        .to_string();
    let verified_secret = associate(&emulator, &access_token).await;
    let enrolment_step = current_step(SystemTime::now());
    ok_self_service(
        &emulator,
        "VerifySoftwareToken",
        &json!({
            "AccessToken": &access_token,
            "UserCode": one_time_password(&verified_secret, enrolment_step),
        }),
    )
    .await;
    ok(
        &emulator,
        "AdminSetUserMFAPreference",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": true },
        }),
    )
    .await;

    // A SECOND association, which nothing verifies.
    let unverified_secret = associate(&emulator, &access_token).await;
    assert_ne!(
        unverified_secret, verified_secret,
        "a fresh association mints its own key"
    );

    // The rows differ along which secret the code is read from and which time step
    // it belongs to: a code from the unverified secret answers for nobody,
    // whichever step it is read in, and a code from the verified one completes the
    // sign-in.
    let rows: [(&str, &str, u64, bool); 3] = [
        (
            "a code from the unverified second secret",
            &unverified_secret,
            enrolment_step + 1,
            false,
        ),
        (
            "a later code from the unverified second secret",
            &unverified_secret,
            enrolment_step + 2,
            false,
        ),
        (
            "a code from the secret that was verified",
            &verified_secret,
            enrolment_step + 1,
            true,
        ),
    ];
    for (case, secret, step, accepted) in rows {
        let challenge = ok_self_service(
            &emulator,
            "InitiateAuth",
            &sign_in_body(&client_id, USERNAME),
        )
        .await;
        assert_eq!(
            challenge["ChallengeName"].as_str(),
            Some("SOFTWARE_TOKEN_MFA"),
            "case {case:?}: the activated factor must be challenged, got {challenge}"
        );
        let session = challenge["Session"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session: {challenge}"))
            .to_string();
        let (status, payload) = dispatch(
            &emulator,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": &client_id,
                "ChallengeName": "SOFTWARE_TOKEN_MFA",
                "Session": session,
                "ChallengeResponses": {
                    "USERNAME": USERNAME,
                    "SOFTWARE_TOKEN_MFA_CODE": one_time_password(secret, step),
                },
            }),
            false,
        )
        .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: the verified secret's code completes the sign-in, got {status} \
                 with {payload}"
            );
            assert!(
                payload["AuthenticationResult"]["AccessToken"].is_string(),
                "case {case:?}: a completed sign-in issues its tokens, got {payload}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload)),
            (400, "CodeMismatchException"),
            "case {case:?}: an unverified secret's code answers for nobody, got {status} with \
             {payload}"
        );
        assert!(
            payload.get("AuthenticationResult").is_none(),
            "case {case:?}: a refused answer issues no tokens, got {payload}"
        );
    }
}

/// `AssociateSoftwareToken` for `access_token`, answering the secret it issued.
async fn associate(emulator: &Emulator, access_token: &str) -> String {
    let associated = ok_self_service(
        emulator,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    associated["SecretCode"]
        .as_str()
        .unwrap_or_else(|| panic!("the association reports a key: {associated}"))
        .to_string()
}

/// The `InitiateAuth` body of a password sign-in of `username`.
fn sign_in_body(client_id: &str, username: &str) -> Value {
    json!({
        "ClientId": client_id,
        "AuthFlow": "USER_PASSWORD_AUTH",
        "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
    })
}

// ---------------------------------------------------------------------------
// A delivered first factor needs a delivery path
// ---------------------------------------------------------------------------

/// RULE: `SMS_OTP` is presented by SENDING a code, so a pool with no SMS delivery
/// path neither offers it among the available challenges nor accepts it as a
/// selection — and configuring one puts the factor back on offer.
#[tokio::test]
async fn sms_otp_is_a_first_factor_only_where_the_pool_can_deliver_it() {
    let emulator = emulator();
    let user_pool_id = pool(
        &emulator,
        "sms-otp-gate-pool",
        json!({
            "UserPoolTier": "ESSENTIALS",
            "Policies": {
                "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD", "SMS_OTP"] },
            },
        }),
    )
    .await;
    let client_id = app_client(
        &emulator,
        &user_pool_id,
        "sms-otp-client",
        json!({ "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"] }),
    )
    .await;
    ok(
        &emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [
                { "Name": "phone_number", "Value": "+15550100" },
                { "Name": "phone_number_verified", "Value": "true" },
            ],
        }),
    )
    .await;
    ok(
        &emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // The rows differ along the SMS delivery path the pool holds: none at all, and
    // the Amazon SNS caller `SmsConfiguration` names.
    for (case, sms_configuration, offered) in [
        ("a pool with no SMS configuration", None, false),
        (
            "the same pool once an SNS caller is configured",
            Some(json!({ "SnsCallerArn": SNS_CALLER_ARN })),
            true,
        ),
    ] {
        if let Some(sms_configuration) = sms_configuration {
            ok(
                &emulator,
                "UpdateUserPool",
                &json!({
                    "UserPoolId": &user_pool_id,
                    "SmsConfiguration": sms_configuration,
                }),
            )
            .await;
        }

        // What the choice OFFERS.
        let choice = ok_self_service(
            &emulator,
            "InitiateAuth",
            &json!({
                "ClientId": &client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": USERNAME },
            }),
        )
        .await;
        let available: Vec<String> = choice["AvailableChallenges"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            available.iter().any(|challenge| challenge == "SMS_OTP"),
            offered,
            "case {case:?}: expected SMS_OTP offered = {offered}, got {available:?}"
        );
        assert!(
            available.iter().any(|challenge| challenge == "PASSWORD"),
            "case {case:?}: the password factor is offered whatever SMS is configured, got \
             {available:?}"
        );

        // And what a SELECTION of it is answered with. A factor the pool cannot
        // present is outside the offered set, so it earns that refusal; one it can
        // present is not refused for being unavailable.
        let session = choice["Session"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the choice carries a session: {choice}"))
            .to_string();
        let (status, payload) = dispatch(
            &emulator,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": &client_id,
                "ChallengeName": SELECT_CHALLENGE,
                "Session": session,
                "ChallengeResponses": { "USERNAME": USERNAME, "ANSWER": "SMS_OTP" },
            }),
            false,
        )
        .await;
        if offered {
            assert_ne!(
                error_message(&payload),
                SELECTED_CHALLENGE_UNAVAILABLE,
                "case {case:?}: a factor the pool can deliver is not refused as unavailable, got \
                 {status} with {payload}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                SELECTED_CHALLENGE_UNAVAILABLE
            ),
            "case {case:?}: expected the unavailable-choice refusal, got {status} with {payload}"
        );

        // The same preference asked for in the sign-in request itself is refused
        // the same way: the factor is unavailable wherever it is selected.
        let (status, payload) = dispatch(
            &emulator,
            "InitiateAuth",
            &json!({
                "ClientId": &client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": USERNAME, "PREFERRED_CHALLENGE": "SMS_OTP" },
            }),
            false,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                SELECTED_CHALLENGE_UNAVAILABLE
            ),
            "case {case:?}: the preferred challenge is refused the same way, got {status} with \
             {payload}"
        );
    }
}

// ---------------------------------------------------------------------------
// An outstanding choice needs the flow to still be enabled
// ---------------------------------------------------------------------------

/// RULE: the challenges of the choice-based sign-in are served under
/// `ALLOW_USER_AUTH` and under no other flow, so once the app client drops it an
/// outstanding answer is refused — whichever factor it names and whichever other
/// flows the client still lists.
#[tokio::test]
async fn an_outstanding_choice_is_refused_once_the_client_drops_the_flow() {
    let emulator = emulator();
    let user_pool_id = pool(
        &emulator,
        "dropped-flow-pool",
        json!({
            "UserPoolTier": "ESSENTIALS",
            "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["PASSWORD"] } },
        }),
    )
    .await;
    ok(
        &emulator,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        &emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;

    // The rows differ along the answer the response gives the outstanding choice,
    // and along the flows the client is LEFT with: the factor each names is served
    // by a flow of its own, which the client keeps, so what refuses the answer is
    // the choice-based flow it is gone from.
    let answers: [(&str, Value, Vec<&str>); 2] = [
        (
            "the password answer, with the password flow still enabled",
            json!({ "USERNAME": USERNAME, "ANSWER": "PASSWORD", "PASSWORD": GOOD_PASSWORD }),
            vec!["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        ),
        (
            "the secure-remote-password answer, with the SRP flow still enabled",
            json!({
                "USERNAME": USERNAME,
                "ANSWER": "PASSWORD_SRP",
                "SRP_A": "9b1dc5f1d3b2b0a7e4cd3f6f7a1b2c3d4e5f60718293a4b5c6d7e8f901234567",
            }),
            vec!["ALLOW_USER_SRP_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        ),
    ];
    for (index, (case, responses, left_with)) in answers.into_iter().enumerate() {
        let client_id = app_client(
            &emulator,
            &user_pool_id,
            &format!("dropped-flow-client-{index}"),
            json!({ "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"] }),
        )
        .await;
        let choice = ok_self_service(
            &emulator,
            "InitiateAuth",
            &json!({
                "ClientId": &client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": USERNAME },
            }),
        )
        .await;
        let session = choice["Session"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the choice carries a session: {choice}"))
            .to_string();

        // The client stops enabling the choice-based flow while keeping the flow
        // that presents this row's factor on its own.
        ok(
            &emulator,
            "UpdateUserPoolClient",
            &json!({
                "UserPoolId": &user_pool_id,
                "ClientId": &client_id,
                "ExplicitAuthFlows": left_with,
            }),
        )
        .await;

        let mut body = Map::new();
        body.insert("ClientId".to_string(), json!(&client_id));
        body.insert("ChallengeName".to_string(), json!(SELECT_CHALLENGE));
        body.insert("Session".to_string(), json!(&session));
        body.insert("ChallengeResponses".to_string(), responses);
        let (status, payload) =
            dispatch(&emulator, "RespondToAuthChallenge", &Value::Object(body), false).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                "USER_AUTH flow not enabled for this client"
            ),
            "case {case:?}: an outstanding choice of a client that dropped the flow is refused, \
             got {status} with {payload}"
        );
        assert!(
            payload.get("ChallengeName").is_none() && payload.get("AuthenticationResult").is_none(),
            "case {case:?}: the refusal carries no challenge and no tokens, got {payload}"
        );
    }
}
