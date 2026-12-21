// SPDX-License-Identifier: CC0-1.0

//! What a snapshot-export ESTATE's own TEARDOWN answers, once the export it exists to run has
//! written into the destination the stack created.
//!
//! RULE: **a stack that declares the resources a snapshot export needs — a destination bucket,
//! an IAM export role, a KMS key and a DB instance — reaches `CREATE_COMPLETE` with every
//! declared output resolved, and its DELETION is then decided by the services that OWN those
//! resources: a destination bucket an accepted export has written objects into is refused by
//! Amazon S3 ("all objects ... must be deleted before the bucket itself can be deleted", code
//! `BucketNotEmpty`, HTTP 409), so the stack reports `DELETE_FAILED` naming that logical
//! resource, quotes the owning service's own sentence, and keeps the bucket; a stack whose
//! destination holds nothing concludes on the first `DeleteStack`. Both documented ways past
//! the refusal conclude the SAME stack: emptying the destination, and naming the resource the
//! delete could not remove in `RetainResources` — which releases that one resource and leaves
//! Amazon S3 holding it.**
//!
//! Why it matters: a deployment tool drives create and delete through the same two calls, and
//! a status it cannot branch on is a tool that hangs. The stack has to reach a TERMINAL status
//! for both, and the reason a terminal failure carries has to name the resource and quote the
//! service that refused it, because that reason is the only thing telling the caller to empty
//! the bucket or to retain it.
//!
//! Only a cross-service suite can pin this: the chain is served by five services over ONE
//! engine, exactly as `core/router/src/lib.rs` mounts them — CloudFormation deploys the estate
//! and tears it down, Amazon S3 owns the destination bucket and the objects in it, IAM the
//! export role, AWS KMS the key the exported data is encrypted under, and Amazon RDS the DB
//! instance, its snapshot and the export task that fills the destination.
//!
//! The rows differ along what the rule generalises over: WHAT the destination holds when the
//! stack is deleted (nothing, or the objects of an export the stack's own resources ran) and,
//! for the rows where it holds them, WHICH documented way past the refusal the caller takes.
//!
//! Every wait is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide any
//! outcome here.

use std::time::Instant;

use serde_json::json;

// The assembled emulator, the Amazon RDS wire, the poll on a condition and the "it was served"
// reader this crate already writes once for its RDS export suites, reused rather than copied.
use crate::cfn_custom_resource_rds_export_settles::{
    emulator, params, rds, read_rds_until, served, TERMINAL_EXPORT_STATUSES,
};
// The CloudFormation wire, the submission that asserts its own acceptance, the poll for a
// status no longer in flight, the failures a stack reported, and the Region and account every
// call here is made in.
use crate::cloudformation_completed_stack_output_values::{
    authorization, cloudformation, create_stack, dispatch, reported_failures, settled_status,
    ACCOUNT, CREATE_COMPLETE, POLL, REGION, SETTLE_DEADLINE,
};
use crate::query_wire::{element, elements, opt_element, outputs_of, unescape};

/// The logical id [`template`] declares its destination bucket under, which is what a failed
/// deletion names and what `RetainResources` addresses.
const BUCKET_RESOURCE: &str = "GoodBucket";

/// `StackStatus` — the terminal status a deletion that could not remove every resource ends in.
const DELETE_FAILED: &str = "DELETE_FAILED";

/// The master user each declared DB instance is created with, and its password — test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "estateadmin";
const MASTER_PASSWORD: &str = "estate-Secret-99";

/// Amazon S3's own sentence for a bucket that still holds something, which the failure a stack
/// reports for such a resource has to quote. The code (`BucketNotEmpty`) and the 409 that
/// sentence comes with are asserted where that call is made, in the object store's own suites;
/// what this suite is about is the stack reporting what that service answered.
const BUCKET_NOT_EMPTY_MESSAGE: &str = "The bucket you tried to delete is not empty";

/// How a row gets past the refusal a filled destination earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PastTheRefusal {
    /// Nothing was exported, so there is no refusal to get past.
    NothingToClear,
    /// Every object the export wrote is deleted, and the same stack is deleted again.
    EmptyTheDestination,
    /// The resource the delete could not remove is named in `RetainResources`.
    RetainTheBucket,
}

