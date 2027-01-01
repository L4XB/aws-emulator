// SPDX-License-Identifier: CC0-1.0

//! What the Amazon RDS snapshot-export estate a stack deploys owes a client whose ONLY read is
//! the stack itself, on the emulator a customer STARTS.
//!
//! RULE under test: **a started stack operation is carried to a TERMINAL status by the clock, not
//! by what its caller reads, so a client whose only call while the deployment runs is
//! `DescribeStacks` on an interval of its own — touching none of the services that own the
//! declared resources — finds a terminal `StackStatus` within one further read of that interval,
//! with the stack's outputs carrying the identities those services minted, and finds each declared
//! resource answered for by its owning service at the moment the stack reports it created.**
//!
//! Why it matters: that is the only access pattern a deploying tool has. `aws cloudformation
//! deploy`, `cdk deploy`, an SDK waiter and any CI step poll `DescribeStacks` on an interval of
//! their own and call nothing else in between, so a deployment that advanced only because some
//! other call happened to touch an owning service would settle for a test that polls that service
//! and never for the client, which is left waiting on a stack that is still `CREATE_IN_PROGRESS`
//! while every dependent value — the export role's ARN, the key's ARN, the bucket's name, the DB
//! identifier — stays unreachable. From outside, that is indistinguishable from a deployment that
//! never runs at all.
//!
//! What the siblings pin and this one does not:
//! [`crate::cloudformation_rds_stack_settles_without_being_read`] pins the same chain for a client
//! that reads the stack LATE and, on its started-binary leg, polls Amazon RDS at a span of its own
//! until the declared instance is available BEFORE it first reads the stack — so the deployment
//! there is observed beside reads of an owning service.
//! [`crate::cfn_custom_resource_rds_export_settles`] and
//! [`crate::cloudformation_rds_export_estate_teardown`] pin the values and the teardown of the
//! same estate over the in-process router. None of them pins what a client that reads ONLY the
//! stack, at a client's interval, over the started binary's own front door observes, which is the
//! whole of what a deploying tool sees.
//!
//! The rows differ along what the rule generalises over: how the one polled call ADDRESSES the
//! stack — by the id its create answered and by its name, both of which `DescribeStacks` takes —
//! and how the template's names reach its declarations, from `Parameters` the request supplies and
//! inlined in the declaration, since a deployment that resolved a parameter late would settle for
//! the one and not the other.
//!
//! Every wait here is a READ of the condition the next step needs, taken again after an interval
//! far wider than every span this emulator gives these transitions. The ONE bound stated tightly
//! is the one the rule is about — how many reads of the stack a polling client needs, which must
//! not grow with the template's levels; every other wait is given room far beyond this emulator's
//! spans, so a loaded host cannot decide an outcome.

use std::time::Duration;

use serde_json::{json, Value};

// The STARTED binary's own harness — the process, its certificate, its published credentials and
// the signature its front door verifies — written once for this crate's started-binary legs.
use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
// The Region every call is signed for, the account every minted ARN carries, and the status a
// completed create reports.
use crate::cloudformation_completed_stack_output_values::{ACCOUNT, CREATE_COMPLETE, REGION};
use crate::query_wire::{element, opt_element, outputs_of};

/// The master user every declared instance is created with, and the password the `NoEcho`
/// parameter carries — test credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "pollingadmin";
const MASTER_PASSWORD: &str = "polling-Secret-99";

/// How far apart this client's reads of the stack are, and how many of them the rule allows it.
///
/// This is the bound the suite is about, so it is the one stated tightly. The interval is an
/// order of magnitude wider than every span this emulator puts between a stack's statuses, so
/// what the count measures is whether the reads DRIVE the deployment — not how fast the host is.
/// Three is what a client that polls pays to observe one transition with room to spare: the read
/// taken straight after the create, which may still find the transient status, and two more, by
/// which the terminal one must be there however the levels were walked.
const CLIENT_INTERVAL: Duration = Duration::from_secs(5);
const READS_ALLOWED: usize = 3;

/// `DBInstance$DBInstanceStatus` — the state Amazon RDS serves a usable instance in.
const INSTANCE_AVAILABLE: &str = "available";

