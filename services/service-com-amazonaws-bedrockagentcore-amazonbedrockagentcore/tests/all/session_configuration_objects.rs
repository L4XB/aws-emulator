// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 OBJECTS a browser session is CONFIGURED FROM, resolved before the session is
//! created.
//!
//! THE RULE under test: an operation configured with an Amazon S3 object resolves that object
//! against the object store that owns it before it allocates anything — at the `versionId` the
//! location pinned when it pinned one — and a start whose object the store does not serve, or
//! whose object holds more bytes than that configuration may load, is refused with the modelled
//! `ValidationException` naming the member at fault and no session created. A start whose
//! objects the store serves within those ceilings runs as usual.
//!
//! Both members of `StartBrowserSession` that carry such a location are under test — the
//! `extensions` the session loads and the `enterprisePolicies` it applies (source:
//! `smithy_query(query="operation", operation="StartBrowserSession")`) — because the rule is
//! about the location, not about one member: the two differ only in the ceiling in force
//! (10 MiB for an extension archive, 5 MiB for a policy file), which the rows exercise at each
//! bound and one byte past it.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! with the AgentCore CONTROL plane (which owns browsers) and Amazon S3 (which holds the
//! objects) mounted beside this service on ONE engine — what the assembled emulator is — and
//! stages every object through object storage's own front door.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;

/// The Region every request in this suite is signed for, which is the Region of the object
/// store the locations are resolved against.
const REGION: &str = "us-west-2";

/// The browser tool the service itself provides, which every account holds without anything
/// creating it.
const SYSTEM_BROWSER: &str = "aws.browser.v1";

/// The bucket every location in this suite names.
const BUCKET: &str = "agentcore-session-configuration";

/// The bucket the version-pinning rows use, so the versioning this suite enables on it does not
/// change what the rows above read.
const VERSIONED_BUCKET: &str = "agentcore-session-configuration-versions";

/// The ceilings in force, which are the ones the service loads each kind of configuration under
/// ([`agentcore::state::MAX_BROWSER_EXTENSION_BYTES`] and
/// [`agentcore::state::MAX_BROWSER_ENTERPRISE_POLICY_BYTES`]).
const EXTENSION_CEILING: usize = 10 * 1024 * 1024;
const POLICY_CEILING: usize = 5 * 1024 * 1024;

