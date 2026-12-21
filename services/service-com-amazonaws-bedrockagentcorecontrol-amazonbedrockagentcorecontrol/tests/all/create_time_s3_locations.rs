// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 locations a create of this control plane is CONFIGURED WITH are RESOLVED
//! while the call is served, and a request whose location the object store cannot serve is
//! refused `ValidationException` (HTTP 400) with nothing persisted.
//!
//! THE RULE under test, one level above any one member: which question settles a location
//! follows what the service does with it.
//!
//! * A location the service READS has to HOLD the object. That covers the enterprise policy
//!   files a browser installs (`CreateBrowser$enterprisePolicies`), the API or tool schema a
//!   gateway target exposes its tools from and the private CA certificate its TLS
//!   verification stands on (`CreateGatewayTarget`/`UpdateGatewayTarget`'s
//!   `targetConfiguration` and `certificateConfigurations`).
//! * A location the service WRITES into has to be WRITABLE, so the service writes into it:
//!   `CreateBrowser$recording.s3Location` is where browser session recordings are delivered,
//!   so the create stores one object under the prefix it names — which is how an operator
//!   sees in a listing that the destination was reached — and a destination the browser's
//!   execution role may not write into is refused instead.
//!
//! Only what the object store ANSWERED refuses a request: an emulator assembled with no
//! object storage to ask establishes nothing, which the last test pins.
//!
//! Every suite here mounts the object-storage service — and, where a row is about a role's
//! permissions, IAM — beside this one on ONE engine, which is what the assembled emulator
//! does, and stores the objects it expects a request to find through object storage's own
//! front door. So the object a create resolves, and the object a create writes, are object
//! storage's own.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The Region every request in this suite is signed for. Not the emulator's default, so the
/// object-storage endpoint the handler resolves a location at is the one the REQUEST named
/// rather than a constant.
const REGION: &str = "us-west-2";

/// The inline policy name every granted role carries, as `iam:PutRolePolicy` stores one.
const POLICY_NAME: &str = "recording-grant";

/// How long a row waits for the gateway's clock-owed transition at the most, and how long it
/// pauses between two reads while it waits: the wait is for the CONDITION, so a host slower
/// than this one only reads again instead of failing.
const POLL_DEADLINE: Duration = Duration::from_secs(30);
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// This emulator, with the services a row needs mounted beside the control plane on the one
/// shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    object_storage: bool,
}

impl Emulator {
    /// An emulator with object storage and IAM answering, which is what the assembled
    /// emulator is.
    fn assembled() -> Self {
        Self::over_engine(true)
    }

    /// An emulator with ONLY the control plane mounted: nothing can be asked about a caller's
    /// object.
    fn without_object_storage() -> Self {
        Self::over_engine(false)
    }

