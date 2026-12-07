// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR a bucket policy document has to satisfy before `PutBucketPolicy` stores it.
//!
//! The rule under test: a `Policy` is a document written in the IAM JSON policy language, so
//! S3 reads it against the clauses that language defines before it attaches anything — the
//! document is a JSON object the text opens with, a `Version` it states is one the language
//! defines, `Statement` names at least one statement, every member name the document and its
//! statements carry is one the language defines, and every statement states an `Effect` of
//! `Allow` or `Deny` and names a principal, an action and a resource (in either spelling the
//! language admits for each), holding its grant only under condition operators the language
//! defines. A document breaking a clause is refused `MalformedPolicy` (HTTP 400) with the
//! sentence of THAT clause, and the policy the bucket already carried is left exactly as it
//! was.
//!
//! What the rule generalises over, and what the rows below therefore differ along: WHICH
//! clause the document breaks, which element the statement owes, whether that element is
//! absent or carried and empty, which spelling (the element or its complement) names the
//! value, which statement of the document carries the fault, and the form `Statement` itself
//! takes (a list or the single statement object the grammar admits) — with accepted rows
//! beside the refused ones, so no clause is pinned by refusals alone.
//!
//! The messages are AWS's own wording for each clause, spelled out here rather than imported
//! wherever the service does not already name one, so this suite pins the text a client
//! branches on.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    EMPTY_STATEMENT_MESSAGE, MALFORMED_POLICY_CODE, STATEMENT_MISSING_ELEMENT_MESSAGE,
    UNREADABLE_JSON_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, get_bucket_policy, put_bucket_policy, router};
use super::bucket_public_access_block::allow_public_access;

/// The bucket every row is put on.
const BUCKET: &str = "policy-grammar-bucket";

/// How AWS words the refusal of a text that does not OPEN the policy object — fixed text
/// stating the first-byte rule.
const NOT_A_POLICY_OBJECT: &str = "Policies must be valid JSON and the first byte must be '{'";

/// How AWS words the refusal of a document stating a version the policy language does not
/// define.
const INVALID_VERSION: &str = "The policy must contain a valid version string";

/// A document the bucket takes, which every refused row is asserted to have left in place.
fn baseline() -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ReadTheObjects",
            "Effect": "Allow",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
        }],
    })
    .to_string()
}

/// A one-statement document carrying `members` — the shape every row varies one element of.
fn document(members: serde_json::Value) -> String {
    serde_json::json!({ "Version": "2012-10-17", "Statement": [members] }).to_string()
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
    // own; this suite is about the document's GRAMMAR, so the guardrail is lifted first.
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

/// The documents the grammar refuses, each with the sentence of the clause it breaks.
fn refused_rows() -> Vec<(&'static str, String, String)> {
    let objects = format!("arn:aws:s3:::{BUCKET}/*");
    vec![
        (
            "a text that is no JSON at all",
            "not a policy".to_string(),
            NOT_A_POLICY_OBJECT.to_string(),
        ),
        (
            "a JSON array rather than the policy object",
            serde_json::json!([{"Effect": "Allow"}]).to_string(),
            NOT_A_POLICY_OBJECT.to_string(),
        ),
        (
            "a scalar",
            "17".to_string(),
            NOT_A_POLICY_OBJECT.to_string(),
        ),
        (
            "no byte at all",
            String::new(),
            NOT_A_POLICY_OBJECT.to_string(),
        ),
        (
            // The object is there, but the text does not OPEN with it.
            "whitespace before the object",
            format!(" {}", baseline()),
            NOT_A_POLICY_OBJECT.to_string(),
        ),
        (
            "a text that opens the object and is no readable JSON",
            "{\"Version\":\"2012-10-17\",\"Statement\":".to_string(),
            UNREADABLE_JSON_MESSAGE.to_string(),
        ),
        (
            "a version the policy language does not define",
            serde_json::json!({
                "Version": "2020-01-01",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": objects,
                }],
            })
            .to_string(),
            INVALID_VERSION.to_string(),
        ),
        (
            "a version that is no string",
            serde_json::json!({
                "Version": 20121017,
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": objects,
                }],
            })
            .to_string(),
            INVALID_VERSION.to_string(),
        ),
        (
            "no Statement element at all",
            serde_json::json!({"Version": "2012-10-17"}).to_string(),
            "Missing required field Statement".to_string(),
        ),
        (
            "a Statement element naming no statement",
            serde_json::json!({"Version": "2012-10-17", "Statement": []}).to_string(),
            EMPTY_STATEMENT_MESSAGE.to_string(),
        ),
        (
            "a top-level member the language does not define",
            serde_json::json!({
                "Version": "2012-10-17",
                "Statements": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": objects,
                }],
            })
            .to_string(),
            "Unknown field Statements".to_string(),
        ),
        (
            "a statement member the language does not define",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
                "Conditions": {"StringEquals": {"aws:SourceAccount": "000000000000"}},
            })),
            "Unknown field Conditions".to_string(),
        ),
        (
            "a statement stating no Effect",
            document(serde_json::json!({
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
            "Missing required field Effect".to_string(),
        ),
        (
            "an Effect naming neither decision",
            document(serde_json::json!({
                "Effect": "Permit",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
            "Invalid effect: Permit".to_string(),
        ),
        (
            "an Effect that is no string",
            document(serde_json::json!({
                "Effect": true,
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
            "Invalid effect: true".to_string(),
        ),
        (
            "a statement naming no principal",
            document(serde_json::json!({
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
            "Missing required field Principal".to_string(),
        ),
        (
            "a Principal the document spelled empty",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": {},
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
            "Missing required field Principal cannot be empty!".to_string(),
        ),
        (
            "a statement naming no action",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Resource": objects,
            })),
            "Missing required field Action".to_string(),
        ),
        (
            "an Action the document spelled as an empty list",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": [],
                "Resource": objects,
            })),
            "Missing required field Action cannot be empty!".to_string(),
        ),
        (
            "a statement naming no resource",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
            })),
            STATEMENT_MISSING_ELEMENT_MESSAGE.to_string(),
        ),
        (
            "a Resource the document spelled as an empty list",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": [],
            })),
            STATEMENT_MISSING_ELEMENT_MESSAGE.to_string(),
        ),
        (
            // The statement written as the object itself rather than as a list, which the
            // grammar admits — and is held to the same clauses.
            "the single statement object, naming no resource",
            serde_json::json!({
                "Version": "2012-10-17",
                "Statement": {
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                },
            })
            .to_string(),
            STATEMENT_MISSING_ELEMENT_MESSAGE.to_string(),
        ),
        (
            "a condition keyed by no operator the language defines",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
                "Condition": {"StringEqual": {"aws:SourceAccount": "000000000000"}},
            })),
            "Invalid Condition type : StringEqual".to_string(),
        ),
        (
            // `Null` is the one operator the `IfExists` suffix is not defined for.
            "a condition keyed by the one combination the language leaves undefined",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
                "Condition": {"NullIfExists": {"aws:TokenIssueTime": "true"}},
            })),
            "Invalid Condition type : NullIfExists".to_string(),
        ),
        (
            // The fault is in the SECOND statement; the first is a statement the grammar
            // reads.
            "the second statement carries the fault",
            serde_json::json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Sid": "First",
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "s3:GetObject",
                        "Resource": objects,
                    },
                    {
                        "Sid": "Second",
                        "Effect": "Deny",
                        "Action": "s3:DeleteObject",
                        "Resource": objects,
                    },
                ],
            })
            .to_string(),
            "Missing required field Principal".to_string(),
        ),
    ]
}

