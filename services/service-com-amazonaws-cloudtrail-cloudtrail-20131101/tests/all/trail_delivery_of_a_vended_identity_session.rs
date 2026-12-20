// SPDX-License-Identifier: CC0-1.0

//! What a logging trail delivers for the call that VENDS a session out of an identity pool —
//! the one call of that data plane whose answer is a credential.
//!
//! Four services are mounted on ONE engine, because the behaviour spans them: CloudTrail holds
//! the trail and decides the delivery, Amazon Cognito Identity serves the pool's administration
//! and its data plane, the token service holds the session the vend mints, and the object store
//! is where the log files land. The bucket is created, policied, listed and READ through Amazon
//! S3's own API over the same in-process callback a handler uses, so a delivered record counts
//! only if the object store itself answers with the object carrying it.
//!
//! RULE: a call on the CONTENTS of an identity pool is delivered into a logging trail's bucket
//! exactly while one of that trail's advanced event selectors admits data events of the
//! identity-pool resource type — whatever that call ANSWERED — and the delivered document
//! carries the pool the call acted on with every secret the call presented or answered withheld.
//!
//! The rows span what the rule generalises over rather than the one call that motivated it: the
//! OPERATION of the data plane (minting an identity, and vending a session for it), the OUTCOME
//! (a vend a pool's role configuration serves, and the modelled refusal of a vend by a pool that
//! configures none) and the SELECTOR in force (one naming another resource type, then one naming
//! the identity-pool type) — the same calls under each, so the only thing a phase changes is
//! which resource type the trail's selector names.
//!
//! The neighbouring suites pin the rest of this surface:
//! `trail_log_file_delivery_of_data_events` reads one record of each of the five data-plane
//! operations under a Data-only selector with the vend REFUSED, and
//! `trail_delivery_of_identity_pool_calls` pins the management leg beside the data leg on one
//! trail. What this one adds is the SERVED vend: a call that answers a live session, which is the
//! shape no suite delivered before — so the record that names the credential, and withholds the
//! secret half of it, is read out of the bucket here.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{AMBIENT_ACCESS_KEY_ID, TARGET_PREFIX};

/// The Region every call below is signed for, which is the Region the trail is homed in and so
/// the Region its log files land under.
const REGION: &str = "us-east-1";

/// Amazon Cognito Identity's `X-Amz-Target` prefix (that service's model declares the service
/// shape `AWSCognitoIdentityService`) and its `sigv4Name`.
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityService";
const COGNITO_SIGNING_NAME: &str = "cognito-identity";

/// The `eventSource` CloudTrail stamps on an Amazon Cognito Identity record
/// (`smithy_query(query="service_info")` on that service -> `endpointPrefix: cognito-identity`).
const COGNITO_EVENT_SOURCE: &str = "cognito-identity.amazonaws.com";

/// The `eventCategory` of a call on a resource's contents.
const DATA_CATEGORY: &str = "Data";

/// The resource type an identity pool is named by in a record's `resources` and in an advanced
/// selector's `resources.type` field.
const IDENTITY_POOL_TYPE: &str = "AWS::Cognito::IdentityPool";

/// Another data-event resource type, naming a class this account never serves at all — no
/// function is created, let alone invoked, anywhere in this suite — which is what the trail's
/// FIRST selector admits.
const FUNCTION_TYPE: &str = "AWS::Lambda::Function";

/// The public login provider both fixture pools declare, and the token a client presents under
/// it. The token is a SECRET by the model (`LoginsMap`'s value targets the `@sensitive`
/// `IdentityProviderToken`), so no byte a consumer inflates may carry it.
const LOGIN_PROVIDER: &str = "graph.facebook.com";
const LOGIN_TOKEN: &str = "vended-session-token-must-not-be-delivered";

/// What CloudTrail writes in place of a value it withholds
/// (`service_common::management_events::HIDDEN_SENSITIVE_VALUE`).
const HIDDEN: &str = "HIDDEN_DUE_TO_SECURITY_REASONS";