    fn over_engine(object_storage: bool) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator, so the suite exercises routing and the
        // handlers rather than this process's SigV4 keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        if object_storage {
            router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
                Arc::clone(&engine),
            ));
            router.register_service(
                service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                    Arc::clone(&engine),
                ),
            );
        }
        Self {
            router,
            engine,
            object_storage,
        }
    }

    /// One `restJson1` request to the control plane, signed for [`REGION`] — which is what
    /// the router routes on and what the handlers read the Region from.
    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261022/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization)
            .header("host", "bedrock-agentcore-control.amazonaws.com");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        Answer::of(self.router.dispatch(request).await)
    }

    async fn create_browser(&self, body: &Value) -> Answer {
        self.call("PUT", "/browsers", Some(body)).await
    }

    async fn list_browsers(&self) -> Answer {
        self.call("POST", "/browsers", None).await
    }

    async fn create_target(&self, gateway: &str, body: &Value) -> Answer {
        self.call("POST", &format!("/gateways/{gateway}/targets/"), Some(body))
            .await
    }

    async fn update_target(&self, gateway: &str, target: &str, body: &Value) -> Answer {
        self.call(
            "PUT",
            &format!("/gateways/{gateway}/targets/{target}/"),
            Some(body),
        )
        .await
    }

    /// Create a gateway and hand back its `gatewayId`, waited out to `READY`: a gateway takes
    /// a target only once the clock-owed transition out of `CREATING` has come due.
    async fn settled_gateway(&self, name: &str) -> String {
        let created = self
            .call(
                "POST",
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": format!(
                        "arn:aws:iam::{}:role/GatewayRole", ::engine::emulator_account_id()
                    ),
                    "authorizerType": "AWS_IAM",
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup CreateGateway: expected HTTP 202, got {} and body {}",
            created.status, created.body
        );
        let gateway_id = created.body["gatewayId"]
            .as_str()
            .expect("the create reports a gatewayId")
            .to_string();
        // The transition is the clock's, so the wait looks for the CONDITION rather than for
        // a fixed time.
        let started = Instant::now();
        loop {
            let read = self.call("GET", &format!("/gateways/{gateway_id}/"), None).await;
            if read.body["status"] == json!("READY") {
                break;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup CreateGateway: the gateway never settled to READY, last read {}",
                read.body
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
        gateway_id
    }

    /// One path-style request to object storage's front door. Object storage is a REST
    /// service: the bucket and the key live in the URI and the body is the object's own
    /// bytes, so this is a raw request. The credential scope names `s3`, which is what the
    /// router claims on.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, Bytes) {
        assert!(
            self.object_storage,
            "an emulator built without object storage cannot be reached for objects"
        );
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261022/{REGION}/s3/aws4_request, \
             SignedHeaders=host, Signature=abc"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", authorization)
            .body(Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().clone())
    }

    /// Create `bucket`, so a location naming it resolves to a bucket object storage holds.
    async fn put_bucket(&self, bucket: &str) {
        let (created, _) = self
            .s3(
                "PUT",
                &format!("/{bucket}"),
                format!(
                    "<CreateBucketConfiguration \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                     <LocationConstraint>{REGION}</LocationConstraint>\
                     </CreateBucketConfiguration>"
                )
                .as_bytes(),
            )
            .await;
        assert!(
            created == 200 || created == 409,
            "seeding s3://{bucket}: expected 200 or 409 from CreateBucket, got {created}"
        );
    }

    /// Store `body` at `key` in `bucket`, creating the bucket first.
    async fn put_object(&self, bucket: &str, key: &str, body: &[u8]) {
        self.put_bucket(bucket).await;
        let (stored, _) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            stored, 200,
            "seeding s3://{bucket}/{key}: expected 200 from PutObject, got {stored}"
        );
    }

    /// Every key of `bucket` that starts with `prefix`, read back through object storage's
    /// own front door.
    async fn keys_under(&self, bucket: &str, prefix: &str) -> Vec<String> {
        let (status, body) = self
            .s3("GET", &format!("/{bucket}?list-type=2&prefix={prefix}"), &[])
            .await;
        assert_eq!(
            status, 200,
            "listing s3://{bucket}/{prefix}: expected 200 from ListObjectsV2, got {status}"
        );
        let listing = String::from_utf8_lossy(&body).into_owned();
        listing
            .split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split_once("</Key>"))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// Record the role `name` as `iam:CreateRole` records it, with `document` in force on it
    /// as `iam:PutRolePolicy` puts one, and hand back its ARN.
    fn given_role(&self, name: &str, document: &Value) -> String {
        let role_arn = format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        );
        let store = iam::service_state(&*self.engine).expect("the IAM store of this engine");
        let mut store = store.lock();
        store.roles.insert(
            iam::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: format!("AROAPROBE{name}"),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        store.role_inline_policies.insert(
            iam::name_key(name),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document.to_string(),
                },
            )]),
        );
        role_arn
    }
}

/// One answer from the emulator: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }

    /// The error code `restJson1` puts in `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// Assert that `answer` is the modelled refusal of a location the store cannot serve: HTTP
/// 400 `ValidationException` carrying exactly `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 for a location the store cannot serve, got {} and \
         body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case {case:?}: expected the modelled ValidationException, got body {}",
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the refusal {message:?}, got body {}",
        answer.body
    );
    assert_eq!(
        answer.body["reason"],
        json!("FieldValidationFailed"),
        "case {case:?}: a member of the request failed validation, got body {}",
        answer.body
    );
}

/// The bytes a policy file, a schema document or a certificate is stored as. Nothing in the
/// emulator interprets them: what each row turns on is whether the object is THERE.
const DOCUMENT: &[u8] = b"{}";