/// One row: whether the stack's own export fills the destination before the stack is deleted,
/// and how the caller gets past the refusal that earns.
struct Row {
    case: &'static str,
    /// The stack, and the names its parameters give the resources it declares — one set per
    /// row, so each row is an estate of its own on the one engine.
    stack: &'static str,
    bucket: &'static str,
    role: &'static str,
    instance: &'static str,
    snapshot: &'static str,
    task: &'static str,
    /// Whether the row runs the export that writes into the destination.
    exports: bool,
    past: PastTheRefusal,
}

const ROWS: &[Row] = &[
    Row {
        case: "a destination nothing was exported to",
        stack: "export-estate-teardown-empty",
        bucket: "export-estate-teardown-empty-destination",
        role: "export-estate-teardown-empty-role",
        instance: "export-estate-teardown-empty-instance",
        snapshot: "export-estate-teardown-empty-snapshot",
        task: "export-estate-teardown-empty-task",
        exports: false,
        past: PastTheRefusal::NothingToClear,
    },
    Row {
        case: "a destination the stack's own export filled, emptied after the refusal",
        stack: "export-estate-teardown-emptied",
        bucket: "export-estate-teardown-emptied-destination",
        role: "export-estate-teardown-emptied-role",
        instance: "export-estate-teardown-emptied-instance",
        snapshot: "export-estate-teardown-emptied-snapshot",
        task: "export-estate-teardown-emptied-task",
        exports: true,
        past: PastTheRefusal::EmptyTheDestination,
    },
    Row {
        case: "a destination the stack's own export filled, retained after the refusal",
        stack: "export-estate-teardown-retained",
        bucket: "export-estate-teardown-retained-destination",
        role: "export-estate-teardown-retained-role",
        instance: "export-estate-teardown-retained-instance",
        snapshot: "export-estate-teardown-retained-snapshot",
        task: "export-estate-teardown-retained-task",
        exports: true,
        past: PastTheRefusal::RetainTheBucket,
    },
];

/// The estate's template: the four resources a snapshot export needs, and the outputs a deploy
/// reads the identities of what it created from.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String"},
            "GoodBucketName": {"Type": "String"},
            "DbInstanceId": {"Type": "String"},
            "MasterUserPassword": {"Type": "String", "NoEcho": true},
        },
        "Resources": {
            // [`BUCKET_RESOURCE`], which is what the teardown below names.
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "GoodBucketName"}},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": {"Ref": "RoleName"},
                    // The principal that performs a snapshot export, which is the only one
                    // that can assume an export role.
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The actions "to allow the transfer of files from Amazon RDS or Amazon
                    // Aurora to an S3 bucket" (`StartExportTask$IamRoleArn`), on the bucket
                    // this stack creates and the objects in it.
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "s3:PutObject*",
                                    "s3:GetObject*",
                                    "s3:ListBucket",
                                    "s3:DeleteObject*",
                                    "s3:GetBucketLocation",
                                ],
                                "Resource": [
                                    {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}"},
                                    {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    // The account's own root, and the two operations the caller of an export
                    // "must be authorized to run" on the key (`StartExportTask$KmsKeyId`)
                    // granted to the export role itself.
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                "Resource": "*",
                            },
                        ],
                    },
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": {"Ref": "DbInstanceId"},
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": {"Ref": "MasterUserPassword"},
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": BUCKET_RESOURCE}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// One Amazon S3 request, as a client sends one.
async fn s3(
    router: &smithy_server_runtime::MultiServiceRouter,
    method: &str,
    path: &str,
    body: bytes::Bytes,
) -> crate::cloudformation_completed_stack_output_values::Answered {
    dispatch(
        router,
        method,
        &format!("s3.{REGION}.amazonaws.com"),
        path,
        &[("authorization", &authorization("s3"))],
        body,
    )
    .await
}

/// Every object key `bucket` holds, with the HTTP status the listing itself answered — a bucket
/// Amazon S3 no longer holds answers 404, which is how this suite reads "the bucket is gone".
async fn listing(
    router: &smithy_server_runtime::MultiServiceRouter,
    bucket: &str,
) -> (u16, Vec<String>) {
    let answered = s3(router, "GET", &format!("/{bucket}?list-type=2"), bytes::Bytes::new()).await;
    let keys = elements(&answered.text(), "Key");
    (answered.status, keys)
}

