// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack that declares Amazon RDS resources owes a client that does NOT
//! poll it.
//!
//! RULE: **a started stack operation is carried to a TERMINAL status by this emulator itself —
//! its declared resources are created in the services that OWN them and those services come to
//! report them ready — without the stack being read at all. How far a deployment has got is
//! never its reader's doing, so the first read a client makes, however late and however it
//! addresses the stack, finds a settled stack whose outputs carry the identities the owning
//! services minted.**
//!
//! Why it matters: every client that deploys by CloudFormation polls. A waiter
//! (`aws cloudformation wait stack-create-complete`, a CDK or SAM deploy, any `DescribeStacks`
//! loop) reads the stack once per interval of its own and does nothing in between, so a
//! deployment that advanced only when it was read would settle at the reader's pace instead of
//! the clock's — and a client with a long interval would be left polling a stack that is still
//! `CREATE_IN_PROGRESS` while every dependent value (an exported role ARN, a bucket name, a DB
//! identifier) stays unreachable.
//!
//! Only a cross-service suite can pin this: what ENDS the wait a declared resource holds the
//! operation at is the owning service's own answer about that resource, so the rule is about
//! CloudFormation, Amazon RDS, Amazon S3, IAM and AWS KMS over ONE engine, assembled as
//! `core/router/src/lib.rs` assembles them — and over the binary a client STARTS, which the
//! second test drives, because a chain that settles in process and stalls on the started binary
//! is a failure a test must report rather than one only a client sees.
//!
//! [`crate::cfn_started_operation_carries_its_whole_walk`] states the same rule in its general
//! form and spans it over the LENGTH of a declared chain, in a resource type whose owning service
//! answers for each link. This suite is not a second copy of that: what it adds is the surface
//! that rule is claimed to fail on — the Amazon RDS resource types a stack declares, whose
//! readiness is that service's own and whose identities the stack's OUTPUTS publish — and the
//! started binary, which no row there drives.
//!
//! The rows differ along what the rule generalises over: WHICH Amazon RDS resources the
//! template declares and how deep the chain to them runs — a standalone DB instance at the end
//! of a four-level chain of the estate an exported snapshot needs, and an Aurora DB cluster with
//! the member instance declared in it — and how the one read addresses the stack, by the stack
//! id its create answered and by its name.
//!
//! Every wait here is on a CONDITION, looked at again until it holds or a deadline far beyond
//! this emulator's own spans passes; the ONE bound this suite tests tightly is the one it is
//! about — how many READS of the stack the deployment needs, which must not grow with the chain
//! — and the reads are spaced far wider than any span this emulator gives these transitions.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

// The assembled emulator, the Amazon RDS wire and the master credentials this crate already
// writes once for its RDS suites, reused rather than copied.
use crate::cfn_custom_resource_rds_export_settles::{
    emulator, params, rds, MASTER_PASSWORD, MASTER_USER,
};
// The STARTED binary's own harness — the process, its certificate, its published credentials and
// the signature its front door verifies — and the form-wire call shapes over it, both written
// once for this crate's started-binary legs.
use crate::cfn_deployed_pipeline_on_a_started_emulator::Started as StartedEmulator;
use crate::started_emulator::LOOK_INTERVAL;
// The CloudFormation wire, the Region every call is signed for, the account every minted ARN
// carries and the reasons a deployment recorded for a resource that did not come up.
use crate::cloudformation_completed_stack_output_values::{
    cloudformation, reported_failures, ACCOUNT, CREATE_COMPLETE, REGION, SETTLE_DEADLINE,
};
use crate::query_wire::{element, opt_element, outputs_of};

/// How long the wait on the OWNING service's own answer is given, and how often it looks again:
/// the deadline is far beyond every span this emulator gives these transitions, so a loaded host
/// cannot decide the outcome.
const OWNER_POLL: Duration = Duration::from_millis(50);

