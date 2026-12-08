// SPDX-License-Identifier: CC0-1.0

//! When a `Condition` keeps a bucket policy from being PUBLIC, and what size a policy is
//! judged by.
//!
//! The rules under test:
//!
//! * **A `Condition` holds a wildcard-principal grant back from the public only when it
//!   REQUIRES one of the published keys to match a set of FIXED values.** A policy that grants
//!   to everyone is public "unless it contains a `Condition` that restricts access to a set of
//!   fixed values" for one of the keys Amazon S3 publishes under *The meaning of "public"*
//!   (Amazon S3 User Guide, *Blocking public access*) — so a clause that a request carrying NO
//!   value for the key already satisfies restricts nothing: an operator spelled `...IfExists`
//!   ("if the key is not present, evaluate the condition element as true"), one qualified
//!   `ForAllValues:` (which "returns true if there are no context keys in the request"), a
//!   negated operator, and a `Null` presence check. Nor does an operand that names every
//!   value the key could take — the bare wildcard, or the whole address space for
//!   `aws:SourceIp`.
//! * **What is judged is the same verdict in both places it is read.** With `BlockPublicPolicy`
//!   on, S3 "reject[s] calls to PUT Bucket policy if the specified bucket policy allows public
//!   access" (`PublicAccessBlockConfiguration$BlockPublicPolicy`) with 403 `AccessDenied`
//!   naming the setting, and `GetBucketPolicyStatus` reports the same classification as
//!   `PolicyStatus$IsPublic` — so a document the one treats as public cannot read back as
//!   `IsPublic false` from the other.
//! * **A policy is measured NORMALISED.** The whitespace between a document's JSON tokens says
//!   nothing about the policy it expresses, so a document indented past the published 20 KB
//!   ceiling is still stored, and one past it once that whitespace is gone is refused 400
//!   `MalformedPolicy` with the sentence that states the ceiling.
//!
//! The rows span what the first rule generalises over: the operator's spelling (plain,
//! `IfExists`, `ForAllValues:`, `ForAnyValue:`, negated, `Null`), the key the clause names
//! (several of the published catalog), and the operand (a fixed value, and one that names
//! every value of the key's own space).
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour and what a later read of the policy status reports.

use service_com_amazonaws_s3_amazons3::state::{
    bucket_policy_too_large_message, caller_principal_arn, MALFORMED_POLICY_CODE,
    MAX_BUCKET_POLICY_BYTES,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, get_bucket_policy, put_bucket_policy, router, send};
use super::object_and_tagging_roundtrip::text;

/// The code and status the Block Public Access guardrail denies a call with.
const ACCESS_DENIED: &str = "AccessDenied";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The status a served `PutBucketPolicy` answers: the 204 its model states.
const POLICY_STORED: u16 = 204;

/// The sentence the guardrail refuses a public document with, for `bucket`.
fn block_public_policy_sentence(bucket: &str) -> String {
    format!(
        "User: {} is not authorized to perform: s3:PutBucketPolicy on resource: \
         \"arn:aws:s3:::{bucket}\" because public policies are prevented by the \
         BlockPublicPolicy setting in S3 Block Public Access.",
        caller_principal_arn()
    )
}

/// A one-statement policy granting `s3:GetObject` on `bucket`'s objects to EVERY principal,
/// carrying `condition` as its whole `Condition` (or none at all for an empty one).
fn open_grant(bucket: &str, condition: &str) -> String {
    let condition = match condition.is_empty() {
        true => String::new(),
        false => format!(",\"Condition\":{condition}"),
    };
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":\"*\",\"Action\":\"s3:GetObject\",\
         \"Resource\":\"arn:aws:s3:::{bucket}/*\"{condition}}}]}}"
    )
}

/// `GET /<bucket>?policyStatus` — `GetBucketPolicyStatus`, answered as the `IsPublic` it
/// reports.
async fn is_public(router: &MultiServiceRouter, bucket: &str) -> Option<String> {
    let read = send(router, "GET", &format!("/{bucket}?policyStatus"), &[], "").await;
    assert_eq!(
        read.status,
        200,
        "the policy status of {bucket:?} must be reported, got {} with body {:?}",
        read.status,
        text(&read)
    );
    read.element("IsPublic")
}