/// The `ValidationExceptionReason` a member-level failure of the request carries.
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// This emulator: the data plane with the control plane and object storage beside it on one
/// shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn assembled() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// One request to an AgentCore plane, signed for [`REGION`].
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://bedrock-agentcore.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One path-style request to object storage's own front door, answering its status and the
    /// response headers (which is where a write's `versionId` travels).
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, http::HeaderMap) {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.headers().clone())
    }

    /// Create `bucket`, so a location naming it is one object storage holds.
    async fn given_bucket(&self, bucket: &str) {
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

    /// Stage `bytes` at `key` of `bucket`, answering the `versionId` the write reports when the
    /// bucket keeps versions.
    async fn given_object(&self, bucket: &str, key: &str, bytes: &[u8]) -> Option<String> {
        let (stored, headers) = self.s3("PUT", &format!("/{bucket}/{key}"), bytes).await;
        assert_eq!(
            stored, 200,
            "seeding s3://{bucket}/{key}: expected 200 from PutObject, got {stored}"
        );
        headers
            .get("x-amz-version-id")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    /// Keep versions of every object of `bucket`, as `s3:PutBucketVersioning` does.
    async fn given_versioning(&self, bucket: &str) {
        let (enabled, _) = self
            .s3(
                "PUT",
                &format!("/{bucket}?versioning"),
                b"<VersioningConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                  <Status>Enabled</Status></VersioningConfiguration>",
            )
            .await;
        assert_eq!(
            enabled, 200,
            "seeding s3://{bucket}: expected 200 from PutBucketVersioning, got {enabled}"
        );
    }

    /// Delete `key` of `bucket`, which on a versioned bucket leaves a delete marker as the
    /// current version while every earlier version stays addressable by its id.
    async fn delete_object(&self, bucket: &str, key: &str) {
        let (deleted, _) = self.s3("DELETE", &format!("/{bucket}/{key}"), &[]).await;
        assert_eq!(
            deleted, 204,
            "deleting s3://{bucket}/{key}: expected 204 from DeleteObject, got {deleted}"
        );
    }

    /// Stage `bytes` at `key` of `bucket` with `content_type` as the object's own type, which
    /// is what the store reports for it afterwards.
    async fn given_typed_object(&self, bucket: &str, key: &str, bytes: &[u8], content_type: &str) {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!(
                "https://s3.{REGION}.amazonaws.com/{bucket}/{key}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", content_type)
            .body(bytes::Bytes::copy_from_slice(bytes))
            .expect("a well-formed request");
        let stored = self.router.dispatch(request).await.status().as_u16();
        assert_eq!(
            stored, 200,
            "seeding s3://{bucket}/{key} as {content_type:?}: expected 200 from PutObject, got \
             {stored}"
        );
    }

    /// Attach `document` to `bucket` as its own policy, or remove the policy when `None`.
    async fn set_bucket_policy(&self, bucket: &str, document: Option<&str>) {
        let (answered, _) = match document {
            Some(document) => {
                self.s3("PUT", &format!("/{bucket}?policy"), document.as_bytes())
                    .await
            }
            None => self.s3("DELETE", &format!("/{bucket}?policy"), &[]).await,
        };
        assert!(
            (200..300).contains(&answered),
            "setting the policy of s3://{bucket}: expected 2xx, got {answered}"
        );
    }

    /// `StartBrowserSession` on the system browser with `request`.
    async fn start_session(&self, request: Value) -> (u16, Value) {
        self.call(
            "PUT",
            &format!("/browsers/{SYSTEM_BROWSER}/sessions/start"),
            Some(request),
        )
        .await
    }

    /// How many sessions the system browser holds, read through `ListBrowserSessions`: a
    /// refused start must allocate none.
    async fn session_count(&self) -> usize {
        let (status, listed) = self
            .call(
                "POST",
                &format!("/browsers/{SYSTEM_BROWSER}/sessions/list"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "expected 200 from ListBrowserSessions, got {status} with {listed}"
        );
        listed["items"].as_array().map_or(0, Vec::len)
    }
}

/// A `ResourceLocation` naming the object `bucket`/`key`, pinned at `version` when one is given.
fn location(bucket: &str, key: &str, version: Option<&str>) -> Value {
    let mut s3 = json!({"bucket": bucket, "prefix": key});
    if let (Some(members), Some(version)) = (s3.as_object_mut(), version) {
        members.insert("versionId".to_string(), json!(version));
    }
    json!({"s3": s3})
}

/// The `StartBrowserSession` body that loads the extension at `location`.
fn with_extension(location: Value) -> Value {
    json!({"extensions": [{"location": location}]})
}

/// The `StartBrowserSession` body that applies the enterprise policy at `location`. `type` is
/// optional on `BrowserEnterprisePolicy`, so the rows carry the published `RECOMMENDED` value.
fn with_policy(location: Value) -> Value {
    json!({"enterprisePolicies": [{"location": location, "type": "RECOMMENDED"}]})
}

/// A bucket policy denying every principal the read of every object under `bucket`.
fn deny_reads(bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }],
    })
    .to_string()
}

/// `value`'s digits grouped in threes by commas, which is how a size refusal writes the byte
/// count it reports. Spelled out here rather than taken from the code under test, so a changed
/// rendering fails the assertions below.
fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.char_indices() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The error code and message a refusal carries.
fn refusal(body: &Value) -> (String, String) {
    (
        body["__type"]
            .as_str()
            .or_else(|| body["code"].as_str())
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        body["message"].as_str().unwrap_or_default().to_string(),
    )
}

/// What a start is expected to answer.
enum Expected {
    /// The session is created.
    Started,
    /// The start is refused with this message, naming this member in its `fieldList`.
    Refused { message: String, member: String },
}

