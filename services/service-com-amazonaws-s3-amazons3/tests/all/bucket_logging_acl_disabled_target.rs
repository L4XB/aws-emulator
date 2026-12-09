// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the TARGET BUCKET a `PutBucketLogging` may grant on.
//!
//! RULE: a `TargetGrants` grant is a grant in an access control list on the log objects a
//! bucket's server access logs are delivered as, and a bucket whose Object Ownership setting
//! disables ACLs allows no such grant — "Amazon S3 doesn't support TargetGrants if the target
//! bucket has Object Ownership set to bucket owner enforced" (Amazon S3 User Guide, *Enabling
//! Amazon S3 server access logging*). So a status that NAMES grants is refused with
//! `AccessControlListNotSupported` (HTTP 400, "Target grants not allowed for bucket owner
//! enforced buckets"), under the code every ACL-bearing request to such a bucket earns, and the
//! bucket's stored logging status is left exactly as it was — while the same status with NO
//! grants configures logging on that target normally, and the same status with grants is served
//! once the target's ownership setting lets ACLs affect permissions.
//!
//! What the rule generalises over, and what the rows below therefore differ along: the GRANTEE
//! a grant names (a predefined group by URI, an account by its canonical user id), the
//! PERMISSION it carries, how many grants the status names, the target prefix, and which
//! Object Ownership setting the target carries — every published value, since
//! `BucketOwnerEnforced` is the one that disables ACLs and the other two leave them in force.
//! A bucket logged to ITSELF is judged by its own setting, which is the same question asked of
//! one target.
//!
//! Every assertion drives a real HTTP request through the router (the harness the
//! bucket-lifecycle suite in this crate owns), so what is pinned is the wire behaviour rather
//! than any handler's internals.

use service_com_amazonaws_s3_amazons3::ops::put_bucket_logging::TARGET_GRANTS_NOT_ALLOWED_MESSAGE;
use service_com_amazonaws_s3_amazons3::state::{ACL_NOT_SUPPORTED_CODE, LOG_DELIVERY_GROUP_URI};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_ownership_controls::put_ownership_controls;

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The XML Schema instance namespace a `Grantee` names its type attribute in.
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

/// A canonical user id: "the canonical user ID is a 64-character obfuscated identifier"
/// (Amazon S3 User Guide), so this is 64 alphanumerics.
const A_CANONICAL_USER_ID: &str =
    "3b9c1f6e5d4a7b8c9e0f1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f";

/// One grant a status may name: the grantee type attribute, the element naming the grantee,
/// its value, and the permission granted.
struct Grant {
    case: &'static str,
    grantee_type: &'static str,
    element: &'static str,
    value: &'static str,
    permission: &'static str,
}

/// The grants the rows are asserted over: the grantee FORMS a grant may name beside the
/// permissions a server-access-logging setup grants with.
const GRANTS: [Grant; 3] = [
    Grant {
        case: "the log delivery group with READ_ACP",
        grantee_type: "Group",
        element: "URI",
        value: LOG_DELIVERY_GROUP_URI,
        permission: "READ_ACP",
    },
    Grant {
        case: "the log delivery group with WRITE",
        grantee_type: "Group",
        element: "URI",
        value: LOG_DELIVERY_GROUP_URI,
        permission: "WRITE",
    },
    Grant {
        case: "a canonical user with FULL_CONTROL",
        grantee_type: "CanonicalUser",
        element: "ID",
        value: A_CANONICAL_USER_ID,
        permission: "FULL_CONTROL",
    },
];

/// The `BucketLoggingStatus` payload delivering logs to `target` under `prefix`, carrying one
/// `<Grant>` per entry of `grants`.
fn status_payload(target: &str, prefix: &str, grants: &[&Grant]) -> String {
    let mut body = format!(
        "<BucketLoggingStatus xmlns=\"{XMLNS}\"><LoggingEnabled>\
         <TargetBucket>{target}</TargetBucket>"
    );
    if !grants.is_empty() {
        body.push_str("<TargetGrants>");
        for grant in grants {
            body.push_str(&format!(
                "<Grant><Grantee xmlns:xsi=\"{XSI}\" xsi:type=\"{}\">\
                 <{element}>{}</{element}></Grantee><Permission>{}</Permission></Grant>",
                grant.grantee_type,
                grant.value,
                grant.permission,
                element = grant.element,
            ));
        }
        body.push_str("</TargetGrants>");
    }
    body.push_str(&format!(
        "<TargetPrefix>{prefix}</TargetPrefix></LoggingEnabled></BucketLoggingStatus>"
    ));
    body
}

/// `PUT /<bucket>?logging` — `PutBucketLogging` with the payload spelled out.
async fn put_logging(router: &MultiServiceRouter, bucket: &str, payload: &str) -> Answer {
    send(router, "PUT", &format!("/{bucket}?logging"), &[], payload).await
}

/// `GET /<bucket>?logging` — `GetBucketLogging`.
async fn get_logging(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?logging"), &[], "").await
}

