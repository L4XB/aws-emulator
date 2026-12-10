// SPDX-License-Identifier: CC0-1.0

//! What a confirmation that met an alias ANOTHER user already holds leaves behind: the
//! refusal Amazon Cognito words, and the code that confirmation spent.
//!
//! Two rules are pinned here, both about the call that presented a code the service
//! ACCEPTED and then refused because the value it confirms is another user's alias:
//!
//! * the refusal is `AliasExistsException` worded as Amazon Cognito words it — an account
//!   holding that value already exists, naming the ATTRIBUTE the value belongs to as a
//!   message names it ("email", "phone number") and no stored value, so the caller learns
//!   which of its own values collided and nothing about whose account holds it. RECORDED: a
//!   confirmation whose `email` is another user's verified alias is refused `An account with
//!   the email already exists.`;
//! * the presented code is SPENT by that call. Accepting a code is what spends it, and the
//!   alias is the POOL's namespace rather than a parameter of the request the caller can
//!   correct — so the same value cannot be presented again, not even asking for the alias to
//!   be migrated, and the confirmation has to be answered with a code issued AFTER the
//!   refusal (`ExpiredCodeException`, the one sentence of a code there is none of).
//!
//! The rows span what the rules generalise over: the ALIAS ATTRIBUTE the shared value
//! belongs to — the two `AliasAttributeType` members that carry a verified flag
//! (`smithy_query(query="shape",shape="AliasAttributeType")`), which is also the message's
//! one variable part — and, for the second presentation of the spent code, whether the
//! retry ASKS for the alias to be migrated. Beside them the whole chain the rules sit in is
//! driven once: the refused confirmation changes neither account, a resent code is a fresh
//! one, and answering that one with the migration asked for moves the alias and leaves the
//! previous holder's value unverified.
//!
//! The same spending rule holds at the other operation that accepts a code and then meets
//! the alias claim it would make — `VerifyUserAttribute` writing a value the pool held
//! pending — so that one is driven here too, through its own estate.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use cognito_idp::state;

/// This service's SigV4 signing name, the 4th field of a credential scope.
const SIGNING_NAME: &str = "cognito-idp";

/// The local name of this service's Smithy shape, which is the `X-Amz-Target` prefix.
const TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// This service's regional endpoint host, which every call below is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A well-formed Amazon SNS caller role, which a pool that verifies a phone number needs
/// before it can send that verification over SMS.
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// The one sentence a code that is not outstanding any more is refused with
/// (`ExpiredCodeException`), which is the state's own
/// ([`state::EXPIRED_CODE_MESSAGE`]) — spelled out so a row fails if that wording moves.
const EXPIRED_SENTENCE: &str = "Invalid code provided, please request a code again.";

/// The sentence `VerifyUserAttribute` refuses a taken alias with, which is the one every
/// ATTRIBUTE WRITE of this service words such a refusal in ([`state::ALIAS_EXISTS_MESSAGE`]).
const ATTRIBUTE_ALIAS_SENTENCE: &str = "User account already exists for the alias.";

/// The shared engine every router in one test mounts.
fn engine() -> Arc<engine::InMemoryEngine> {
    Arc::new(engine::InMemoryEngine::new())
}

/// One emulator with just this service mounted over `engine`.
fn router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(engine)));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/{SIGNING_NAME}/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let payload = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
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

/// The `(code, message)` pair of a refusal, as a client branches on them.
fn refusal(payload: &Value) -> (String, String) {
    let class = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (class, message)
}

/// The code outstanding for `purpose`, read out of the emulator's own state: the service
/// delivers a code out of band, so no response carries it.
fn outstanding_code(
    engine: &Arc<engine::InMemoryEngine>,
    user_pool_id: &str,
    username: &str,
    purpose: &state::CodePurpose,
) -> Option<String> {
    let service_state = state::service_state(&**engine).expect("this service's state");
    let guard = service_state.lock();
    guard
        .pool(user_pool_id)
        .and_then(|pool| pool.user(username))
        .and_then(|user| user.outstanding_code(purpose))
        .map(|code| code.code.clone())
}

/// Create a pool carrying `extra` beside its name, plus an app client that admits the flows
/// below, and return both minted ids.
async fn pool_with_client(
    router: &MultiServiceRouter,
    pool_name: &str,
    extra: Value,
) -> (String, String) {
    let mut configuration = json!({ "PoolName": pool_name })
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(extra) = extra.as_object() {
        for (name, value) in extra {
            configuration.insert(name.clone(), value.clone());
        }
    }
    let created = ok(router, "CreateUserPool", &Value::Object(configuration)).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "app",
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    (user_pool_id, client_id)
}

/// Create `username` holding `attributes`, with a permanent password — which is what makes
/// it a `CONFIRMED` user an access token can be issued for.
async fn admin_user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    attributes: &[(&str, &str)],
) {
    let held: Vec<Value> = attributes
        .iter()
        .map(|(name, value)| json!({ "Name": name, "Value": value }))
        .collect();
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "UserAttributes": held,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
}