/// RULE: every Amazon S3 object a start is configured with has to be one the object store
/// SERVES and no larger than that configuration may load; a start whose object the store holds
/// nothing at, or will not let the read reach, or whose object is past the ceiling, is refused
/// with `ValidationException` naming the member at fault, and no session is allocated.
///
/// The rows span what the rule generalises over: which member carries the location (both of
/// them), what the store answered about the object (served, nothing there, read withheld), and
/// the size it holds — at each member's own published ceiling, one byte past it, and a size that
/// is past one member's ceiling while inside the other's.
#[tokio::test]
async fn a_configured_object_must_be_served_and_within_the_ceiling_it_is_loaded_under() {
    let emulator = Emulator::assembled();
    emulator.given_bucket(BUCKET).await;
    // Staged once and named by many rows: a small object, one at each member's ceiling, and one
    // byte past each ceiling. Every object a row names as an EXTENSION is staged as the archive
    // an extension is loaded from, which is what the store then serves it as.
    emulator
        .given_typed_object(BUCKET, "addons/extension.zip", b"PK\x03\x04", "application/zip")
        .await;
    emulator
        .given_object(BUCKET, "policies/recommended.json", b"{}")
        .await;
    emulator
        .given_object(BUCKET, "sized/policy-ceiling", &vec![b'p'; POLICY_CEILING])
        .await;
    emulator
        .given_typed_object(
            BUCKET,
            "sized/policy-ceiling-plus-one",
            &vec![b'p'; POLICY_CEILING + 1],
            "application/zip",
        )
        .await;
    emulator
        .given_typed_object(
            BUCKET,
            "sized/extension-ceiling",
            &vec![b'e'; EXTENSION_CEILING],
            "application/zip",
        )
        .await;
    emulator
        .given_object(
            BUCKET,
            "sized/extension-ceiling-plus-one",
            &vec![b'e'; EXTENSION_CEILING + 1],
        )
        .await;
    emulator
        .given_typed_object(
            BUCKET,
            "guarded/extension.zip",
            b"PK\x03\x04",
            "application/zip",
        )
        .await;
    emulator
        .given_object(BUCKET, "guarded/recommended.json", b"{}")
        .await;

    let not_found = |key: &str| format!("S3 object not found - bucket: {BUCKET}, key: {key}");
    // Each ceiling states its OWN limit and the size the store reported, so the refusal of an
    // extension archive and the refusal of a policy file cannot read alike.
    let extension_too_large = |key: &str, bytes: usize| {
        format!(
            "File size exceeds 10 MB limit for bucket: {BUCKET}, key: {key}. Current size: {} \
             bytes",
            grouped(bytes)
        )
    };
    let policy_too_large = |key: &str, bytes: usize| {
        format!(
            "Policy file size exceeds 5MB limit for bucket: {BUCKET}, key: {key}. Current size: \
             {} bytes",
            grouped(bytes)
        )
    };
    let extension_member = "extensions.1.member.location.s3";
    let policy_member = "enterprisePolicies.1.member.location.s3";

    // (case, the body the start carries, what it must answer)
    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "an extension the store serves",
            with_extension(location(BUCKET, "addons/extension.zip", None)),
            Expected::Started,
        ),
        (
            "a policy file the store serves",
            with_policy(location(BUCKET, "policies/recommended.json", None)),
            Expected::Started,
        ),
        (
            "an extension key the store holds nothing at",
            with_extension(location(BUCKET, "addons/absent.zip", None)),
            Expected::Refused {
                message: not_found("addons/absent.zip"),
                member: extension_member.to_string(),
            },
        ),
        (
            "a policy key the store holds nothing at",
            with_policy(location(BUCKET, "policies/absent.json", None)),
            Expected::Refused {
                message: not_found("policies/absent.json"),
                member: policy_member.to_string(),
            },
        ),
        (
            "a bucket that holds no object anywhere",
            with_policy(location("agentcore-no-such-bucket", "policies/any.json", None)),
            Expected::Refused {
                message: "S3 object not found - bucket: agentcore-no-such-bucket, key: \
                          policies/any.json"
                    .to_string(),
                member: policy_member.to_string(),
            },
        ),
        (
            "a policy file exactly at the ceiling a policy is loaded under",
            with_policy(location(BUCKET, "sized/policy-ceiling", None)),
            Expected::Started,
        ),
        (
            "a policy file one byte past it",
            with_policy(location(BUCKET, "sized/policy-ceiling-plus-one", None)),
            Expected::Refused {
                message: policy_too_large("sized/policy-ceiling-plus-one", POLICY_CEILING + 1),
                member: policy_member.to_string(),
            },
        ),
        (
            "that same object as an EXTENSION, which is loaded under a larger ceiling",
            with_extension(location(BUCKET, "sized/policy-ceiling-plus-one", None)),
            Expected::Started,
        ),
        (
            "an extension exactly at the ceiling an extension is loaded under",
            with_extension(location(BUCKET, "sized/extension-ceiling", None)),
            Expected::Started,
        ),
        (
            "an extension one byte past it",
            with_extension(location(BUCKET, "sized/extension-ceiling-plus-one", None)),
            Expected::Refused {
                message: extension_too_large(
                    "sized/extension-ceiling-plus-one",
                    EXTENSION_CEILING + 1,
                ),
                member: extension_member.to_string(),
            },
        ),
    ];

    for (case, body, expected) in rows {
        let before = emulator.session_count().await;
        let (status, answered) = emulator.start_session(body).await;
        match expected {
            Expected::Started => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200 from StartBrowserSession, got {status} \
                     with {answered}"
                );
                assert!(
                    answered["sessionId"].as_str().is_some_and(|id| !id.is_empty()),
                    "case {case:?}: a started session reports a sessionId, got {answered}"
                );
            }
            Expected::Refused { message, member } => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from StartBrowserSession, got {status} \
                     with {answered}"
                );
                let (code, said) = refusal(&answered);
                assert_eq!(
                    (code.as_str(), said.as_str()),
                    ("ValidationException", message.as_str()),
                    "case {case:?}: expected ValidationException {message:?}, got {code:?} \
                     {said:?}"
                );
                assert_eq!(
                    answered["reason"].as_str(),
                    Some(FIELD_VALIDATION_FAILED),
                    "case {case:?}: expected the member-level reason, got {answered}"
                );
                assert_eq!(
                    answered["fieldList"][0]["name"].as_str(),
                    Some(member.as_str()),
                    "case {case:?}: expected {member:?} in the fieldList, got {answered}"
                );
                assert_eq!(
                    emulator.session_count().await,
                    before,
                    "case {case:?}: a refused start must allocate no session"
                );
            }
        }
    }
}

