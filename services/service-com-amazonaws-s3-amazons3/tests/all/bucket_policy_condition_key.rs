// SPDX-License-Identifier: CC0-1.0

//! The CONDITION KEYS a bucket policy may hold its grant under.
//!
//! RULE: a statement's `Condition` block compares a condition KEY against values, and a key is
//! a `<namespace>:<name>` pair whose namespace says which service answers it. A key written in
//! Amazon S3's own namespace that S3 publishes no such key in names a value no request can ever
//! carry, so the statement grants — or refuses — nothing; S3 refuses the document rather than
//! storing it: `MalformedPolicy` with HTTP 400 and "Policy has an invalid condition key", the
//! same class as a document naming an action the service does not publish, and the policy the
//! bucket already carries is left exactly as it was. A key of ANY OTHER namespace — a global
//! `aws:` key, a directory bucket's `s3express:` key, another service's — is not S3's to
//! publish, so it is admitted.
//!
//! What the rule generalises over, and what the rows below therefore differ along: the KEY
//! (misspellings of published keys, names S3 has never defined, the published families with and
//! without the tag key they carry), the CASING (condition key names are not case-sensitive),
//! the OPERATOR the clause stands under, which statement of the document carries it, and the
//! NAMESPACE — the accepted rows include keys the emulator answers for no request at all,
//! because publishing a key and answering it are different questions.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    INVALID_CONDITION_KEY_MESSAGE, MALFORMED_POLICY_CODE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, get_bucket_policy, put_bucket_policy, router};
use super::bucket_public_access_block::allow_public_access;

/// The bucket every row is put on.
const BUCKET: &str = "policy-condition-key-bucket";

/// A document the bucket takes, which every refused row is asserted to have left in place.
fn baseline() -> String {
    document(serde_json::json!({"StringEquals": {"s3:prefix": "home/"}}))
}

/// A one-statement document whose grant is held under `condition` — the shape every row varies
/// the `Condition` element of.
fn document(condition: serde_json::Value) -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ConditionedRead",
            "Effect": "Allow",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
            "Condition": condition,
        }],
    })
    .to_string()
}

