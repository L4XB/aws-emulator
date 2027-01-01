// SPDX-License-Identifier: CC0-1.0

//! What a stack's deployment owes a host that can run only ONE task at a time.
//!
//! RULE under test: **a started stack operation is carried to a terminal status by the clock
//! alone, so it converges on the scarcest runtime a host can give it — one worker — without any
//! other task being polled beside it, and the resources it declared are created in the services
//! that own them all the same.**
//!
//! Why it matters: the emulator a client starts builds its runtime with as many workers as the
//! machine has cores (`core/router/src/main.rs` builds a multi-threaded runtime with tokio's own
//! default worker count), so on a single-core host the whole emulator — the request being served,
//! the deployment it started, and the services that deployment calls — shares ONE worker. A
//! deployment that only advances while a second task is runnable would settle on a developer's
//! machine and never on such a host, where a client deploying by template is left polling a stack
//! that stays `CREATE_IN_PROGRESS` with every dependent value unreachable. That is
//! indistinguishable from a deployment that never runs, and it is the one difference between such
//! a host and this crate's other suites, which all ask the runtime for two workers.
//!
//! The rows differ along what the rule generalises over: how many LEVELS the deployment has to
//! walk before the resource at the end of the chain can be created — the snapshot-export estate's
//! destination bucket, export role and key with the DB instance declared beside them, and the same
//! estate with the instance at the end of the chain — since a deployment that needed a second task
//! to advance a level would differ between the two.
//!
//! The values this estate produces and the calls behind it are
//! [`crate::rds_s3_export_estate_stack`]'s and
//! [`crate::rds_s3_export_estate_named_by_parameters`]'s; what this suite adds is the runtime the
//! deployment is asked to converge on.
//!
//! Every wait here is a READ of the condition the next step needs, looked at again until it holds
//! or a deadline far beyond every span this emulator gives these transitions passes (the crate's
//! own `harness::settled_stack` waiter), so a loaded host cannot decide an outcome.

use serde_json::{json, Value};

use crate::harness::{
    call, member, reported_failures, router_with_engine, settled_stack, xml_text,
};
use crate::stack_lifecycle::{rds, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge, both of the pair a client driving such a template sends.
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "oneworkeradmin";
const MASTER_PASSWORD: &str = "oneworker-Secret-99";

/// `DBInstance$DBInstanceStatus` — the state Amazon RDS serves a usable instance in.
const INSTANCE_AVAILABLE: &str = "available";

/// Whether the resource at the end of the row's template reads the one before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Chained {
    /// The instance is declared beside the estate, so the deployment can create it on the first
    /// level it walks.
    Beside,
    /// The instance reads the key, which reads the role, which reads the bucket, so the
    /// deployment walks a level per link before it can be created.
    AtTheEnd,
}

struct Row {
    case: &'static str,
    stack: &'static str,
    chained: Chained,
}

const ROWS: &[Row] = &[
    Row {
        case: "the instance declared beside the estate",
        stack: "one-worker-estate-beside",
        chained: Chained::Beside,
    },
    Row {
        case: "the instance at the end of the estate's chain",
        stack: "one-worker-estate-chained",
        chained: Chained::AtTheEnd,
    },
];

/// The names one row's estate is deployed under, derived from that row's own stack so the rows
/// never share a resource.
struct Names {
    bucket: String,
    role: String,
    instance: String,
}

impl Names {
    fn of(row: &Row) -> Self {
        Self {
            bucket: format!("{}-destination", row.stack),
            role: format!("{}-role", row.stack),
            instance: format!("{}-instance", row.stack),
        }
    }
}

/// The estate a snapshot export needs: the destination bucket, the role the export runs as, the
/// key it is encrypted under, and the DB instance whose snapshot is exported.
fn template(row: &Row, names: &Names) -> String {
    let mut instance = json!({
        "Type": "AWS::RDS::DBInstance",
        "Properties": {
            "DBInstanceIdentifier": names.instance,
            "Engine": "postgres",
            "DBInstanceClass": "db.t3.micro",
            "AllocatedStorage": "20",
            "MasterUsername": MASTER_USER,
            "MasterUserPassword": MASTER_PASSWORD,
            "BackupRetentionPeriod": 0,
            "PubliclyAccessible": false,
        },
    });
    if row.chained == Chained::AtTheEnd {
        instance["DependsOn"] = json!("ExportKey");
    }
    // Every key policy states the account's own root, since a policy that does not "will not
    // allow you to update the key policy in the future" and AWS KMS refuses it. The chained row
    // states a SECOND statement naming the export role, which is what puts the key a level below
    // the role; the row that declares the instance beside the estate states only the root, so the
    // key depends on nothing.
    let mut key_statements = vec![json!({
        "Effect": "Allow",
        "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
        "Action": "kms:*",
        "Resource": "*",
    })];
    if row.chained == Chained::AtTheEnd {
        key_statements.push(json!({
            "Effect": "Allow",
            "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "Action": ["kms:CreateGrant", "kms:DescribeKey"],
            "Resource": "*",
        }));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": names.bucket},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    // The principal that performs a snapshot export, which is the only one that
                    // can assume an export role.
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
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
                                    {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                    {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": Value::Array(key_statements),
                    },
                },
            },
            "DbInstance": instance,
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// RULE: the deployment converges on a runtime with ONE worker.
///
/// One worker, deliberately: every other suite of this target asks for two, so the scarcest
/// runtime a host can give the emulator is asked for exactly here.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_single_worker_runtime_carries_the_estate_to_a_terminal_status() {
    for row in ROWS {
        let case = row.case;
        let names = Names::of(row);
        let (router, _engine) = router_with_engine();

        let (code, created) = call(
            &router,
            "CreateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &template(row, &names)),
                member("Capabilities.member.1", IAM),
                member("Capabilities.member.2", NAMED_IAM),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        // The crate's own waiter, which looks again for the CONDITION — a status no operation is
        // in flight in — under a deadline far beyond every span this emulator gives these
        // transitions.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            reported_failures(&router, REGION, row.stack).await
        );

        // ---- and the instance the stack reports created really is Amazon RDS's, available at
        // the moment the stack says so ----
        let (code, instance) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(INSTANCE_AVAILABLE),
            "case {case:?}: expected the deployed instance to be {INSTANCE_AVAILABLE:?} once the \
             stack reports it created, got {instance}"
        );
    }
}
