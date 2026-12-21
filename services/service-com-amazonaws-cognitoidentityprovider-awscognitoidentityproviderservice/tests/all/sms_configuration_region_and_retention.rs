// SPDX-License-Identifier: CC0-1.0

//! A user pool's SMS delivery configuration: the Region the service resolves for it, and what
//! an `UpdateUserPool` that says nothing about it leaves behind. Driven through the router
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`) and read back through
//! `DescribeUserPool`.
//!
//! Two rules, both about the ONE `SmsConfiguration` a pool holds — the member is settable "in
//! `CreateUserPool` and `UpdateUserPool`, or in `SetUserPoolMfaConfig`"
//! (`smithy_query(query="shape",shape="SmsMfaConfigType")`), so every row here is driven
//! through each of those three writers and read back from the one stored copy:
//!
//! * **The Region.** A stored configuration that names an Amazon SNS caller carries the
//!   Region of that integration: `SnsRegion` is "the Amazon Web Services Region to use with
//!   Amazon SNS integration. You can choose the same Region as your user pool, or a supported
//!   Legacy Amazon SNS alternate Region"
//!   (`smithy_query(query="doc",shape="SmsConfigurationType",member="SnsRegion")`), so the
//!   Region the request names is kept and a request that names none leaves the service to
//!   resolve it to the Region of the pool the configuration belongs to. A configuration with
//!   no Amazon SNS integration to resolve — one sending through Amazon Web Services End User
//!   Messaging, or naming no caller at all — is stored exactly as it was sent.
//!
//! * **What an omitted member keeps.** `SmsConfiguration` is the pool's SMS DELIVERY PATH
//!   rather than configuration the service holds a default for, so an `UpdateUserPool` that
//!   does not name it asks for no change to it and the pool keeps what it holds; an update
//!   that DOES name one replaces it whole.
//!
//! The rows differ along what the rules generalise over: which members the configuration
//! carries, which of the two delivery paths it names, which operation writes it, the Region
//! the call is made in, and — for the second rule — what else the update carries.
//!
//! Each assertion names its case and reports the value it saw.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The Amazon SNS caller role a pool's text messages are published through: "the ARN of the
/// IAM role in your Amazon Web Services account that Amazon Cognito will use to send SMS
/// messages" (`SmsConfigurationType.SnsCallerArn`).
const SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/sms-caller";

/// A second caller role, so a row can replace the stored one.
const OTHER_SNS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/other-sms-caller";

/// The Amazon Web Services End User Messaging caller, the OTHER path a pool can send through:
/// "in a user pool, provide either the Amazon SNS configuration (`SnsCallerArn`) or this
/// configuration, but not both" (`SmsConfigurationType.EumsSms`).
const EUMS_CALLER_ARN: &str = "arn:aws:iam::000000000000:role/eums-caller";

/// The Region most rows are driven in, and a second one, so the resolved Region is shown to
/// follow the pool rather than a constant.
const REGION: &str = "us-east-1";
const OTHER_REGION: &str = "us-west-2";

/// A Region a configuration can name for its Amazon SNS integration instead of the pool's own:
/// "Amazon Cognito resources in the Asia Pacific (Seoul) Amazon Web Services Region must use
/// your Amazon SNS configuration in the Asia Pacific (Tokyo) Region"
/// (`smithy_query(query="doc",shape="SmsConfigurationType",member="SnsRegion")`), which is
/// that documented alternate Region.
const ALTERNATE_SNS_REGION: &str = "ap-northeast-1";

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

/// Call `operation` with `body` in `region` and return its status and JSON response body.
///
/// A request's SigV4 credential scope is what names the Region it is made in and routes it to
/// this service; the signature is never checked here, since the suite turns request
/// authentication off.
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
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/\
                 aws4_request, SignedHeaders=host;x-amz-date, Signature=0000"
            ),
        )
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

/// Call `operation` in `region`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, region: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The pool `user_pool_id` names in `region`, as `DescribeUserPool` renders it.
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

/// A pool created in `region` with `members` merged into the create request, and its minted
/// id.
async fn pool_with(
    router: &MultiServiceRouter,
    region: &str,
    pool_name: &str,
    members: &Value,
) -> String {
    let mut request = json!({ "PoolName": pool_name });
    if let (Some(target), Some(carried)) = (request.as_object_mut(), members.as_object()) {
        for (name, value) in carried {
            target.insert(name.clone(), value.clone());
        }
    }
    let created = ok(router, region, "CreateUserPool", &request).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string()
}

/// Which operation writes the row's configuration. The member belongs to the pool, so all
/// three write the one stored copy every reader renders.
#[derive(Clone, Copy, Debug)]
enum Writer {
    /// `CreateUserPool`, which stores it with the new pool.
    Create,
    /// `UpdateUserPool`, which stores it on a pool that held none.
    Update,
    /// `SetUserPoolMfaConfig`, whose `SmsMfaConfiguration.SmsConfiguration` is the same
    /// pool-level member.
    SetMfaConfig,
}

impl Writer {
    /// A pool of `region` holding the configuration `sms_configuration`, written by this
    /// operation, and its minted id.
    async fn pool_holding(
        self,
        router: &MultiServiceRouter,
        region: &str,
        pool_name: &str,
        sms_configuration: &Value,
    ) -> String {
        match self {
            Self::Create => {
                pool_with(
                    router,
                    region,
                    pool_name,
                    &json!({ "SmsConfiguration": sms_configuration }),
                )
                .await
            }
            Self::Update => {
                let user_pool_id = pool_with(router, region, pool_name, &json!({})).await;
                ok(
                    router,
                    region,
                    "UpdateUserPool",
                    &json!({
                        "UserPoolId": &user_pool_id,
                        "SmsConfiguration": sms_configuration,
                    }),
                )
                .await;
                user_pool_id
            }
            Self::SetMfaConfig => {
                let user_pool_id = pool_with(router, region, pool_name, &json!({})).await;
                ok(
                    router,
                    region,
                    "SetUserPoolMfaConfig",
                    &json!({
                        "UserPoolId": &user_pool_id,
                        // The mode a configuration that names no caller is settable in, so
                        // every row below reaches the store rather than the MFA factor's own
                        // precondition.
                        "MfaConfiguration": "OFF",
                        "SmsMfaConfiguration": { "SmsConfiguration": sms_configuration },
                    }),
                )
                .await;
                user_pool_id
            }
        }
    }
}

/// One row: the configuration a write carries, the Region the call is made in, and the
/// configuration the pool must report afterwards.
struct RegionCase {
    case: &'static str,
    region: &'static str,
    sent: Value,
    stored: Value,
}

/// The table. The rows differ along which members the configuration carries, which of the two
/// delivery paths it names, whether it names a Region of its own, and the Region the call is
/// made in.
fn region_cases() -> Vec<RegionCase> {
    vec![
        RegionCase {
            case: "an Amazon SNS caller alone",
            region: REGION,
            sent: json!({ "SnsCallerArn": SNS_CALLER_ARN }),
            stored: json!({ "SnsCallerArn": SNS_CALLER_ARN, "SnsRegion": REGION }),
        },
        RegionCase {
            case: "an Amazon SNS caller and an external id",
            region: REGION,
            sent: json!({ "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant-one" }),
            stored: json!({
                "SnsCallerArn": SNS_CALLER_ARN,
                "ExternalId": "tenant-one",
                "SnsRegion": REGION
            }),
        },
        RegionCase {
            // The same configuration in another Region: the resolved Region follows the pool
            // the configuration belongs to rather than one fixed value.
            case: "an Amazon SNS caller and an external id, in another Region",
            region: OTHER_REGION,
            sent: json!({ "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant-two" }),
            stored: json!({
                "SnsCallerArn": SNS_CALLER_ARN,
                "ExternalId": "tenant-two",
                "SnsRegion": OTHER_REGION
            }),
        },
        RegionCase {
            // A Region the request names is the Region of the integration, whether or not it
            // is the pool's own.
            case: "an Amazon SNS caller naming an alternate Region of its own",
            region: REGION,
            sent: json!({ "SnsCallerArn": SNS_CALLER_ARN, "SnsRegion": ALTERNATE_SNS_REGION }),
            stored: json!({ "SnsCallerArn": SNS_CALLER_ARN, "SnsRegion": ALTERNATE_SNS_REGION }),
        },
        RegionCase {
            case: "an Amazon SNS caller naming the pool's own Region explicitly",
            region: OTHER_REGION,
            sent: json!({ "SnsCallerArn": SNS_CALLER_ARN, "SnsRegion": OTHER_REGION }),
            stored: json!({ "SnsCallerArn": SNS_CALLER_ARN, "SnsRegion": OTHER_REGION }),
        },
        RegionCase {
            // The other delivery path: there is no Amazon SNS integration to resolve a Region
            // for, so nothing is added.
            case: "an End User Messaging caller, which is not an Amazon SNS integration",
            region: REGION,
            sent: json!({
                "EumsSms": { "CallerArn": EUMS_CALLER_ARN, "OriginationIdentity": "+15550100" }
            }),
            stored: json!({
                "EumsSms": { "CallerArn": EUMS_CALLER_ARN, "OriginationIdentity": "+15550100" }
            }),
        },
        RegionCase {
            // A configuration that names nobody to send through names no integration either.
            case: "an external id with no caller at all",
            region: REGION,
            sent: json!({ "ExternalId": "tenant-three" }),
            stored: json!({ "ExternalId": "tenant-three" }),
        },
    ]
}

#[tokio::test]
async fn a_stored_sms_configuration_carries_the_region_of_its_amazon_sns_integration() {
    let router = router();

    for (index, case) in region_cases().iter().enumerate() {
        for writer in [Writer::Create, Writer::Update, Writer::SetMfaConfig] {
            let label = format!("{} written by {writer:?}", case.case);
            let user_pool_id = writer
                .pool_holding(
                    &router,
                    case.region,
                    &format!("sms-region-{index}-{writer:?}"),
                    &case.sent,
                )
                .await;
            let pool = described(&router, case.region, &user_pool_id).await;
            assert_eq!(
                pool.get("SmsConfiguration"),
                Some(&case.stored),
                "case {label:?}: the pool must report {}, got {pool}",
                case.stored
            );
        }
    }
}

#[tokio::test]
async fn an_update_that_does_not_name_the_sms_configuration_keeps_the_stored_one() {
    let router = router();

    // The configuration every row below starts from, stored by the create with the Region of
    // the pool resolved into it.
    let created_configuration = json!({
        "SnsCallerArn": SNS_CALLER_ARN,
        "ExternalId": "tenant-kept",
        "SnsRegion": REGION
    });

    // (case, the members the update carries beyond `UserPoolId`) — every row leaves
    // `SmsConfiguration` out, so none of them asks for a change to the pool's delivery path.
    let silent_updates: Vec<(&str, Value)> = vec![
        ("the pool id alone", json!({})),
        ("a renamed pool", json!({ "PoolName": "sms-kept-renamed" })),
        (
            "a tag write",
            json!({ "UserPoolTags": { "env": "updated" } }),
        ),
        (
            "a trigger configuration",
            json!({
                "LambdaConfig": {
                    "PreSignUp": "arn:aws:lambda:us-east-1:000000000000:function:pre-sign-up"
                }
            }),
        ),
        (
            "a password policy",
            json!({
                "Policies": {
                    "PasswordPolicy": { "MinimumLength": 10, "RequireSymbols": false }
                }
            }),
        ),
        (
            "a verification message template",
            json!({
                "VerificationMessageTemplate": {
                    "DefaultEmailOption": "CONFIRM_WITH_CODE",
                    "SmsMessage": "Your code is {####}"
                }
            }),
        ),
    ];

    for (index, (case, members)) in silent_updates.into_iter().enumerate() {
        let user_pool_id = pool_with(
            &router,
            REGION,
            &format!("sms-kept-{index}"),
            &json!({
                "SmsConfiguration": {
                    "SnsCallerArn": SNS_CALLER_ARN,
                    "ExternalId": "tenant-kept"
                }
            }),
        )
        .await;
        let before = described(&router, REGION, &user_pool_id).await;
        assert_eq!(
            before.get("SmsConfiguration"),
            Some(&created_configuration),
            "case {case:?}: the created pool must hold {created_configuration}, got {before}"
        );

        let mut request = members;
        request["UserPoolId"] = json!(&user_pool_id);
        ok(&router, REGION, "UpdateUserPool", &request).await;

        let after = described(&router, REGION, &user_pool_id).await;
        assert_eq!(
            after.get("SmsConfiguration"),
            Some(&created_configuration),
            "case {case:?}: an update that does not name the SMS configuration must keep \
             {created_configuration}, got {after}"
        );
    }

    // An update that DOES name one replaces it whole, with the Region resolved the same way.
    let user_pool_id = pool_with(
        &router,
        REGION,
        "sms-replaced",
        &json!({
            "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant-kept" }
        }),
    )
    .await;
    ok(
        &router,
        REGION,
        "UpdateUserPool",
        &json!({
            "UserPoolId": &user_pool_id,
            "SmsConfiguration": { "SnsCallerArn": OTHER_SNS_CALLER_ARN },
        }),
    )
    .await;
    let replaced = described(&router, REGION, &user_pool_id).await;
    assert_eq!(
        replaced.get("SmsConfiguration"),
        Some(&json!({ "SnsCallerArn": OTHER_SNS_CALLER_ARN, "SnsRegion": REGION })),
        "case \"a named configuration\": the update must replace the stored one whole, got \
         {replaced}"
    );

    // And an update naming a configuration that names NO caller leaves the pool with no
    // Amazon SNS caller to publish through — and so with no Region to report for one.
    ok(
        &router,
        REGION,
        "UpdateUserPool",
        &json!({ "UserPoolId": &user_pool_id, "SmsConfiguration": {} }),
    )
    .await;
    let cleared = described(&router, REGION, &user_pool_id).await;
    let caller = cleared
        .get("SmsConfiguration")
        .and_then(|sms| sms.get("SnsCallerArn"))
        .and_then(Value::as_str);
    assert!(
        caller.is_none_or(str::is_empty),
        "case \"a configuration naming no caller\": the pool must name no Amazon SNS caller, \
         got {cleared}"
    );
    let region = cleared
        .get("SmsConfiguration")
        .and_then(|sms| sms.get("SnsRegion"));
    assert_eq!(
        region, None,
        "case \"a configuration naming no caller\": a configuration with no Amazon SNS \
         integration reports no Region for one, got {cleared}"
    );
}

#[tokio::test]
async fn a_read_of_the_sms_configuration_can_be_written_back_unchanged() {
    let router = router();
    let case = "a DescribeUserPool -> UpdateUserPool round trip";

    let user_pool_id = pool_with(
        &router,
        OTHER_REGION,
        "sms-round-trip",
        &json!({
            "SmsConfiguration": { "SnsCallerArn": SNS_CALLER_ARN, "ExternalId": "tenant-trip" }
        }),
    )
    .await;
    let read = described(&router, OTHER_REGION, &user_pool_id).await;
    let configuration = read
        .get("SmsConfiguration")
        .unwrap_or_else(|| panic!("case {case:?}: the pool must hold an SmsConfiguration: {read}"))
        .clone();

    // The Region is part of what a read reports, so re-applying the read configuration cannot
    // drop it: the pool holds exactly what it held before.
    ok(
        &router,
        OTHER_REGION,
        "UpdateUserPool",
        &json!({ "UserPoolId": &user_pool_id, "SmsConfiguration": &configuration }),
    )
    .await;
    let again = described(&router, OTHER_REGION, &user_pool_id).await;
    assert_eq!(
        again.get("SmsConfiguration"),
        Some(&configuration),
        "case {case:?}: writing back what was read must leave {configuration}, got {again}"
    );
    assert_eq!(
        configuration.get("SnsRegion"),
        Some(&json!(OTHER_REGION)),
        "case {case:?}: the read must report the Region of the pool's Amazon SNS integration, \
         got {configuration}"
    );
}
