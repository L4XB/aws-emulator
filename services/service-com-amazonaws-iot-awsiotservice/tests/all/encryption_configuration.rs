// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the account's ENCRYPTION CONFIGURATION:
//! `UpdateEncryptionConfiguration` and the `DescribeEncryptionConfiguration` reader that
//! proves what it persisted.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal function's return value.
//!
//! The rule under test: an account-wide configuration both operations address with no
//! resource name (`PATCH /encryption-configuration` and `GET /encryption-configuration`,
//! `smithy_query(query="operation",operation="DescribeEncryptionConfiguration,UpdateEncryptionConfiguration")`)
//! is ONE record. The reader reports it for an account that has never written it — "By
//! default, Amazon Web Services IoT Core encrypts your data at rest using Amazon Web
//! Services owned keys", so that account reports `AWS_OWNED_KMS_KEY` and names no key and
//! no role — and each update states the selection in FULL, since `encryptionType` is the
//! request's one required member: the customer managed type IS the pair of the KMS key
//! the data is encrypted under and the role Amazon Web Services IoT Core "assumed … to
//! call KMS on behalf of the customer", so a selection of it that names either of them is
//! refused, and so is one that names either BESIDE the Amazon Web Services owned key,
//! which uses neither. The reader dates the configuration either way
//! (`lastModifiedDate`, "The date when encryption configuration is last updated"), since
//! the account has held one since its record came into being. `configurationDetails` is
//! "the status information of the Key Management Service (KMS) key and the KMS access
//! role", so it is reported only by a configuration that HOLDS those two and left out
//! where the Amazon Web Services owned key is in force.
//!
//! The table spans what that rule generalises over rather than one recorded request:
//! which type is selected, whether the key and the role are supplied, absent or blank,
//! the form and the length of each ARN including the published bound and one past it, and
//! the record the account starts from (never written, written under a customer managed
//! key, and written back to the Amazon Web Services owned key).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. The configuration is
/// account-wide, so no assertion depends on it.
const REGION: &str = "eu-west-1";

/// The account every ARN in this suite names: the one this emulator signs for.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// The error shape this plane models for a request it will not accept
/// (`smithy_query(query="operation",operation="UpdateEncryptionConfiguration")` lists
/// `InvalidRequestException`, HTTP 400), as it is NAMED on the wire: this service's
/// shapes carry the API doc namespace in `x-amzn-errortype`.
const INVALID_REQUEST_EXCEPTION: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// `EncryptionType`'s two members
/// (`smithy_query(query="shape",shape="EncryptionType")`).
const AWS_OWNED: &str = "AWS_OWNED_KMS_KEY";
const CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED_KMS_KEY";

/// The published maximum length of `kmsKeyArn` and of `kmsAccessRoleArn`: both target
/// strings of length 0..2048 with no pattern
/// (`smithy_query(query="operation",operation="UpdateEncryptionConfiguration")`).
const ARN_MAX_LENGTH: usize = 2048;

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name:
/// the scope is how the router picks the claiming service. The signature itself is never
/// checked here — the harness turns request authentication off, exactly as an
/// unauthenticated emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// A customer managed KMS key ARN of this account.
fn key_arn() -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/4e2f8c21-6f1a-4c55-9b7d-0a1b2c3d4e5f",
        account()
    )
}

/// A multi-Region KMS key ARN of this account, another admissible form of the same
/// member: a key ARN's id is opaque, so the suite does not test only one spelling of it.
fn multi_region_key_arn() -> String {
    format!("arn:aws:kms:{REGION}:{}:key/mrk-0123456789abcdef", account())
}

