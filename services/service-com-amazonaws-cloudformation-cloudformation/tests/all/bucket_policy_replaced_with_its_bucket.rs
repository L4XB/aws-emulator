// SPDX-License-Identifier: CC0-1.0

//! An `UpdateStack` that RE-POINTS a resource which is the policy OF another resource, and the
//! identity the stack publishes for it afterwards.
//!
//! **The rule.** The property by which a resource that IS another resource's policy names the
//! resource it is the policy of is a create-only property of its type: the owning service
//! addresses the policy by that resource alone and publishes no call that moves a policy to
//! another one, so a declaration naming a different one asks for a DIFFERENT policy — which
//! CloudFormation REPLACES, creating a new physical resource and publishing the new generated
//! physical id for it, while the DOCUMENT itself is what the owning service's own put replaces
//! in place (the identity then stands still). An `AWS::S3::BucketPolicy` is such a resource:
//! `PutBucketPolicy`, `GetBucketPolicy` and `DeleteBucketPolicy` each address one by its
//! `Bucket`, and the type declares no name of its own, so its physical id is the generated
//! `<stack name>-<logical id>-<unique id>` — and a replacement's is a generated id of its own,
//! which is what tells a client that a replacement happened at all.
//!
//! The rows differ along what the rule generalises over: which property the update restates (the
//! bucket alone, the document alone, both at once), what becomes of the policy the replacement
//! supersedes (`UpdateReplacePolicy` left to its default, and `Retain`), and — in the second
//! test — how MANY times one declaration is re-pointed, each replacement minting an id of its
//! own.
//!
//! `bucket_policy_update_and_rename_rollback.rs` pins the in-place half of the same type for a
//! bucket that is not empty; this suite pins what a REPLACEMENT of the policy publishes.

use serde_json::{json, Value};

use crate::harness::{
    call, create_stack, member, physical_resource_id, router, settled_stack_status,
    stack_event_reasons, REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

/// The logical ids every template below declares its three resources under.
const FIRST_BUCKET: &str = "First";
/// See [`FIRST_BUCKET`].
const SECOND_BUCKET: &str = "Second";
/// See [`FIRST_BUCKET`].
const POLICY: &str = "Policy";

/// The error code Amazon S3 answers for a bucket that carries no policy at all
/// ("the bucket policy does not exist"), which is what the bucket a deleted policy was on
/// reports afterwards.
const NO_SUCH_BUCKET_POLICY: &str = "NoSuchBucketPolicy";

/// The bucket names a row deploys, derived from its stack so two rows never share a bucket.
fn buckets(stack: &str) -> (String, String) {
    (format!("{stack}-first"), format!("{stack}-second"))
}

/// A bucket policy granting the account that owns the bucket one action on its objects — a
/// principal this emulator's IAM resolves, and a grant that is not a public one.
fn policy_document(bucket: &str, action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AccountOwnObjects",
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id()) },
            "Action": action,
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }],
    })
}

/// The template one revision deploys: two buckets, and the `AWS::S3::BucketPolicy` on the one
/// `on` names, granting `action`.
///
/// `retain` asks for the policy the replacement supersedes to be KEPT
/// (`UpdateReplacePolicy: Retain`), which is the other thing a row varies.
fn template(stack: &str, on: &str, action: &str, retain: bool) -> String {
    let (first, second) = buckets(stack);
    let named = if on == FIRST_BUCKET { &first } else { &second };
    let mut policy = json!({
        "Type": "AWS::S3::BucketPolicy",
        "Properties": {
            "Bucket": { "Ref": on },
            "PolicyDocument": policy_document(named, action),
        },
    });
    if retain {
        policy
            .as_object_mut()
            .expect("the policy declaration is an object")
            .insert("UpdateReplacePolicy".to_string(), json!("Retain"));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            FIRST_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": first },
            },
            SECOND_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": second },
            },
            POLICY: policy,
        },
    })
    .to_string()
}

/// Deploy `body` as an update of `stack` and assert it settles `UPDATE_COMPLETE`.
async fn updated(case: &str, router: &MultiServiceRouter, stack: &str, body: &str) {
    let (code, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the update must be accepted, got {code} {answered}"
    );
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to complete, got {settled:?}; the stack reports {:?}",
        stack_event_reasons(router, REGION, stack).await
    );
}

/// The policy document Amazon S3 reports for `bucket`, or `None` for a bucket carrying none.
async fn policy_in_force(case: &str, router: &MultiServiceRouter, bucket: &str) -> Option<String> {
    let answered = s3(router, "GET", &format!("/{bucket}?policy"), b"").await;
    if answered.status == 200 {
        return Some(answered.body);
    }
    assert!(
        answered.body.contains(NO_SUCH_BUCKET_POLICY),
        "case {case:?}: a bucket with no policy must answer {NO_SUCH_BUCKET_POLICY}, got {} {}",
        answered.status,
        answered.body
    );
    None
}

/// Whether `published` is a physical id CLOUDFORMATION generated for this stack's policy: the
/// `<stack name>-<logical id>-<unique id>` form a type that declares no name of its own takes.
fn is_a_generated_id(stack: &str, published: &str) -> bool {
    published
        .strip_prefix(&format!("{stack}-{POLICY}-"))
        .is_some_and(|unique| !unique.is_empty())
}

/// Assert the stack created its two buckets and the policy on the first of them, and answer the
/// physical id it publishes for that policy.
async fn created(case: &str, router: &MultiServiceRouter, stack: &str, body: &str) -> String {
    let (code, answered) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the create must be accepted, got {code} {answered}"
    );
    let settled = settled_stack_status(case, router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {settled:?}; the stack reports {:?}",
        stack_event_reasons(router, REGION, stack).await
    );
    let published = physical_resource_id(router, case, stack, POLICY).await;
    assert!(
        is_a_generated_id(stack, &published),
        "case {case:?}: expected a generated <stack>-{POLICY}-<unique id> for the policy, got \
         {published:?}"
    );
    published
}

