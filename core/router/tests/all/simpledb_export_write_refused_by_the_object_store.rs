// SPDX-License-Identifier: CC0-1.0

//! What a SimpleDBv2 domain export reports when this emulator's own Amazon S3 ANSWERS its
//! write with a refusal — whatever that answer's error code is.
//!
//! RULE: a domain export IS the write of the exported domain's items into the caller's
//! bucket, so every answer the object store names an ERROR CODE in is an answer about that
//! write: nothing was stored at the address the export was pointed at. Such an export
//! therefore reaches `FAILED` — "export encountered an error"
//! (`smithy_query(query="shape",shape="ExportStatus")`) — carrying the store's own answer as
//! its `failureCode` and `failureMessage`, and reports no `exportManifest` and no
//! `itemsCount`, because neither describes anything that exists. Only a write the store TOOK
//! completes the export.
//!
//! The rows span what the rule generalises over — WHICH code the store answered with, in
//! each of the classes it answers one from:
//!
//! * a refusal the store raised inside another service and relays under that service's
//!   exception name (`KMS.NotFoundException`, for server-side encryption asking for a key
//!   the key service holds no key for);
//! * a refusal about the composed object key itself (`KeyTooLongError`, Amazon S3's
//!   published code for a key past the 1,024-byte limit of "a sequence of Unicode characters
//!   whose UTF-8 encoding is at most 1,024 bytes long");
//! * a refusal about the bucket the export names (`NoSuchBucket`);
//!
//! beside the control row where the store takes every object and the export completes. The
//! `failureCode` each publishes is inside the modelled member's own `^[a-zA-Z0-9]+$`
//! (`smithy_query(query="shape",shape="FailureCode",model_path="services/service-com-amazonaws-simpledbv2-simpledbv2/smithy-model/com-amazonaws-simpledbv2-simpledbv2.json")`),
//! which is asserted of every row.
//!
//! The refusal only exists when there is an object store to refuse — and, for the relayed
//! one, a key service to raise it — so these assertions need the assembled emulator rather
//! than the service's own single-service router. The wire helpers are the ones
//! `all/simpledb_domain_export_writes_its_items_to_s3.rs` already owns.

use serde_json::{json, Value};

use crate::simpledb_domain_export_writes_its_items_to_s3::{
    emulator, given_bucket, listed_keys, poll_until_terminal, sdb, simpledbv2, BUCKET, REGION,
};
use crate::simpledb_export_artifacts_are_located_by_listing::{export_id_of, MANIFEST_SUMMARY};

/// The emulator's own account, which a key ARN this emulator can resolve names.
const ACCOUNT: &str = "000000000000";

/// A key id in the form AWS KMS issues one in, and which no `CreateKey` in this emulator
/// ever minted — so the key service answers that it holds no key for it. (The form is the one
/// KMS's own `KeyId` documentation gives as its example.)
const UNMINTED_KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";

/// The error code Amazon S3 answers a write whose SSE-KMS key reference resolves to no key
/// with: the exception the key service raised, qualified by the service that raised it.
const RELAYED_KEY_CODE: &str = "KMS.NotFoundException";

/// Amazon S3's published code for an object key past the byte limit ("KeyTooLongError — Your
/// key is too long", Amazon S3 "Error responses").
const KEY_TOO_LONG_CODE: &str = "KeyTooLongError";

/// Amazon S3's published code for a bucket the store does not hold, and a bucket name no
/// create here ever made.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";
const ABSENT_BUCKET: &str = "simpledb-refused-export-bucket-missing";

/// The modelled maximum of `s3KeyPrefix` (`@length(1, 850)`), and the published maximum
/// number of bytes an Amazon S3 object key carries — a prefix at the first composes, with a
/// domain name at the 255 characters Amazon SimpleDB admits, a key past the second.
const LONGEST_KEY_PREFIX_LEN: usize = 850;
const MAX_OBJECT_KEY_BYTES: usize = 1024;
const LONGEST_DOMAIN_NAME_LEN: usize = 255;

/// The number a completed export answers for `itemsCount`, spelled out rather than taken
/// from the service's own constant.
const PUBLISHED_ITEMS_COUNT: i64 = 100;

