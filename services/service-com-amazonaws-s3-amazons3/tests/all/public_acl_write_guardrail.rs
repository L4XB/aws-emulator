// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the Block Public Access guardrail on a WRITE that merely CARRIES an
//! access control list.
//!
//! RULE: with the `BlockPublicAcls` setting in force, a request that includes a PUBLIC ACL is
//! refused HTTP 403 `AccessDenied` ("With BlockPublicAcls on, PUT Object calls fail if the
//! request includes a public ACL" — Amazon S3 User Guide, *Blocking public access to your
//! Amazon S3 storage*). An ACL is public when it grants to one of the predefined groups that
//! stand for people outside the bucket owner's account (`AllUsers`, `AuthenticatedUsers` — "The
//! Meaning of 'Public'"), and the ACL the request DESCRIBES is what is judged, whichever form
//! it arrives in. The setting in force is the union of the bucket's own configuration and its
//! account's, and a bucket being CREATED carries the all-on posture every new bucket starts
//! with, so a create naming a public ACL is refused too.
//!
//! The DECISION is one rule for every write that can carry the member; the SENTENCE is the
//! refused operation's own, so each row asserts the message that operation answers: the writes
//! into an existing bucket the IAM-shaped sentence naming the caller, the action and the
//! resource, a multipart initiation the guardrail's own clause, and a create the sentence that
//! names the ACL the bucket could not be created with.
//!
//! The guardrail is one rule for every write that can carry the member, so the rows below span
//! what it generalises over:
//!
//! * WHICH operation carries the ACL — `PutObject`, `CopyObject`, `CreateMultipartUpload` and
//!   `CreateBucket`, which is the set this crate's one gate serves;
//! * WHICH FORM the ACL arrives in — a canned value or the explicit `x-amz-grant-*` headers;
//! * WHICH public group it reaches — `AllUsers` through `public-read` / `public-read-write`,
//!   `AuthenticatedUsers` through `authenticated-read`;
//! * and the NON-public ACLs beside them (`private`, `bucket-owner-full-control`, a grant to
//!   the log delivery group, no ACL at all), which the same requests are SERVED with — so what
//!   is pinned is the guardrail and not "every ACL-bearing write fails".
//!
//! The precedence between this guardrail and the Object Ownership setting that disables ACLs is
//! `crate::object_ownership_canned_acl_gate`'s rule; every bucket here has ACLs enabled, so
//! what answers is this guardrail.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    block_public_acls_denial, bucket_arn, caller_principal_arn, object_arn, ACCESS_DENIED_CODE,
    ALL_USERS_GROUP_URI, AUTHENTICATED_USERS_GROUP_URI,
    BLOCK_PUBLIC_ACLS_ON_AN_INITIATION_MESSAGE, LOG_DELIVERY_GROUP_URI,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, send_bytes, Answer};
use super::bucket_ownership_controls::put_ownership_controls;
use super::bucket_public_access_block::put_public_access_block;

/// The object every write in this suite addresses.
const KEY: &str = "guarded.txt";