/// RULE: a location that names a `versionId` is resolved AT that version — so the start is
/// checked against the version the caller pinned and not against whatever the current object
/// holds — while a location that names none is resolved against the current object.
///
/// The rows span what the rule generalises over: whether a version is pinned, which version is
/// pinned (an earlier one and the current one), and whether the current object is a delete
/// marker.
#[tokio::test]
async fn a_pinned_version_is_the_version_the_start_is_checked_against() {
    let emulator = Emulator::assembled();
    emulator.given_bucket(VERSIONED_BUCKET).await;
    emulator.given_versioning(VERSIONED_BUCKET).await;
    let key = "policies/pinned/recommended.json";
    // The earlier version is a policy file the service can load; the current one is past the
    // ceiling a policy is loaded under, so the two versions answer differently.
    let first = emulator
        .given_object(VERSIONED_BUCKET, key, b"{\"policy\": true}")
        .await
        .expect("a versioned write reports the version it stored");
    let current = emulator
        .given_object(VERSIONED_BUCKET, key, &vec![b'p'; POLICY_CEILING + 1])
        .await
        .expect("a versioned write reports the version it stored");

    let too_large = format!(
        "Policy file size exceeds 5MB limit for bucket: {VERSIONED_BUCKET}, key: {key}. Current \
         size: {} bytes",
        grouped(POLICY_CEILING + 1)
    );
    let not_found = format!("S3 object not found - bucket: {VERSIONED_BUCKET}, key: {key}");

    // (case, the version the location pins, what the start must answer)
    let rows: Vec<(&str, Option<String>, Expected)> = vec![
        (
            "no version pinned, so the current object decides",
            None,
            Expected::Refused {
                message: too_large.clone(),
                member: "enterprisePolicies.1.member.location.s3".to_string(),
            },
        ),
        (
            "the earlier version pinned, which the service can load",
            Some(first.clone()),
            Expected::Started,
        ),
        (
            "the current version pinned explicitly",
            Some(current.clone()),
            Expected::Refused {
                message: too_large.clone(),
                member: "enterprisePolicies.1.member.location.s3".to_string(),
            },
        ),
    ];
    for (case, pinned, expected) in rows {
        assert_start(&emulator, case, pinned.as_deref(), key, expected).await;
    }

    // Deleting the key leaves a delete marker as the current version: a location that pins
    // nothing names no object any more, while the earlier version is still addressable.
    emulator.delete_object(VERSIONED_BUCKET, key).await;
    assert_start(
        &emulator,
        "a versionless location behind a delete marker",
        None,
        key,
        Expected::Refused {
            message: not_found,
            member: "enterprisePolicies.1.member.location.s3".to_string(),
        },
    )
    .await;
    assert_start(
        &emulator,
        "the earlier version, still pinned, behind that same delete marker",
        Some(&first),
        key,
        Expected::Started,
    )
    .await;
}