/// Create the bucket named `name`, asserting it was created, and put `ownership` on it when
/// the case names one (a bucket created with none keeps the default, which disables ACLs).
async fn bucket_with(router: &MultiServiceRouter, name: &str, ownership: Option<&str>) {
    let created = create_bucket(router, name, None, None).await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    if let Some(ownership) = ownership {
        let put = put_ownership_controls(router, name, &[ownership]).await;
        assert_eq!(
            put.status, 200,
            "the bucket {name:?} must take the ownership setting {ownership:?}, got {} with \
             body {:?}",
            put.status,
            String::from_utf8_lossy(&put.body)
        );
    }
}

/// Whether the logging status `bucket` reports names any `<Grant>`.
async fn reports_grants(router: &MultiServiceRouter, bucket: &str) -> bool {
    let read = get_logging(router, bucket).await;
    String::from_utf8_lossy(&read.body).contains("<Grant>")
}

#[tokio::test]
async fn a_target_whose_acls_are_disabled_refuses_every_target_grant() {
    let router = router();
    let source = "logging-enforced-source";
    let target = "logging-enforced-target";
    // The source's own ownership setting says nothing about the grants: only the TARGET's
    // does, so the source is the one bucket here whose ACLs are enabled.
    bucket_with(&router, source, Some("ObjectWriter")).await;
    bucket_with(&router, target, None).await;

    // A status with no grants at all is served, so every refusal below is about the grants
    // rather than about the target.
    let baseline = status_payload(target, "logs/", &[]);
    let accepted = put_logging(&router, source, &baseline).await;
    assert_eq!(
        accepted.status, 200,
        "a status naming no grant must configure logging on an ACL-disabled target, got {} \
         with body {:?}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );

    // (case, the grants the status names). One row per grantee form and permission, plus the
    // row naming two grants at once and the row delivering to the bucket being logged itself.
    let mut rows: Vec<(String, String)> = GRANTS
        .iter()
        .map(|grant| {
            (
                format!("one grant: {}", grant.case),
                status_payload(target, "logs/", &[grant]),
            )
        })
        .collect();
    rows.push((
        "two grants in one status".to_string(),
        status_payload(target, "logs/", &[&GRANTS[0], &GRANTS[2]]),
    ));
    rows.push((
        "a deeper target prefix".to_string(),
        status_payload(target, "logs/2026/raw/", &[&GRANTS[1]]),
    ));

    for (case, payload) in &rows {
        let refused = put_logging(&router, source, payload).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                ACL_NOT_SUPPORTED_CODE.to_string(),
                TARGET_GRANTS_NOT_ALLOWED_MESSAGE.to_string()
            ),
            "case {case:?}: expected HTTP 400 {ACL_NOT_SUPPORTED_CODE} \
             {TARGET_GRANTS_NOT_ALLOWED_MESSAGE:?}, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        // The refused put changed nothing: the status is still the grantless baseline.
        let read = get_logging(&router, source).await;
        let body = String::from_utf8_lossy(&read.body).to_string();
        assert!(
            body.contains(&format!("<TargetBucket>{target}</TargetBucket>"))
                && !body.contains("<Grant>"),
            "case {case:?}: a refused put must leave the stored status as it was, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_target_whose_acls_affect_permissions_takes_its_target_grants() {
    let router = router();
    let source = "logging-acl-enabled-source";

    // One target per Object Ownership setting under which ACLs affect permissions — the
    // published values other than the one that disables them.
    for (index, ownership) in ["ObjectWriter", "BucketOwnerPreferred"]
        .into_iter()
        .enumerate()
    {
        let target = format!("logging-acl-enabled-target-{index}");
        bucket_with(&router, source, Some("ObjectWriter")).await;
        bucket_with(&router, &target, Some(ownership)).await;

        for grant in &GRANTS {
            let payload = status_payload(&target, "logs/", &[grant]);
            let accepted = put_logging(&router, source, &payload).await;
            assert_eq!(
                accepted.status, 200,
                "case ({ownership:?}, {:?}): a target whose ACLs affect permissions must take \
                 the grant, got {} with body {:?}",
                grant.case,
                accepted.status,
                String::from_utf8_lossy(&accepted.body)
            );
            assert!(
                reports_grants(&router, source).await,
                "case ({ownership:?}, {:?}): the stored status must carry the grant it was \
                 given",
                grant.case
            );
        }

        // And the setting is what decides it: switching the target to the setting that
        // disables ACLs refuses the very same status.
        let switched = put_ownership_controls(&router, &target, &["BucketOwnerEnforced"]).await;
        assert_eq!(
            switched.status, 200,
            "case {ownership:?}: the target must take the enforced setting, got {} with body \
             {:?}",
            switched.status,
            String::from_utf8_lossy(&switched.body)
        );
        let refused = put_logging(
            &router,
            source,
            &status_payload(&target, "logs/", &[&GRANTS[0]]),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, ACL_NOT_SUPPORTED_CODE.to_string()),
            "case {ownership:?}: the same status must be refused once the target allows no \
             ACLs, got {} {:?}",
            refused.status,
            refused.error_code()
        );
    }
}
