// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the governance-BYPASS field a delete STATES, against the bucket it is
//! stated of.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour (status, error code, message, `<ArgumentName>`, whether the object is still there)
//! rather than any handler's internals.
//!
//! RULE: `x-amz-bypass-governance-retention` "indicates whether S3 Object Lock should bypass
//! Governance-mode restrictions" (`DeleteObjectRequest$BypassGovernanceRetention`, and the same
//! member on `DeleteObjects`) — a retention only a bucket with S3 Object Lock enabled holds — so
//! a request that STATES the field of a bucket without Object Lock states a field that bucket has
//! no use for and is refused 400 `InvalidArgument`, "x-amz-bypass-governance-retention is only
//! applicable to Object Lock enabled buckets.", naming the field in `<ArgumentName>`, with
//! nothing taken away. The refusal is about the field being stated rather than about the state it
//! names: a request stating either state earns it, and one that states the field nowhere is
//! served.
//!
//! The rows differ along what the rule generalises over: WHICH state the value names and in which
//! case it spells it, whether the field is stated at all, WHICH call carries it (the single-object
//! delete and the batch), whether the delete addresses a VERSION, and whether the addressed bucket
//! has Object Lock.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_s3_amazons3::state::{
    BYPASS_GOVERNANCE_RETENTION_HEADER, BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE,
    INVALID_ARGUMENT_CODE,
};

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// What every delete of this suite addresses.
const BODY: &[u8] = b"a-version-a-delete-addresses";

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// A bucket created with S3 Object Lock enabled — "specifies whether you want S3 Object Lock to
/// be enabled for the new bucket" (`CreateBucketRequest$ObjectLockEnabledForBucket`).
async fn object_lock_bucket(router: &MultiServiceRouter, name: &str) {
    let created = send(
        router,
        "PUT",
        &format!("/{name}"),
        &[("x-amz-bucket-object-lock-enabled", "true")],
        "",
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the Object Lock bucket {name:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// The headers a row sends the field with — none at all where it states the field nowhere.
fn field(value: Option<&str>) -> Vec<(&str, &str)> {
    value
        .map(|value| vec![(BYPASS_GOVERNANCE_RETENTION_HEADER, value)])
        .unwrap_or_default()
}

#[tokio::test]
async fn the_governance_bypass_field_is_refused_wherever_the_bucket_has_no_object_lock() {
    let router = router();
    let plain = "bypass-field-plain";
    let locked = "bypass-field-locked";
    bucket(&router, plain).await;
    object_lock_bucket(&router, locked).await;

    // (case, the bucket, the value the field carries — `None` states the field nowhere, whether
    //  the delete is carried out)
    let rows: [(&str, &str, Option<&str>, bool); 8] = [
        ("the state that asks for a bypass", plain, Some("true"), false),
        ("that state in upper case", plain, Some("TRUE"), false),
        ("the state that asks for none", plain, Some("false"), false),
        ("that state in mixed case", plain, Some("False"), false),
        ("the field stated nowhere", plain, None, true),
        ("a bypass on an Object Lock bucket", locked, Some("true"), true),
        ("no bypass on an Object Lock bucket", locked, Some("false"), true),
        ("the field stated nowhere on an Object Lock bucket", locked, None, true),
    ];

    for (index, (case, name, value, carried_out)) in rows.iter().enumerate() {
        // One key per row for the single-object delete, one for the version-addressed delete and
        // one for the batch, so a row that is carried out cannot take another row's subject away.
        let single = format!("bypass/single-{index}.bin");
        let versioned = format!("bypass/versioned-{index}.bin");
        let batched = format!("bypass/batched-{index}.bin");
        let mut version_id = String::new();
        for key in [&single, &versioned, &batched] {
            let stored = put_object(&router, name, key, BODY, &[]).await;
            assert_eq!(
                stored.status, 200,
                "case {case:?}: the write of {key:?} must succeed, got {} with body {:?}",
                stored.status,
                text(&stored)
            );
            if key == &versioned {
                version_id = stored.header("x-amz-version-id").unwrap_or_default();
            }
        }

        let headers = field(*value);
        let answered: Answer =
            send(&router, "DELETE", &format!("/{name}/{single}"), &headers, "").await;
        let address = match version_id.is_empty() {
            true => format!("/{name}/{versioned}"),
            false => format!("/{name}/{versioned}?versionId={version_id}"),
        };
        let by_version: Answer = send(&router, "DELETE", &address, &headers, "").await;
        let batch: Answer = send(
            &router,
            "POST",
            &format!("/{name}?delete"),
            &headers,
            &format!("<Delete xmlns=\"{XMLNS}\"><Object><Key>{batched}</Key></Object></Delete>"),
        )
        .await;

        if *carried_out {
            for (call, served, expected) in [
                ("DeleteObject", &answered, 204),
                ("DeleteObject by version", &by_version, 204),
                ("DeleteObjects", &batch, 200),
            ] {
                assert_eq!(
                    served.status, expected,
                    "case {case:?}/{call}: the delete must be carried out, got {} with body {:?}",
                    served.status,
                    text(served)
                );
            }
            let after = get_object(&router, name, &single, "", &[]).await;
            assert_eq!(
                after.status, 404,
                "case {case:?}: {single:?} must be gone, got {}",
                after.status
            );
            continue;
        }

        for (call, refused) in [
            ("DeleteObject", &answered),
            ("DeleteObject by version", &by_version),
            ("DeleteObjects", &batch),
        ] {
            let body = text(refused);
            assert_eq!(
                refused.status, 400,
                "case {case:?}/{call}: expected HTTP 400, got {} with body {body:?}",
                refused.status
            );
            assert_eq!(
                refused.error_code(),
                INVALID_ARGUMENT_CODE,
                "case {case:?}/{call}: expected the code {INVALID_ARGUMENT_CODE}, got {:?}",
                refused.error_code()
            );
            assert_eq!(
                refused.error_message(),
                BYPASS_GOVERNANCE_RETENTION_WITHOUT_LOCK_MESSAGE,
                "case {case:?}/{call}: expected that condition's published sentence, got {:?}",
                refused.error_message()
            );
            assert_eq!(
                refused.element("ArgumentName").as_deref(),
                Some(BYPASS_GOVERNANCE_RETENTION_HEADER),
                "case {case:?}/{call}: the refusal must name the field, got {:?} in body {body:?}",
                refused.element("ArgumentName")
            );
        }
        // And nothing the refused calls named was taken away.
        for key in [&single, &versioned, &batched] {
            let after = get_object(&router, name, key, "", &[]).await;
            assert_eq!(
                after.status, 200,
                "case {case:?}: {key:?} must still be there, got {} with body {:?}",
                after.status,
                text(&after)
            );
        }
    }
}