/// The KMS access role ARN of this account, by `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// An ARN of exactly `length` characters that still names the resource `prefix` opens
/// with, so a case at a published bound reaches it by padding the id rather than by
/// naming something else.
fn padded_to_length(prefix: &str, length: usize) -> String {
    let base = &prefix[..prefix.len().min(length)];
    format!("{base}{}", "0".repeat(length.saturating_sub(prefix.len())))
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name
    /// is qualified with.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// One member of the body, or `Value::Null` when the body carries none.
    fn member(&self, name: &str) -> Value {
        self.body.get(name).cloned().unwrap_or(Value::Null)
    }

    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The configuration the reader reports, reduced to the three members a caller
    /// selects: the type, the key and the access role.
    fn selection(&self) -> (Value, Value, Value) {
        (
            self.member("encryptionType"),
            self.member("kmsKeyArn"),
            self.member("kmsAccessRoleArn"),
        )
    }

    /// `lastModifiedDate` as the epoch-seconds number the restJson1 protocol carries it
    /// as, or `None` when the body reports none.
    fn last_modified_date(&self) -> Option<f64> {
        self.body.get("lastModifiedDate").and_then(Value::as_f64)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached
/// the way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// `UpdateEncryptionConfiguration`: `PATCH /encryption-configuration`.
    async fn update_configuration(&self, body: &Value) -> Reply {
        self.call("PATCH", "/encryption-configuration", Some(body))
            .await
    }

    /// `DescribeEncryptionConfiguration`: `GET /encryption-configuration`.
    async fn describe_configuration(&self) -> Reply {
        self.call("GET", "/encryption-configuration", None).await
    }
}

/// The `configurationDetails` a customer managed configuration in force reports: "To use
/// a customer managed KMS key, the value of `configurationStatus` must be `HEALTHY`", and
/// the modelled `errorCode` / `errorMessage` report why a key or a role is `UNHEALTHY`, so
/// a configuration that applies carries neither
/// (`smithy_query(query="shape",shape="ConfigurationDetails")`).
fn healthy() -> Value {
    json!({ "configurationStatus": "HEALTHY" })
}

/// One update this service accepts, and the configuration the reader must report after
/// it.
struct AcceptedUpdate {
    /// What this row is, for the assertion messages.
    case: String,
    /// The body the update carries.
    body: Value,
    /// The `encryptionType`, `kmsKeyArn` and `kmsAccessRoleArn` the reader must report.
    expected: (Value, Value, Value),
    /// The `configurationDetails` the reader must report, `Value::Null` for a
    /// configuration that holds no customer managed key whose health it could describe.
    expected_details: Value,
}

/// Every accepted row of the table, each applied to an account whose configuration has
/// never been written.
fn accepted_updates() -> Vec<AcceptedUpdate> {
    let key = key_arn();
    let multi_region = multi_region_key_arn();
    let role = role_arn("iot-kms-access");
    let other_role = role_arn("service-role/iot-core-kms");
    let longest_key = padded_to_length(&format!("{key}-"), ARN_MAX_LENGTH);
    let longest_role = padded_to_length(&format!("{role}-"), ARN_MAX_LENGTH);

    vec![
        AcceptedUpdate {
            case: "the AWS owned key, which uses no key and no role".to_string(),
            body: json!({ "encryptionType": AWS_OWNED }),
            expected: (json!(AWS_OWNED), Value::Null, Value::Null),
            expected_details: Value::Null,
        },
        AcceptedUpdate {
            case: "the AWS owned key with blank members, which supply nothing".to_string(),
            body: json!({ "encryptionType": AWS_OWNED, "kmsKeyArn": "", "kmsAccessRoleArn": "" }),
            expected: (json!(AWS_OWNED), Value::Null, Value::Null),
            expected_details: Value::Null,
        },
        AcceptedUpdate {
            case: "a customer managed key with its access role".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": key,
                "kmsAccessRoleArn": role,
            }),
            expected: (json!(CUSTOMER_MANAGED), json!(key), json!(role)),
            expected_details: healthy(),
        },
        AcceptedUpdate {
            case: "a multi-Region customer managed key under a role with a path".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": multi_region,
                "kmsAccessRoleArn": other_role,
            }),
            expected: (
                json!(CUSTOMER_MANAGED),
                json!(multi_region),
                json!(other_role),
            ),
            expected_details: healthy(),
        },
        AcceptedUpdate {
            // 2048 is the published maximum length of both members.
            case: "a key and a role at the published maximum length".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": longest_key,
                "kmsAccessRoleArn": longest_role,
            }),
            expected: (
                json!(CUSTOMER_MANAGED),
                json!(longest_key),
                json!(longest_role),
            ),
            expected_details: healthy(),
        },
    ]
}