/// What the object store does with the export's write, and what the export must then report.
enum Outcome {
    /// The store ANSWERED the write with this error code, so the export carries it: the
    /// `failureCode` it publishes, and the text its `failureMessage` states.
    Refused {
        failure_code: &'static str,
        stated: Vec<String>,
    },
    /// The store took every object, so the export completed.
    Written,
}

/// One row: the case, the domain exported, where it is exported to and what the export must
/// report.
struct Row {
    case: &'static str,
    domain: String,
    bucket: String,
    prefix: Option<String>,
    /// `s3SseAlgorithm` and `s3SseKmsKeyId`, as the start names them.
    sse: Option<(&'static str, Option<String>)>,
    outcome: Outcome,
}

fn rows() -> Vec<Row> {
    let unminted_key = format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{UNMINTED_KEY_ID}");
    vec![
        Row {
            case: "server-side encryption naming a key the key service holds no key for",
            domain: "refused-export-sse-kms-domain".to_string(),
            bucket: BUCKET.to_string(),
            prefix: Some("refused/kms/".to_string()),
            sse: Some(("KMS", Some(unminted_key.clone()))),
            outcome: Outcome::Refused {
                // The store's own code, with the characters the modelled member does not
                // admit removed, and its own sentence about the key it could not use.
                failure_code: "KMSNotFoundException",
                stated: vec![RELAYED_KEY_CODE.to_string(), unminted_key],
            },
        },
        Row {
            case: "a composed object key longer than an Amazon S3 key may be",
            // 255 characters, the longest domain name Amazon SimpleDB admits.
            domain: format!(
                "refused-export-long-key-{filler}",
                filler = "d".repeat(LONGEST_DOMAIN_NAME_LEN - "refused-export-long-key-".len())
            ),
            bucket: BUCKET.to_string(),
            prefix: Some("p".repeat(LONGEST_KEY_PREFIX_LEN)),
            sse: None,
            outcome: Outcome::Refused {
                failure_code: KEY_TOO_LONG_CODE,
                stated: vec![],
            },
        },
        Row {
            case: "a bucket the object store does not hold",
            domain: "refused-export-absent-bucket-domain".to_string(),
            bucket: ABSENT_BUCKET.to_string(),
            prefix: Some("refused/absent/".to_string()),
            sse: None,
            outcome: Outcome::Refused {
                failure_code: NO_SUCH_BUCKET_CODE,
                stated: vec![ABSENT_BUCKET.to_string()],
            },
        },
        Row {
            case: "a write the object store takes, under server-side encryption it performs",
            domain: "refused-export-served-domain".to_string(),
            bucket: BUCKET.to_string(),
            prefix: Some("refused/served/".to_string()),
            sse: Some(("AES256", None)),
            outcome: Outcome::Written,
        },
    ]
}

/// The item every row's domain holds, so each export has data to write.
const ITEM: (&str, &str, &str) = ("item-a", "owner", "accounting");

#[tokio::test]
async fn an_answered_refusal_of_an_exports_write_fails_the_export() {
    let router = emulator();
    given_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        // The domain and its item, written over the API that owns them: the 2009-04-15
        // `CreateDomain` and `PutAttributes` this same endpoint serves.
        let (status, body) = sdb(
            &router,
            &[("Action", "CreateDomain"), ("DomainName", &row.domain)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the domain must be created on the sdb wire, got {status} with \
             {body}"
        );
        let (item, name, value) = ITEM;
        let (status, body) = sdb(
            &router,
            &[
                ("Action", "PutAttributes"),
                ("DomainName", &row.domain),
                ("ItemName", item),
                ("Attribute.0.Name", name),
                ("Attribute.0.Value", value),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the item must be written, got {status} with {body}"
        );

        let mut start = json!({"domainName": row.domain, "s3Bucket": row.bucket});
        if let Some(prefix) = &row.prefix {
            start["s3KeyPrefix"] = json!(prefix);
        }
        if let Some((algorithm, key)) = &row.sse {
            start["s3SseAlgorithm"] = json!(algorithm);
            if let Some(key) = key {
                start["s3SseKmsKeyId"] = json!(key);
            }
        }
        // The start itself is ACCEPTED whatever the write runs into: the export's outcome is
        // what `GetExport` reports, not what the start answers.
        let (status, accepted) = simpledbv2(&router, "StartDomainExport", &start).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the export must be accepted, got {status} with {accepted:?}"
        );
        let arn = accepted
            .get("exportArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !arn.is_empty(),
            "case {case:?}: the start answers the export's ARN, got {accepted:?}"
        );
        let export_id = export_id_of(&arn);
        let prefix = row.prefix.clone().unwrap_or_default();

        let settled = poll_until_terminal(&router, case, &arn).await;
        let reported = settled
            .get("exportStatus")
            .and_then(Value::as_str)
            .unwrap_or_default();

        match &row.outcome {
            Outcome::Refused {
                failure_code,
                stated,
            } => {
                assert_eq!(
                    reported, "FAILED",
                    "case {case:?}: an export whose write the object store refused reaches \
                     FAILED, got {settled:?}"
                );
                let published = settled
                    .get("failureCode")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert_eq!(
                    published, *failure_code,
                    "case {case:?}: the export publishes the answer the object store gave, \
                     expected {failure_code:?}, got {settled:?}"
                );
                assert!(
                    !published.is_empty()
                        && published.chars().all(|held| held.is_ascii_alphanumeric()),
                    "case {case:?}: the published failureCode is inside the modelled \
                     ^[a-zA-Z0-9]+$, got {published:?}"
                );
                let message = settled
                    .get("failureMessage")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                assert!(
                    !message.is_empty(),
                    "case {case:?}: a failed export states why, got {settled:?}"
                );
                for fragment in stated {
                    assert!(
                        message.contains(fragment.as_str()),
                        "case {case:?}: the failure message states {fragment:?}, got \
                         {message:?}"
                    );
                }
                // Neither member describes anything that exists, so neither is published.
                assert!(
                    settled.get("exportManifest").is_none()
                        && settled.get("itemsCount").is_none(),
                    "case {case:?}: an export that wrote nothing reports no manifest and no \
                     itemsCount, got {settled:?}"
                );
                // And the bucket holds none of this export's objects.
                let keys = listed_keys(&router, case, &prefix).await;
                assert!(
                    keys.iter().all(|key| !key.contains(&export_id)),
                    "case {case:?}: a refused export leaves no object behind, got {keys:?}"
                );
            }
            Outcome::Written => {
                assert_eq!(
                    reported, "SUCCEEDED",
                    "case {case:?}: an export whose data the store took reaches SUCCEEDED, \
                     got {settled:?}"
                );
                assert!(
                    settled.get("failureCode").is_none()
                        && settled.get("failureMessage").is_none(),
                    "case {case:?}: a completed export has no failure to report, got \
                     {settled:?}"
                );
                assert_eq!(
                    settled.get("itemsCount").and_then(Value::as_i64),
                    Some(PUBLISHED_ITEMS_COUNT),
                    "case {case:?}: a completed export publishes its itemsCount, got \
                     {settled:?}"
                );
                let keys = listed_keys(&router, case, &prefix).await;
                assert!(
                    keys.iter()
                        .any(|key| key.contains(&export_id) && key.ends_with(MANIFEST_SUMMARY)),
                    "case {case:?}: a completed export's artifacts are in the bucket, got \
                     {keys:?}"
                );
            }
        }
    }
}

/// The key the row above composes is really past Amazon S3's published limit, which is WHY
/// the object store answers that row's write with its over-long-key code: the modelled
/// maximum prefix, the fixed segment, the export's own id, the longest domain name Amazon
/// SimpleDB admits and the shortest artifact name of the layout already exceed it.
#[test]
fn the_longest_admissible_prefix_and_domain_compose_a_key_past_the_published_limit() {
    // The layout's own part of the key: `/AWSSimpleDB/<id>/<domain>/` plus the marker
    // object's name, with an id in the hyphenated RFC 4122 rendering this service mints.
    let composed = LONGEST_KEY_PREFIX_LEN
        + "/AWSSimpleDB/".len()
        + "1234abcd-12ab-34cd-56ef-1234567890ab/".len()
        + LONGEST_DOMAIN_NAME_LEN
        + "/_started".len();
    assert!(
        composed > MAX_OBJECT_KEY_BYTES,
        "the composed key is past the published {MAX_OBJECT_KEY_BYTES}-byte limit, got \
         {composed}"
    );
}