/// Every browser name a `ListBrowsers` answer reports, which is what says whether a refused
/// create persisted anything.
fn listed_names(listed: &Answer) -> Vec<String> {
    listed.body["browserSummaries"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter_map(|summary| summary["name"].as_str())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// A `CreateBrowser` body with the two `@required` members and whatever `extra` carries.
fn browser_body(name: &str, extra: Value) -> Value {
    let mut body = json!({"name": name, "networkConfiguration": {"networkMode": "PUBLIC"}});
    for (member, value) in extra.as_object().expect("the row's members are an object") {
        body[member] = value.clone();
    }
    body
}

/// One row of the policy table: where the request says the policy file is, what object
/// storage holds, and whether the create is served.
struct PolicyRow {
    case: &'static str,
    /// `S3Location$bucket` the request carries, and whether object storage holds it.
    bucket: &'static str,
    held_bucket: bool,
    /// `S3Location$prefix` the request carries.
    prefix: &'static str,
    /// The key object storage really holds under that bucket, when it holds one.
    key: Option<&'static str>,
    /// `BrowserEnterprisePolicyType` — `MANAGED | RECOMMENDED` (`smithy_query
    /// shape=BrowserEnterprisePolicyType`), so the rule is asserted for both.
    policy_type: &'static str,
    served: bool,
}

/// `CreateBrowser` resolves every enterprise-policy file its body names: a location object
/// storage holds a policy at yields a browser, and one it holds nothing at is refused 400
/// `ValidationException` naming the bucket and key the request carried, with no browser
/// recorded.
///
/// The rows span what the rule generalises over: the policy type, whether the bucket exists,
/// whether the key exists, the form of the location (a flat key, a nested key, and a prefix
/// an object is stored under), and a key that merely shares the named value as a string.
#[tokio::test]
async fn create_browser_resolves_every_enterprise_policy_object() {
    let rows: &[PolicyRow] = &[
        PolicyRow {
            case: "a managed policy at the flat key the location names",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "managed.json",
            key: Some("managed.json"),
            policy_type: "MANAGED",
            served: true,
        },
        PolicyRow {
            case: "a recommended policy at a nested key the location names",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "policies/recommended.json",
            key: Some("policies/recommended.json"),
            policy_type: "RECOMMENDED",
            served: true,
        },
        PolicyRow {
            case: "a prefix the bucket holds a policy under",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "policies/",
            key: Some("policies/managed.json"),
            policy_type: "MANAGED",
            served: true,
        },
        PolicyRow {
            case: "a key the bucket does not hold",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "policies/managed.json",
            key: None,
            policy_type: "MANAGED",
            served: false,
        },
        PolicyRow {
            case: "a prefix nothing is stored under",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "unused/",
            key: None,
            policy_type: "RECOMMENDED",
            served: false,
        },
        PolicyRow {
            case: "only a longer key sharing the named key's value",
            bucket: "agentcore-policies",
            held_bucket: true,
            prefix: "managed.json",
            key: Some("managed.json.bak"),
            policy_type: "MANAGED",
            served: false,
        },
        PolicyRow {
            case: "a bucket object storage does not hold",
            bucket: "agentcore-absent-policies",
            held_bucket: false,
            prefix: "policies/managed.json",
            key: None,
            policy_type: "MANAGED",
            served: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::assembled();
        if row.held_bucket {
            emulator.put_bucket(row.bucket).await;
        }
        if let Some(key) = row.key {
            emulator.put_object(row.bucket, key, DOCUMENT).await;
        }

        let body = browser_body(
            &format!("policyBrowser{index}"),
            json!({"enterprisePolicies": [{
                "location": {"s3": {"bucket": row.bucket, "prefix": row.prefix}},
                "type": row.policy_type,
            }]}),
        );
        let created = emulator.create_browser(&body).await;

        if row.served {
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected HTTP 202 from CreateBrowser, got {} and body {}",
                created.status, created.body
            );
            continue;
        }
        assert_refused(
            case,
            &created,
            &format!(
                "S3 object not found - bucket: {}, key: {}",
                row.bucket, row.prefix
            ),
        );
        // Refused BEFORE anything is recorded: the browser the request asked for is not
        // listed, so a client cannot see one it would believe is configured. The listing
        // also reports the browser the SERVICE provides to every account, which no create
        // of this suite made.
        let named = format!("policyBrowser{index}");
        let listed = emulator.list_browsers().await;
        assert!(
            !listed_names(&listed).contains(&named),
            "case {case:?}: no browser named {named:?} may have been recorded, got {} and \
             body {}",
            listed.status,
            listed.body
        );
    }
}

/// What one recording row says about the browser's execution role.
enum Grant {
    /// The body names no execution role at all, so nothing is established about any
    /// principal and the destination's own writability decides.
    NoRole,
    /// IAM holds the role, with a policy granting `s3:PutObject` under this prefix of the
    /// destination bucket.
    Granted(&'static str),
}

/// One row of the recording table: the destination the request names, what object storage
/// holds, what the execution role may write, and whether the create is served.
struct RecordingRow {
    case: &'static str,
    bucket: &'static str,
    held_bucket: bool,
    /// `S3Location$prefix` the request carries.
    prefix: &'static str,
    grant: Grant,
    /// The refusal the create earns, or `None` for a create that is served.
    refusal: Option<RecordingRefusal>,
}

/// Which of the two refusals a destination earns.
enum RecordingRefusal {
    /// The object store holds no such destination.
    Absent,
    /// The execution role may not write into it.
    Withheld,
}

/// `CreateBrowser` establishes that it can DELIVER into the recording destination its body
/// names: a destination the browser's execution role may write into is written — the create
/// leaves one object under the prefix, which is how a client sees the destination was
/// reached — and a destination that is not there, or that the role may not write into, is
/// refused 400 `ValidationException` in that destination's own sentence, with no browser
/// recorded.
///
/// The rows span what the rule generalises over: whether the destination bucket exists,
/// whether the request names an execution role at all, whether the role's grant covers the
/// prefix the destination names, the depth of that prefix, and whether the prefix is written
/// with a trailing separator.
#[tokio::test]
async fn create_browser_establishes_it_can_deliver_into_the_recording_destination() {
    let rows: &[RecordingRow] = &[
        RecordingRow {
            case: "a destination in a held bucket, with no execution role to decide for",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "sessions/",
            grant: Grant::NoRole,
            refusal: None,
        },
        RecordingRow {
            case: "a destination the role is granted exactly",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "granted/",
            grant: Grant::Granted("granted/"),
            refusal: None,
        },
        RecordingRow {
            case: "a deep destination under a prefix the role is granted",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "granted/2026/sessions/",
            grant: Grant::Granted("granted/"),
            refusal: None,
        },
        RecordingRow {
            case: "a destination written without a trailing separator, inside the grant",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "granted",
            grant: Grant::Granted("granted/"),
            refusal: None,
        },
        RecordingRow {
            case: "a destination outside the prefix the role is granted",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "withheld/",
            grant: Grant::Granted("granted/"),
            refusal: Some(RecordingRefusal::Withheld),
        },
        RecordingRow {
            case: "a destination in another bucket than the one the role is granted",
            bucket: "agentcore-recordings",
            held_bucket: true,
            prefix: "granted/",
            grant: Grant::Granted("elsewhere/"),
            refusal: Some(RecordingRefusal::Withheld),
        },
        RecordingRow {
            case: "a destination whose bucket object storage does not hold",
            bucket: "agentcore-absent-recordings",
            held_bucket: false,
            prefix: "sessions/",
            grant: Grant::NoRole,
            refusal: Some(RecordingRefusal::Absent),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::assembled();
        if row.held_bucket {
            emulator.put_bucket(row.bucket).await;
        }
        let mut extra = json!({"recording": {
            "enabled": true,
            "s3Location": {"bucket": row.bucket, "prefix": row.prefix},
        }});
        let role_arn = match row.grant {
            Grant::NoRole => None,
            Grant::Granted(granted) => {
                let document = json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": "s3:PutObject",
                        "Resource": format!("arn:aws:s3:::{}/{granted}*", row.bucket),
                    }],
                });
                let arn = emulator.given_role(&format!("BrowserRole{index}"), &document);
                extra["executionRoleArn"] = json!(arn);
                Some(arn)
            }
        };

        let created = emulator
            .create_browser(&browser_body(&format!("recordedBrowser{index}"), extra))
            .await;

        // The destination as a refusal names it: a PLACE, so the URI ends at the key
        // separator whichever way the request spelled the prefix.
        let place = if row.prefix.ends_with('/') {
            format!("s3://{}/{}", row.bucket, row.prefix)
        } else {
            format!("s3://{}/{}/", row.bucket, row.prefix)
        };
        match &row.refusal {
            Some(RecordingRefusal::Absent) => {
                assert_refused(
                    case,
                    &created,
                    &format!("S3 location '{place}' does not exist or is in a different region"),
                );
            }
            Some(RecordingRefusal::Withheld) => {
                let role_arn = role_arn.as_deref().expect("a withheld row names a role");
                assert_refused(
                    case,
                    &created,
                    &format!(
                        "The execution role '{role_arn}' does not have permission to write to \
                         S3 location '{place}'"
                    ),
                );
                // Nothing was written where the role may not write.
                let written = emulator.keys_under(row.bucket, row.prefix).await;
                assert!(
                    written.is_empty(),
                    "case {case:?}: nothing may be written under a prefix the role may not \
                     write into, got {written:?}"
                );
            }
            None => {
                assert_eq!(
                    created.status, 202,
                    "case {case:?}: expected HTTP 202 from CreateBrowser, got {} and body {}",
                    created.status, created.body
                );
                // The destination was really reached: an object of the bucket stands under
                // the prefix the configuration named.
                let written = emulator.keys_under(row.bucket, row.prefix).await;
                assert!(
                    !written.is_empty(),
                    "case {case:?}: the create must leave an object under the destination \
                     prefix {:?}, got {written:?}",
                    row.prefix
                );
            }
        }
        if row.refusal.is_some() {
            let named = format!("recordedBrowser{index}");
            let listed = emulator.list_browsers().await;
            assert!(
                !listed_names(&listed).contains(&named),
                "case {case:?}: no browser named {named:?} may have been recorded, got body {}",
                listed.body
            );
        }
    }
}