/// How the one polled call addresses the stack: "the name or the unique stack ID that's
/// associated with the stack" are both what `DescribeStacks` takes, and a waiter polls the id its
/// create answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    StackId,
    StackName,
}

/// How a row's declarations reach the names they carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The request supplies every `ParameterValue` and each declaration reads it with `Ref`.
    ByParameters,
    /// Each declaration carries the name itself.
    Inlined,
}

struct Row {
    case: &'static str,
    stack: &'static str,
    addressed_by: AddressedBy,
    named: Named,
}

const ROWS: &[Row] = &[
    Row {
        case: "names the request supplied as parameters, polled by the stack id its create \
               answered",
        stack: "rds-polled-estate-parameterised",
        addressed_by: AddressedBy::StackId,
        named: Named::ByParameters,
    },
    Row {
        case: "names inlined in the declarations, polled by the stack's own name",
        stack: "rds-polled-estate-inlined",
        addressed_by: AddressedBy::StackName,
        named: Named::Inlined,
    },
];

/// The names one row's estate is deployed under, each derived from that row's own stack so the
/// two rows never share a resource.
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

/// How a declaration carries the name `parameter` holds: by reference to the parameter, or as the
/// value itself.
fn named(row: &Row, parameter: &str, value: &str) -> Value {
    match row.named {
        Named::ByParameters => json!({ "Ref": parameter }),
        Named::Inlined => json!(value),
    }
}

/// The estate the snapshot export of a declared DB instance needs: the destination bucket, the
/// role the export runs as, the key it is encrypted under, and the instance itself.
fn template(row: &Row, names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String", "Default": names.role},
            "GoodBucketName": {"Type": "String", "Default": names.bucket},
            "DbInstanceId": {"Type": "String", "Default": names.instance},
            "MasterUserPassword": {
                "Type": "String",
                "NoEcho": true,
                "Default": MASTER_PASSWORD,
            },
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": named(row, "GoodBucketName", &names.bucket),
                },
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": named(row, "RoleName", &names.role),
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
                    "DBInstanceIdentifier": named(row, "DbInstanceId", &names.instance),
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": named(row, "MasterUserPassword", MASTER_PASSWORD),
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// The `CreateStack` members a row sends: the template, both capabilities a named-IAM estate is
/// acknowledged with ("CAPABILITY_NAMED_IAM … if you have IAM resources with custom names"), and
/// the `ParameterValue`s the row supplies.
fn create_members<'a>(row: &'a Row, names: &'a Names, body: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut members = vec![
        ("StackName", row.stack),
        ("TemplateBody", body),
        ("Capabilities.member.1", "CAPABILITY_IAM"),
        ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
    ];
    if row.named == Named::ByParameters {
        members.extend([
            ("Parameters.member.1.ParameterKey", "RoleName"),
            ("Parameters.member.1.ParameterValue", names.role.as_str()),
            ("Parameters.member.2.ParameterKey", "GoodBucketName"),
            ("Parameters.member.2.ParameterValue", names.bucket.as_str()),
            ("Parameters.member.3.ParameterKey", "DbInstanceId"),
            ("Parameters.member.3.ParameterValue", names.instance.as_str()),
            ("Parameters.member.4.ParameterKey", "MasterUserPassword"),
            ("Parameters.member.4.ParameterValue", MASTER_PASSWORD),
        ]);
    }
    members
}

/// What one output's value is held to, computed from the row's own declaration and from the
/// Region and account this emulator mints its ARNs in — never read back out of the answer under
/// test. An output whose value only the OWNING service can mint is stated as the prefix that
/// service's own identifier carries.
enum Expected {
    Exactly(String),
    StartingWith(String),
}