/// What the update records is what the reader reports, over every accepted row — and the
/// read does not change what a later reader sees.
#[tokio::test]
async fn update_encryption_configuration_records_what_describe_reports() {
    for AcceptedUpdate {
        case,
        body,
        expected,
        expected_details,
    } in accepted_updates()
    {
        // A fresh emulator per row: each row starts from an account whose configuration
        // has never been written.
        let emulator = Emulator::new();

        let updated = emulator.update_configuration(&body).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must answer 200, got {updated:?}"
        );
        assert!(
            updated.body == Value::Null || updated.body == json!({}),
            "case {case:?}: the update's response binds no members, got {updated:?}"
        );

        let read = emulator.describe_configuration().await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must answer 200, got {read:?}"
        );
        assert_eq!(
            read.selection(),
            expected,
            "case {case:?}: expected {expected:?}, got {read:?}"
        );
        assert_eq!(
            read.member("configurationDetails"),
            expected_details,
            "case {case:?}: expected {expected_details:?}, got {read:?}"
        );
        assert!(
            read.last_modified_date().is_some(),
            "case {case:?}: a written configuration must report when it was written, got {read:?}"
        );

        let read_again = emulator.describe_configuration().await;
        assert_eq!(
            read_again.body, read.body,
            "case {case:?}: the record must be stable across reads, got {read_again:?}"
        );
    }
}

/// An account that has never written the configuration still HAS one: the reader reports
/// the Amazon Web Services owned key, names no key and no role, and dates the record it
/// has held since the account did — instead of refusing or leaving the date out.
#[tokio::test]
async fn an_unwritten_configuration_reports_the_aws_owned_key() {
    let emulator = Emulator::new();
    let mut dated = None;

    for attempt in ["first read", "second read"] {
        let read = emulator.describe_configuration().await;
        assert_eq!(
            read.status, 200,
            "case {attempt:?}: an unconfigured account must be reported, got {read:?}"
        );
        assert_eq!(
            read.selection(),
            (json!(AWS_OWNED), Value::Null, Value::Null),
            "case {attempt:?}: expected the AWS owned key and no key or role, got {read:?}"
        );
        // `configurationDetails` is "the status information of the Key Management Service
        // (KMS) key and the KMS access role" — this account holds neither, so there is
        // nothing for the member to report and the body carries none of it.
        assert_eq!(
            read.member("configurationDetails"),
            Value::Null,
            "case {attempt:?}: expected no KMS health block, got {read:?}"
        );
        let reported = read.last_modified_date().unwrap_or_else(|| {
            panic!("case {attempt:?}: expected a modification date, got {read:?}")
        });
        // Reading the configuration changes nothing, the date included: a later caller
        // sees exactly what the first one saw.
        if let Some(first) = dated {
            assert_eq!(
                reported, first,
                "case {attempt:?}: expected the date {first} every reader sees, got {reported}"
            );
        }
        dated = Some(reported);
    }
}

/// One update this service will not accept, and the sentence it is refused with.
struct RefusedUpdate {
    /// What this row is, for the assertion messages.
    case: String,
    /// The body the update carries.
    body: Value,
    /// The refusal's `message`, or `None` for a row the boundary validator refuses
    /// before the handler runs (whose clause is the validator's, not this plane's).
    message: Option<String>,
}