/// One row of the gateway-target table: the member the schema or certificate object is named
/// in, the configuration the request carries, and the URI that object stands at.
struct TargetRow {
    case: &'static str,
    /// The `targetConfiguration` the request carries, built around [`SCHEMA_URI`].
    configuration: fn() -> Value,
    /// The `certificateConfigurations` the request carries, when the row is about one.
    certificates: Option<fn() -> Value>,
    /// The `s3://` URI the refusal has to name — `None` for a row that names no object.
    uri: Option<&'static str>,
}

/// The URI every schema row names, whose object the row stores or leaves absent.
const SCHEMA_URI: &str = "s3://agentcore-schemas/schemas/catalog.json";

/// The URI every certificate row names.
const CERTIFICATE_URI: &str = "s3://agentcore-schemas/certs/private-ca.pem";

/// The bucket both URIs above stand in, and the keys under it.
const SCHEMA_BUCKET: &str = "agentcore-schemas";
const SCHEMA_KEY: &str = "schemas/catalog.json";
const CERTIFICATE_KEY: &str = "certs/private-ca.pem";

/// The credential provider every target row configures, which `CreateGatewayTarget` requires
/// a response to report.
fn credential_providers() -> Value {
    json!([{"credentialProviderType": "GATEWAY_IAM_ROLE"}])
}

