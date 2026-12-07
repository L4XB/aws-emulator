// SPDX-License-Identifier: CC0-1.0

//! What the modelled LENGTH of a policy document admits, at every operation of
//! this service that takes one.
//!
//! The rule under test: a value a modelled `@length` admits reaches the service's
//! own reading of it, and one outside that bound is refused by the parameter
//! validator in FRONT of the service — under that validator's code, stating the
//! member path and the requirement read off the model and withholding the value —
//! leaving whatever document the resource already carried exactly where it was.
//!
//! `ResourcePolicy` is `@length(1, 20480)`
//! (`smithy_query(query="shape", shape="ResourcePolicy")`), and both operations
//! that carry a member targeting it — `PutTablePolicy` on a table and
//! `PutTableBucketPolicy` on the bucket holding it — are held to that one bound
//! here, so neither can come to admit a different size.
//!
//! The rows span what the rule generalises over: WHICH resource the document is
//! attached to, and where the document's size sits relative to the published
//! bound — AT the maximum, one byte past it, far past it, AT the minimum, and one
//! byte under it. The document at the maximum is a real policy and is read back
//! through the resource's own read, so what the bound admits is stored rather
//! than merely accepted; the one at the minimum is inside the bound and so is
//! answered by the service's own policy grammar instead of by the validator,
//! which is what shows where the boundary between the two layers lies.

use serde_json::json;

use crate::harness::{encode, served, Emulator, Reply};

/// The region every case works in.
const REGION: &str = "us-east-1";

/// The place one table lives.
const NAMESPACE: &str = "analytics";
const TABLE: &str = "orders";

/// The one open table format `CreateTable$format` admits (`OpenTableFormat`).
const TABLE_FORMAT: &str = "ICEBERG";

/// `ResourcePolicy`'s length bounds as the model publishes them
/// (`smithy_query(query="shape", shape="ResourcePolicy")`), which both policy
/// puts carry a member targeting.
const POLICY_MIN: usize = 1;
const POLICY_MAX: usize = 20480;

/// The member both puts carry the document in.
const MEMBER: &str = "resourcePolicy";

/// The code the parameter validator in front of the service answers under: none
/// of this model's error shapes, which is what tells a client the request was
/// refused for the SHAPE of a parameter rather than by a rule of the service.
const PARAMETER_VALIDATION: &str = "ValidationException";

/// The code of a refusal the SERVICE itself words, which is the model's one
/// client-input error.
const BAD_REQUEST: &str = "BadRequestException";

/// The sentence the service answers a document that is not a resource policy
/// with, spelled out here rather than read from the crate so this suite pins the
/// wording itself. It carries no closing full stop, as the service states it.
const INVALID_POLICY: &str = "The specified policy is malformed";

/// The whole sentence a refusal of a value outside the published bound carries:
/// the validator's envelope over one clause naming the member and the
/// requirement, with nothing of the document that was sent.
fn over_the_maximum() -> String {
    format!(
        "1 validation error detected: Value at '{MEMBER}' failed to satisfy constraint: Member \
         must have length less than or equal to {POLICY_MAX}"
    )
}

/// The same for a value under the published minimum.
fn under_the_minimum() -> String {
    format!(
        "1 validation error detected: Value at '{MEMBER}' failed to satisfy constraint: Member \
         must have length greater than or equal to {POLICY_MIN}"
    )
}

/// The layout an attached policy document is reported in, read from the shared
/// crate rather than spelled out here.
fn reported(policy: &str) -> String {
    ::service_common::iam_policy::canonical_document(policy)
}

/// One resource policy, with `sid` as its statement's `Sid` — the member a case
/// pads to reach a chosen document size, since the identifier a statement is
/// given is free text the grammar reads nothing out of.
fn policy_with_sid(sid: &str) -> String {
    reported(
        &json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": sid,
                "Effect": "Allow",
                "Principal": { "AWS": "arn:aws:iam::000000000000:role/analytics" },
                "Action": "s3tables:GetTable",
                "Resource": "*",
            }],
        })
        .to_string(),
    )
}