/// Every refused row of the table: the pairing broken in each direction, under values
/// that name no key or no role at all, and past a published length bound.
fn refused_updates() -> Vec<RefusedUpdate> {
    let key = key_arn();
    let role = role_arn("iot-kms-access");
    let past_the_maximum = padded_to_length(&format!("{key}-"), ARN_MAX_LENGTH + 1);

    vec![
        RefusedUpdate {
            case: "customer managed naming neither the key nor the role".to_string(),
            body: json!({ "encryptionType": CUSTOMER_MANAGED }),
            message: Some(format!(
                "kmsKeyArn and kmsAccessRoleArn are required when encryptionType is \
                 {CUSTOMER_MANAGED}"
            )),
        },
        RefusedUpdate {
            case: "customer managed without the key".to_string(),
            body: json!({ "encryptionType": CUSTOMER_MANAGED, "kmsAccessRoleArn": role }),
            message: Some(format!(
                "kmsKeyArn is required when encryptionType is {CUSTOMER_MANAGED}"
            )),
        },
        RefusedUpdate {
            case: "customer managed with a blank key, which supplies none".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": "   ",
                "kmsAccessRoleArn": role,
            }),
            message: Some(format!(
                "kmsKeyArn is required when encryptionType is {CUSTOMER_MANAGED}"
            )),
        },
        RefusedUpdate {
            case: "customer managed without the access role".to_string(),
            body: json!({ "encryptionType": CUSTOMER_MANAGED, "kmsKeyArn": key }),
            message: Some(format!(
                "kmsAccessRoleArn is required when encryptionType is {CUSTOMER_MANAGED}"
            )),
        },
        RefusedUpdate {
            case: "the AWS owned key with a customer managed key beside it".to_string(),
            body: json!({ "encryptionType": AWS_OWNED, "kmsKeyArn": key }),
            message: Some(format!(
                "kmsKeyArn must be omitted when encryptionType is {AWS_OWNED}"
            )),
        },
        RefusedUpdate {
            case: "the AWS owned key with an access role beside it".to_string(),
            body: json!({ "encryptionType": AWS_OWNED, "kmsAccessRoleArn": role }),
            message: Some(format!(
                "kmsAccessRoleArn must be omitted when encryptionType is {AWS_OWNED}"
            )),
        },
        RefusedUpdate {
            case: "the AWS owned key with both beside it".to_string(),
            body: json!({
                "encryptionType": AWS_OWNED,
                "kmsKeyArn": key,
                "kmsAccessRoleArn": role,
            }),
            message: Some(format!(
                "kmsKeyArn and kmsAccessRoleArn must be omitted when encryptionType is {AWS_OWNED}"
            )),
        },
        RefusedUpdate {
            case: "a key that is not the ARN of a KMS key".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": "my-favourite-key",
                "kmsAccessRoleArn": role,
            }),
            message: Some(
                "kmsKeyArn must be the ARN of a customer managed KMS key: my-favourite-key"
                    .to_string(),
            ),
        },
        RefusedUpdate {
            case: "a key ARN naming another service's resource".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": role,
                "kmsAccessRoleArn": role,
            }),
            message: Some(format!(
                "kmsKeyArn must be the ARN of a customer managed KMS key: {role}"
            )),
        },
        RefusedUpdate {
            case: "an access role that is the ARN of an IAM user".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": key,
                "kmsAccessRoleArn": format!("arn:aws:iam::{}:user/someone", account()),
            }),
            message: Some(format!(
                "kmsAccessRoleArn must be the ARN of an IAM role: arn:aws:iam::{}:user/someone",
                account()
            )),
        },
        RefusedUpdate {
            // 2048 is the published maximum length of `kmsKeyArn`, so this row is one
            // character past it and the boundary validator refuses it.
            case: "a key one character past the published maximum length".to_string(),
            body: json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": past_the_maximum,
                "kmsAccessRoleArn": role,
            }),
            message: None,
        },
    ]
}