/// The header a response names the request it answers in, lowercased as HTTP compares it.
const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The member a log file's document holds its records in, and what such a file's name ends with.
const RECORDS_MEMBER: &str = "Records";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// The error a pool that configures no role answers a vend with
/// (`smithy_query(query="operation", operation="GetCredentialsForIdentity")` declares it).
const INVALID_POOL_CONFIGURATION: &str = "InvalidIdentityPoolConfigurationException";

/// One answer as its caller reads it: the parsed body and the id the response named the request
/// by.
struct Answered {
    body: Value,
    request_id: String,
}

/// CloudTrail, Amazon Cognito Identity, the token service and the object store over one shared
/// engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the credential scope
        // is still carried, because it is what names the Region and the caller.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_cognitoidentity_awscognitoidentityservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self {
            router,
            callback,
            engine,
        }
    }

    /// One `X-Amz-Target` RPC call signed for `signing_name`: its status, parsed body and the id
    /// it was answered under.
    async fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Answered) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 \
             Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("x-amz-target", target)
            .header("content-type", "application/x-amz-json-1.1")
            .header("authorization", authorization)
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let request_id = response
            .headers()
            .get(REQUEST_ID_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (
            status,
            Answered {
                body: parsed,
                request_id,
            },
        )
    }

    /// One CloudTrail call that has to be served.
    async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Answered {
        let (status, answered) = self
            .rpc("cloudtrail", &format!("{TARGET_PREFIX}{operation}"), body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {status} with {}",
            answered.body
        );
        answered
    }

    /// One Amazon Cognito Identity call, served or refused: its status and its answer.
    async fn cognito_call(&self, operation: &str, body: &Value) -> (u16, Answered) {
        self.rpc(
            COGNITO_SIGNING_NAME,
            &format!("{COGNITO_TARGET_PREFIX}.{operation}"),
            body,
        )
        .await
    }

    /// One Amazon Cognito Identity call that has to be served.
    async fn cognito(&self, case: &str, operation: &str, body: &Value) -> Answered {
        let (status, answered) = self.cognito_call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {operation}, got {status} with {}",
            answered.body
        );
        answered
    }

    /// Seed `role_name` into the IAM store of the SAME shared engine, carrying the trust
    /// document an identity pool's role needs — the record `iam:CreateRole` writes — and answer
    /// its ARN.
    fn seed_role(&self, role_name: &str) -> String {
        use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
        let arn = iam::state::role_arn(iam::state::DEFAULT_PATH, role_name);
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Federated": COGNITO_EVENT_SOURCE},
                "Action": "sts:AssumeRoleWithWebIdentity",
            }],
        });
        let role = iam::ops::types::Role {
            path: iam::state::DEFAULT_PATH.to_string(),
            role_name: role_name.to_string(),
            role_id: format!("AROASEEDED{:0>11}", role_name.len()),
            arn: arn.clone(),
            create_date: aws_smithy_types::DateTime::from_secs(1_767_225_600),
            assume_role_policy_document: Some(trust.to_string()),
            description: None,
            max_session_duration: Some(43_200),
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        };
        self.engine
            .state::<iam::ComAmazonawsIamAwsidentitymanagementv20100508State>()
            .lock()
            .roles
            .insert(iam::state::name_key(role_name), role);
        arn
    }

    /// The Amazon S3 client, over the same in-process callback the delivery uses — built by the
    /// same shared constructor, so the reader's transport is the delivery's by construction.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create `bucket` and attach the policy CloudTrail's own documentation states for a trail's
    /// destination: the ACL check on the bucket, and the object write scoped to the AREA the
    /// trail delivers into, under the canned ACL the delivery carries.
    async fn log_bucket(&self, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Sid": "AWSCloudTrailAclCheck",
                    "Effect": "Allow",
                    "Principal": {"Service": "cloudtrail.amazonaws.com"},
                    "Action": "s3:GetBucketAcl",
                    "Resource": format!("arn:aws:s3:::{bucket}"),
                },
                {
                    "Sid": "AWSCloudTrailWrite",
                    "Effect": "Allow",
                    "Principal": {"Service": "cloudtrail.amazonaws.com"},
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{bucket}/AWSLogs/{}/*", account()),
                    "Condition": {
                        "StringEquals": {"s3:x-amz-acl": "bucket-owner-full-control"},
                    },
                },
            ],
        })
        .to_string();
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(policy)
            .send()
            .await
            .unwrap_or_else(|error| panic!("policying {bucket} must succeed, got {error:?}"));
    }

    /// Every record the trail delivered into its area, each with the whole document it arrived
    /// in — which is where a secret would show up if one had been delivered.
    async fn delivered(&self, bucket: &str) -> Vec<(String, Value)> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(bucket)
            .prefix(delivery_area())
            .send()
            .await
            .unwrap_or_else(|error| panic!("listing {bucket} must succeed, got {error:?}"));
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        let mut delivered = Vec::new();
        for key in keys {
            assert!(
                key.ends_with(LOG_FILE_SUFFIX),
                "case \"a delivered object\": expected a {LOG_FILE_SUFFIX} log file under {:?}, \
                 got {key:?}",
                delivery_area()
            );
            let object = self
                .s3()
                .get_object()
                .bucket(bucket)
                .key(&key)
                .send()
                .await
                .unwrap_or_else(|error| panic!("reading {key} must succeed, got {error:?}"));
            let body = object
                .body
                .collect()
                .await
                .unwrap_or_else(|error| panic!("reading {key}'s body must succeed, got {error:?}"))
                .into_bytes();
            let mut document = String::new();
            flate2::read::GzDecoder::new(body.as_ref())
                .read_to_string(&mut document)
                .unwrap_or_else(|error| panic!("{key} must inflate, got {error}"));
            let parsed: Value = serde_json::from_str(&document)
                .unwrap_or_else(|error| panic!("{key} must inflate to JSON, got {error}"));
            let records = parsed
                .get(RECORDS_MEMBER)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| panic!("{key} must hold {RECORDS_MEMBER}, got {parsed}"));
            for record in records {
                delivered.push((document.clone(), record));
            }
        }
        delivered
    }
}

/// The account every trail, bucket, pool and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The area a trail carrying NO key prefix delivers this Region's calls into:
/// `AWSLogs/<account-id>/CloudTrail/<region>/`.
fn delivery_area() -> String {
    format!("AWSLogs/{}/CloudTrail/{REGION}/", account())
}

/// The ARN of the identity pool `pool_id`: how a record names the resource a data call acted on.
fn pool_arn(pool_id: &str) -> String {
    format!(
        "arn:aws:cognito-identity:{REGION}:{}:identitypool/{pool_id}",
        account()
    )
}

/// The text a record holds at `member`, or `""` for one that holds none.
fn text(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One advanced event selector admitting the data events of one resource type, as
/// `AdvancedEventSelector` carries it: the category, and the type of the resource the call acted
/// on. Nothing of the `Management` category is named, so only a data event can reach the trail.
fn data_event_selector(name: &str, resource_type: &str) -> Value {
    json!([{
        "Name": name,
        "FieldSelectors": [
            {"Field": "eventCategory", "Equals": [DATA_CATEGORY]},
            {"Field": "resources.type", "Equals": [resource_type]},
        ],
    }])
}

/// One pool of the account: it declares the public provider the identity flow presents a login
/// under, and points at `role` when one is given.
async fn fixture_pool(emulator: &Emulator, name: &str, role: Option<&str>) -> String {
    let created = emulator
        .cognito(
            "setup",
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": false,
                "SupportedLoginProviders": {LOGIN_PROVIDER: "declared-app-id"},
            }),
        )
        .await;
    let pool_id = created.body["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "CreateIdentityPool must answer an IdentityPoolId, got {}",
                created.body
            )
        })
        .to_string();
    if let Some(role) = role {
        emulator
            .cognito(
                "setup",
                "SetIdentityPoolRoles",
                &json!({"IdentityPoolId": &pool_id, "Roles": {"authenticated": role}}),
            )
            .await;
    }
    pool_id
}

/// One call of the data plane a row makes, and what it was answered.
struct Call {
    /// The case the row is, named in every assertion it makes.
    case: &'static str,
    /// The operation called, which is also the `eventName` its record carries.
    operation: &'static str,
    /// The pool the call acted on, which the record names as its one resource.
    pool_id: String,
    /// The id the caller was answered under, which joins the record to this call.
    request_id: String,
    /// The error code the caller was answered with, for a call the pool's configuration refused.
    refused_as: Option<&'static str>,
    /// Every secret this call presented or was answered with, none of which may reach a
    /// delivered byte.
    secrets: Vec<String>,
}

/// Mint an identity in `pool_id` and vend a session for it, answering the two calls as rows.
///
/// `served` says whether the pool configures a role, which is what decides whether the vend is
/// served or refused: "if you don't provide this value, Amazon Cognito returns an error"
/// (`GetCredentialsForIdentity` answers `InvalidIdentityPoolConfigurationException` for a pool
/// that configures none).
async fn identity_round(
    emulator: &Emulator,
    case_mint: &'static str,
    case_vend: &'static str,
    pool_id: &str,
    served: bool,
) -> Vec<Call> {
    let minted = emulator
        .cognito(
            case_mint,
            "GetId",
            &json!({
                "IdentityPoolId": pool_id,
                "Logins": {LOGIN_PROVIDER: LOGIN_TOKEN},
            }),
        )
        .await;
    let identity_id = minted.body["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("GetId must answer an IdentityId, got {}", minted.body))
        .to_string();
    let (vend_status, vended) = emulator
        .cognito_call(
            "GetCredentialsForIdentity",
            &json!({
                "IdentityId": &identity_id,
                "Logins": {LOGIN_PROVIDER: LOGIN_TOKEN},
            }),
        )
        .await;
    let mut secrets = vec![LOGIN_TOKEN.to_string()];
    let refused_as = if served {
        assert_eq!(
            vend_status, 200,
            "case {case_vend:?}: a pool configuring a role vends, got {vend_status} with {}",
            vended.body
        );
        // The SECRET half of the session the vend answered: the one member of a credential no
        // record may carry (`Credentials$SecretKey` is `@sensitive` in this model).
        let secret_key = vended.body["Credentials"]["SecretKey"]
            .as_str()
            .unwrap_or_else(|| panic!("a served vend answers a SecretKey, got {}", vended.body))
            .to_string();
        secrets.push(secret_key);
        None
    } else {
        assert_ne!(
            vend_status, 200,
            "case {case_vend:?}: a pool configuring no role cannot vend, got {}",
            vended.body
        );
        let class = vended.body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            class, INVALID_POOL_CONFIGURATION,
            "case {case_vend:?}: expected {INVALID_POOL_CONFIGURATION}, got {}",
            vended.body
        );
        Some(INVALID_POOL_CONFIGURATION)
    };
    vec![
        Call {
            case: case_mint,
            operation: "GetId",
            pool_id: pool_id.to_string(),
            request_id: minted.request_id,
            refused_as: None,
            secrets: vec![LOGIN_TOKEN.to_string()],
        },
        Call {
            case: case_vend,
            operation: "GetCredentialsForIdentity",
            pool_id: pool_id.to_string(),
            request_id: vended.request_id,
            refused_as,
            secrets,
        },
    ]
}

/// Assert the record delivered for `call` is the one the account's CloudTrail writes for a DATA
/// event of this service: the serving service, the operation, the category and its
/// `managementEvent` flag, the Region and the account, the pool the call acted on as the event's
/// one resource, the OUTCOME the caller was answered with, and every secret withheld from the
/// whole file.
fn assert_data_record(call: &Call, document: &str, record: &Value) {
    let case = call.case;
    assert_eq!(
        (
            text(record, "eventName").as_str(),
            text(record, "eventSource").as_str(),
            text(record, "eventCategory").as_str(),
            record.get("managementEvent"),
        ),
        (
            call.operation,
            COGNITO_EVENT_SOURCE,
            DATA_CATEGORY,
            Some(&json!(false)),
        ),
        "case {case:?}: expected the {DATA_CATEGORY} record of {} by {COGNITO_EVENT_SOURCE}, got \
         {record}",
        call.operation
    );
    assert_eq!(
        (
            text(record, "awsRegion").as_str(),
            text(record, "recipientAccountId").as_str(),
        ),
        (REGION, account().as_str()),
        "case {case:?}: expected the account's own record of this Region, got {record}"
    );
    assert_eq!(
        record.get("resources"),
        Some(&json!([{
            "accountId": account(),
            "type": IDENTITY_POOL_TYPE,
            "ARN": pool_arn(&call.pool_id),
        }])),
        "case {case:?}: expected the pool the call acted on as the event's one resource, got \
         {record}"
    );
    match call.refused_as {
        Some(error_code) => assert_eq!(
            record.get("errorCode"),
            Some(&json!(error_code)),
            "case {case:?}: expected the record to carry the refusal the caller was answered \
             with, got {record}"
        ),
        None => assert_eq!(
            record.get("errorCode"),
            None,
            "case {case:?}: expected a served call to be recorded with no error, got {record}"
        ),
    }
    assert_eq!(
        record.pointer("/requestParameters/logins"),
        Some(&json!({LOGIN_PROVIDER: HIDDEN})),
        "case {case:?}: expected the presented provider keyed to the redaction literal, got \
         {record}"
    );
    for secret in &call.secrets {
        assert!(
            !document.contains(secret.as_str()),
            "case {case:?}: no delivered byte may carry the secret {secret:?}, got {document}"
        );
    }
}

/// RULE: a call on the CONTENTS of an identity pool — whatever it answered — is delivered into a
/// logging trail's bucket exactly while one of that trail's advanced event selectors admits data
/// events of the identity-pool resource type, with the pool it acted on named and every secret
/// withheld.
#[tokio::test]
async fn a_trail_delivers_a_vended_identity_session_only_once_a_selector_names_the_pool_type() {
    let emulator = Emulator::new();
    let bucket = "vended-session-trail-delivery";
    let trail = "vended-session-trail";
    emulator.log_bucket(bucket).await;
    emulator
        .cloudtrail(
            "setup",
            "CreateTrail",
            &json!({
                "Name": trail,
                "S3BucketName": bucket,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        )
        .await;
    // The selector in force for the FIRST phase names a resource type this account never serves,
    // and names no management category at all — so only a data event of that type could reach
    // this trail, and nothing in this suite is one. It is installed before the trail logs
    // anything, so every object under the area is a record the selector in force admitted.
    let elsewhere = data_event_selector("functions-only", FUNCTION_TYPE);
    let put = emulator
        .cloudtrail(
            "a selector naming another resource type",
            "PutEventSelectors",
            &json!({"TrailName": trail, "AdvancedEventSelectors": elsewhere}),
        )
        .await;
    assert_eq!(
        put.body["AdvancedEventSelectors"], elsewhere,
        "case \"a selector naming another resource type\": PutEventSelectors must echo it, got {}",
        put.body
    );
    emulator
        .cloudtrail("setup", "StartLogging", &json!({"Name": trail}))
        .await;

    // Two pools, differing along the one thing that decides whether a vend is served: the role
    // the pool points at.
    let role = emulator.seed_role("vended-session-authenticated");
    let with_role = fixture_pool(&emulator, "vend-served", Some(&role)).await;
    let without_role = fixture_pool(&emulator, "vend-refused", None).await;

    // PHASE ONE: the same calls while the only selector of the account names another resource
    // type. Nothing may reach the trail's area, which only a data event can reach at all.
    let mut withheld = identity_round(
        &emulator,
        "a mint while no selector names the pool type",
        "a served vend while no selector names the pool type",
        &with_role,
        true,
    )
    .await;
    withheld.extend(
        identity_round(
            &emulator,
            "a mint on a pool configuring no role, no selector naming the pool type",
            "a refused vend while no selector names the pool type",
            &without_role,
            false,
        )
        .await,
    );
    let delivered = emulator.delivered(bucket).await;
    assert!(
        delivered.is_empty(),
        "case \"a data call no selector of the account names\": expected nothing delivered under \
         {:?}, got {} record(s)",
        delivery_area(),
        delivered.len()
    );

    // The selector that names identity-pool data events, read back verbatim.
    let naming = data_event_selector("identity-pools", IDENTITY_POOL_TYPE);
    let put = emulator
        .cloudtrail(
            "the identity-pool data selector",
            "PutEventSelectors",
            &json!({"TrailName": trail, "AdvancedEventSelectors": naming}),
        )
        .await;
    assert_eq!(
        put.body["AdvancedEventSelectors"], naming,
        "case \"the identity-pool data selector\": PutEventSelectors must echo it, got {}",
        put.body
    );
    let read = emulator
        .cloudtrail(
            "the identity-pool data selector",
            "GetEventSelectors",
            &json!({"TrailName": trail}),
        )
        .await;
    assert_eq!(
        read.body["AdvancedEventSelectors"], naming,
        "case \"the identity-pool data selector\": GetEventSelectors must report it verbatim, got \
         {}",
        read.body
    );

    // PHASE TWO: the identical calls against pools the selector now names.
    let mut named = identity_round(
        &emulator,
        "a mint under the identity-pool data selector",
        "a served vend under the identity-pool data selector",
        &with_role,
        true,
    )
    .await;
    named.extend(
        identity_round(
            &emulator,
            "a mint on a pool configuring no role, under the identity-pool data selector",
            "a refused vend under the identity-pool data selector",
            &without_role,
            false,
        )
        .await,
    );

    let delivered = emulator.delivered(bucket).await;
    for call in &named {
        let found = delivered
            .iter()
            .find(|(_, record)| text(record, "requestID") == call.request_id);
        let Some((document, record)) = found else {
            let observed: Vec<String> = delivered
                .iter()
                .map(|(_, record)| {
                    format!(
                        "{}:{}",
                        text(record, "eventName"),
                        text(record, "requestID")
                    )
                })
                .collect();
            panic!(
                "case {:?}: expected the record of the call answered as {:?} delivered, got \
                 records of {observed:?}",
                call.case, call.request_id
            );
        };
        assert_data_record(call, document, record);
    }

    // And the calls made BEFORE the selector named the pool type are in none of those files: a
    // record of them that arrived late would be found here, after the later calls' own records
    // have shown that a delivery is made while its call is being served.
    for call in &withheld {
        let late = delivered
            .iter()
            .find(|(_, record)| text(record, "requestID") == call.request_id);
        assert!(
            late.is_none(),
            "case {:?}: expected the call answered as {:?} delivered nowhere, got {:?}",
            call.case,
            call.request_id,
            late.map(|(_, record)| record.clone())
        );
    }
    for (document, _) in &delivered {
        for secret in named.iter().chain(withheld.iter()).flat_map(|call| &call.secrets) {
            assert!(
                !document.contains(secret.as_str()),
                "case \"every delivered file\": no delivered byte may carry the secret \
                 {secret:?}, got {document}"
            );
        }
    }
}