/// RULE: a read the object store WITHHOLDS refuses the start — the authorization boundary
/// between the start and the object it is configured from is the object store's own — and the
/// same location is served again once the policy that withheld it is gone.
///
/// The rows span what the rule generalises over: which member carries the location, and whether
/// the bucket's policy is in force.
#[tokio::test]
async fn a_read_the_object_store_withholds_refuses_the_start() {
    let emulator = Emulator::assembled();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_typed_object(
            BUCKET,
            "guarded/extension.zip",
            b"PK\x03\x04",
            "application/zip",
        )
        .await;
    emulator
        .given_object(BUCKET, "guarded/recommended.json", b"{}")
        .await;
    let denied = |key: &str| {
        format!(
            "Access denied to S3 object - bucket: {BUCKET}, key: {key}. Verify that the caller \
             has permission to access this bucket and is the bucket owner."
        )
    };

    // With the bucket's own policy denying the read, neither member resolves.
    emulator
        .set_bucket_policy(BUCKET, Some(&deny_reads(BUCKET)))
        .await;
    for (case, body, message, member) in [
        (
            "an extension whose read the bucket policy denies",
            with_extension(location(BUCKET, "guarded/extension.zip", None)),
            denied("guarded/extension.zip"),
            "extensions.1.member.location.s3",
        ),
        (
            "a policy file whose read the bucket policy denies",
            with_policy(location(BUCKET, "guarded/recommended.json", None)),
            denied("guarded/recommended.json"),
            "enterprisePolicies.1.member.location.s3",
        ),
    ] {
        let before = emulator.session_count().await;
        let (status, answered) = emulator.start_session(body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from StartBrowserSession, got {status} with \
             {answered}"
        );
        let (code, said) = refusal(&answered);
        assert_eq!(
            (code.as_str(), said.as_str()),
            ("ValidationException", message.as_str()),
            "case {case:?}: expected ValidationException {message:?}, got {code:?} {said:?}"
        );
        assert_eq!(
            answered["fieldList"][0]["name"].as_str(),
            Some(member),
            "case {case:?}: expected {member:?} in the fieldList, got {answered}"
        );
        assert_eq!(
            emulator.session_count().await,
            before,
            "case {case:?}: a refused start must allocate no session"
        );
    }

    // With the policy removed, the very same locations resolve and the sessions start.
    emulator.set_bucket_policy(BUCKET, None).await;
    for (case, body) in [
        (
            "the same extension once the policy is gone",
            with_extension(location(BUCKET, "guarded/extension.zip", None)),
        ),
        (
            "the same policy file once the policy is gone",
            with_policy(location(BUCKET, "guarded/recommended.json", None)),
        ),
    ] {
        let (status, answered) = emulator.start_session(body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from StartBrowserSession, got {status} with \
             {answered}"
        );
    }
}