/// RULE: a clause a request carrying no value for the key already satisfies restricts nothing,
/// so the grant is still public — and the guardrail and the policy status agree about it.
#[tokio::test]
async fn a_condition_restricts_the_public_only_where_it_requires_a_match() {
    let router = router();
    // (case, the whole Condition clause, restricts?). Every bucket is created with the four
    // Block Public Access switches on, which is the configuration this rule is about.
    let rows: Vec<(&str, &str, bool)> = vec![
        (
            "a fixed source account under a plain operator",
            "{\"StringEquals\":{\"aws:SourceAccount\":\"123456789012\"}}",
            true,
        ),
        (
            "the same account under the IfExists spelling",
            "{\"StringEqualsIfExists\":{\"aws:SourceAccount\":\"123456789012\"}}",
            false,
        ),
        (
            "a fixed VPC under ForAllValues",
            "{\"ForAllValues:StringEquals\":{\"aws:SourceVpc\":\"vpc-0123456789abcdef0\"}}",
            false,
        ),
        (
            "a fixed VPC under ForAnyValue",
            "{\"ForAnyValue:StringEquals\":{\"aws:SourceVpc\":\"vpc-0123456789abcdef0\"}}",
            true,
        ),
        (
            "every principal but one account",
            "{\"StringNotEquals\":{\"aws:PrincipalAccount\":\"123456789012\"}}",
            false,
        ),
        (
            "a presence check on the organization id",
            "{\"Null\":{\"aws:PrincipalOrgID\":\"false\"}}",
            false,
        ),
        (
            // The published catalog names `aws:userid` among the keys a condition restricts
            // the public with, so a caller named by its unique id is a fixed value — and so is
            // a role's sessions, which name the role's id and every session of it.
            "one caller named by its unique id",
            "{\"StringEquals\":{\"aws:userid\":\"AIDAEXAMPLEUSERID\"}}",
            true,
        ),
        (
            "every session of one role",
            "{\"StringLike\":{\"aws:userid\":\"AROAEXAMPLEROLEID:*\"}}",
            true,
        ),
        (
            "a fixed source ARN under the IfExists spelling",
            "{\"ArnEqualsIfExists\":{\"aws:SourceArn\":\
             \"arn:aws:cloudtrail:us-east-1:123456789012:trail/audit\"}}",
            false,
        ),
        (
            "a fixed source ARN under a plain operator",
            "{\"ArnEquals\":{\"aws:SourceArn\":\
             \"arn:aws:cloudtrail:us-east-1:123456789012:trail/audit\"}}",
            true,
        ),
        (
            // The operand names every value the key could take, so the clause narrows nothing
            // even under an operator that requires a match.
            "every VPC whose id starts as every VPC id does",
            "{\"StringLike\":{\"aws:SourceVpc\":\"vpc-*\"}}",
            false,
        ),
        ("no condition at all", "", false),
    ];

    for (index, (case, condition, restricts)) in rows.into_iter().enumerate() {
        let bucket = format!("public-condition-{index}");
        let created = create_bucket(&router, &bucket, None, None).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the bucket must exist, got {} with body {:?}",
            created.status,
            text(&created)
        );
        let document = open_grant(&bucket, condition);
        let put = put_bucket_policy(&router, &bucket, &document).await;
        match restricts {
            true => {
                assert_eq!(
                    put.status,
                    POLICY_STORED,
                    "case {case:?}: a grant restricted to fixed values must be stored, got {} \
                     with body {:?}",
                    put.status,
                    text(&put)
                );
                // ...and the status read of the stored document agrees: it is not public.
                assert_eq!(
                    is_public(&router, &bucket).await.as_deref(),
                    Some("false"),
                    "case {case:?}: the stored document must read back as not public"
                );
            }
            false => {
                assert_eq!(
                    (put.status, put.error_code(), put.error_message()),
                    (
                        ACCESS_DENIED_STATUS,
                        ACCESS_DENIED.to_string(),
                        block_public_policy_sentence(&bucket)
                    ),
                    "case {case:?}: expected the guardrail's refusal, got {:?} with body {:?}",
                    (put.status, put.error_code(), put.error_message()),
                    text(&put)
                );
                // The refused document was not stored, so the bucket still carries none.
                let read = get_bucket_policy(&router, &bucket).await;
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: a refused put must store no policy, got {} with body {:?}",
                    read.status,
                    text(&read)
                );
            }
        }
    }
}

/// RULE: the ceiling is judged against the NORMALISED document, so indentation is not charged
/// for and a document past the ceiling without it is refused.
#[tokio::test]
async fn the_policy_size_ceiling_is_judged_against_the_normalised_document() {
    let router = router();
    let bucket = "policy-size-normalised";
    let created = create_bucket(&router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket must exist, got {} with body {:?}",
        created.status,
        text(&created)
    );

    // A statement list whose `Resource` values are the padding: each is a key under the
    // bucket, so the document stays a policy S3 can store whatever its size. The statement
    // DENIES, so no row of this test is a public document and what judges it is the size
    // alone.
    let document = |resources: usize, indent: usize| {
        let padding = " ".repeat(indent);
        let resources: Vec<String> = (0..resources)
            .map(|index| format!("{padding}\"arn:aws:s3:::{bucket}/object-{index:08}\""))
            .collect();
        format!(
            "{{{padding}\"Version\":\"2012-10-17\",{padding}\"Statement\":[{{{padding}\
             \"Effect\":\"Deny\",{padding}\"Principal\":\"*\",{padding}\
             \"Action\":\"s3:GetObject\",{padding}\"Resource\":[{}]}}]}}",
            resources.join(",")
        )
    };

    // A document whose RAW bytes are past the ceiling only because of the whitespace between
    // its tokens: S3 judges what the policy expresses, so it is stored.
    let indented = document(100, 400);
    assert!(
        indented.len() > MAX_BUCKET_POLICY_BYTES,
        "case \"an indented document\": the row must send more raw bytes than the ceiling, got {}",
        indented.len()
    );
    let stored = put_bucket_policy(&router, bucket, &indented).await;
    assert_eq!(
        stored.status,
        POLICY_STORED,
        "case \"an indented document\": a document the ceiling admits once its whitespace is \
         gone must be stored, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    // ...while one past the ceiling with no whitespace at all is refused, with the sentence
    // that states the ceiling and nothing of the request.
    let oversized = document(900, 0);
    assert!(
        oversized.len() > MAX_BUCKET_POLICY_BYTES,
        "case \"an oversized document\": the row must send more than the ceiling, got {}",
        oversized.len()
    );
    let refused = put_bucket_policy(&router, bucket, &oversized).await;
    assert_eq!(
        (refused.status, refused.error_code(), refused.error_message()),
        (
            400,
            MALFORMED_POLICY_CODE.to_string(),
            bucket_policy_too_large_message()
        ),
        "case \"an oversized document\": expected the published size refusal, got {:?} with body \
         {:?}",
        (refused.status, refused.error_code(), refused.error_message()),
        text(&refused)
    );
    // The refused document changed nothing: the bucket still carries the one it took.
    let read = get_bucket_policy(&router, bucket).await;
    assert_eq!(
        read.status, 200,
        "a refused put must leave the stored policy alone, got {} with body {:?}",
        read.status,
        text(&read)
    );
}
