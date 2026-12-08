// SPDX-License-Identifier: CC0-1.0

//! What a device registration may carry, and which Region serves a write of a
//! USER's own stored state — driven over the wire through the router exactly as
//! an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rules under test:
//!
//! * the two values a device registration carries are numbers of the Secure
//!   Remote Password group the device exchange runs over —
//!   `DeviceSecretVerifierConfig` is "a Secure Remote Password (SRP) value that
//!   your application generates when you register a user's device"
//!   (`smithy_query(query="doc",shape="ConfirmDeviceRequest",member="DeviceSecretVerifierConfig")`)
//!   — and each is read from its big-endian spelling as a SIGNED number, so a
//!   salt or a password verifier whose leading byte carries the sign bit spells a
//!   negative number, is refused where it is registered, and leaves the device
//!   unregistered;
//! * a Region holding only a SECONDARY replica of a user pool serves no call that
//!   creates or changes a user's own stored state: "the primary replica supports
//!   all end user and administrator operations", while "the secondary replica
//!   supports a limited set … only administrator operations that set
//!   configurations specific to the replica, and only end-user operations that do
//!   not create or change attributes of a user"
//!   (`smithy_query(query="doc",shape="UserPoolReplicaType",member="Role")`), and
//!   such a call is refused `OperationNotEnabledException`, which "is thrown when
//!   an operation is not available in the current region … This can occur when
//!   attempting to perform operations that are not supported in secondary replica
//!   regions"
//!   (`smithy_query(query="doc",shape="OperationNotEnabledException")`), HTTP
//!   400.
//!
//! Each table row names the case it asserts and every assertion reports the value
//! the call actually answered. The rows differ along what the rules generalise
//! over: WHICH of the two registered values carries the sign bit and WHERE in it,
//! and WHICH user-state write the request asks for — a sign-out, a factor's
//! registration, a passkey registration, a group membership, a registration and
//! its confirmation, a code the service sends, a profile a caller creates or
//! deactivates, an identity link, a session revocation and a feedback submission.

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope names the Region it was addressed to; the
/// signature itself is never checked here.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// The Region every fixture creates its pool in, which holds its PRIMARY replica.
const PRIMARY_REGION: &str = "us-east-1";

/// The Region a secondary replica is created in.
const REPLICA_REGION: &str = "eu-west-1";

