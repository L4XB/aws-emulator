// SPDX-License-Identifier: CC0-1.0

//! What a user pool's `EmailConfiguration` may say, and what the pool's email sender
//! lets the pool configure, over the wire — driven through the router exactly as an
//! SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`) and read back through `DescribeUserPool`
//! and `GetUserPoolMfaConfig`.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one
//! request:
//!
//! * the Region of `EmailConfiguration.SourceArn` "must indicate a supported Amazon Web
//!   Services Region of your user pool. Typically, the Region in the `SourceArn` and the
//!   user pool Region are the same" (that member in this service's model), so a pool may
//!   name an identity in its OWN Region or in one of the Regions every pool can reach
//!   Amazon SES in, and a value naming any other Region — a foreign Region, a Region
//!   field naming no single Region, an empty one — is refused with
//!   `InvalidParameterException` stating the Regions that pool may name, whatever the
//!   identity behind it would have answered;
//! * `COGNITO_DEFAULT` is the account under which Amazon Cognito emails users with "its
//!   built-in email functionality"
//!   (`EmailConfigurationType.EmailSendingAccount`), which takes neither the `From`
//!   address the caller's own Amazon SES would send as nor the `ConfigurationSet` it
//!   would publish that send's events through, so a configuration naming it beside
//!   either is refused — and refused AHEAD of anything Amazon SES is asked about the
//!   identity the same configuration names;
//! * email message MFA is delivered through the pool's own email sender and "to activate
//!   this setting, your user pool must be in the Essentials tier or higher"
//!   (`EmailMfaConfigType`), so `SetUserPoolMfaConfig` carrying it is refused on a pool
//!   whose feature plan excludes the factor and on a pool that sends through the
//!   built-in account, and a refused call leaves the pool's MFA configuration as it was.
//!
//! Each table row names its case and every assertion reports the actual value.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A Region every user pool can reach Amazon SES in, used as a pool Region and as an
/// identity Region.
const REACHABLE_REGION: &str = "us-east-1";

/// Another of those Regions, so a row can name an identity in a reachable Region that is
/// not the pool's own.
const OTHER_REACHABLE_REGION: &str = "eu-west-1";

/// A Region a pool can live in that is NOT one every pool can reach Amazon SES in, so a
/// row can name the pool's OWN Region beside those three.
const OWN_REGION: &str = "eu-central-1";

/// A Region no pool may name its Amazon SES identity in.
const FOREIGN_REGION: &str = "ap-northeast-3";

/// The Amazon SES Regions a pool may name an identity in whatever Region it lives in, as
/// the Amazon Cognito Developer Guide's email configuration Region mapping lists them —
/// the list the refusal states, with the pool's own Region beside them.
const REACHABLE_SES_REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-west-1"];

/// The feature plan email message MFA is not included in (`UserPoolTierType`).
const LITE_TIER: &str = "LITE";

/// The sentence a configuration naming the built-in sending account beside a `From`
/// address is refused with.
const DEFAULT_SENDER_FROM: &str = "Cannot configure From email address for default email configuration";

/// The sentence it is refused with when it names an Amazon SES configuration set.
const DEFAULT_SENDER_CONFIGURATION_SET: &str =
    "Cannot configure SES configuration set for default email configuration";

/// The sentence email message MFA is refused with on a pool that sends through the
/// built-in email account.
const EMAIL_MFA_DEFAULT_SENDER: &str =
    "Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an \
     EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount.";

/// What a USER-POOL write naming an identity that grants Amazon Cognito no send is
/// refused with, which is what the SES gate answers for an identity carrying no
/// sending-authorization policy.
const IDENTITY_NOT_ALLOWED: &str = "Cognito is not allowed to use your email identity";

/// This account's id, as every ARN of this emulator is minted with.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The ARN of the email identity `identity` names in `region`'s Amazon SES.
fn identity_arn(region: &str, identity: &str) -> String {
    format!("arn:aws:ses:{region}:{}:identity/{identity}", account())
}