/// RULE: a browser EXTENSION is loaded from a zip archive, so the object its location names has
/// to be one the store serves as an archive; one the store states another content type for is
/// refused with no session created, while a type that states nothing about the content is no
/// statement that the object is not an archive. An enterprise POLICY file is a document rather
/// than an archive, so no archive type is required of it.
///
/// The rows span what the rule generalises over: the archive type and a spelling a client may
/// store it under, the type Amazon S3 stores for a write that named none, document types a
/// caller might stage by mistake, and the member the location stands in.
#[tokio::test]
async fn an_extension_is_loaded_only_from_an_object_the_store_serves_as_an_archive() {
    let emulator = Emulator::assembled();
    emulator.given_bucket(BUCKET).await;

    // (the key, the content type it is staged with)
    let staged: [(&str, &str); 5] = [
        ("typed/archive.zip", "application/zip"),
        ("typed/compressed.zip", "application/x-zip-compressed"),
        ("typed/plain.txt", "text/plain"),
        ("typed/document.json", "application/json"),
        ("typed/tarball.tgz", "application/gzip"),
    ];
    for (key, content_type) in staged {
        emulator
            .given_typed_object(BUCKET, key, b"PK\x03\x04", content_type)
            .await;
    }
    // One staged with no content type at all, which object storage stores as its own default.
    emulator
        .given_object(BUCKET, "typed/untyped.zip", b"PK\x03\x04")
        .await;

    // The sentence names the type an extension object must be served as and the one the store
    // actually serves it as; the untyped object is served as the type Amazon S3 stores for a
    // write that named none.
    let not_a_zip = |key: &str, served_as: &str| {
        format!(
            "File must have application/zip content type for bucket: {BUCKET}, key: {key}. Found: \
             {served_as}"
        )
    };
    let extension_member = "extensions.1.member.location.s3";

    // (case, the body the start carries, what it must answer)
    let rows: Vec<(&str, Value, Expected)> = vec![
        (
            "an extension served as the registered archive type",
            with_extension(location(BUCKET, "typed/archive.zip", None)),
            Expected::Started,
        ),
        (
            "an extension served as the compressed-zip spelling",
            with_extension(location(BUCKET, "typed/compressed.zip", None)),
            Expected::Started,
        ),
        (
            "an extension the store states no type for, which states nothing about its content",
            with_extension(location(BUCKET, "typed/untyped.zip", None)),
            Expected::Refused {
                message: not_a_zip("typed/untyped.zip", "binary/octet-stream"),
                member: extension_member.to_string(),
            },
        ),
        (
            "an extension served as plain text",
            with_extension(location(BUCKET, "typed/plain.txt", None)),
            Expected::Refused {
                message: not_a_zip("typed/plain.txt", "text/plain"),
                member: extension_member.to_string(),
            },
        ),
        (
            "an extension served as a JSON document",
            with_extension(location(BUCKET, "typed/document.json", None)),
            Expected::Refused {
                message: not_a_zip("typed/document.json", "application/json"),
                member: extension_member.to_string(),
            },
        ),
        (
            "an extension served as another archive format",
            with_extension(location(BUCKET, "typed/tarball.tgz", None)),
            Expected::Refused {
                message: not_a_zip("typed/tarball.tgz", "application/gzip"),
                member: extension_member.to_string(),
            },
        ),
        (
            "a policy file served as a JSON document, which is no archive",
            with_policy(location(BUCKET, "typed/document.json", None)),
            Expected::Started,
        ),
    ];

    for (case, body, expected) in rows {
        let before = emulator.session_count().await;
        let (status, answered) = emulator.start_session(body).await;
        match expected {
            Expected::Started => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200 from StartBrowserSession, got {status} with \
                     {answered}"
                );
            }
            Expected::Refused { message, member } => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from StartBrowserSession, got {status} with \
                     {answered}"
                );
                let (code, said) = refusal(&answered);
                assert_eq!(
                    (code.as_str(), said.as_str()),
                    ("ValidationException", message.as_str()),
                    "case {case:?}: expected ValidationException {message:?}, got {code:?} \
                     {said:?}"
                );
                assert_eq!(
                    answered["fieldList"][0]["name"].as_str(),
                    Some(member.as_str()),
                    "case {case:?}: expected {member:?} in the fieldList, got {answered}"
                );
                assert_eq!(
                    emulator.session_count().await,
                    before,
                    "case {case:?}: a refused start must allocate no session"
                );
            }
        }
    }
}

/// Start one session whose enterprise policy stands at `key`, pinned at `version` when one is
/// given, and assert it answers `expected`.
async fn assert_start(
    emulator: &Emulator,
    case: &str,
    version: Option<&str>,
    key: &str,
    expected: Expected,
) {
    let before = emulator.session_count().await;
    let (status, answered) = emulator
        .start_session(with_policy(location(VERSIONED_BUCKET, key, version)))
        .await;
    match expected {
        Expected::Started => {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from StartBrowserSession, got {status} with \
                 {answered}"
            );
        }
        Expected::Refused { message, member } => {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from StartBrowserSession, got {status} with \
                 {answered}"
            );
            let (code, said) = refusal(&answered);
            assert_eq!(
                (code.as_str(), said.as_str()),
                ("ValidationException", message.as_str()),
                "case {case:?}: expected ValidationException {message:?}, got {code:?} {said:?}"
            );
            assert_eq!(
                answered["fieldList"][0]["name"].as_str(),
                Some(member.as_str()),
                "case {case:?}: expected {member:?} in the fieldList, got {answered}"
            );
            assert_eq!(
                emulator.session_count().await,
                before,
                "case {case:?}: a refused start must allocate no session"
            );
        }
    }
}
