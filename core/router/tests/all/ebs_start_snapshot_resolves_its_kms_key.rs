// SPDX-License-Identifier: CC0-1.0

//! The KMS key an EBS `StartSnapshot` names, resolved through KMS.
//!
//! RULE: `StartSnapshotRequest$KmsKeyArn` is a reference to a resource ANOTHER service
//! holds — all the model constrains is the ARN's form
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#StartSnapshotRequest")` reports
//! `pattern ^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/`) — so EBS resolves it through KMS
//! BEFORE creating a snapshot that claims to be encrypted under it. A key KMS does not
//! hold is the dependent-service refusal: HTTP 400 `ValidationException` with `Reason`
//! `INVALID_DEPENDENCY_REQUEST`, whose `Message` wraps the answer KMS gave — the exception
//! class, its sentence, the status its class is answered with and the identifier of that
//! answer. A snapshot created regardless would leave the caller believing it holds a
//! snapshot encrypted under a key that does not exist, and the failure would surface
//! later, or never.
//!
//! KMS's own sentence is worded around the key identifier the CALLER supplied, and it is
//! relayed WHOLE: those are the dependency's words about the key the request named, so the
//! `Message` carries the whole of them and the whole clause naming the answer — past the
//! `@length` the member carrying it declares
//! (`smithy_query(query="shape",shape="com.amazonaws.ebs#ErrorMessage")` reports `@length`
//! 0..256), which is a bound AWS does not hold a relayed dependency refusal to. Only a
//! sentence this service words ITSELF around a request value is fitted to that bound.
//!
//! Two services have to agree for this to hold — EBS asks and KMS answers — so this is the
//! suite that can pin it: the EBS crate's own tests see no KMS at all, and an emulator
//! assembled without one accepts the reference as given.
//!
//! The rows span what the rule generalises over: which key the reference names — two KMS
//! holds, and the identifiers it does not hold, differing in the key id, in the account,
//! Region and partition their ARN names, and so in the CLASS KMS refuses each under and the
//! sentence that class words — and the encryption requests that name NO key, which have
//! nothing to resolve.
//!
//! The reference is resolved on the way to CREATING a snapshot, so a call that creates
//! nothing resolves nothing: a retry carrying the `ClientToken` of a call that already
//! succeeded returns that call's result and "have no additional effect"
//! (`smithy_query(query="doc",shape="com.amazonaws.ebs#StartSnapshotRequest",member="ClientToken")`),
//! whatever has since become of the key it named — the last test here.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account every generated emulator presents, which is the account a key ARN this
/// endpoint could hold names.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request here signs for. A KMS key is a regional resource, so the ARN
/// the snapshot names and the key KMS holds must agree on it.
const REGION: &str = "us-west-2";

/// The long-term key every emulator publishes, which is the account's own ambient
/// identity.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The `X-Amz-Target` prefix of KMS's awsJson1_1 wire.
const KMS_TARGET_PREFIX: &str = "TrentService";

/// How EBS introduces a dependent service's refusal, and the package the relayed KMS
/// exception class is named under.
const DEPENDENCY_PREFIX: &str = "Invalid parameters for a dependent service:";
const KMS_EXCEPTION_PACKAGE: &str = "com.amazonaws.services.kms.model";

/// The two classes `DescribeKey` refuses a key reference under
/// (`smithy_query(query="operation",operation="DescribeKey")` declares `NotFoundException`
/// and `InvalidArnException` among its errors): an identifier that resolves to no key, and
/// one that cannot be read as the ARN it is written as.
const NOT_FOUND_CLASS: &str = "NotFoundException";
const INVALID_ARN_CLASS: &str = "InvalidArnException";

/// A key id of the single-Region form, used by the rows that only need an identifier this
/// endpoint never issued.
const ZEROED_KEY_ID: &str = "00000000-0000-0000-0000-000000000000";

/// The `Reason` a reference another service refused is reported under, a member of
/// `ValidationExceptionReason`.
const DEPENDENCY_REASON: &str = "INVALID_DEPENDENCY_REQUEST";

/// The `@length` maximum of `com.amazonaws.ebs#KmsKeyArn`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#KmsKeyArn")` reports `@length`
/// 1..2048), which is how large a key identifier a request may name.
const KMS_KEY_ARN_MAX_LENGTH: usize = 2048;