/// A request's SigV4 credential scope is what routes it to this service, and the Region
/// it names is the one a created pool lives in. The signature is never checked here:
/// every suite below turns request authentication off.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// One emulator with this service and Amazon SES's v2 surface on one shared engine —
/// exactly as the assembled emulator mounts them — so an identity is created through
/// Amazon SES's own wire and resolved through the state Amazon SES serves its reads
/// from.
fn router_with_amazon_ses() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body`, signed for `region`, and return its status and JSON
/// response body.
async fn call(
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

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, region: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Call Amazon SES's v2 surface at `path` in `region`.
async fn amazon_ses(
    router: &MultiServiceRouter,
    region: &str,
    path: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://email.{region}.amazonaws.com{path}"))
        .header("host", format!("email.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/ses/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code and message a refusal carries.
fn refusal(payload: &Value) -> (String, String) {
    let code = payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .to_string();
    let message = payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string();
    (code, message)
}

/// The pool `user_pool_id` names, as `DescribeUserPool` renders it.
async fn described(router: &MultiServiceRouter, region: &str, user_pool_id: &str) -> Value {
    ok(
        router,
        region,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await["UserPool"]
        .clone()
}

/// Create a pool named `pool_name` in `region` with `email_configuration`, requiring
/// success, and answer its id.
async fn pool_sending_with(
    router: &MultiServiceRouter,
    region: &str,
    pool_name: &str,
    request: Value,
) -> String {
    let mut body = json!({ "PoolName": pool_name });
    for (member, value) in request.as_object().expect("an object of members") {
        body[member] = value.clone();
    }
    ok(router, region, "CreateUserPool", &body).await["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id for {pool_name:?}"))
        .to_string()
}

/// The sentence a `SourceArn` whose Region a pool in `pool_region` may not send from is
/// refused with: fixed text and then the Regions that pool MAY name an identity in — the
/// Regions every pool can reach, with the pool's own Region beside them.
fn region_refusal(pool_region: &str) -> String {
    let mut regions: Vec<&str> = REACHABLE_SES_REGIONS.to_vec();
    if !regions.contains(&pool_region) {
        regions.push(pool_region);
    }
    format!(
        "Invalid EmailConfiguration.SourceArn. Provided SourceArn must be in one of the following \
         SES regions: {}.",
        regions.join(", ")
    )
}

/// One row of the Region table: the Region the pool lives in, the `SourceArn` it names
/// its sender with, and whether that sender is admitted.
struct RegionCase {
    case: &'static str,
    pool_region: &'static str,
    source_arn: String,
    admitted: bool,
}

/// The rows, differing along what the rule generalises over: whether the identity's
/// Region is the pool's own, one every pool can reach, another Region entirely, a field
/// naming no single Region or an empty field — and along whether the pool itself lives
/// in one of the reachable Regions.
fn region_cases() -> Vec<RegionCase> {
    vec![
        RegionCase {
            case: "the pool's own Region, which every pool can reach",
            pool_region: REACHABLE_REGION,
            source_arn: identity_arn(REACHABLE_REGION, "sender@example.com"),
            admitted: true,
        },
        RegionCase {
            case: "a reachable Region other than the pool's",
            pool_region: REACHABLE_REGION,
            source_arn: identity_arn(OTHER_REACHABLE_REGION, "example.com"),
            admitted: true,
        },
        RegionCase {
            case: "the pool's own Region, which no other pool can reach",
            pool_region: OWN_REGION,
            source_arn: identity_arn(OWN_REGION, "sender@example.com"),
            admitted: true,
        },
        RegionCase {
            case: "a reachable Region, for a pool outside those Regions",
            pool_region: OWN_REGION,
            source_arn: identity_arn(OTHER_REACHABLE_REGION, "example.com"),
            admitted: true,
        },
        RegionCase {
            case: "another Region entirely",
            pool_region: REACHABLE_REGION,
            source_arn: identity_arn(FOREIGN_REGION, "sender@example.com"),
            admitted: false,
        },
        RegionCase {
            case: "another Region entirely, for a pool outside the reachable Regions",
            pool_region: OWN_REGION,
            source_arn: identity_arn(FOREIGN_REGION, "sender@example.com"),
            admitted: false,
        },
        RegionCase {
            case: "a Region field naming no single Region",
            pool_region: REACHABLE_REGION,
            source_arn: identity_arn("*", "sender@example.com"),
            admitted: false,
        },
        RegionCase {
            case: "an empty Region field",
            pool_region: REACHABLE_REGION,
            source_arn: identity_arn("", "sender@example.com"),
            admitted: false,
        },
    ]
}

#[tokio::test]
async fn create_user_pool_takes_a_sender_in_a_region_the_pool_can_reach() {
    let router = router();
    for (index, row) in region_cases().into_iter().enumerate() {
        let case = row.case;
        let pool_name = format!("ses-region-create-{index}");
        let (status, payload) = call(
            &router,
            row.pool_region,
            "CreateUserPool",
            &json!({
                "PoolName": pool_name,
                "EmailConfiguration": {
                    "EmailSendingAccount": "DEVELOPER",
                    "SourceArn": row.source_arn,
                },
            }),
        )
        .await;

        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: CreateUserPool must take the sender {:?}, got {status} with \
                 {payload}",
                row.source_arn
            );
            continue;
        }
        assert_eq!(
            (status, refusal(&payload)),
            (
                400,
                (
                    "InvalidParameterException".to_string(),
                    region_refusal(row.pool_region)
                )
            ),
            "case {case:?}: CreateUserPool must refuse the sender {:?} with the Regions the pool \
             may name, got {status} with {payload}",
            row.source_arn
        );
        // A refused create leaves no pool behind.
        let listed = ok(&router, row.pool_region, "ListUserPools", &json!({ "MaxResults": 60 })).await;
        let named = listed["UserPools"]
            .as_array()
            .expect("a listing of pools")
            .iter()
            .any(|entry| entry["Name"] == json!(pool_name));
        assert!(
            !named,
            "case {case:?}: a refused create stores no pool, got {listed}"
        );
    }
}

#[tokio::test]
async fn update_user_pool_takes_a_sender_in_a_region_the_pool_can_reach() {
    let router = router();
    // What every row's pool starts from: the built-in sender with no identity named at
    // all, so a refused update is visible as the pool still holding exactly this.
    let starting_configuration = json!({ "EmailSendingAccount": "COGNITO_DEFAULT" });

    for (index, row) in region_cases().into_iter().enumerate() {
        let case = row.case;
        let user_pool_id = pool_sending_with(
            &router,
            row.pool_region,
            &format!("ses-region-update-{index}"),
            json!({}),
        )
        .await;
        let before = described(&router, row.pool_region, &user_pool_id).await;
        assert_eq!(
            before["EmailConfiguration"], starting_configuration,
            "case {case:?}: the pool must start from the built-in sender, got {before}"
        );

        let (status, payload) = call(
            &router,
            row.pool_region,
            "UpdateUserPool",
            &json!({
                "UserPoolId": user_pool_id,
                "EmailConfiguration": {
                    "EmailSendingAccount": "DEVELOPER",
                    "SourceArn": row.source_arn,
                },
            }),
        )
        .await;
        let stored = described(&router, row.pool_region, &user_pool_id).await;

        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateUserPool must take the sender {:?}, got {status} with \
                 {payload}",
                row.source_arn
            );
            assert_eq!(
                stored["EmailConfiguration"]["SourceArn"],
                json!(row.source_arn),
                "case {case:?}: the updated pool must hold the sender it named, got {stored}"
            );
            continue;
        }
        assert_eq!(
            (status, refusal(&payload)),
            (
                400,
                (
                    "InvalidParameterException".to_string(),
                    region_refusal(row.pool_region)
                )
            ),
            "case {case:?}: UpdateUserPool must refuse the sender {:?} with the Regions the pool \
             may name, got {status} with {payload}",
            row.source_arn
        );
        assert_eq!(
            stored["EmailConfiguration"], starting_configuration,
            "case {case:?}: a refused update stores no sender, got {stored}"
        );
    }
}

/// One row of the sending-account table: the `EmailConfiguration` a pool write carries
/// and the sentence it is refused with, or `None` where the configuration is stored.
struct SenderCase {
    case: &'static str,
    configuration: Value,
    refused_with: Option<&'static str>,
}

/// The rows, differing along which of the two members the configuration carries, whether
/// it carries both, which sending account it names — including naming none, which is the
/// built-in one — and whether it names an identity beside them.
fn sender_cases() -> Vec<SenderCase> {
    let identity = identity_arn(REACHABLE_REGION, "sender@example.com");
    vec![
        SenderCase {
            case: "the built-in account with a From address",
            configuration: json!({
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "From": "Pool Sender <sender@example.com>",
            }),
            refused_with: Some(DEFAULT_SENDER_FROM),
        },
        SenderCase {
            case: "the built-in account with a From address beside an identity",
            configuration: json!({
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "From": "Pool Sender <sender@example.com>",
                "SourceArn": identity,
            }),
            refused_with: Some(DEFAULT_SENDER_FROM),
        },
        SenderCase {
            case: "no sending account named, with a From address",
            configuration: json!({ "From": "Pool Sender <sender@example.com>" }),
            refused_with: Some(DEFAULT_SENDER_FROM),
        },
        SenderCase {
            case: "the built-in account with an existing-looking configuration set",
            configuration: json!({
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "ConfigurationSet": "pool-events",
            }),
            refused_with: Some(DEFAULT_SENDER_CONFIGURATION_SET),
        },
        SenderCase {
            case: "no sending account named, with a configuration set",
            configuration: json!({ "ConfigurationSet": "never-created" }),
            refused_with: Some(DEFAULT_SENDER_CONFIGURATION_SET),
        },
        SenderCase {
            case: "the built-in account with both",
            configuration: json!({
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "From": "Pool Sender <sender@example.com>",
                "ConfigurationSet": "pool-events",
            }),
            refused_with: Some(DEFAULT_SENDER_FROM),
        },
        SenderCase {
            case: "the built-in account with neither",
            configuration: json!({ "EmailSendingAccount": "COGNITO_DEFAULT" }),
            refused_with: None,
        },
        SenderCase {
            case: "the built-in account with a custom FROM identity",
            configuration: json!({
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "SourceArn": identity,
            }),
            refused_with: None,
        },
        SenderCase {
            case: "the caller's own Amazon SES with both",
            configuration: json!({
                "EmailSendingAccount": "DEVELOPER",
                "SourceArn": identity,
                "From": "Pool Sender <sender@example.com>",
                "ConfigurationSet": "pool-events",
            }),
            refused_with: None,
        },
    ]
}

#[tokio::test]
async fn a_source_arn_that_is_no_arn_at_all_keeps_the_declared_expression() {
    let router = router();
    // The Region rule reads the ARN the value names, so it is available only for a
    // value an ARN can be read out of: text that is no ARN names no identity whose
    // Region could be judged, and stays a value outside the member's declared
    // expression.
    for (case, source_arn) in [
        ("text that is no ARN at all", "not-an-arn-at-all-whatsoever"),
        (
            "an ARN missing its account and resource fields",
            "arn:aws:ses:us-east-1",
        ),
    ] {
        let (status, payload) = call(
            &router,
            REACHABLE_REGION,
            "CreateUserPool",
            &json!({
                "PoolName": format!("ses-malformed-{}", source_arn.len()),
                "EmailConfiguration": {
                    "EmailSendingAccount": "DEVELOPER",
                    "SourceArn": source_arn,
                },
            }),
        )
        .await;
        let (code, message) = refusal(&payload);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidParameterException"),
            "case {case:?}: expected the modelled bad-parameter class, got {status} with \
             {payload}"
        );
        assert!(
            message.contains("emailConfiguration.sourceArn")
                && message.contains("failed to satisfy constraint"),
            "case {case:?}: expected the member's own constraint report, got {message:?}"
        );
    }
}

#[tokio::test]
async fn create_user_pool_refuses_what_the_built_in_sending_account_cannot_carry() {
    let router = router();
    for (index, row) in sender_cases().into_iter().enumerate() {
        let case = row.case;
        let pool_name = format!("default-sender-create-{index}");
        let (status, payload) = call(
            &router,
            REACHABLE_REGION,
            "CreateUserPool",
            &json!({ "PoolName": pool_name, "EmailConfiguration": row.configuration }),
        )
        .await;

        match row.refused_with {
            Some(message) => {
                assert_eq!(
                    (status, refusal(&payload)),
                    (
                        400,
                        ("InvalidParameterException".to_string(), message.to_string())
                    ),
                    "case {case:?}: CreateUserPool must refuse this configuration, got {status} \
                     with {payload}"
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: CreateUserPool must store this configuration, got {status} with \
                 {payload}"
            ),
        }
    }
}

#[tokio::test]
async fn update_user_pool_refuses_what_the_built_in_sending_account_cannot_carry() {
    let router = router();
    let starting_configuration = json!({ "EmailSendingAccount": "COGNITO_DEFAULT" });

    for (index, row) in sender_cases().into_iter().enumerate() {
        let case = row.case;
        let user_pool_id = pool_sending_with(
            &router,
            REACHABLE_REGION,
            &format!("default-sender-update-{index}"),
            json!({}),
        )
        .await;

        let (status, payload) = call(
            &router,
            REACHABLE_REGION,
            "UpdateUserPool",
            &json!({
                "UserPoolId": user_pool_id,
                "EmailConfiguration": row.configuration,
            }),
        )
        .await;
        let stored = described(&router, REACHABLE_REGION, &user_pool_id).await;

        match row.refused_with {
            Some(message) => {
                assert_eq!(
                    (status, refusal(&payload)),
                    (
                        400,
                        ("InvalidParameterException".to_string(), message.to_string())
                    ),
                    "case {case:?}: UpdateUserPool must refuse this configuration, got {status} \
                     with {payload}"
                );
                assert_eq!(
                    stored["EmailConfiguration"], starting_configuration,
                    "case {case:?}: a refused update stores nothing, got {stored}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: UpdateUserPool must store this configuration, got {status} \
                     with {payload}"
                );
                assert_eq!(
                    stored["EmailConfiguration"]["EmailSendingAccount"],
                    row.configuration
                        .get("EmailSendingAccount")
                        .cloned()
                        .unwrap_or_else(|| json!("COGNITO_DEFAULT")),
                    "case {case:?}: the updated pool must hold the sending account it named, got \
                     {stored}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_built_in_sender_rules_are_applied_before_amazon_ses_is_asked_anything() {
    let router = router_with_amazon_ses();
    // An identity this account holds that carries no sending-authorization policy, so
    // Amazon SES's own answer about it refuses a pool write that names it.
    let identity = "pending.example.com";
    let (status, payload) = amazon_ses(
        &router,
        REACHABLE_REGION,
        "/v2/email/identities",
        json!({ "EmailIdentity": identity }),
    )
    .await;
    assert_eq!(
        status, 200,
        "Amazon SES must record the identity {identity:?}, got {status} with {payload}"
    );
    let source_arn = identity_arn(REACHABLE_REGION, identity);

    let user_pool_id = pool_sending_with(
        &router,
        REACHABLE_REGION,
        "default-sender-order",
        json!({}),
    )
    .await;

    // The control: with nothing the built-in account cannot carry, the same identity is
    // what the write is refused over, so the identity really is one Amazon SES refuses.
    let (status, payload) = call(
        &router,
        REACHABLE_REGION,
        "UpdateUserPool",
        &json!({
            "UserPoolId": user_pool_id,
            "EmailConfiguration": {
                "EmailSendingAccount": "COGNITO_DEFAULT",
                "SourceArn": source_arn,
            },
        }),
    )
    .await;
    assert_eq!(
        (status, refusal(&payload)),
        (
            400,
            (
                "InvalidEmailRoleAccessPolicyException".to_string(),
                IDENTITY_NOT_ALLOWED.to_string()
            )
        ),
        "the identity Amazon SES holds without a sending-authorization policy must be what this \
         write is refused over, got {status} with {payload}"
    );

    // The rule: a `From` address beside that same identity is refused as the
    // configuration it is, ahead of anything Amazon SES is asked about the identity.
    for (case, member, value, expected) in [
        (
            "a From address",
            "From",
            "Pool Sender <sender@example.com>",
            DEFAULT_SENDER_FROM,
        ),
        (
            "a configuration set",
            "ConfigurationSet",
            "pool-events",
            DEFAULT_SENDER_CONFIGURATION_SET,
        ),
    ] {
        let (status, payload) = call(
            &router,
            REACHABLE_REGION,
            "UpdateUserPool",
            &json!({
                "UserPoolId": user_pool_id,
                "EmailConfiguration": {
                    "EmailSendingAccount": "COGNITO_DEFAULT",
                    "SourceArn": source_arn,
                    member: value,
                },
            }),
        )
        .await;
        assert_eq!(
            (status, refusal(&payload)),
            (
                400,
                (
                    "InvalidParameterException".to_string(),
                    expected.to_string()
                )
            ),
            "case {case:?}: the built-in account's own rule must answer before Amazon SES is \
             asked about the identity, got {status} with {payload}"
        );
    }
}

/// One row of the email-MFA table: the feature plan the pool is on, the sending account
/// it sends through, and what `SetUserPoolMfaConfig` answers for `EmailMfaConfiguration`.
struct EmailMfaCase {
    case: &'static str,
    tier: Option<&'static str>,
    email_configuration: Value,
    refused_with: Option<(&'static str, String)>,
}

/// The rows, differing along the pool's feature plan — including the plan a create that
/// names none is put on — and along the account the pool's email is sent through.
fn email_mfa_cases() -> Vec<EmailMfaCase> {
    let built_in = json!({ "EmailSendingAccount": "COGNITO_DEFAULT" });
    let own_amazon_ses = json!({
        "EmailSendingAccount": "DEVELOPER",
        "SourceArn": identity_arn(REACHABLE_REGION, "sender@example.com"),
    });
    let tier_refusal = |tier: &str| {
        (
            "FeatureUnavailableInTierException",
            format!("The following feature is not available for the {tier} pricing tier configured: Email MFA"),
        )
    };
    vec![
        EmailMfaCase {
            case: "a LITE pool sending through the built-in account",
            tier: Some(LITE_TIER),
            email_configuration: built_in.clone(),
            refused_with: Some(tier_refusal(LITE_TIER)),
        },
        EmailMfaCase {
            case: "a LITE pool sending through the caller's own Amazon SES",
            tier: Some(LITE_TIER),
            email_configuration: own_amazon_ses.clone(),
            refused_with: Some(tier_refusal(LITE_TIER)),
        },
        EmailMfaCase {
            case: "an ESSENTIALS pool sending through the built-in account",
            tier: Some("ESSENTIALS"),
            email_configuration: built_in.clone(),
            refused_with: Some((
                "InvalidParameterException",
                EMAIL_MFA_DEFAULT_SENDER.to_string(),
            )),
        },
        EmailMfaCase {
            case: "a PLUS pool sending through the built-in account",
            tier: Some("PLUS"),
            email_configuration: built_in.clone(),
            refused_with: Some((
                "InvalidParameterException",
                EMAIL_MFA_DEFAULT_SENDER.to_string(),
            )),
        },
        EmailMfaCase {
            case: "a pool on the plan a create that names none is put on, sending through the \
                   built-in account",
            tier: None,
            email_configuration: built_in,
            refused_with: Some((
                "InvalidParameterException",
                EMAIL_MFA_DEFAULT_SENDER.to_string(),
            )),
        },
        EmailMfaCase {
            case: "an ESSENTIALS pool sending through the caller's own Amazon SES",
            tier: Some("ESSENTIALS"),
            email_configuration: own_amazon_ses.clone(),
            refused_with: None,
        },
        EmailMfaCase {
            case: "a PLUS pool sending through the caller's own Amazon SES",
            tier: Some("PLUS"),
            email_configuration: own_amazon_ses,
            refused_with: None,
        },
    ]
}

#[tokio::test]
async fn email_mfa_needs_the_plan_and_the_sender_that_can_deliver_it() {
    let router = router();
    let email_mfa = json!({
        "Message": "Your verification code is {####}",
        "Subject": "Your verification code",
    });

    for (index, row) in email_mfa_cases().into_iter().enumerate() {
        let case = row.case;
        let mut members = json!({ "EmailConfiguration": row.email_configuration });
        if let Some(tier) = row.tier {
            members["UserPoolTier"] = json!(tier);
        }
        let user_pool_id = pool_sending_with(
            &router,
            REACHABLE_REGION,
            &format!("email-mfa-{index}"),
            members,
        )
        .await;

        let (status, payload) = call(
            &router,
            REACHABLE_REGION,
            "SetUserPoolMfaConfig",
            &json!({
                "UserPoolId": user_pool_id,
                "MfaConfiguration": "OPTIONAL",
                "EmailMfaConfiguration": email_mfa,
            }),
        )
        .await;
        let stored = ok(
            &router,
            REACHABLE_REGION,
            "GetUserPoolMfaConfig",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;

        match row.refused_with {
            Some((code, message)) => {
                assert_eq!(
                    (status, refusal(&payload)),
                    (400, (code.to_string(), message)),
                    "case {case:?}: SetUserPoolMfaConfig must refuse email MFA here, got {status} \
                     with {payload}"
                );
                // A refused call leaves the pool's MFA configuration as it was.
                assert_eq!(
                    stored["EmailMfaConfiguration"],
                    Value::Null,
                    "case {case:?}: a refused call configures no email MFA, got {stored}"
                );
                assert_eq!(
                    stored["MfaConfiguration"],
                    json!("OFF"),
                    "case {case:?}: a refused call leaves the pool's MFA mode as it was, got \
                     {stored}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: SetUserPoolMfaConfig must configure email MFA here, got \
                     {status} with {payload}"
                );
                // Read back through the pool's own reader: what was stored is what the
                // call answered.
                assert_eq!(
                    stored["EmailMfaConfiguration"], email_mfa,
                    "case {case:?}: the pool must hold the email MFA it was configured with, got \
                     {stored}"
                );
                assert_eq!(
                    stored["MfaConfiguration"],
                    json!("OPTIONAL"),
                    "case {case:?}: the pool must hold the MFA mode it was configured with, got \
                     {stored}"
                );
            }
        }
    }
}