/// Stand the bucket up with the baseline policy stored on it.
async fn bucket_with_baseline() -> MultiServiceRouter {
    let router = router();
    let created = create_bucket(&router, BUCKET, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    // Every row grants to the wildcard principal, which Block Public Access would deny on its
    // own; this suite is about the condition KEY, so the guardrail is lifted first.
    allow_public_access(&router, BUCKET).await;
    let stored = put_bucket_policy(&router, BUCKET, &baseline()).await;
    assert_eq!(
        stored.status, 204,
        "the baseline document must be stored, got {} with body {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );
    router
}

#[tokio::test]
async fn a_condition_key_this_service_publishes_none_of_refuses_the_document() {
    let router = bucket_with_baseline().await;
    let rows: Vec<(&str, String)> = vec![
        (
            "a name S3 has never defined",
            document(serde_json::json!({"StringEquals": {"s3:nosuchkey": "x"}})),
        ),
        (
            "a misspelling of a published key",
            document(serde_json::json!({"StringEquals": {"s3:prefixx": "home/"}})),
        ),
        (
            "a published key with a character dropped",
            document(serde_json::json!({"StringEquals": {"s3:x-amz-ac": "private"}})),
        ),
        (
            "a published family named without its tag key",
            document(serde_json::json!({"StringEquals": {"s3:ExistingObjectTag": "red"}})),
        ),
        (
            "a published family named with an empty tag key",
            document(serde_json::json!({"StringEquals": {"s3:ExistingObjectTag/": "red"}})),
        ),
        (
            // A member name is arbitrary text: a key carrying MULTI-BYTE characters where a
            // published family's name ends is read as the unpublished key it is.
            "a key whose characters straddle a published family's name",
            document(
                serde_json::json!({"StringEquals": {"s3:ExistingObjectTag\u{1f600}/colour": "red"}}),
            ),
        ),
        (
            "a key that is multi-byte text under this service's namespace",
            document(serde_json::json!({"StringEquals": {"s3:\u{20ac}\u{20ac}\u{20ac}": "x"}})),
        ),
        (
            // The clause stands under another operator, and the key is still the fault.
            "an unpublished key under a numeric operator",
            document(serde_json::json!({"NumericLessThan": {"s3:max-key": "10"}})),
        ),
        (
            // One clause of a block whose other clause is fine.
            "an unpublished key beside a published one",
            document(serde_json::json!({
                "StringEquals": {"s3:prefix": "home/"},
                "StringLike": {"s3:Delimeter": "/"},
            })),
        ),
        (
            // The fault is in the SECOND statement.
            "the second statement carries the fault",
            serde_json::json!({
                "Statement": [
                    {
                        "Sid": "First",
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "s3:GetObject",
                        "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        "Condition": {"Bool": {"aws:SecureTransport": "true"}},
                    },
                    {
                        "Sid": "Second",
                        "Effect": "Deny",
                        "Principal": "*",
                        "Action": "s3:GetObject",
                        "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                        "Condition": {"StringEquals": {"s3:NotAKeyAtAll": "x"}},
                    },
                ],
            })
            .to_string(),
        ),
    ];
    for (case, document) in rows {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        let body = String::from_utf8_lossy(&answer.body).to_string();
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (
                400,
                MALFORMED_POLICY_CODE.to_string(),
                INVALID_CONDITION_KEY_MESSAGE.to_string()
            ),
            "case {case:?}: expected HTTP 400 {MALFORMED_POLICY_CODE} \
             {INVALID_CONDITION_KEY_MESSAGE:?}, got {} with body {body:?}",
            answer.status
        );
        // Nothing the refused document carried reached the store.
        let read = get_bucket_policy(&router, BUCKET).await;
        assert_eq!(
            String::from_utf8_lossy(&read.body),
            baseline(),
            "case {case:?}: a refused put must leave the stored policy as it was, got {} with \
             body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}

#[tokio::test]
async fn a_published_condition_key_is_stored_whatever_namespace_it_names() {
    let router = bucket_with_baseline().await;
    let rows: Vec<(&str, String)> = vec![
        (
            "a published S3 key",
            document(serde_json::json!({"StringEquals": {"s3:prefix": "home/"}})),
        ),
        (
            // Condition key names are not case-sensitive, so another casing names the key.
            "a published S3 key in another casing",
            document(serde_json::json!({"StringEquals": {"S3:PREFIX": "home/"}})),
        ),
        (
            // A key the catalogue publishes that this emulator answers for no request: still a
            // clause a caller may legitimately write.
            "a published key this emulator answers for no request",
            document(serde_json::json!({"StringEquals": {"s3:TlsVersion": "1.2"}})),
        ),
        (
            "a published family with its tag key",
            document(
                serde_json::json!({"StringEquals": {"s3:ExistingObjectTag/department": "finance"}}),
            ),
        ),
        (
            "the global secure-transport key",
            document(serde_json::json!({"Bool": {"aws:SecureTransport": "true"}})),
        ),
        (
            "another service's namespace",
            document(serde_json::json!({"StringEquals": {"kms:ViaService": "s3.us-east-1.amazonaws.com"}})),
        ),
        (
            "the directory-bucket namespace",
            document(serde_json::json!({"StringEquals": {"s3express:SessionMode": "ReadOnly"}})),
        ),
        (
            "two published keys under two operators",
            document(serde_json::json!({
                "StringEquals": {"s3:x-amz-acl": "bucket-owner-full-control"},
                "NumericLessThanEquals": {"s3:max-keys": "100"},
            })),
        ),
    ];
    for (case, document) in rows {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected HTTP 204, got {} with body {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        // Stored, not merely accepted: the read reports the document the write stored.
        let read = get_bucket_policy(&router, BUCKET).await;
        assert_eq!(
            String::from_utf8_lossy(&read.body),
            document.as_str(),
            "case {case:?}: the stored policy must read back byte for byte, got {} with body \
             {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
    }
}