/// The key a replicated pool needs: "you must use a multi-region key to enable
/// multi-region replication for a user pool"
/// (`smithy_query(query="doc",shape="KeyConfigurationType",member="KeyType")`).
/// Named rather than created: no KMS service is mounted here.
const MULTI_REGION_KEY_ARN: &str = "arn:aws:kms:us-east-1:123456789012:key/multi-region-example";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every fixture signs in as.
const USERNAME: &str = "ada";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` in `region` with `body`, and return its status and JSON body.
async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization(region))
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

/// [`call_in`] in the Region every fixture's pool lives in.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in(router, PRIMARY_REGION, operation, body).await
}

/// Call `operation` in the pool's own Region, requiring success, and return its
/// body.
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

/// A pool with one app client and one confirmed user holding a permanent
/// password, plus the credentials of a completed sign-in.
struct Fixture {
    user_pool_id: String,
    client_id: String,
    access_token: String,
    refresh_token: String,
    /// The device that sign-in came from, for a pool that tracks devices.
    device_key: Option<String>,
}

/// Create the pool, its app client and its user, and sign that user in.
///
/// `replicated` asks for the pool to be created with the tier and the key a
/// replica needs, which is what lets a secondary replica be added to it.
async fn fixture(
    router: &MultiServiceRouter,
    pool_name: &str,
    tracks_devices: bool,
    replicated: bool,
) -> Fixture {
    let mut pool = json!({ "PoolName": pool_name });
    if tracks_devices {
        pool["DeviceConfiguration"] = json!({ "DeviceOnlyRememberedOnUserPrompt": true });
    }
    if replicated {
        pool["UserPoolTier"] = json!("ESSENTIALS");
        pool["KeyConfiguration"] = json!({
            "KeyType": "CUSTOMER_MANAGED_KEY",
            "KmsKeyArn": MULTI_REGION_KEY_ARN,
        });
    }
    let created = ok(router, "CreateUserPool", &pool).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "user-state-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok(
        router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let result = &signed_in["AuthenticationResult"];
    Fixture {
        user_pool_id,
        client_id,
        access_token: result["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("a completed sign-in issues an access token, got {signed_in}"))
            .to_string(),
        refresh_token: result["RefreshToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("a completed sign-in issues a refresh token, got {signed_in}")
            })
            .to_string(),
        device_key: result["NewDeviceMetadata"]["DeviceKey"]
            .as_str()
            .map(str::to_string),
    }
}

/// One row of the device-credential table: the two values a registration
/// submits, and whether the service registers them.
struct SecretCase {
    case: &'static str,
    /// The bytes the `PasswordVerifier` is the base64 of.
    verifier: &'static [u8],
    /// The bytes the `Salt` is the base64 of.
    salt: &'static [u8],
    /// Whether the registration is expected to be served.
    registered: bool,
}

/// The rows differ along WHICH of the two submitted values carries the sign bit
/// and WHERE in it: the sign is a property of the leading byte of a value's
/// big-endian spelling, so a value whose top bit is set anywhere else states a
/// positive number and a leading zero byte is what keeps a wide value positive.
const SECRET_CASES: &[SecretCase] = &[
    SecretCase {
        case: "a password verifier whose leading byte carries the sign bit",
        verifier: &[0x9C, 0x01, 0x02, 0x03],
        salt: &[0x3A, 0x3A, 0x3A, 0x3A],
        registered: false,
    },
    SecretCase {
        case: "a salt whose leading byte carries the sign bit",
        verifier: &[0x01, 0x02, 0x03, 0x04],
        salt: &[0x80, 0x00, 0x00, 0x01],
        registered: false,
    },
    SecretCase {
        case: "both values spelled as negative numbers",
        verifier: &[0xFF, 0xFF],
        salt: &[0xFF, 0xFF],
        registered: false,
    },
    SecretCase {
        case: "the same wide values behind a leading zero byte",
        verifier: &[0x00, 0x9C, 0x01, 0x02, 0x03],
        salt: &[0x00, 0x80, 0x00, 0x00, 0x01],
        registered: true,
    },
    SecretCase {
        case: "a top bit set past the leading byte, which is a positive number",
        verifier: &[0x01, 0xFF, 0xFF, 0xFF],
        salt: &[0x02, 0xFF, 0xFF, 0xFF],
        registered: true,
    },
];

/// The whole refusal a negative salt or password verifier earns: HTTP 400, the
/// parameter error class, and fixed text that names neither value.
const NEGATIVE_SECRET: (u16, &str, &str) = (
    400,
    "InvalidParameterException",
    "Found negative value for salt or password verifier.",
);

#[tokio::test]
async fn a_device_registration_refuses_a_negative_salt_or_password_verifier() {
    for (index, row) in SECRET_CASES.iter().enumerate() {
        let case = row.case;
        let router = router();
        // A fresh pool per row, so the device key each registration names is one
        // no earlier row confirmed.
        let fixture = fixture(&router, &format!("device-secret-pool-{index}"), true, false).await;
        let device_key = fixture
            .device_key
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: a sign-in mints a device key"));

        let (status, payload) = call(
            &router,
            "ConfirmDevice",
            &json!({
                "AccessToken": fixture.access_token,
                "DeviceKey": device_key,
                "DeviceName": "ada's phone",
                "DeviceSecretVerifierConfig": {
                    "PasswordVerifier": BASE64.encode(row.verifier),
                    "Salt": BASE64.encode(row.salt),
                },
            }),
        )
        .await;
        if row.registered {
            assert_eq!(
                status, 200,
                "case {case:?}: values of the group are registered, got {status} with {payload}"
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                NEGATIVE_SECRET,
                "case {case:?}: a negative value is refused, got {status} with {payload}"
            );
        }

        // ROUND TRIP: what the registration left behind is read back through the
        // administrative listing. A refused registration left the device
        // unconfirmed, so the listing does not hold its key; a served one does.
        let listed = ok(
            &router,
            "AdminListDevices",
            &json!({ "UserPoolId": fixture.user_pool_id, "Username": USERNAME }),
        )
        .await;
        let keys: Vec<&str> = listed["Devices"]
            .as_array()
            .map(|devices| {
                devices
                    .iter()
                    .filter_map(|device| device["DeviceKey"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            keys.contains(&device_key.as_str()),
            row.registered,
            "case {case:?}: expected the device listed {}, got {keys:?}",
            row.registered
        );
    }
}

/// The whole refusal an operation the Region a request reached does not serve
/// earns: HTTP 400, the error class the model declares for it, and fixed text
/// that names neither the operation, the Region nor the pool.
const NOT_ENABLED_IN_REGION: (u16, &str, &str) = (
    400,
    "OperationNotEnabledException",
    "This operation is not enabled in this region for this User Pool",
);

/// One row of the replica-Region table: the user-state write asked for, and the
/// request that asks for it.
struct WriteCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
}

/// Every call this suite drives against a Region holding only a secondary
/// replica, built from the fixture the rows name.
///
/// The rows differ along WHICH part of a user's own stored state the call would
/// create or change, and along whether the caller is the signed-in user itself
/// or an administrator — the two halves of the set the replica Region limits.
fn user_state_writes(fixture: &Fixture) -> Vec<WriteCase> {
    let pool = &fixture.user_pool_id;
    let client = &fixture.client_id;
    let token = &fixture.access_token;
    let federated = json!({
        "ProviderName": "MySaml",
        "ProviderAttributeName": "Cognito_Subject",
        "ProviderAttributeValue": "saml-subject-1",
    });
    vec![
        WriteCase {
            case: "the signed-in user signs itself out",
            operation: "GlobalSignOut",
            body: json!({ "AccessToken": token }),
        },
        WriteCase {
            case: "an administrator signs the user out",
            operation: "AdminUserGlobalSignOut",
            body: json!({ "UserPoolId": pool, "Username": USERNAME }),
        },
        WriteCase {
            case: "the user begins a software token's enrolment",
            operation: "AssociateSoftwareToken",
            body: json!({ "AccessToken": token }),
        },
        WriteCase {
            case: "the user registers the software token it enrolled",
            operation: "VerifySoftwareToken",
            body: json!({ "AccessToken": token, "UserCode": "123456" }),
        },
        WriteCase {
            case: "an administrator deletes the user's software token",
            operation: "AdminDeleteSoftwareToken",
            body: json!({ "UserPoolId": pool, "Username": USERNAME }),
        },
        WriteCase {
            case: "the user starts a passkey registration",
            operation: "StartWebAuthnRegistration",
            body: json!({ "AccessToken": token }),
        },
        WriteCase {
            case: "the user deletes a registered passkey",
            operation: "DeleteWebAuthnCredential",
            body: json!({ "AccessToken": token, "CredentialId": "Y3JlZGVudGlhbA" }),
        },
        WriteCase {
            case: "an administrator adds the user to a group",
            operation: "AdminAddUserToGroup",
            body: json!({ "UserPoolId": pool, "Username": USERNAME, "GroupName": "admins" }),
        },
        WriteCase {
            case: "an administrator removes the user from a group",
            operation: "AdminRemoveUserFromGroup",
            body: json!({ "UserPoolId": pool, "Username": USERNAME, "GroupName": "admins" }),
        },
        WriteCase {
            case: "a visitor signs itself up",
            operation: "SignUp",
            body: json!({
                "ClientId": client,
                "Username": "newcomer",
                "Password": GOOD_PASSWORD,
            }),
        },
        WriteCase {
            case: "a registration is confirmed with its code",
            operation: "ConfirmSignUp",
            body: json!({
                "ClientId": client,
                "Username": USERNAME,
                "ConfirmationCode": "123456",
            }),
        },
        WriteCase {
            case: "an administrator confirms a registration",
            operation: "AdminConfirmSignUp",
            body: json!({ "UserPoolId": pool, "Username": USERNAME }),
        },
        WriteCase {
            case: "an administrator creates a user",
            operation: "AdminCreateUser",
            body: json!({ "UserPoolId": pool, "Username": "grace" }),
        },
        WriteCase {
            case: "an administrator deactivates the user",
            operation: "AdminDisableUser",
            body: json!({ "UserPoolId": pool, "Username": USERNAME }),
        },
        WriteCase {
            case: "an administrator activates the user",
            operation: "AdminEnableUser",
            body: json!({ "UserPoolId": pool, "Username": USERNAME }),
        },
        WriteCase {
            case: "the user asks for a password reset",
            operation: "ForgotPassword",
            body: json!({ "ClientId": client, "Username": USERNAME }),
        },
        WriteCase {
            case: "the user asks for its confirmation code again",
            operation: "ResendConfirmationCode",
            body: json!({ "ClientId": client, "Username": USERNAME }),
        },
        WriteCase {
            case: "the user asks for an attribute's verification code",
            operation: "GetUserAttributeVerificationCode",
            body: json!({ "AccessToken": token, "AttributeName": "email" }),
        },
        WriteCase {
            case: "the user sets its own MFA settings",
            operation: "SetUserSettings",
            body: json!({ "AccessToken": token, "MFAOptions": [] }),
        },
        WriteCase {
            case: "an administrator sets the user's MFA settings",
            operation: "AdminSetUserSettings",
            body: json!({ "UserPoolId": pool, "Username": USERNAME, "MFAOptions": [] }),
        },
        WriteCase {
            case: "a refresh token's lineage is revoked",
            operation: "RevokeToken",
            body: json!({ "Token": fixture.refresh_token, "ClientId": client }),
        },
        WriteCase {
            case: "an administrator links a federated identity to the user",
            operation: "AdminLinkProviderForUser",
            body: json!({
                "UserPoolId": pool,
                "DestinationUser": {
                    "ProviderName": "Cognito",
                    "ProviderAttributeValue": USERNAME,
                },
                "SourceUser": federated.clone(),
            }),
        },
        WriteCase {
            case: "an administrator deactivates a federated identity of the user",
            operation: "AdminDisableProviderForUser",
            body: json!({ "UserPoolId": pool, "User": federated }),
        },
        WriteCase {
            case: "the user submits feedback on one of its sign-in events",
            operation: "UpdateAuthEventFeedback",
            body: json!({
                "UserPoolId": pool,
                "Username": USERNAME,
                "EventId": "00000000-0000-0000-0000-000000000000",
                "FeedbackToken": "feedback-token",
                "FeedbackValue": "Valid",
            }),
        },
        WriteCase {
            case: "an administrator submits feedback on one of the user's sign-in events",
            operation: "AdminUpdateAuthEventFeedback",
            body: json!({
                "UserPoolId": pool,
                "Username": USERNAME,
                "EventId": "00000000-0000-0000-0000-000000000000",
                "FeedbackValue": "Valid",
            }),
        },
    ]
}

#[tokio::test]
async fn a_replica_region_serves_no_write_of_a_users_own_state() {
    let router = router();
    let fixture = fixture(&router, "replica-write-scope-pool", false, true).await;
    ok(
        &router,
        "CreateUserPoolReplica",
        &json!({ "UserPoolId": fixture.user_pool_id, "RegionName": REPLICA_REGION }),
    )
    .await;

    let rows = user_state_writes(&fixture);
    // The Region holding only the secondary replica refuses every one of them,
    // and refuses it BEFORE anything is written: the refused calls below leave
    // the user they name untouched, which the control that follows relies on.
    for row in &rows {
        let (status, payload) = call_in(&router, REPLICA_REGION, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            NOT_ENABLED_IN_REGION,
            "case {:?}: {} is not served by a replica Region, got {status} with {payload}",
            row.case,
            row.operation
        );
    }

    // A READ of the same user IS served there: what the replica Region limits is
    // the set of calls that create or change a user's state, not every call.
    let read = ok_in(
        &router,
        REPLICA_REGION,
        "AdminGetUser",
        &json!({ "UserPoolId": fixture.user_pool_id, "Username": USERNAME }),
    )
    .await;
    assert_eq!(
        read["Username"].as_str(),
        Some(USERNAME),
        "the replica Region reads the user back, got {read}"
    );

    // CONTROL: the pool's OWN Region answers each of those calls on its merits —
    // whatever it answers, it is never this Region refusal, so the refusal above
    // belongs to the Region and not to the request.
    for row in &rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_ne!(
            error_code(&payload),
            NOT_ENABLED_IN_REGION.1,
            "case {:?}: the pool's own Region serves {}, got {status} with {payload}",
            row.case,
            row.operation
        );
    }
}

/// [`call_in`] requiring success, for a call made in a Region other than the
/// pool's own.
async fn ok_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = call_in(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed in {region}, got {status} with {payload}"
    );
    payload
}