/// What `AdminGetUser` reports `attribute` as for `username`, or `<absent>`.
async fn attribute_of(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    attribute: &str,
) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["Name"].as_str() == Some(attribute))
        .and_then(|held| held["Value"].as_str())
        .unwrap_or("<absent>")
        .to_string()
}

/// What `AdminGetUser` reports as `username`'s status.
async fn status_of(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserStatus"].as_str().unwrap_or("<absent>").to_string()
}

/// One row: the alias attribute the shared value belongs to, a value of that attribute's own
/// form, the flag that vouches for it, the attribute as the refusal names it, and whether the
/// retry of the spent code asks for the alias to be migrated.
struct Row {
    case: &'static str,
    attribute: &'static str,
    shared: &'static str,
    verified_flag: &'static str,
    named: &'static str,
    retry_forces: bool,
}

/// RULE: a confirmation whose value is another user's alias is refused
/// `AliasExistsException` worded as Amazon Cognito words it, and has SPENT the code it
/// accepted — so presenting that code again, with or without asking for the migration, is
/// refused as a code there is none of.
#[tokio::test]
async fn a_confirmation_refused_for_a_taken_alias_spends_the_code_it_accepted() {
    let rows = [
        Row {
            case: "an email alias, retried without asking for the migration",
            attribute: "email",
            shared: "shared@example.test",
            verified_flag: "email_verified",
            named: "email",
            retry_forces: false,
        },
        Row {
            case: "an email alias, retried asking for the migration",
            attribute: "email",
            shared: "twin@example.test",
            verified_flag: "email_verified",
            named: "email",
            retry_forces: true,
        },
        Row {
            case: "a phone-number alias, retried asking for the migration",
            attribute: "phone_number",
            shared: "+15550700800",
            verified_flag: "phone_number_verified",
            named: "phone number",
            retry_forces: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let engine = engine();
        let emulator = router(&engine);
        let mut configuration = json!({
            "AliasAttributes": [row.attribute],
            "AutoVerifiedAttributes": [row.attribute],
        })
        .as_object()
        .cloned()
        .unwrap_or_default();
        // A pool that verifies a phone number sends that verification over SMS, so it needs
        // the Amazon SNS caller SMS is sent through.
        if row.attribute == "phone_number" {
            configuration.insert(
                "SmsConfiguration".to_string(),
                json!({ "SnsCallerArn": SNS_CALLER_ARN }),
            );
        }
        let (user_pool_id, client_id) = pool_with_client(
            &emulator,
            &format!("spent-code-pool-{index}"),
            Value::Object(configuration),
        )
        .await;
        let verified_flag = row.verified_flag;

        // The owner holds the value as its VERIFIED alias, which is what makes a second
        // claim of it a collision at all.
        admin_user(
            &emulator,
            &user_pool_id,
            "owner",
            &[(row.attribute, row.shared), (verified_flag, "true")],
        )
        .await;

        // The twin registers the same value: the registration is accepted and owes a
        // confirmation, because the claim is the confirmation rather than the sign-up.
        ok(
            &emulator,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": "twin",
                "Password": GOOD_PASSWORD,
                "UserAttributes": [{ "Name": row.attribute, "Value": row.shared }],
            }),
        )
        .await;
        let purpose = state::CodePurpose::SignUpConfirmation;
        let code = outstanding_code(&engine, &user_pool_id, "twin", &purpose)
            .unwrap_or_else(|| panic!("case {case:?}: the registration must issue a code"));

        // The unforced confirmation is refused, with the sentence Amazon Cognito words it.
        let (status, refused) = call(
            &emulator,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": "twin",
                "ConfirmationCode": code,
                "ForceAliasCreation": false,
            }),
        )
        .await;
        assert_eq!(
            (status, refusal(&refused)),
            (
                400,
                (
                    "AliasExistsException".to_string(),
                    format!("An account with the {} already exists.", row.named)
                )
            ),
            "case {case:?}: expected the taken alias to be refused, got {status} with {refused}"
        );

        // Neither account moved: the twin still owes its confirmation and the owner keeps
        // the alias it confirmed.
        assert_eq!(
            (
                status_of(&emulator, &user_pool_id, "twin").await,
                attribute_of(&emulator, &user_pool_id, "twin", verified_flag).await,
                attribute_of(&emulator, &user_pool_id, "owner", verified_flag).await,
            ),
            (
                "UNCONFIRMED".to_string(),
                "false".to_string(),
                "true".to_string()
            ),
            "case {case:?}: expected the refused confirmation to change neither account"
        );

        // The code that refusal ACCEPTED is spent: presenting it again finds nothing
        // outstanding, whether or not the retry asks for the migration.
        let (status, retried) = call(
            &emulator,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": "twin",
                "ConfirmationCode": code,
                "ForceAliasCreation": row.retry_forces,
            }),
        )
        .await;
        assert_eq!(
            (status, refusal(&retried)),
            (
                400,
                (
                    "ExpiredCodeException".to_string(),
                    EXPIRED_SENTENCE.to_string()
                )
            ),
            "case {case:?}: expected the spent code to be refused, got {status} with {retried}"
        );
        assert!(
            outstanding_code(&engine, &user_pool_id, "twin", &purpose).is_none(),
            "case {case:?}: expected the accepted code to be gone from the store"
        );

        // A resend issues a FRESH code, and answering THAT one with the migration asked for
        // completes the confirmation: the alias moves to the twin and the previous holder's
        // value is no longer verified.
        ok(
            &emulator,
            "ResendConfirmationCode",
            &json!({ "ClientId": client_id, "Username": "twin" }),
        )
        .await;
        let fresh = outstanding_code(&engine, &user_pool_id, "twin", &purpose)
            .unwrap_or_else(|| panic!("case {case:?}: the resend must issue a code"));
        assert_ne!(
            fresh, code,
            "case {case:?}: expected the resend to issue a code of its own"
        );
        let (status, confirmed) = call(
            &emulator,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": "twin",
                "ConfirmationCode": fresh,
                "ForceAliasCreation": true,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the fresh code to confirm the account, got {status} with \
             {confirmed}"
        );
        assert_eq!(
            (
                status_of(&emulator, &user_pool_id, "twin").await,
                attribute_of(&emulator, &user_pool_id, "twin", verified_flag).await,
                attribute_of(&emulator, &user_pool_id, "owner", verified_flag).await,
            ),
            (
                "CONFIRMED".to_string(),
                "true".to_string(),
                "false".to_string()
            ),
            "case {case:?}: expected the migration to move the alias to the twin"
        );
    }
}