/// Poll `stack` until CloudFormation answers that it no longer resolves the name, or reports a
/// status that is not `*_IN_PROGRESS`, and answer `(http status, reported status, body)`.
///
/// The wait is on that CONDITION — a deletion walks the resources it takes down, so the status
/// a client reads is `DELETE_IN_PROGRESS` until it has — and the deadline is far beyond the
/// spans this emulator gives those transitions.
async fn deletion_outcome(
    router: &smithy_server_runtime::MultiServiceRouter,
    stack: &str,
) -> (u16, String, String) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        let body = answered.text();
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        let settled = answered.status != 200
            || (!reported.is_empty() && !reported.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= giving_up_at {
            return (answered.status, reported, body);
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Deploy the row's estate and answer the `DescribeStacks` body of the completed stack, failing
/// with every reason the deployment recorded when it did not complete.
async fn deployed(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> String {
    let Row { case, stack, .. } = row;
    create_stack(
        router,
        case,
        stack,
        &template(),
        &[
            ("RoleName", row.role),
            ("GoodBucketName", row.bucket),
            ("DbInstanceId", row.instance),
            ("MasterUserPassword", MASTER_PASSWORD),
        ],
    )
    .await;
    let (settled, described) = settled_status(router, stack).await;
    if settled != CREATE_COMPLETE {
        let failures = reported_failures(router, stack).await;
        panic!(
            "case {case:?}: expected {stack:?} to settle at {CREATE_COMPLETE}, got {settled:?}; \
             the failures it reported: {failures:?}; last answer {described}"
        );
    }
    described
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deployed_export_estate_is_torn_down_as_its_destination_allows() {
    let router = emulator();

    for row in ROWS {
        let Row { case, stack, .. } = row;

        // ---- the estate settles, and publishes the identities of what it created ----
        let described = deployed(&router, row).await;
        let outputs = outputs_of(&described);
        for (key, expected) in [
            (
                "ExportRoleArn",
                format!("arn:aws:iam::{ACCOUNT}:role/{}", row.role),
            ),
            ("GoodBucketName", row.bucket.to_string()),
            ("DbInstanceId", row.instance.to_string()),
        ] {
            assert_eq!(
                outputs.get(key).map(String::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected the stack to publish {key} as {expected:?}, got \
                 {outputs:?} in {described}"
            );
        }
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the stack to publish its key, got {outputs:?}")
        });
        assert!(
            key_arn.starts_with(&format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
            "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
        );
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();

        // ---- the destination the stack created is held by the object store, and empty ----
        let (listed, keys) = listing(&router, row.bucket).await;
        assert!(
            listed == 200 && keys.is_empty(),
            "case {case:?}: expected the object store to hold the bucket the stack created and \
             nothing in it, got HTTP {listed} with {keys:?}"
        );

        if row.exports {
            // ---- the export the estate exists to run, into the bucket the stack created ----
            served(
                case,
                rds(
                    &router,
                    "CreateDBSnapshot",
                    &params![
                        "DBInstanceIdentifier" => row.instance,
                        "DBSnapshotIdentifier" => row.snapshot,
                    ],
                )
                .await,
            );
            let snapshot = read_rds_until(
                &router,
                case,
                "DescribeDBSnapshots",
                &params!["DBSnapshotIdentifier" => row.snapshot],
                "Status",
                &["available"],
            )
            .await;
            let snapshot_arn = element(&snapshot, "DBSnapshotArn");
            served(
                case,
                rds(
                    &router,
                    "StartExportTask",
                    &params![
                        "ExportTaskIdentifier" => row.task,
                        "SourceArn" => snapshot_arn,
                        "S3BucketName" => row.bucket,
                        "IamRoleArn" => role_arn,
                        "KmsKeyId" => key_arn,
                    ],
                )
                .await,
            );
            let settled = read_rds_until(
                &router,
                case,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => row.task],
                "Status",
                &TERMINAL_EXPORT_STATUSES,
            )
            .await;
            assert_ne!(
                element(&settled, "Status"),
                "FAILED",
                "case {case:?}: an export to the bucket the stack created, under the role and \
                 key it created, must not fail; it reported {settled}"
            );
            // What the deletion below is decided by: the export left objects in the bucket the
            // stack has to delete.
            let (listed, keys) = listing(&router, row.bucket).await;
            assert!(
                listed == 200 && !keys.is_empty(),
                "case {case:?}: expected the completed export's objects in the destination, got \
                 HTTP {listed} with {keys:?}"
            );
        }

        // ---- the teardown: what the services that own the resources answer ----
        let asked = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
        assert_eq!(
            asked.status,
            200,
            "case {case:?}: expected HTTP 200 from DeleteStack({stack:?}), got {} with {}",
            asked.status,
            asked.text()
        );
        let (status, reported, body) = deletion_outcome(&router, stack).await;

        if row.past == PastTheRefusal::NothingToClear {
            // Nothing is in the way: the stack concludes on this call and is not resolvable by
            // name afterwards, and the bucket it created is gone with it.
            assert_ne!(
                status, 200,
                "case {case:?}: expected a deleted stack to be resolvable by name no longer, \
                 got HTTP {status} reporting {reported:?} in {body}"
            );
            let (listed, keys) = listing(&router, row.bucket).await;
            assert_eq!(
                listed, 404,
                "case {case:?}: expected the object store to hold the deleted stack's bucket no \
                 longer, got HTTP {listed} with {keys:?}"
            );
            continue;
        }

        // The destination holds the export's objects, so the resource the stack has to delete
        // is one the object store refuses to delete: the stack ends at a TERMINAL failure that
        // names that resource and quotes the owning service's own refusal.
        assert_eq!(
            (status, reported.as_str()),
            (200, DELETE_FAILED),
            "case {case:?}: expected the stack to report {DELETE_FAILED} while its destination \
             still holds the export's objects, got HTTP {status} reporting {reported:?} in {body}"
        );
        let failures = reported_failures(&router, stack).await;
        assert!(
            failures
                .iter()
                .any(|failure| failure.starts_with(BUCKET_RESOURCE)
                    && unescape(failure).contains(BUCKET_NOT_EMPTY_MESSAGE)),
            "case {case:?}: expected the failure to name {BUCKET_RESOURCE} and quote the object \
             store's own sentence for a bucket that still holds objects, got {failures:?}"
        );
        // And nothing about the bucket changed: a refused delete takes nothing away.
        let (listed, keys) = listing(&router, row.bucket).await;
        assert!(
            listed == 200 && !keys.is_empty(),
            "case {case:?}: expected the refused deletion to leave the destination and its \
             objects exactly as they were, got HTTP {listed} with {keys:?}"
        );

        // ---- past the refusal, the SAME stack concludes ----
        let retained: Vec<(&str, &str)> = match row.past {
            PastTheRefusal::EmptyTheDestination => {
                let document = format!(
                    "<Delete>{}</Delete>",
                    keys.iter()
                        .map(|key| format!("<Object><Key>{key}</Key></Object>"))
                        .collect::<Vec<_>>()
                        .join("")
                );
                let emptied = s3(
                    &router,
                    "POST",
                    &format!("/{}?delete", row.bucket),
                    bytes::Bytes::from(document),
                )
                .await;
                assert_eq!(
                    emptied.status,
                    200,
                    "case {case:?}: expected the object store to take the delete of the export's \
                     own objects, got HTTP {} with {}",
                    emptied.status,
                    emptied.text()
                );
                let (listed, left) = listing(&router, row.bucket).await;
                assert!(
                    listed == 200 && left.is_empty(),
                    "case {case:?}: expected the destination to hold nothing once its objects \
                     were deleted, got HTTP {listed} with {left:?}"
                );
                vec![("StackName", stack)]
            }
            // "For stacks in the DELETE_FAILED state, a list of resource logical IDs that are
            // associated with the resources you want to retain" — the one way out of that
            // status for a resource the delete cannot remove.
            PastTheRefusal::RetainTheBucket => vec![
                ("StackName", stack),
                ("RetainResources.member.1", BUCKET_RESOURCE),
            ],
            PastTheRefusal::NothingToClear => unreachable!("answered above"),
        };
        let again = cloudformation(&router, "DeleteStack", &retained).await;
        assert_eq!(
            again.status,
            200,
            "case {case:?}: expected HTTP 200 from the DeleteStack that gets past the refusal, \
             got {} with {}",
            again.status,
            again.text()
        );
        let (status, reported, body) = deletion_outcome(&router, stack).await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected the stack to be resolvable by name no longer once the \
             refusal was dealt with, got HTTP {status} reporting {reported:?} in {body}"
        );

        // A bucket the caller RETAINED is one the stack released rather than deleted, so the
        // object store still holds it and what the export wrote; one the caller emptied went
        // with the stack.
        let (listed, keys) = listing(&router, row.bucket).await;
        match row.past {
            PastTheRefusal::RetainTheBucket => assert!(
                listed == 200 && !keys.is_empty(),
                "case {case:?}: expected the object store to still hold the retained bucket and \
                 the export's objects in it, got HTTP {listed} with {keys:?}"
            ),
            _ => assert_eq!(
                listed, 404,
                "case {case:?}: expected the object store to hold the emptied bucket no longer \
                 once the stack that created it was deleted, got HTTP {listed} with {keys:?}"
            ),
        }
    }
}