/// The two services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts
/// them, answering that engine as well so a test can read back what each service stored.
fn build_router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing here signs: the `Authorization` header carries only the credential scope,
    // which is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ebs_ebs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// The same two services, for a row that needs no reading behind the wire.
fn build_router() -> MultiServiceRouter {
    build_router_with_engine().0
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={AMBIENT_KEY}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One KMS call on its awsJson1_1 wire, returning `(status, body)`.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{KMS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("kms"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed)
}

/// One EBS `StartSnapshot` on its restJson1 wire, returning `(status, error code, body)`.
async fn start_snapshot(router: &MultiServiceRouter, body: &Value) -> (u16, String, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/snapshots")
        .header("host", format!("ebs.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("ebs"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the test request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
        .unwrap_or_default();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, error_code, parsed)
}

/// Create a symmetric encryption key through KMS's own `CreateKey` and answer its ARN.
async fn create_key(router: &MultiServiceRouter, description: &str) -> String {
    let (status, created) = kms(router, "CreateKey", &json!({ "Description": description })).await;
    assert_eq!(
        status, 200,
        "case {description:?}: CreateKey must succeed, got {status} {created}"
    );
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {description:?}: CreateKey reports an Arn, got {created}"))
        .to_string()
}

/// A key ARN of this endpoint's Region and account naming the key id `key_id`, which is
/// the form `KmsKeyArn`'s pattern admits.
fn key_arn(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")
}

/// A member of a response body, or the empty string when it is absent.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What a KMS refusal states on its awsJson1_1 wire: the simple name of the class its
/// `__type` discriminator carries — which is also the simple name of the exception class an
/// SDK raises for it, and so the one a relay reports — and the sentence it worded, which that
/// wire carries in `message`.
fn kms_error(body: &Value) -> (String, String) {
    let class = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    (class, member(body, "message"))
}

/// Make KMS stop holding the key `arn` names, which is the state its store is in once the
/// key is gone: `DescribeKey` then answers its not-found class for that identifier, exactly
/// as it does for an identifier the endpoint never issued.
fn forget_key(engine: &engine::InMemoryEngine, case: &str, arn: &str) {
    let state = service_com_amazonaws_kms_trentservice::state::service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: KMS's own store must be reachable"));
    let mut store = state.lock();
    store.keys.remove(arn);
    store.key_order.retain(|held| held != arn);
}

/// How many snapshots the EBS store holds, which is what says whether a call minted one.
fn stored_snapshots(engine: &engine::InMemoryEngine, case: &str) -> usize {
    let state = service_com_amazonaws_ebs_ebs::state::service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: the EBS store must be reachable"));
    let store = state.lock();
    store.snapshots.len()
}

/// One row of the replay table: its name, and the create request it words around the key ARN
/// it is handed.
type ReplayRow = (&'static str, fn(&str) -> Value);

/// RULE: a retry carrying the `ClientToken` of a call that SUCCEEDED returns that call's
/// result and has no additional effect — "The subsequent retries with the same client token
/// return the result from the original successful request and they have no additional
/// effect"
/// (`smithy_query(query="doc",shape="com.amazonaws.ebs#StartSnapshotRequest",member="ClientToken")`).
/// So the recorded answer is what the retry gets however the resources the request
/// REFERENCES have moved on, and the retry resolves none of them: the reference to a key
/// ANOTHER service holds is resolved only on the way to creating a snapshot, which a retry
/// does not do.
///
/// The rows span what the rule generalises over: what the create request carries beside the
/// key reference (nothing, a description and tags, a `Timeout` and a larger volume), and
/// whether the retry repeats the original request (which replays) or a different one under
/// the same token (which is still the token conflict, not the dependency refusal).
///
/// Two services have to agree for this to hold, so this is the suite that can pin it: the
/// EBS crate's own tests see no KMS, and an emulator assembled without one accepts every key
/// reference as given.
#[tokio::test]
async fn a_retry_replays_the_original_answer_for_a_key_kms_no_longer_holds() {
    let rows: &[ReplayRow] = &[
        (
            "a bare key reference",
            |arn| json!({ "VolumeSize": 1, "KmsKeyArn": arn }),
        ),
        ("a key reference with a description and tags", |arn| {
            json!({
                "VolumeSize": 2,
                "KmsKeyArn": arn,
                "Description": "encrypted under a key that goes away",
                "Tags": [{ "Key": "team", "Value": "backup" }],
            })
        }),
        ("a key reference with a Timeout and a larger volume", |arn| {
            json!({ "VolumeSize": 4, "KmsKeyArn": arn, "Timeout": 30 })
        }),
    ];

    for (case, request) in rows {
        let (router, engine) = build_router_with_engine();
        let arn = create_key(&router, case).await;
        // `ClientToken`'s pattern `^[\S]+$` admits no whitespace, so the row's name is
        // joined into one token.
        let token = format!("token-{}", case.replace(' ', "-"));
        let mut body = request(&arn);
        body["ClientToken"] = json!(token);

        let (status, error_code, original) = start_snapshot(&router, &body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the create must answer 201, got {status} {error_code} {original}"
        );
        let minted = stored_snapshots(&engine, case);
        assert_eq!(
            minted, 1,
            "case {case:?}: the create must have stored its snapshot, got {minted} stored"
        );

        forget_key(&engine, case, &arn);

        // The key really did stop resolving, so the replay below is not just a create whose
        // reference still resolves: the same request under a FREE token is now the
        // dependent-service refusal.
        let mut fresh = body.clone();
        fresh["ClientToken"] = json!(format!("{token}-free"));
        let (refused_status, refused_code, refused_body) = start_snapshot(&router, &fresh).await;
        assert_eq!(
            refused_status, 400,
            "case {case:?}: a key KMS no longer holds must be refused 400, got \
             {refused_status} {refused_code} {refused_body}"
        );
        assert_eq!(
            member(&refused_body, "Reason"),
            DEPENDENCY_REASON,
            "case {case:?}: expected Reason {DEPENDENCY_REASON}, got {refused_body}"
        );

        // The retry of the request that SUCCEEDED replays its answer, byte for byte.
        let (retry_status, retry_code, retry) = start_snapshot(&router, &body).await;
        assert_eq!(
            retry_status, 201,
            "case {case:?}: expected the retry to replay the original 201, got {retry_status} \
             {retry_code} {retry}"
        );
        assert_eq!(
            retry, original,
            "case {case:?}: expected the retry to return the original body {original}, got {retry}"
        );

        // "they have no additional effect": the retry minted no snapshot, and the refused
        // create under the free token minted none either.
        let after = stored_snapshots(&engine, case);
        assert_eq!(
            after, minted,
            "case {case:?}: expected the retry to mint no snapshot, got {after} stored"
        );

        // A DIFFERENT request under the same token is the token conflict, whatever has
        // become of the key it names: the token is consulted before the reference is, so
        // which refusal a mismatched retry earns does not depend on another service either.
        let mut different = body.clone();
        different["VolumeSize"] = json!(64);
        let (conflict_status, conflict_code, conflict_body) =
            start_snapshot(&router, &different).await;
        assert_eq!(
            conflict_status, 409,
            "case {case:?}: a different request under the same token must be refused 409, got \
             {conflict_status} {conflict_code} {conflict_body}"
        );
        assert!(
            conflict_code.ends_with("ConflictException"),
            "case {case:?}: expected the ConflictException error code, got {conflict_code:?} with \
             {conflict_body}"
        );
    }
}

#[tokio::test]
async fn start_snapshot_refuses_a_kms_key_that_kms_does_not_hold() {
    let router = build_router();

    // Rows differ in the identifier the reference names, and so in the CLASS KMS refuses it
    // under and the sentence that class words — which together are the whole of what the
    // relay has to carry through. None of the identifiers was ever issued by this endpoint,
    // and each is of the form `KmsKeyArn`'s modelled `@pattern` admits
    // (`^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/`), so every row reaches the resolution rather
    // than the request boundary. The spread: well-formed single-Region key ids and a
    // multi-Region one, which are reported as the key ARN that does not exist; ARNs whose
    // Region, partition or account is not this endpoint's, which are reported by the field
    // that places them outside; an identifier at the member's modelled maximum, which is how
    // far the relayed sentence could grow and which KMS words as an identifier it could never
    // have issued; and an ARN naming no key id at all, which KMS refuses under its
    // invalid-ARN class rather than its not-found one. So each row states the ARN it names,
    // the class it earns and the sentence that class words for it.
    let maximal = key_arn(&"a".repeat(KMS_KEY_ARN_MAX_LENGTH - key_arn("").len()));
    let other_account = format!("arn:aws:kms:{REGION}:999999999999:key/{ZEROED_KEY_ID}");
    let no_key_id = format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/");
    let rows: &[(&str, String, &str, String)] = &[
        (
            "a key id of zeroes",
            key_arn(ZEROED_KEY_ID),
            NOT_FOUND_CLASS,
            format!("Key '{}' does not exist", key_arn(ZEROED_KEY_ID)),
        ),
        (
            "a key id of repeated digits",
            key_arn("11111111-2222-3333-4444-555555555555"),
            NOT_FOUND_CLASS,
            format!(
                "Key '{}' does not exist",
                key_arn("11111111-2222-3333-4444-555555555555")
            ),
        ),
        (
            "a key id of mixed hex",
            key_arn("9f8e7d6c-5b4a-3928-1706-fedcba987654"),
            NOT_FOUND_CLASS,
            format!(
                "Key '{}' does not exist",
                key_arn("9f8e7d6c-5b4a-3928-1706-fedcba987654")
            ),
        ),
        (
            "a multi-Region key id",
            key_arn(&format!("mrk-{}", "0".repeat(32))),
            NOT_FOUND_CLASS,
            format!(
                "Key '{}' does not exist",
                key_arn(&format!("mrk-{}", "0".repeat(32)))
            ),
        ),
        (
            "an ARN of another account",
            other_account.clone(),
            NOT_FOUND_CLASS,
            format!("Key '{other_account}' does not exist"),
        ),
        (
            "an ARN pinned to another Region",
            format!("arn:aws:kms:eu-west-1:{ACCOUNT}:key/{ZEROED_KEY_ID}"),
            NOT_FOUND_CLASS,
            "Invalid arn eu-west-1".to_string(),
        ),
        (
            "an ARN of another partition",
            format!("arn:aws-cn:kms:{REGION}:{ACCOUNT}:key/{ZEROED_KEY_ID}"),
            NOT_FOUND_CLASS,
            "Invalid arn aws-cn".to_string(),
        ),
        (
            "a key identifier at the modelled maximum",
            maximal.clone(),
            NOT_FOUND_CLASS,
            format!("Invalid keyId '{maximal}'"),
        ),
        (
            "an ARN naming no key id at all",
            no_key_id.clone(),
            INVALID_ARN_CLASS,
            format!("The specified ARN is not valid: {no_key_id}."),
        ),
    ];

    for (case, arn, class, said) in rows {
        // The sentence and the class this row expects are the dependency's OWN, so the row
        // is checked against KMS itself first, on KMS's wire: a relay can only be held to
        // carrying through what the dependency actually answered.
        let (kms_status, refused) = kms(&router, "DescribeKey", &json!({ "KeyId": arn })).await;
        assert_eq!(
            kms_status, 400,
            "case {case:?}: KMS must refuse this identifier, got {kms_status} {refused}"
        );
        assert_eq!(
            kms_error(&refused),
            ((*class).to_string(), said.clone()),
            "case {case:?}: expected KMS to answer {class} {said:?}, got {refused}"
        );

        let (status, error_code, body) = start_snapshot(
            &router,
            &json!({ "VolumeSize": 1, "Encrypted": true, "KmsKeyArn": arn.clone() }),
        )
        .await;

        assert_eq!(
            status, 400,
            "case {case:?}: a key KMS does not hold must be refused 400, got {status} {body}"
        );
        assert!(
            error_code.ends_with("ValidationException"),
            "case {case:?}: expected the ValidationException error code, got {error_code:?}"
        );
        assert_eq!(
            member(&body, "Reason"),
            DEPENDENCY_REASON,
            "case {case:?}: expected Reason {DEPENDENCY_REASON}, got {body}"
        );

        // The message wraps KMS's own answer: the class it refused under, named in KMS's own
        // package, its sentence about the identifier the request supplied, and the clause
        // naming the service, the status of that class, the error code and the identifier of
        // the answer.
        let message = member(&body, "Message");
        let opening = format!("{DEPENDENCY_PREFIX} {KMS_EXCEPTION_PACKAGE}.{class}: ");
        assert!(
            message.starts_with(&opening),
            "case {case:?}: expected the message to open {opening:?}, got {message:?}"
        );
        assert!(
            message.contains(&format!(
                "(Service: AWSKMS; Status Code: 400; Error Code: {class}; Request ID: "
            )) && message.ends_with("; Proxy: null)"),
            "case {case:?}: expected the relayed clause naming the dependency, got {message:?}"
        );

        // The dependency's own sentence is relayed WHOLE: it is KMS's report of the key the
        // request named, so the caller reads exactly what KMS said about it — the whole ARN
        // included, however far that takes the message past the `@length` the modelled
        // `Message` member carries, which is a bound AWS does not hold a relayed dependency
        // refusal to.
        let relayed = message
            .strip_prefix(&opening)
            .and_then(|rest| rest.split(" (Service: AWSKMS;").next())
            .unwrap_or_else(|| panic!("case {case:?}: expected a relayed sentence in {message:?}"))
            .to_string();
        assert_eq!(
            relayed, *said,
            "case {case:?}: expected KMS's whole sentence {said:?}, got {relayed:?}"
        );
        assert!(
            !message.contains("bytes]"),
            "case {case:?}: no part of the relayed sentence is marked as elided, got \
             {message:?}"
        );

        assert!(
            body.get("SnapshotId").is_none(),
            "case {case:?}: a refused StartSnapshot must create no snapshot, got {body}"
        );
    }
}

#[tokio::test]
async fn start_snapshot_accepts_a_kms_key_that_kms_holds() {
    let router = build_router();

    // Rows: two keys KMS really holds (so the acceptance is about the key resolving, not
    // about the first create being special), plus the two encryption requests that name
    // no key at all and so have no reference to resolve.
    let first = create_key(&router, "the first snapshot key").await;
    let second = create_key(&router, "the second snapshot key").await;
    let cases: &[(&str, Value, Option<&str>)] = &[
        (
            "a key KMS holds",
            json!({ "VolumeSize": 1, "KmsKeyArn": first.clone() }),
            Some("sse-kms"),
        ),
        (
            "a second key KMS holds",
            json!({ "VolumeSize": 2, "KmsKeyArn": second.clone() }),
            Some("sse-kms"),
        ),
        (
            "encryption with no key named",
            json!({ "VolumeSize": 1, "Encrypted": true }),
            Some("sse-ebs"),
        ),
        (
            "no encryption at all",
            json!({ "VolumeSize": 1 }),
            None,
        ),
    ];

    for (case, request, expected_sse) in cases {
        let (status, error_code, body) = start_snapshot(&router, request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: StartSnapshot must answer 201, got {status} {error_code} {body}"
        );
        assert_eq!(
            body.get("SseType").and_then(Value::as_str),
            *expected_sse,
            "case {case:?}: SseType must follow the encryption inputs, got {body}"
        );
        assert_eq!(
            body.get("KmsKeyArn").and_then(Value::as_str),
            request.get("KmsKeyArn").and_then(Value::as_str),
            "case {case:?}: the stored key reference must be reported back, got {body}"
        );

        // Round trip: the snapshot was really created, which is what the refusal above
        // must prevent. The read path sees a snapshot once it is sealed, so it is sealed
        // with the count of blocks written to it — none.
        let snapshot_id = body
            .get("SnapshotId")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: StartSnapshot reports a SnapshotId, got {body}"))
            .to_string();
        let sealed = http::Request::builder()
            .method("POST")
            .uri(format!("/snapshots/completion/{snapshot_id}"))
            .header("host", format!("ebs.{REGION}.amazonaws.com"))
            .header("x-amz-ChangedBlocksCount", "0")
            .header("authorization", authorization("ebs"))
            .body(Bytes::new())
            .expect("the test request builds");
        assert_eq!(
            router.dispatch(sealed).await.status().as_u16(),
            202,
            "case {case:?}: the created snapshot must be completable"
        );
        let listed = http::Request::builder()
            .method("GET")
            .uri(format!("/snapshots/{snapshot_id}/blocks"))
            .header("host", format!("ebs.{REGION}.amazonaws.com"))
            .header("authorization", authorization("ebs"))
            .body(Bytes::new())
            .expect("the test request builds");
        assert_eq!(
            router.dispatch(listed).await.status().as_u16(),
            200,
            "case {case:?}: the created snapshot must be readable back"
        );
    }
}