/// A resource policy of exactly `total` bytes, in the layout an attached document
/// is reported in — so a document the bound admits reads back byte for byte and a
/// case can be stated in sizes rather than in a literal.
///
/// The padding goes in the statement's `Sid`, one ASCII character per byte, so
/// the rendering grows exactly as much as the padding does.
fn policy_of_length(total: usize) -> String {
    let unpadded = policy_with_sid("").len();
    let padding = total.checked_sub(unpadded).unwrap_or_else(|| {
        panic!("a policy of {total} bytes is shorter than the {unpadded} bytes one needs")
    });
    let policy = policy_with_sid(&"a".repeat(padding));
    assert_eq!(
        policy.len(),
        total,
        "the padded document must be exactly {total} bytes, got {actual}",
        actual = policy.len()
    );
    policy
}

/// The URI a table's own policy is bound to
/// (`/tables/{tableBucketARN}/{namespace}/{name}/policy`).
fn table_policy_path(bucket_arn: &str) -> String {
    format!(
        "/tables/{}/{}/{}/policy",
        encode(bucket_arn),
        encode(NAMESPACE),
        encode(TABLE)
    )
}

/// The URI the table bucket's own policy is bound to.
fn bucket_policy_path(bucket_arn: &str) -> String {
    format!("/buckets/{}/policy", encode(bucket_arn))
}

/// The two resources of this service a policy document is attached to, each with
/// the put and the read that carry it.
#[derive(Clone, Copy)]
enum Attached {
    /// `PutTablePolicy`/`GetTablePolicy`: the table's own document.
    Table,
    /// `PutTableBucketPolicy`/`GetTableBucketPolicy`: the bucket's.
    Bucket,
}

impl Attached {
    /// How a case names this resource.
    fn label(self) -> &'static str {
        match self {
            Self::Table => "the table's own policy",
            Self::Bucket => "the table bucket's policy",
        }
    }

    /// The path both the put and the read of this document are addressed at.
    fn path(self, bucket_arn: &str) -> String {
        match self {
            Self::Table => table_policy_path(bucket_arn),
            Self::Bucket => bucket_policy_path(bucket_arn),
        }
    }

    /// Attach `policy` here.
    async fn put(self, emulator: &Emulator, bucket_arn: &str, policy: &str) -> Reply {
        emulator
            .call(
                "PUT",
                &self.path(bucket_arn),
                REGION,
                Some(&json!({ "resourcePolicy": policy })),
            )
            .await
    }

    /// Read whatever document is attached here.
    async fn get(self, emulator: &Emulator, bucket_arn: &str) -> Reply {
        emulator
            .call("GET", &self.path(bucket_arn), REGION, None)
            .await
    }
}

/// Assert `reply` is the refusal `(code, message)` names, at HTTP 400.
fn assert_refusal(reply: &Reply, code: &str, message: &str, case: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected status 400, got {actual} {body}",
        actual = reply.status,
        body = reply.body
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(code),
        "case {case:?}: expected error type {code}, got {actual:?}",
        actual = reply.error_code
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected the stated sentence, got {actual:?}",
        actual = reply.message()
    );
}

