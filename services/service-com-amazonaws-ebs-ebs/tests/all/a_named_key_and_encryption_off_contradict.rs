// SPDX-License-Identifier: CC0-1.0

//! A request that names an encryption KEY while asking for NO encryption states two
//! opposite intents about the one snapshot, so the service refuses it and creates nothing.
//!
//! `StartSnapshotRequest$KmsKeyArn` is "the Amazon Resource Name (ARN) of the Key
//! Management Service (KMS) key to be used to encrypt the snapshot" and
//! `StartSnapshotRequest$Encrypted` "indicates whether to encrypt the snapshot"
//! (`smithy_query(query="operation",operation="StartSnapshot",model_path="services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json")`),
//! so naming a key asks for an encrypted snapshot while `Encrypted: false` asks for one
//! that is not encrypted at all. The modelled `ValidationException` (HTTP 400) is what
//! such a request earns, with the service's fixed sentence for the pair, and no snapshot
//! is minted for it.
//!
//! The rule is about the two members DISAGREEING, not about either one: a key named beside
//! `Encrypted: true`, a key named on its own, and `Encrypted: false` on its own are each
//! accepted, and the snapshot each stores carries the encryption the request asked for.
//!
//! Every test drives real HTTP through the same `MultiServiceRouter` the production router
//! uses, over the harness `snapshot_block_loop` owns, and asserts the rule over a TABLE of
//! inputs whose rows differ along the key's partition, Region, account and id spelling, the
//! volume size, and which other optional members travel beside the encryption ones.

use serde_json::json;
use service_com_amazonaws_ebs_ebs::state::service_state;

use crate::snapshot_block_loop::{member, router_with_engine, start_snapshot};

/// The sentence this service refuses the contradiction with, written out here rather than
/// imported so the test pins the text a caller reads off the wire.
const ENCRYPT_FALSE_WITH_KEY_REFUSAL: &str = "Encrypt cannot be false when KmsKeyArn is specified";

/// Key ARNs a request may name, each satisfying the modelled `KmsKeyArn` pattern
/// `^arn:aws[a-z\-]*:kms:.*:[0-9]{12}:key/`
/// (`smithy_query(query="shape",shape="com.amazonaws.ebs#KmsKeyArn",model_path="services/service-com-amazonaws-ebs-ebs/smithy-model/com-amazonaws-ebs-ebs.json")`):
/// keys of three partitions, three Regions, two accounts and two id spellings, so no
/// assertion below is a property of one key's form.
const KEY_ARN_COMMERCIAL: &str =
    "arn:aws:kms:us-east-1:000000000000:key/1a2b3c4d-5e6f-4071-8293-a4b5c6d7e8f9";
const KEY_ARN_UPPERCASE_ID: &str =
    "arn:aws:kms:eu-central-1:123456789012:key/F00DCAFE-1111-4222-8333-444455556666";
const KEY_ARN_GOV_PARTITION: &str =
    "arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/9f8e7d6c-5b4a-4938-9706-fedcba987654";
const KEY_ARN_CN_PARTITION: &str =
    "arn:aws-cn:kms:cn-north-1:000000000000:key/abcdef01-2345-4678-89ab-cdef01234567";

/// How many snapshots this service's store holds.
fn stored_snapshot_count(engine: &engine::InMemoryEngine, case: &str) -> usize {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let store = state.lock();
    store.snapshots.len()
}

/// The stored snapshot's encryption, as `(encrypted, sse type, key arn)`.
fn stored_encryption(
    engine: &engine::InMemoryEngine,
    case: &str,
    snapshot_id: &str,
) -> (bool, Option<String>, Option<String>) {
    let state = service_state(engine)
        .unwrap_or_else(|| panic!("case {case:?}: this service's store must be reachable"));
    let store = state.lock();
    let snapshot = store
        .snapshots
        .get(snapshot_id)
        .unwrap_or_else(|| panic!("case {case:?}: {snapshot_id} must be stored"));
    (
        snapshot.encrypted,
        snapshot
            .sse_type
            .map(|sse_type| sse_type.as_wire().to_string()),
        snapshot.kms_key_arn.clone(),
    )
}