/// How far apart the reads of the stack are, and how many of them the rule allows.
///
/// This is the bound the suite is about, so it is the one stated tightly: a client reading on an
/// interval of its own must find the stack settled on its first read, and the second is the
/// allowance for the pass that records the LAST readiness answer landing between the owning
/// service's answer and the read that follows it. The interval is an order of magnitude wider
/// than the span this emulator puts between a stack's statuses, so what the count measures is
/// whether the reads drive the deployment — not how fast the host is.
const READ_INTERVAL: Duration = Duration::from_secs(5);
const READS_ALLOWED: usize = 2;

/// Which Amazon RDS resources a row's template declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A DB instance at the end of the chain the estate an exported snapshot needs runs through:
    /// the destination bucket, the export role and the key the export is encrypted under, each
    /// declared `DependsOn` the one before it — so the deployment takes a level per link, and
    /// one paced by its reader would take a read per level.
    ExportEstateChain,
    /// An Aurora DB cluster and the member instance declared in it, which Amazon RDS resolves
    /// against the cluster it holds.
    AuroraClusterWithMember,
}

/// How the one read addresses the stack: "the name or the unique stack ID that's associated
/// with the stack" are both what `DescribeStacks` takes, and a waiter polls the id its create
/// answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    StackId,
    StackName,
}

struct Row {
    case: &'static str,
    stack: &'static str,
    shape: Shape,
    addressed_by: AddressedBy,
    /// The DB instance the template declares, which Amazon RDS must come to report `available`
    /// with nobody reading the stack.
    instance: &'static str,
    /// The DB cluster the template declares, for the shape that declares one.
    cluster: &'static str,
    /// The destination bucket and the export role the estate declares, for the shape that
    /// declares them.
    bucket: &'static str,
    role: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // Four levels, so a deployment advancing one level per read could not be settled by the
        // reads this case allows.
        case: "a DB instance at the end of the export estate's chain, read by its stack id",
        stack: "rds-unread-estate",
        shape: Shape::ExportEstateChain,
        addressed_by: AddressedBy::StackId,
        instance: "rds-unread-estate-instance",
        cluster: "",
        bucket: "rds-unread-estate-destination",
        role: "rds-unread-estate-role",
    },
    Row {
        case: "an Aurora cluster and its declared member instance, read by its stack name",
        stack: "rds-unread-aurora",
        shape: Shape::AuroraClusterWithMember,
        addressed_by: AddressedBy::StackName,
        instance: "rds-unread-aurora-member",
        cluster: "rds-unread-aurora-cluster",
        bucket: "",
        role: "",
    },
];