/// One table bucket holding one namespace holding one table, and the bucket's
/// ARN — the place every case addresses.
async fn estate(emulator: &Emulator, bucket: &str) -> String {
    let arn = served(
        emulator
            .create_table_bucket(REGION, &json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        bucket,
    )
    .text("arn");
    served(
        emulator
            .create_namespace(REGION, &arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        bucket,
    );
    served(
        emulator
            .create_table(
                REGION,
                &arn,
                NAMESPACE,
                &json!({ "name": TABLE, "format": TABLE_FORMAT }),
            )
            .await,
        "CreateTable",
        bucket,
    );
    arn
}

#[tokio::test]
async fn a_document_at_the_published_maximum_is_stored_whole() {
    let emulator = Emulator::new();
    let arn = estate(&emulator, "policy-length-at-the-bound").await;

    // The largest document the member admits, attached to each resource that
    // carries one and read back through that resource's own read: what the bound
    // admits is STORED, not merely accepted, and the read reports every byte of
    // it.
    let whole = policy_of_length(POLICY_MAX);
    for attached in [Attached::Table, Attached::Bucket] {
        let case = format!("{} at the published maximum", attached.label());
        let put = attached.put(&emulator, &arn, &whole).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: a document at the bound must be served, got {status} {body}",
            status = put.status,
            body = put.body
        );
        let read = attached.get(&emulator, &arn).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the read must succeed, got {status} {body}",
            status = read.status,
            body = read.body
        );
        let held = read.text(MEMBER);
        assert_eq!(
            held.len(),
            POLICY_MAX,
            "case {case:?}: the read must report all {POLICY_MAX} bytes, got {actual}",
            actual = held.len()
        );
        assert_eq!(
            held, whole,
            "case {case:?}: the read must report the document the put stored"
        );
    }
}

#[tokio::test]
async fn a_document_outside_the_published_bound_is_the_parameter_validators_refusal() {
    let emulator = Emulator::new();
    let arn = estate(&emulator, "policy-length-outside").await;

    // One document inside the bound is in force on each resource, so a refusal
    // has something to have left untouched.
    let standing = policy_of_length(POLICY_MAX / 2);
    for attached in [Attached::Table, Attached::Bucket] {
        let put = attached.put(&emulator, &arn, &standing).await;
        assert_eq!(
            put.status, 200,
            "the standing {label} must be attached, got {status} {body}",
            label = attached.label(),
            status = put.status,
            body = put.body
        );
    }

    // Every size outside the bound: one byte past the maximum, far past it, and
    // one byte under the minimum — which is the empty document, since the minimum
    // is one byte. The sentence is the same for each end whatever was sent, so
    // the rows also show it cannot vary with the size that offended.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "one byte past the published maximum",
            policy_of_length(POLICY_MAX + 1),
            over_the_maximum(),
        ),
        (
            "far past the published maximum",
            policy_of_length(POLICY_MAX * 3),
            over_the_maximum(),
        ),
        (
            "one byte under the published minimum",
            String::new(),
            under_the_minimum(),
        ),
    ];

    for (row, document, expected) in rows {
        for attached in [Attached::Table, Attached::Bucket] {
            let case = format!("{row}, on {}", attached.label());
            let refused = attached.put(&emulator, &arn, &document).await;
            assert_refusal(&refused, PARAMETER_VALIDATION, &expected, &case);
            // The clause states the member and the requirement alone: nothing of
            // the document that was sent comes back, not even its size.
            let message = refused.message();
            assert!(
                !message.contains("aaa"),
                "case {case:?}: the refusal must quote no document, got {message:?}"
            );

            // The refusal was stated in front of the service, so the document
            // the resource carried is exactly where it was.
            let read = attached.get(&emulator, &arn).await;
            assert_eq!(
                read.text(MEMBER),
                standing,
                "case {case:?}: a refused put must leave the standing document in force"
            );
        }
    }
}

#[tokio::test]
async fn a_document_at_the_published_minimum_reaches_the_services_own_grammar() {
    let emulator = Emulator::new();
    let arn = estate(&emulator, "policy-length-at-the-minimum").await;

    // A one-byte document is INSIDE the bound, so the validator in front of the
    // service passes it and the service's own reading of the document is what
    // refuses it — a different code and a different sentence, which is how a
    // client tells a document of an inadmissible SIZE from one that is no policy.
    // Each row is a single byte, so each is exactly at the published minimum.
    for byte in ["{", "[", "1", " "] {
        for attached in [Attached::Table, Attached::Bucket] {
            let case = format!(
                "the one-byte document {byte:?} on {label}",
                label = attached.label()
            );
            let refused = attached.put(&emulator, &arn, byte).await;
            assert_refusal(&refused, BAD_REQUEST, INVALID_POLICY, &case);
        }
    }
}