/// `CreateGatewayTarget` and `UpdateGatewayTarget` resolve every Amazon S3 object the target
/// configuration names: an object storage holds yields a target, and one it holds nothing at
/// is refused 400 `ValidationException` naming the URI the request carried, with the stored
/// target untouched.
///
/// The rows span what the rule generalises over: each schema member of the configuration
/// union that can name an object (`openApiSchema`, `smithyModel`, a Lambda target's
/// `toolSchema`, an MCP server's `mcpToolSchema`, a passthrough target's `schema.source`),
/// the private CA certificate member beside them, and the inline spelling that names no
/// object at all.
#[tokio::test]
async fn gateway_target_operations_resolve_every_schema_object_they_name() {
    let rows: &[TargetRow] = &[
        TargetRow {
            case: "an OpenAPI schema stored as an object",
            configuration: || json!({"mcp": {"openApiSchema": {"s3": {"uri": SCHEMA_URI}}}}),
            certificates: None,
            uri: Some(SCHEMA_URI),
        },
        TargetRow {
            case: "a Smithy model stored as an object",
            configuration: || json!({"mcp": {"smithyModel": {"s3": {"uri": SCHEMA_URI}}}}),
            certificates: None,
            uri: Some(SCHEMA_URI),
        },
        TargetRow {
            case: "a Lambda target whose tool schema is stored as an object",
            configuration: || {
                json!({"mcp": {"lambda": {
                    "lambdaArn": format!(
                        "arn:aws:lambda:{REGION}:{}:function:tools",
                        ::engine::emulator_account_id()
                    ),
                    "toolSchema": {"s3": {"uri": SCHEMA_URI}},
                }}})
            },
            certificates: None,
            uri: Some(SCHEMA_URI),
        },
        TargetRow {
            case: "an MCP server pinned to a tool schema stored as an object",
            configuration: || {
                json!({"mcp": {"mcpServer": {
                    "endpoint": "https://tools.example.com/mcp",
                    "mcpToolSchema": {"s3": {"uri": SCHEMA_URI}},
                }}})
            },
            certificates: None,
            uri: Some(SCHEMA_URI),
        },
        TargetRow {
            case: "a passthrough target whose schema is stored as an object",
            configuration: || {
                json!({"http": {"passthrough": {
                    "endpoint": "https://api.example.com",
                    "protocolType": "CUSTOM",
                    "schema": {"source": {"s3": {"uri": SCHEMA_URI}}},
                }}})
            },
            certificates: None,
            uri: Some(SCHEMA_URI),
        },
        TargetRow {
            case: "a private CA certificate stored as an object",
            configuration: || {
                json!({"mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}})
            },
            certificates: Some(|| json!([{"s3": {"uri": CERTIFICATE_URI}}])),
            uri: Some(CERTIFICATE_URI),
        },
        TargetRow {
            case: "a schema carried inline, which names no object",
            configuration: || {
                json!({"mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}})
            },
            certificates: None,
            uri: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::assembled();
        let gateway = emulator.settled_gateway(&format!("s3schemagw{index}")).await;
        // The bucket exists and holds nothing: what each row turns on is the OBJECT.
        emulator.put_bucket(SCHEMA_BUCKET).await;

        let mut body = json!({
            "name": format!("catalog{index}"),
            "targetConfiguration": (row.configuration)(),
            "credentialProviderConfigurations": credential_providers(),
        });
        if let Some(certificates) = row.certificates {
            body["certificateConfigurations"] = certificates();
        }

        let Some(uri) = row.uri else {
            // A configuration that names no object is served with an object storage holding
            // nothing at all: a location-based gate applied to it would refuse it.
            let created = emulator.create_target(&gateway, &body).await;
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {} and body {}",
                created.status, created.body
            );
            continue;
        };

        let refused = emulator.create_target(&gateway, &body).await;
        assert_refused(
            case,
            &refused,
            &format!("The provided S3 URI {uri} does not exist"),
        );

        // Once the object is uploaded the identical request is served.
        emulator
            .put_object(SCHEMA_BUCKET, SCHEMA_KEY, DOCUMENT)
            .await;
        emulator
            .put_object(SCHEMA_BUCKET, CERTIFICATE_KEY, DOCUMENT)
            .await;
        let created = emulator.create_target(&gateway, &body).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: the identical request must be served once the object is stored, \
             got {} and body {}",
            created.status, created.body
        );

        // And the UPDATE of that stored target answers the same way: the other operation
        // that writes a whole target configuration resolves the same member.
        let target_id = created.body["targetId"]
            .as_str()
            .expect("the create reports a targetId")
            .to_string();
        let (deleted, _) = emulator
            .s3("DELETE", &format!("/{SCHEMA_BUCKET}/{SCHEMA_KEY}"), &[])
            .await;
        assert_eq!(
            deleted, 204,
            "case {case:?}: expected 204 from DeleteObject, got {deleted}"
        );
        let (deleted, _) = emulator
            .s3(
                "DELETE",
                &format!("/{SCHEMA_BUCKET}/{CERTIFICATE_KEY}"),
                &[],
            )
            .await;
        assert_eq!(
            deleted, 204,
            "case {case:?}: expected 204 from DeleteObject, got {deleted}"
        );
        let updated = emulator.update_target(&gateway, &target_id, &body).await;
        assert_refused(
            case,
            &updated,
            &format!("The provided S3 URI {uri} does not exist"),
        );
    }
}

/// An emulator assembled WITHOUT object storage cannot say a location is absent, so it
/// refuses nothing for one.
///
/// The request such an emulator makes is answered by the router's own `UnknownService` — a
/// statement about the emulator, not about the caller's location — and reporting it as a
/// missing object would tell a client its policy file is not there when nothing looked for
/// it. The create is served and the location the request named is stored as it stands.
#[tokio::test]
async fn an_emulator_without_object_storage_refuses_no_location() {
    let emulator = Emulator::without_object_storage();
    // (case, the members the body carries beyond the required ones)
    let rows: [(&str, Value); 2] = [
        (
            "an enterprise policy nothing holds",
            json!({"enterprisePolicies": [{
                "location": {"s3": {"bucket": "agentcore-policies", "prefix": "managed.json"}},
                "type": "MANAGED",
            }]}),
        ),
        (
            "a recording destination nothing holds",
            json!({"recording": {
                "enabled": true,
                "s3Location": {"bucket": "agentcore-recordings", "prefix": "sessions/"},
            }}),
        ),
    ];
    for (index, (case, extra)) in rows.into_iter().enumerate() {
        let created = emulator
            .create_browser(&browser_body(&format!("unresolved{index}"), extra))
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateBrowser, got {} and body {}",
            created.status, created.body
        );
    }
}