/// A refused update persists NOTHING: the account keeps reporting the configuration the
/// last accepted update wrote — here the one it has never written.
#[tokio::test]
async fn a_selection_outside_the_rule_is_refused_and_persists_nothing() {
    for RefusedUpdate {
        case,
        body,
        message,
    } in refused_updates()
    {
        let emulator = Emulator::new();
        let before = emulator.describe_configuration().await;

        let refused = emulator.update_configuration(&body).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the update must be refused with 400, got {refused:?}"
        );
        if let Some(expected) = message {
            assert_eq!(
                refused.error_type.as_deref(),
                Some(INVALID_REQUEST_EXCEPTION),
                "case {case:?}: expected {INVALID_REQUEST_EXCEPTION}, got {refused:?}"
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }

        let read = emulator.describe_configuration().await;
        assert_eq!(
            read.selection(),
            (json!(AWS_OWNED), Value::Null, Value::Null),
            "case {case:?}: a refused update must persist nothing, got {read:?}"
        );
        assert_eq!(
            read.last_modified_date(),
            before.last_modified_date(),
            "case {case:?}: a refused update must date no change, got {read:?}"
        );
    }
}

/// Each update states the selection in FULL: one naming the Amazon Web Services owned key
/// drops the customer managed key and the access role a previous update selected, and the
/// modification date never runs backwards.
#[tokio::test]
async fn each_update_replaces_the_whole_selection() {
    let emulator = Emulator::new();
    let key = key_arn();
    let other_key = multi_region_key_arn();
    let role = role_arn("iot-kms-access");
    let other_role = role_arn("iot-core-kms");

    // (case, the body sent, what the reader must report afterwards, the
    // `configurationDetails` it must report with it)
    let steps = [
        (
            "a customer managed key with its access role",
            json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": key,
                "kmsAccessRoleArn": role,
            }),
            (json!(CUSTOMER_MANAGED), json!(key), json!(role)),
            healthy(),
        ),
        (
            "another key and another role replace both",
            json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": other_key,
                "kmsAccessRoleArn": other_role,
            }),
            (
                json!(CUSTOMER_MANAGED),
                json!(other_key),
                json!(other_role),
            ),
            healthy(),
        ),
        (
            "the AWS owned key drops the key and the role",
            json!({ "encryptionType": AWS_OWNED }),
            (json!(AWS_OWNED), Value::Null, Value::Null),
            // With the key and the role dropped, the health block goes with them.
            Value::Null,
        ),
        (
            "the customer managed key is selected again",
            json!({
                "encryptionType": CUSTOMER_MANAGED,
                "kmsKeyArn": key,
                "kmsAccessRoleArn": role,
            }),
            (json!(CUSTOMER_MANAGED), json!(key), json!(role)),
            healthy(),
        ),
    ];

    let mut previous_date = Some(
        emulator
            .describe_configuration()
            .await
            .last_modified_date()
            .expect("the unwritten configuration is dated"),
    );
    for (case, body, expected, expected_details) in steps {
        let updated = emulator.update_configuration(&body).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must answer 200, got {updated:?}"
        );

        let read = emulator.describe_configuration().await;
        assert_eq!(
            read.selection(),
            expected,
            "case {case:?}: expected {expected:?}, got {read:?}"
        );
        assert_eq!(
            read.member("configurationDetails"),
            expected_details,
            "case {case:?}: expected {expected_details:?}, got {read:?}"
        );
        let dated = read
            .last_modified_date()
            .unwrap_or_else(|| panic!("case {case:?}: expected a modification date, got {read:?}"));
        if let Some(earlier) = previous_date {
            assert!(
                dated >= earlier,
                "case {case:?}: expected a date no earlier than {earlier}, got {dated}"
            );
        }
        previous_date = Some(dated);
    }
}