/// The template a row deploys, and the outputs it publishes.
fn template(row: &Row) -> String {
    let mut resources = Map::new();
    let mut outputs = Map::new();
    match row.shape {
        Shape::ExportEstateChain => {
            resources.insert(
                "GoodBucket".to_string(),
                json!({
                    "Type": "AWS::S3::Bucket",
                    "Properties": {"BucketName": row.bucket},
                }),
            );
            resources.insert(
                "ExportRole".to_string(),
                json!({
                    "Type": "AWS::IAM::Role",
                    "DependsOn": "GoodBucket",
                    "Properties": {
                        "RoleName": row.role,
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
                        // What the export role may DO on the destination is not what this rule
                        // is about, and is pinned by
                        // `cloudformation_rds_s3_export_estate_chain`; what makes the chain a
                        // chain is the `DependsOn` above.
                        "Policies": [],
                    },
                }),
            );
            resources.insert(
                "ExportKmsKey".to_string(),
                json!({
                    "Type": "AWS::KMS::Key",
                    "DependsOn": "ExportRole",
                    "Properties": {
                        "Description": "the export's own key",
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
                                    "Principal": {
                                        "AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]},
                                    },
                                    "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                    "Resource": "*",
                                },
                            ],
                        },
                    },
                }),
            );
            resources.insert(
                "DbInstance".to_string(),
                json!({
                    "Type": "AWS::RDS::DBInstance",
                    "DependsOn": "ExportKmsKey",
                    "Properties": {
                        "DBInstanceIdentifier": row.instance,
                        "Engine": "postgres",
                        "DBInstanceClass": "db.t3.micro",
                        "AllocatedStorage": "20",
                        "MasterUsername": MASTER_USER,
                        "MasterUserPassword": MASTER_PASSWORD,
                        "BackupRetentionPeriod": 0,
                        "PubliclyAccessible": false,
                    },
                }),
            );
            outputs.insert(
                "ExportRoleArn".to_string(),
                json!({"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}}),
            );
            outputs.insert(
                "ExportKmsKeyArn".to_string(),
                json!({"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}}),
            );
            outputs.insert(
                "GoodBucketName".to_string(),
                json!({"Value": {"Ref": "GoodBucket"}}),
            );
            outputs.insert(
                "DbInstanceId".to_string(),
                json!({"Value": {"Ref": "DbInstance"}}),
            );
        }
        Shape::AuroraClusterWithMember => {
            resources.insert(
                "DbCluster".to_string(),
                json!({
                    "Type": "AWS::RDS::DBCluster",
                    "Properties": {
                        "DBClusterIdentifier": row.cluster,
                        "Engine": "aurora-postgresql",
                        "MasterUsername": MASTER_USER,
                        "MasterUserPassword": MASTER_PASSWORD,
                    },
                }),
            );
            resources.insert(
                "DbMember".to_string(),
                json!({
                    "Type": "AWS::RDS::DBInstance",
                    "Properties": {
                        "DBInstanceIdentifier": row.instance,
                        "Engine": "aurora-postgresql",
                        "DBInstanceClass": "db.t3.medium",
                        "DBClusterIdentifier": {"Ref": "DbCluster"},
                    },
                }),
            );
            outputs.insert(
                "DbClusterId".to_string(),
                json!({"Value": {"Ref": "DbCluster"}}),
            );
            outputs.insert(
                "DbMemberId".to_string(),
                json!({"Value": {"Ref": "DbMember"}}),
            );
            outputs.insert(
                "ClusterEndpoint".to_string(),
                json!({"Value": {"Fn::GetAtt": ["DbCluster", "Endpoint.Address"]}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// What one output's value is held to.
enum Expected {
    Exactly(String),
    StartingWith(String),
    Present,
}

/// What each declared output must carry, computed from the row's own declaration and from the
/// Region and account this emulator mints its ARNs in — never read back out of the answer under
/// test. An output whose value only the OWNING service can mint is stated as the prefix that
/// service's own identifier carries.
fn expected_outputs(row: &Row) -> Vec<(&'static str, Expected)> {
    match row.shape {
        Shape::ExportEstateChain => vec![
            (
                "ExportRoleArn",
                Expected::Exactly(format!("arn:aws:iam::{ACCOUNT}:role/{}", row.role)),
            ),
            (
                "ExportKmsKeyArn",
                Expected::StartingWith(format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
            ),
            ("GoodBucketName", Expected::Exactly(row.bucket.to_string())),
            ("DbInstanceId", Expected::Exactly(row.instance.to_string())),
        ],
        Shape::AuroraClusterWithMember => vec![
            ("DbClusterId", Expected::Exactly(row.cluster.to_string())),
            ("DbMemberId", Expected::Exactly(row.instance.to_string())),
            // The address the cluster's own data plane is answered at, which only Amazon RDS
            // can state: held to carrying a value at all, since what that value has to be is
            // already pinned by `cloudformation_aurora_cluster_published_endpoint_names`.
            ("ClusterEndpoint", Expected::Present),
        ],
    }
}

/// `CreateStack` for the row's template, answering the stack id CloudFormation minted for it.
async fn create_stack(router: &MultiServiceRouter, row: &Row) -> String {
    let answered = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", &template(row)),
            // "CAPABILITY_NAMED_IAM … if you have IAM resources with custom names", which the
            // estate's export role is.
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    let body = answered.text();
    assert_eq!(
        answered.status,
        200,
        "case {:?}: CreateStack must be accepted, got HTTP {} with {body}",
        row.case,
        answered.status
    );
    let stack_id = opt_element(&body, "StackId").unwrap_or_default();
    assert!(
        stack_id.starts_with(&format!(
            "arn:aws:cloudformation:{REGION}:{ACCOUNT}:stack/{}/",
            row.stack
        )),
        "case {:?}: CreateStack answers the stack's own id, got {body}",
        row.case
    );
    stack_id
}

/// Wait until Amazon RDS reports the resource `identifier` ready, WITHOUT reading the stack: the
/// deployment that creates it there is the one nobody is polling.
///
/// `action`, `member` and `identifier_member` are the call one resource family is read by, the
/// member it reports its state in and the member it is addressed by — `DescribeDBInstances`'
/// `DBInstanceStatus` and `DescribeDBClusters`' `Status` — and `available` is the state either is
/// served in.
async fn owned_resource_is_available(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    member: &str,
    identifier_member: &str,
    identifier: &str,
) {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = rds(router, action, &params![identifier_member => identifier]).await;
        if answered.status == 200 {
            let body = answered.text();
            if element(&body, member) == "available" {
                return;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected Amazon RDS to report {identifier:?} available with \
                 nobody reading the stack, got {body}"
            );
        } else {
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected Amazon RDS to hold {identifier:?} with nobody reading \
                 the stack, got HTTP {} with {}",
                answered.status,
                answered.text()
            );
        }
        tokio::time::sleep(OWNER_POLL).await;
    }
}

/// The row the STARTED-binary leg below deploys: the same estate, under names of its own so the
/// two legs cannot be confused in a failure.
const STARTED: Row = Row {
    case: "the export estate deployed on a started emulator",
    stack: "rds-unread-started",
    shape: Shape::ExportEstateChain,
    addressed_by: AddressedBy::StackId,
    instance: "rds-unread-started-instance",
    cluster: "",
    bucket: "rds-unread-started-destination",
    role: "rds-unread-started-role",
};

/// RULE, on the emulator a client STARTS: the same deployment, driven over the binary's own
/// front door — TLS, a SigV4 signature the front door verifies, and a process of its own — must
/// settle with nobody reading the stack, because that is the emulator a client polls. A chain
/// that settles in process and stalls on the started binary is a failure a test reports rather
/// than one only a client sees, which is why this crate keeps a started-binary leg per rule.
///
/// Blocking, like every other suite of that family: the harness's client is a blocking one
/// ([`crate::started_emulator`]).
#[test]
fn a_started_emulator_settles_an_rds_stack_without_being_read() {
    let case = STARTED.case;
    let emulator = StartedEmulator::start();
    let (status, body) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", STARTED.stack),
            ("TemplateBody", &template(&STARTED)),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} with {body}; the log:\n{}",
        emulator.log()
    );
    let stack_id = opt_element(&body, "StackId").unwrap_or_default();
    assert!(
        !stack_id.is_empty(),
        "case {case:?}: CreateStack answers the stack's own id, got {body}"
    );

    // Nobody reads the stack: Amazon RDS is asked, on the started binary's own wire, until it
    // reports the declared instance available.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator.form_call(
            "rds",
            "2014-10-31",
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", STARTED.instance)],
        );
        if status == 200 && element(&body, "DBInstanceStatus") == "available" {
            break;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected Amazon RDS to report {:?} available with nobody reading the \
             stack, last read {status} {body}; the log:\n{}",
            STARTED.instance,
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }

    // ...and the first read of the stack, by the id its create answered, finds it settled with
    // its outputs published.
    let mut reads = 0usize;
    let (reported, described) = loop {
        let (status, body) = emulator.cloudformation("DescribeStacks", &[("StackName", &stack_id)]);
        reads += 1;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks({stack_id:?}) must be served, got {status} with {body}"
        );
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") || reads >= READS_ALLOWED {
            break (reported, body);
        }
        std::thread::sleep(READ_INTERVAL);
    };
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected the stack to report {CREATE_COMPLETE} within {READS_ALLOWED} \
         reads of a client that polls it, got {reported:?} after {reads} in {described}; the \
         log:\n{}",
        emulator.log()
    );
    let outputs = outputs_of(&described);
    for (key, expected) in expected_outputs(&STARTED) {
        let published = outputs.get(key).cloned().unwrap_or_default();
        match expected {
            Expected::Exactly(value) => assert_eq!(
                published, value,
                "case {case:?}: expected the stack to publish {key} as {value:?}, got {outputs:?}"
            ),
            Expected::StartingWith(prefix) => assert!(
                published.starts_with(&prefix),
                "case {case:?}: expected the stack to publish {key} as the identifier the owning \
                 service minted, which starts {prefix:?}, got {published:?}"
            ),
            Expected::Present => assert!(
                !published.is_empty(),
                "case {case:?}: expected the stack to publish {key} with the value the owning \
                 service minted, got {outputs:?}"
            ),
        }
    }
}