/// One row of the table: the case, the stack it deploys, what the update restates, and whether
/// that update replaces the policy.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The bucket the UPDATE's policy names — the first one where the update keeps it.
    on: &'static str,
    /// The action the create's document grants, and the one the update's does.
    created_action: &'static str,
    /// See [`Row::created_action`].
    updated_action: &'static str,
    /// Whether the declaration asks for the superseded policy to be retained.
    retain: bool,
    /// Whether the update REPLACES the policy, so the stack must publish a new generated id.
    replaced: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the bucket alone, re-pointed at the other bucket",
            stack: "policy-replaced-bucket",
            on: SECOND_BUCKET,
            created_action: "s3:GetObject",
            updated_action: "s3:GetObject",
            retain: false,
            replaced: true,
        },
        Row {
            case: "the bucket re-pointed with the superseded policy retained",
            stack: "policy-replaced-retained",
            on: SECOND_BUCKET,
            created_action: "s3:GetObject",
            updated_action: "s3:GetObject",
            retain: true,
            replaced: true,
        },
        Row {
            case: "the document alone",
            stack: "policy-replaced-document",
            on: FIRST_BUCKET,
            created_action: "s3:GetObject",
            updated_action: "s3:PutObject",
            retain: false,
            replaced: false,
        },
        Row {
            case: "the bucket and the document at once",
            stack: "policy-replaced-both",
            on: SECOND_BUCKET,
            created_action: "s3:GetObject",
            updated_action: "s3:DeleteObject",
            retain: false,
            replaced: true,
        },
    ]
}

/// THE RULE: see the module header — an update that re-points the bucket a policy is the policy
/// of replaces the policy and publishes a new generated physical id for it, while an update of
/// the document alone leaves that id where it is.
#[tokio::test]
async fn re_pointing_the_bucket_of_a_policy_mints_a_new_physical_id() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (first, second) = buckets(row.stack);
        let before = created(
            case,
            &router,
            row.stack,
            &template(row.stack, FIRST_BUCKET, row.created_action, row.retain),
        )
        .await;

        updated(
            case,
            &router,
            row.stack,
            &template(row.stack, row.on, row.updated_action, row.retain),
        )
        .await;
        let after = physical_resource_id(&router, case, row.stack, POLICY).await;
        assert!(
            is_a_generated_id(row.stack, &after),
            "case {case:?}: the policy must keep a generated <stack>-{POLICY}-<unique id>, got \
             {after:?}"
        );
        if row.replaced {
            assert_ne!(
                after, before,
                "case {case:?}: a replacement must publish a new physical id, got {after:?} both \
                 before and after"
            );
        } else {
            assert_eq!(
                after, before,
                "case {case:?}: an in-place update keeps the policy's identity, expected \
                 {before:?}, got {after:?}"
            );
        }

        // The policy really is on the bucket the update declared, carrying the document it
        // declared: a new physical id is reported for a resource that exists.
        let named = if row.on == FIRST_BUCKET { &first } else { &second };
        let in_force = policy_in_force(case, &router, named).await.unwrap_or_else(|| {
            panic!("case {case:?}: expected the declared policy in force on {named}")
        });
        assert!(
            in_force.contains(row.updated_action),
            "case {case:?}: expected the declared action {:?} in force on {named}, got {in_force}",
            row.updated_action
        );

        // ...and what became of the policy the replacement superseded is what the declaration
        // asked for: retained on the bucket it was put on, or deleted from it.
        if row.replaced {
            let superseded = policy_in_force(case, &router, &first).await;
            if row.retain {
                let kept = superseded.unwrap_or_else(|| {
                    panic!("case {case:?}: a retained policy must stay on {first}")
                });
                assert!(
                    kept.contains(row.created_action),
                    "case {case:?}: expected the retained document on {first}, got {kept}"
                );
            } else {
                assert!(
                    superseded.is_none(),
                    "case {case:?}: the superseded policy must be removed from {first}, got \
                     {superseded:?}"
                );
            }
        }
    }
}

/// THE RULE AGAIN, over the number of times one declaration is re-pointed: every replacement
/// publishes an id DIFFERENT from the one in force when it ran, so a client comparing the id
/// across an update sees each replacement as one.
#[tokio::test]
async fn every_replacement_of_one_policy_publishes_its_own_id() {
    let case = "re-pointed to the second bucket and back to the first";
    let stack = "policy-replaced-twice";
    let router = router();
    let action = "s3:GetObject";
    let first = created(case, &router, stack, &template(stack, FIRST_BUCKET, action, false)).await;

    updated(
        case,
        &router,
        stack,
        &template(stack, SECOND_BUCKET, action, false),
    )
    .await;
    let second = physical_resource_id(&router, case, stack, POLICY).await;

    updated(
        case,
        &router,
        stack,
        &template(stack, FIRST_BUCKET, action, false),
    )
    .await;
    let third = physical_resource_id(&router, case, stack, POLICY).await;

    for published in [&second, &third] {
        assert!(
            is_a_generated_id(stack, published),
            "case {case:?}: every published id keeps the generated form, got {published:?}"
        );
    }
    assert_ne!(
        second, first,
        "case {case:?}: the first replacement must publish a new physical id, got {second:?}"
    );
    assert_ne!(
        third, second,
        "case {case:?}: the second replacement must publish a new physical id, got {third:?}"
    );
}