/// One ACL a write may name: the case, the headers that carry it, and whether a BUCKET accepts
/// it — the canned ACL table has an OBJECT half and a BUCKET half
/// (`crate::bucket_canned_acl_set` pins which values a bucket takes), so a value of the object
/// half is named on the object writes alone.
struct Acl {
    case: &'static str,
    headers: Vec<(&'static str, String)>,
    on_a_bucket: bool,
}

/// The PUBLIC ACLs, each in the form a request carries it: the canned values that reach a
/// predefined group, and the explicit grant headers naming those groups directly.
fn public_acls() -> Vec<Acl> {
    vec![
        Acl {
            case: "the public-read canned ACL",
            headers: vec![("x-amz-acl", "public-read".to_string())],
            on_a_bucket: true,
        },
        Acl {
            case: "the public-read-write canned ACL",
            headers: vec![("x-amz-acl", "public-read-write".to_string())],
            on_a_bucket: true,
        },
        Acl {
            case: "the authenticated-read canned ACL",
            headers: vec![("x-amz-acl", "authenticated-read".to_string())],
            on_a_bucket: true,
        },
        Acl {
            case: "a grant header naming AllUsers",
            headers: vec![("x-amz-grant-read", format!("uri={ALL_USERS_GROUP_URI}"))],
            on_a_bucket: true,
        },
        Acl {
            case: "a grant header naming AuthenticatedUsers",
            headers: vec![(
                "x-amz-grant-read",
                format!("uri={AUTHENTICATED_USERS_GROUP_URI}"),
            )],
            on_a_bucket: true,
        },
    ]
}

/// The ACLs that reach nobody outside the account, which the same writes are served with: the
/// owner-only canned values, a grant to the log delivery group (an S3 service principal, not
/// the public), and no ACL at all.
fn private_acls() -> Vec<Acl> {
    vec![
        Acl {
            case: "no ACL at all",
            headers: Vec::new(),
            on_a_bucket: true,
        },
        Acl {
            case: "the private canned ACL",
            headers: vec![("x-amz-acl", "private".to_string())],
            on_a_bucket: true,
        },
        Acl {
            case: "the bucket-owner-full-control canned ACL",
            headers: vec![("x-amz-acl", "bucket-owner-full-control".to_string())],
            on_a_bucket: false,
        },
        Acl {
            case: "a grant header naming the log delivery group",
            headers: vec![(
                "x-amz-grant-read",
                format!("uri={LOG_DELIVERY_GROUP_URI}"),
            )],
            on_a_bucket: true,
        },
    ]
}

/// `acl`'s headers as the borrowed pairs the harness's sender takes.
fn headers_of(acl: &Acl) -> Vec<(&str, &str)> {
    acl.headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

/// A bucket whose ACLs affect permissions and whose `BlockPublicAcls` switch is `on` — the
/// posture the guardrail is judged under. The other three switches are off, so nothing else
/// about the request can be what refuses it.
async fn bucket_blocking_public_acls(router: &MultiServiceRouter, bucket: &str) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket {bucket:?} must be created, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let enabled = put_ownership_controls(router, bucket, &["ObjectWriter"]).await;
    assert_eq!(
        enabled.status, 200,
        "the bucket {bucket:?} must take the setting that enables ACLs, got {} with body {:?}",
        enabled.status,
        String::from_utf8_lossy(&enabled.body)
    );
    let posture = put_public_access_block(
        router,
        bucket,
        &[
            ("BlockPublicAcls", true),
            ("IgnorePublicAcls", false),
            ("BlockPublicPolicy", false),
            ("RestrictPublicBuckets", false),
        ],
        &[],
    )
    .await;
    assert_eq!(
        posture.status, 200,
        "the bucket {bucket:?} must take the Block Public Access posture, got {} with body {:?}",
        posture.status,
        String::from_utf8_lossy(&posture.body)
    );
}

/// A bucket whose ACLs affect permissions and whose Block Public Access switches are all OFF —
/// the control the same writes are served under.
async fn bucket_allowing_public_acls(router: &MultiServiceRouter, bucket: &str) {
    bucket_blocking_public_acls(router, bucket).await;
    let posture = put_public_access_block(router, bucket, &[("BlockPublicAcls", false)], &[]).await;
    assert_eq!(
        posture.status, 200,
        "the bucket {bucket:?} must take the all-off posture, got {} with body {:?}",
        posture.status,
        String::from_utf8_lossy(&posture.body)
    );
}

/// `PUT /<bucket>/<key>` — `PutObject` carrying `acl`'s headers.
async fn put_object_with(router: &MultiServiceRouter, bucket: &str, acl: &Acl) -> Answer {
    send_bytes(
        router,
        "PUT",
        &format!("/{bucket}/{KEY}"),
        &headers_of(acl),
        b"guarded",
    )
    .await
}

/// `POST /<bucket>/<key>?uploads` — `CreateMultipartUpload` carrying `acl`'s headers.
async fn create_multipart_upload_with(
    router: &MultiServiceRouter,
    bucket: &str,
    acl: &Acl,
) -> Answer {
    send_bytes(
        router,
        "POST",
        &format!("/{bucket}/{KEY}?uploads"),
        &headers_of(acl),
        b"",
    )
    .await
}

/// `PUT /<bucket>/<key>` carrying `x-amz-copy-source` — `CopyObject` carrying `acl`'s headers.
async fn copy_object_with(
    router: &MultiServiceRouter,
    bucket: &str,
    source: &str,
    acl: &Acl,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = vec![("x-amz-copy-source", source)];
    headers.extend(headers_of(acl));
    send_bytes(
        router,
        "PUT",
        &format!("/{bucket}/copied-{KEY}"),
        &headers,
        b"",
    )
    .await
}

/// `PUT /<bucket>` — `CreateBucket` naming the ownership setting that enables ACLs beside
/// `acl`'s headers, so what the guardrail judges is the ACL and not the ownership setting.
async fn create_bucket_with(router: &MultiServiceRouter, bucket: &str, acl: &Acl) -> Answer {
    let mut headers: Vec<(&str, &str)> = vec![("x-amz-object-ownership", "ObjectWriter")];
    headers.extend(headers_of(acl));
    send(router, "PUT", &format!("/{bucket}"), &headers, "").await
}

/// The sentence a WRITE into an existing bucket is refused with: the IAM-shaped one naming the
/// caller this emulator's credential speaks for, the action the write is authorized under and
/// the object it addressed — read from the crate so the test and the handler cannot drift.
fn write_denial(bucket: &str, key: &str) -> String {
    block_public_acls_denial(
        &caller_principal_arn(),
        "s3:PutObject",
        &object_arn(bucket, key),
    )
}

/// The same sentence for a CREATE, which names the ACL action the create needs for the ACL it
/// carries and the bucket it addressed.
fn create_denial(bucket: &str) -> String {
    block_public_acls_denial(
        &caller_principal_arn(),
        "s3:PutBucketAcl",
        &bucket_arn(bucket),
    )
}

#[tokio::test]
async fn every_write_naming_a_public_acl_is_refused_while_the_setting_is_in_force() {
    let router = router();
    let bucket = "public-acl-write-blocked";
    bucket_blocking_public_acls(&router, bucket).await;
    // A source object for the copy rows, written with no ACL so the write itself is served.
    let source = put_object_with(
        &router,
        bucket,
        &Acl {
            case: "the copy source",
            headers: Vec::new(),
            on_a_bucket: true,
        },
    )
    .await;
    assert_eq!(
        source.status, 200,
        "the copy source must be stored, got {} with body {:?}",
        source.status,
        String::from_utf8_lossy(&source.body)
    );
    let copy_source = format!("/{bucket}/{KEY}");

    for (index, acl) in public_acls().into_iter().enumerate() {
        let created = format!("public-acl-create-{index}");
        // (the operation, the message it words the refusal in, its answer). One row per
        // operation this crate's one gate serves.
        let answers: Vec<(&str, String, Answer)> = vec![
            (
                "PutObject",
                write_denial(bucket, KEY),
                put_object_with(&router, bucket, &acl).await,
            ),
            (
                "CreateMultipartUpload",
                BLOCK_PUBLIC_ACLS_ON_AN_INITIATION_MESSAGE.to_string(),
                create_multipart_upload_with(&router, bucket, &acl).await,
            ),
            (
                "CopyObject",
                write_denial(bucket, &format!("copied-{KEY}")),
                copy_object_with(&router, bucket, &copy_source, &acl).await,
            ),
            (
                "CreateBucket",
                create_denial(&created),
                create_bucket_with(&router, &created, &acl).await,
            ),
        ];
        for (operation, message, answer) in answers {
            assert_eq!(
                (answer.status, answer.error_code(), answer.error_message()),
                (403, ACCESS_DENIED_CODE.to_string(), message.clone()),
                "case ({operation}, {:?}): expected HTTP 403 {ACCESS_DENIED_CODE} {message:?}, \
                 got {} with body {:?}",
                acl.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }

    // The refused multipart initiations left no upload behind, and the refused creates left no
    // bucket: a write S3 would not serve records nothing.
    let uploads = send(&router, "GET", &format!("/{bucket}?uploads"), &[], "").await;
    let listed = String::from_utf8_lossy(&uploads.body).to_string();
    assert!(
        !listed.contains("<Upload>"),
        "a refused initiation must leave no upload behind, got {listed:?}"
    );
    for (index, acl) in public_acls().into_iter().enumerate() {
        let name = format!("public-acl-create-{index}");
        let head = send(&router, "HEAD", &format!("/{name}"), &[], "").await;
        assert_eq!(
            head.status, 404,
            "case {:?}: a refused create must leave no bucket behind, got {}",
            acl.case, head.status
        );
    }
}

#[tokio::test]
async fn a_write_naming_no_public_acl_is_served_while_the_setting_is_in_force() {
    let router = router();
    let bucket = "public-acl-write-private";
    bucket_blocking_public_acls(&router, bucket).await;
    let copy_source = format!("/{bucket}/{KEY}");

    for (index, acl) in private_acls().into_iter().enumerate() {
        let put = put_object_with(&router, bucket, &acl).await;
        assert_eq!(
            put.status, 200,
            "case ({:?}, PutObject): an ACL that reaches nobody public must be served, got {} \
             with body {:?}",
            acl.case,
            put.status,
            String::from_utf8_lossy(&put.body)
        );
        let initiated = create_multipart_upload_with(&router, bucket, &acl).await;
        assert_eq!(
            initiated.status, 200,
            "case ({:?}, CreateMultipartUpload): expected the initiation to be served, got {} \
             with body {:?}",
            acl.case,
            initiated.status,
            String::from_utf8_lossy(&initiated.body)
        );
        let copied = copy_object_with(&router, bucket, &copy_source, &acl).await;
        assert_eq!(
            copied.status, 200,
            "case ({:?}, CopyObject): expected the copy to be served, got {} with body {:?}",
            acl.case,
            copied.status,
            String::from_utf8_lossy(&copied.body)
        );
        let created = create_bucket_with(
            &router,
            &format!("public-acl-private-create-{index}"),
            &acl,
        )
        .await;
        let expected = match acl.on_a_bucket {
            // A canned value of the OBJECT half of the table is no value a bucket accepts, so
            // such a create is refused for the VALUE — which is `bucket_canned_acl_set`'s rule
            // and not this guardrail's.
            true => 200,
            false => 400,
        };
        assert_eq!(
            created.status, expected,
            "case ({:?}, CreateBucket): expected HTTP {expected}, got {} with body {:?}",
            acl.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
    }
}

#[tokio::test]
async fn the_same_public_acl_is_served_once_the_setting_is_off() {
    let router = router();
    let bucket = "public-acl-write-allowed";
    bucket_allowing_public_acls(&router, bucket).await;
    let copy_source = format!("/{bucket}/{KEY}");

    // The bucket's own switch is off, so the public ACLs the rows above were refused for are
    // accepted on the two writes a bucket's posture governs — which is what makes the refusals
    // a statement about the stored configuration rather than about the ACL's value.
    for acl in public_acls() {
        let put = put_object_with(&router, bucket, &acl).await;
        assert_eq!(
            put.status, 200,
            "case ({:?}, PutObject): with the setting off the public ACL must be served, got {} \
             with body {:?}",
            acl.case,
            put.status,
            String::from_utf8_lossy(&put.body)
        );
        let initiated = create_multipart_upload_with(&router, bucket, &acl).await;
        assert_eq!(
            initiated.status, 200,
            "case ({:?}, CreateMultipartUpload): with the setting off the initiation must be \
             served, got {} with body {:?}",
            acl.case,
            initiated.status,
            String::from_utf8_lossy(&initiated.body)
        );
        let copied = copy_object_with(&router, bucket, &copy_source, &acl).await;
        assert_eq!(
            copied.status, 200,
            "case ({:?}, CopyObject): with the setting off the copy must be served, got {} with \
             body {:?}",
            acl.case,
            copied.status,
            String::from_utf8_lossy(&copied.body)
        );
    }
}