/// RULE, at the other operation that accepts a code and then meets the alias claim it would
/// make: a `VerifyUserAttribute` that would write a value another user holds as its alias is
/// refused, and has spent the code it accepted — so the same code cannot be presented again.
#[tokio::test]
async fn a_refused_attribute_verification_spends_the_code_it_accepted() {
    let case = "an email another user holds as its verified alias";
    let engine = engine();
    let emulator = router(&engine);
    let (user_pool_id, client_id) = pool_with_client(
        &emulator,
        "spent-attribute-code-pool",
        json!({
            "AliasAttributes": ["email"],
            "AutoVerifiedAttributes": ["email"],
            // The pool holds a changed address pending until the user confirms it, which is
            // what makes this verification a WRITE of a new value.
            "UserAttributeUpdateSettings": {
                "AttributesRequireVerificationBeforeUpdate": ["email"],
            },
        }),
    )
    .await;
    admin_user(
        &emulator,
        &user_pool_id,
        "owner",
        &[("email", "owner@example.test"), ("email_verified", "true")],
    )
    .await;
    admin_user(
        &emulator,
        &user_pool_id,
        "mover",
        &[("email", "mover@example.test"), ("email_verified", "true")],
    )
    .await;
    let signed_in = ok(
        &emulator,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": "mover", "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a sign-in issues an access token"))
        .to_string();

    // The update holds the owner's address pending and sends the code that would confirm it.
    ok(
        &emulator,
        "UpdateUserAttributes",
        &json!({
            "AccessToken": access_token,
            "UserAttributes": [{ "Name": "email", "Value": "owner@example.test" }],
        }),
    )
    .await;
    let purpose = state::CodePurpose::AttributeVerification("email".to_string());
    let code = outstanding_code(&engine, &user_pool_id, "mover", &purpose)
        .unwrap_or_else(|| panic!("case {case:?}: the update must issue a code"));

    let (status, refused) = call(
        &emulator,
        "VerifyUserAttribute",
        &json!({
            "AccessToken": access_token,
            "AttributeName": "email",
            "Code": code,
        }),
    )
    .await;
    assert_eq!(
        (status, refusal(&refused)),
        (
            400,
            (
                "AliasExistsException".to_string(),
                ATTRIBUTE_ALIAS_SENTENCE.to_string()
            )
        ),
        "case {case:?}: expected the taken alias to be refused, got {status} with {refused}"
    );
    assert_eq!(
        attribute_of(&emulator, &user_pool_id, "mover", "email").await,
        "mover@example.test",
        "case {case:?}: expected the refused verification to write nothing"
    );

    let (status, retried) = call(
        &emulator,
        "VerifyUserAttribute",
        &json!({
            "AccessToken": access_token,
            "AttributeName": "email",
            "Code": code,
        }),
    )
    .await;
    assert_eq!(
        (status, refusal(&retried)),
        (
            400,
            (
                "ExpiredCodeException".to_string(),
                EXPIRED_SENTENCE.to_string()
            )
        ),
        "case {case:?}: expected the spent code to be refused, got {status} with {retried}"
    );
    assert!(
        outstanding_code(&engine, &user_pool_id, "mover", &purpose).is_none(),
        "case {case:?}: expected the accepted code to be gone from the store"
    );
}