fn expected_outputs(names: &Names) -> Vec<(&'static str, Expected)> {
    vec![
        (
            "ExportRoleArn",
            Expected::Exactly(format!("arn:aws:iam::{ACCOUNT}:role/{}", names.role)),
        ),
        (
            "ExportKmsKeyArn",
            Expected::StartingWith(format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
        ),
        ("GoodBucketName", Expected::Exactly(names.bucket.clone())),
        ("DbInstanceId", Expected::Exactly(names.instance.clone())),
    ]
}

/// RULE, on the emulator a client STARTS: a client whose only read is the stack, on an interval of
/// its own, finds the deployment terminal within the reads this rule allows it — and everything
/// the stack reports created is answered for by the service that owns it.
///
/// Blocking, like every other suite of that family: the harness's client is a blocking one
/// ([`crate::started_emulator`]).
#[test]
fn a_client_polling_only_the_stack_sees_the_rds_estate_settle() {
    let emulator = Started::start();
    for row in ROWS {
        let case = row.case;
        let names = Names::of(row);
        let body = template(row, &names);
        let (status, created) =
            emulator.cloudformation("CreateStack", &create_members(row, &names, &body));
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must be accepted, got {status} with {created}; the \
             log:\n{}",
            emulator.log()
        );
        let stack_id = opt_element(&created, "StackId").unwrap_or_default();
        assert!(
            stack_id.starts_with(&format!(
                "arn:aws:cloudformation:{REGION}:{ACCOUNT}:stack/{}/",
                row.stack
            )),
            "case {case:?}: CreateStack answers the stack's own id, got {created}"
        );
        let addressed = match row.addressed_by {
            AddressedBy::StackId => stack_id.as_str(),
            AddressedBy::StackName => row.stack,
        };

        // ---- the ONE call this client makes while the deployment runs ----
        let mut reads = 0usize;
        let (reported, described) = loop {
            let (status, body) =
                emulator.cloudformation("DescribeStacks", &[("StackName", addressed)]);
            reads += 1;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeStacks({addressed:?}) must be served, got {status} with \
                 {body}"
            );
            let reported = opt_element(&body, "StackStatus").unwrap_or_default();
            if !reported.ends_with("_IN_PROGRESS") || reads >= READS_ALLOWED {
                break (reported, body);
            }
            std::thread::sleep(CLIENT_INTERVAL);
        };
        assert_eq!(
            reported, CREATE_COMPLETE,
            "case {case:?}: expected the deployment to report {CREATE_COMPLETE} within \
             {READS_ALLOWED} reads of a client that polls only the stack, got {reported:?} after \
             {reads} in {described}; the log:\n{}",
            emulator.log()
        );

        // ---- carrying the identities the owning services minted, and not the NoEcho value ----
        let outputs = outputs_of(&described);
        for (key, expected) in expected_outputs(&names) {
            let published = outputs.get(key).cloned().unwrap_or_default();
            match expected {
                Expected::Exactly(value) => assert_eq!(
                    published, value,
                    "case {case:?}: expected the stack to publish {key} as {value:?}, got \
                     {outputs:?}"
                ),
                Expected::StartingWith(prefix) => assert!(
                    published.starts_with(&prefix),
                    "case {case:?}: expected the stack to publish {key} as the identifier the \
                     owning service minted, which starts {prefix:?}, got {published:?}"
                ),
            }
        }
        assert!(
            !described.contains(MASTER_PASSWORD),
            "case {case:?}: a NoEcho parameter's value must not be reported, got {described}"
        );
        // (the row that inlines its names sends no `MasterUserPassword` parameter at all, so it is
        // the parameterised row that holds the masking to account; the inlined row states only
        // that the value does not reach the report by some other path.)

        // ---- and what it reports created is answered for by the service that OWNS it: the
        // FIRST call this client makes to Amazon RDS, made only once the stack said so ----
        let (status, instance) = emulator.form_call(
            "rds",
            "2014-10-31",
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", names.instance.as_str())],
        );
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon RDS to hold the instance the stack reports created, \
             got {status} with {instance}"
        );
        assert_eq!(
            element(&instance, "DBInstanceStatus"),
            INSTANCE_AVAILABLE,
            "case {case:?}: expected the deployed instance to be {INSTANCE_AVAILABLE:?} at the \
             moment the stack reports it created, got {instance}"
        );
        assert_eq!(
            element(&instance, "MasterUsername"),
            MASTER_USER,
            "case {case:?}: expected the instance to carry the declared master user, got {instance}"
        );

        // ---- the destination the estate exists to export into is held by Amazon S3, read the
        // same way: one call, made once the stack said the bucket was created ----
        let (status, held) = emulator.s3("GET", &format!("/{}?location=", names.bucket), "");
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon S3 to hold the destination the stack reports created, \
             got {status} with {held}"
        );
    }
}