// Two worker threads: a declared Aurora cluster brings its own data plane up in this process, so
// the suite must not be the only thing the runtime can poll.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stack_that_declares_rds_resources_settles_without_being_read() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let stack_id = create_stack(&router, row).await;

        // ---- nobody reads the stack: the owning service is what is asked ----
        if !row.cluster.is_empty() {
            owned_resource_is_available(
                &router,
                case,
                "DescribeDBClusters",
                "Status",
                "DBClusterIdentifier",
                row.cluster,
            )
            .await;
        }
        owned_resource_is_available(
            &router,
            case,
            "DescribeDBInstances",
            "DBInstanceStatus",
            "DBInstanceIdentifier",
            row.instance,
        )
        .await;

        // ---- and the FIRST read of the stack finds it settled, however it is addressed ----
        let addressed = match row.addressed_by {
            AddressedBy::StackId => stack_id.as_str(),
            AddressedBy::StackName => row.stack,
        };
        let mut reads = 0usize;
        let (reported, described) = loop {
            let answered =
                cloudformation(&router, "DescribeStacks", &[("StackName", addressed)]).await;
            reads += 1;
            let described = answered.text();
            assert_eq!(
                answered.status, 200,
                "case {case:?}: DescribeStacks({addressed:?}) must be served, got HTTP {} with \
                 {described}",
                answered.status
            );
            let reported = opt_element(&described, "StackStatus").unwrap_or_default();
            if !reported.ends_with("_IN_PROGRESS") || reads >= READS_ALLOWED {
                break (reported, described);
            }
            tokio::time::sleep(READ_INTERVAL).await;
        };
        if reported != CREATE_COMPLETE {
            // Read only on the way to the failure, so the pass path makes exactly the reads this
            // suite bounds: the reasons the deployment recorded for a resource that did not come
            // up are what a row that did not settle has to quote.
            let failures = reported_failures(&router, row.stack).await;
            panic!(
                "case {case:?}: expected the stack to report {CREATE_COMPLETE} within \
                 {READS_ALLOWED} reads of a client that polls it, got {reported:?} after \
                 {reads}; the failures it recorded: {failures:?}; last answer {described}"
            );
        }

        // ---- carrying every value its outputs publish ----
        let outputs = outputs_of(&described);
        for (key, expected) in expected_outputs(row) {
            let published = outputs.get(key).cloned().unwrap_or_default();
            match expected {
                Expected::Exactly(value) => assert_eq!(
                    published, value,
                    "case {case:?}: expected the stack to publish {key} as {value:?}, got \
                     {outputs:?} in {described}"
                ),
                Expected::StartingWith(prefix) => assert!(
                    published.starts_with(&prefix),
                    "case {case:?}: expected the stack to publish {key} as the identifier the \
                     owning service minted, which starts {prefix:?}, got {published:?} in \
                     {described}"
                ),
                Expected::Present => assert!(
                    !published.is_empty(),
                    "case {case:?}: expected the stack to publish {key} with the value the \
                     owning service minted, got {outputs:?} in {described}"
                ),
            }
        }
    }
}