/// The documents the grammar reads, every one of which must be stored and read back.
fn accepted_rows() -> Vec<(&'static str, String)> {
    let bucket = format!("arn:aws:s3:::{BUCKET}");
    let objects = format!("arn:aws:s3:::{BUCKET}/*");
    vec![
        (
            "the current policy-language version",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
            })),
        ),
        (
            "the legacy policy-language version",
            serde_json::json!({
                "Version": "2008-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": objects,
                }],
            })
            .to_string(),
        ),
        (
            // `Version` is optional: a document stating none is read under the language's own
            // default.
            "no version at all, beside the document's own id",
            serde_json::json!({
                "Id": "PolicyForTheObjects",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:GetObject",
                    "Resource": objects,
                }],
            })
            .to_string(),
        ),
        (
            "the complement spellings of all three elements",
            document(serde_json::json!({
                "Sid": "EverythingElse",
                "Effect": "Deny",
                "NotPrincipal": {"Service": "cloudfront.amazonaws.com"},
                "NotAction": "s3:DeleteObject",
                "NotResource": objects,
            })),
        ),
        (
            "the single statement object the grammar admits",
            serde_json::json!({
                "Version": "2012-10-17",
                "Statement": {
                    "Effect": "Allow",
                    "Principal": "*",
                    "Action": "s3:ListBucket",
                    "Resource": bucket,
                },
            })
            .to_string(),
        ),
        (
            "a condition under an operator written with a set qualifier and the IfExists suffix",
            document(serde_json::json!({
                "Effect": "Allow",
                "Principal": "*",
                "Action": "s3:GetObject",
                "Resource": objects,
                "Condition": {
                    "ForAnyValue:StringEqualsIfExists": {"aws:SourceAccount": "000000000000"},
                    "Null": {"aws:TokenIssueTime": "true"},
                },
            })),
        ),
        (
            "two statements, each naming its own elements",
            serde_json::json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Sid": "ListIt",
                        "Effect": "Allow",
                        "Principal": "*",
                        "Action": "s3:ListBucket",
                        "Resource": bucket,
                    },
                    {
                        "Sid": "ReadThem",
                        "Effect": "Allow",
                        "Principal": {"Service": "cloudfront.amazonaws.com"},
                        "Action": ["s3:GetObject", "s3:GetObjectVersion"],
                        "Resource": objects,
                    },
                ],
            })
            .to_string(),
        ),
    ]
}

/// RULE: a document that breaks a clause of the policy language is refused `MalformedPolicy`
/// (400) with that clause's own sentence, and the stored policy is left as it was.
#[tokio::test]
async fn a_document_breaking_a_clause_of_the_language_is_refused() {
    let router = bucket_with_baseline().await;
    for (case, document, message) in refused_rows() {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        let body = String::from_utf8_lossy(&answer.body).to_string();
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, MALFORMED_POLICY_CODE.to_string(), message.clone()),
            "case {case:?}: expected HTTP 400 {MALFORMED_POLICY_CODE} {message:?}, got {} with \
             body {body:?}",
            answer.status
        );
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

/// RULE: a document the language reads is stored, and read back byte for byte.
#[tokio::test]
async fn a_document_the_language_reads_is_stored() {
    let router = bucket_with_baseline().await;
    for (case, document) in accepted_rows() {
        let answer = put_bucket_policy(&router, BUCKET, &document).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected HTTP 204, got {} with body {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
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