/// RULE: `Encrypted: false` beside a `KmsKeyArn` is the modelled `ValidationException`,
/// whichever key the request names and whatever else it carries — and the refused call
/// mints no snapshot, so no caller that asked for an unencrypted snapshot is left holding
/// an encrypted one.
#[tokio::test]
async fn a_key_named_with_encryption_off_is_refused_and_stores_nothing() {
    let (router, engine) = router_with_engine();

    // Rows differ along the key's partition, Region, account and id spelling, the volume
    // size, and which other optional members the request carries beside the two that
    // disagree.
    let cases: &[(&str, serde_json::Value)] = &[
        (
            "a commercial-partition key",
            json!({ "VolumeSize": 1, "Encrypted": false, "KmsKeyArn": KEY_ARN_COMMERCIAL }),
        ),
        (
            "a key of another Region, account and id spelling",
            json!({ "VolumeSize": 64, "Encrypted": false, "KmsKeyArn": KEY_ARN_UPPERCASE_ID }),
        ),
        (
            "a GovCloud-partition key",
            json!({ "VolumeSize": 2, "Encrypted": false, "KmsKeyArn": KEY_ARN_GOV_PARTITION }),
        ),
        (
            "a China-partition key",
            json!({ "VolumeSize": 8, "Encrypted": false, "KmsKeyArn": KEY_ARN_CN_PARTITION }),
        ),
        (
            "a key beside a description, tags and a timeout",
            json!({
                "VolumeSize": 4,
                "Encrypted": false,
                "KmsKeyArn": KEY_ARN_COMMERCIAL,
                "Description": "a snapshot that asked for no encryption",
                "Tags": [{ "Key": "sim2real", "Value": "x" }],
                "Timeout": 30,
            }),
        ),
        (
            "a key beside a client token",
            json!({
                "VolumeSize": 1,
                "Encrypted": false,
                "KmsKeyArn": KEY_ARN_COMMERCIAL,
                "ClientToken": "token-key-with-encryption-off",
            }),
        ),
    ];

    for (case, request) in cases {
        let reply = start_snapshot(&router, request).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: a key named with encryption off must be refused 400, got {} with \
             body {}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        assert!(
            reply.error_code().ends_with("ValidationException"),
            "case {case:?}: expected the ValidationException error code, got {:?}",
            reply.error_code()
        );
        assert_eq!(
            member(&reply, "Reason"),
            "INVALID_PARAMETER_VALUE",
            "case {case:?}: the refusal must carry the parameter-value reason, got {}",
            reply.json()
        );
        let message = member(&reply, "Message");
        assert_eq!(
            message, ENCRYPT_FALSE_WITH_KEY_REFUSAL,
            "case {case:?}: the refusal's sentence is the service's fixed text, got {message:?}"
        );
        let stored = stored_snapshot_count(&engine, case);
        assert_eq!(
            stored, 0,
            "case {case:?}: a refused request must mint no snapshot, got {stored} stored"
        );
    }
}

/// One accepted row: the request, and the encryption the snapshot it mints must have.
struct AcceptedCase<'a> {
    case: &'a str,
    request: serde_json::Value,
    encrypted: bool,
    sse_type: Option<&'a str>,
    key_arn: Option<&'a str>,
}

/// RULE: the refusal is about the two members DISAGREEING. A key asked for WITH encryption,
/// a key asked for without saying anything about encryption, and encryption declined
/// without naming a key are each accepted, and each stores and reports the encryption the
/// request asked for.
#[tokio::test]
async fn agreeing_encryption_members_are_accepted_and_persisted() {
    let (router, engine) = router_with_engine();

    // Rows differ along which encryption members the request carries, the key they name and
    // the encryption that follows: `(reported SseType, reported KmsKeyArn)`.
    let cases = [
        AcceptedCase {
            case: "a key with Encrypted true",
            request: json!({ "VolumeSize": 1, "Encrypted": true, "KmsKeyArn": KEY_ARN_COMMERCIAL }),
            encrypted: true,
            sse_type: Some("sse-kms"),
            key_arn: Some(KEY_ARN_COMMERCIAL),
        },
        AcceptedCase {
            case: "a key of another partition with Encrypted true",
            request: json!({
                "VolumeSize": 2,
                "Encrypted": true,
                "KmsKeyArn": KEY_ARN_GOV_PARTITION,
            }),
            encrypted: true,
            sse_type: Some("sse-kms"),
            key_arn: Some(KEY_ARN_GOV_PARTITION),
        },
        AcceptedCase {
            case: "a key with no Encrypted at all",
            request: json!({ "VolumeSize": 4, "KmsKeyArn": KEY_ARN_UPPERCASE_ID }),
            encrypted: true,
            sse_type: Some("sse-kms"),
            key_arn: Some(KEY_ARN_UPPERCASE_ID),
        },
        AcceptedCase {
            case: "Encrypted false with no key",
            request: json!({ "VolumeSize": 1, "Encrypted": false }),
            encrypted: false,
            sse_type: None,
            key_arn: None,
        },
        AcceptedCase {
            case: "Encrypted true with no key",
            request: json!({ "VolumeSize": 1, "Encrypted": true }),
            encrypted: true,
            sse_type: Some("sse-ebs"),
            key_arn: None,
        },
    ];

    for AcceptedCase {
        case,
        request,
        encrypted,
        sse_type,
        key_arn,
    } in &cases
    {
        let reply = start_snapshot(&router, request).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: agreeing encryption members must be accepted 201, got {} with \
             body {}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let snapshot_id = member(&reply, "SnapshotId");
        assert!(
            snapshot_id.starts_with("snap-"),
            "case {case:?}: expected a minted snapshot id, got {snapshot_id:?}"
        );
        let reported = (
            reply.json().get("SseType").cloned(),
            reply.json().get("KmsKeyArn").cloned(),
        );
        let expected_reported = (
            sse_type.map(|value| json!(value)),
            key_arn.map(|value| json!(value)),
        );
        assert_eq!(
            reported, expected_reported,
            "case {case:?}: expected the reported (SseType, KmsKeyArn) {expected_reported:?}, \
             got {reported:?}"
        );
        let stored = stored_encryption(&engine, case, &snapshot_id);
        let expected_stored = (
            *encrypted,
            sse_type.map(str::to_string),
            key_arn.map(str::to_string),
        );
        assert_eq!(
            stored, expected_stored,
            "case {case:?}: expected the stored encryption {expected_stored:?}, got {stored:?}"
        );
    }
}
