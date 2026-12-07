// SPDX-License-Identifier: CC0-1.0

//! What `StartExportTask` answers when the export role's S3 grant is scoped to ONE bucket and
//! the request names another, over a source this control plane provisioned itself.
//!
//! RULE: the calls an export makes on its destination are authorized on the bucket the REQUEST
//! names, so a role whose effective identity policies grant the export actions on one bucket
//! only is refused `IamRoleMissingPermissions` naming the first of those calls
//! (`s3:GetBucketLocation`) and the bucket of the request for every OTHER destination, while
//! the bucket its grant covers is accepted and the export task is reported by
//! `DescribeExportTasks`.
//!
//! Only a cross-service suite can pin this: the decision spans five services over ONE engine
//! (EC2 for the network the subnet group is over, Amazon RDS for the instance, its snapshot and
//! the export, IAM for the role and its inline policy, AWS KMS for the key the export data is
//! encrypted under, and Amazon S3 for the destinations), exactly as `core/router/src/lib.rs`
//! mounts them.
//!
//! Every call goes over the wire, on a router with request authentication off as every suite in
//! this crate runs it. Assembling the whole router costs stack (see `boot_serve.rs`), so it is
//! built — and the requests driven — on a sized thread.

use std::sync::Arc;
use std::time::Duration;

use aws_emulator_router::{build_router, InMemoryEngine};
use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, elements, form_encode, opt_element};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The bucket the export role's policy grants the export actions on.
const GRANTED_BUCKET: &str = "rds-export-scope-granted";

/// A bucket the object store HOLDS and the role's policy says nothing about.
const UNGRANTED_BUCKET: &str = "rds-export-scope-elsewhere";

/// A second bucket outside the grant, named differently from [`UNGRANTED_BUCKET`] so the row
/// about it is not the one bucket name the grant's own name is close to.
const OTHER_UNGRANTED_BUCKET: &str = "rds-export-scope-third-party-store";

/// A bucket outside the grant whose NAME begins with the granted bucket's: the grant's
/// resource element names one bucket, and a statement about `arn:aws:s3:::<bucket>` covers
/// that bucket rather than every name it is a prefix of.
const PREFIXED_UNGRANTED_BUCKET: &str = "rds-export-scope-granted-two";

/// The DB instance whose snapshot every export below reads.
const INSTANCE: &str = "rds-export-scope-instance";

/// The snapshot of [`INSTANCE`] that is the exports' `SourceArn`.
const SNAPSHOT: &str = "rds-export-scope-snapshot";

/// The export role's name.
const ROLE: &str = "rds-export-scope-role";

/// The trust policy of an export role: the document that lets Amazon RDS's export service
/// principal assume it.
const EXPORT_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"export.rds.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// How many times a wait looks again before it gives up. The transitions this control plane
/// owes are due on a sub-second clock, so this leaves generous room on a loaded machine while
/// never waiting on something that is not coming.
const POLL_LOOKS: usize = 600;

/// How long one look waits before the next. Inside the poll loop only: nothing here sleeps for
/// a state instead of looking for it.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// What one call answered.
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    /// Assert the call was served, and hand back its body.
    fn served(self, case: &str) -> String {
        assert_eq!(
            self.status, 200,
            "case {case:?}: the call must be served, got HTTP {} with {}",
            self.status, self.body
        );
        self.body
    }
}

/// One call of `method` to the service `signing_name` at `path`, with `body`.
fn dispatch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: String,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            // The signature is never checked: this router runs with authentication off. What
            // the scope carries is the Region and the service a handler reads.
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One awsQuery call to the service `signing_name`, as an SDK client sends one.
fn query(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> Answer {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    dispatch(
        router,
        runtime,
        signing_name,
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body,
    )
}

/// One awsQuery call to Amazon RDS.
fn rds(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, String)],
) -> Answer {
    query(router, runtime, "rds", "2014-10-31", action, params)
}

/// One awsQuery call to IAM.
fn iam(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, String)],
) -> Answer {
    query(router, runtime, "iam", "2010-05-08", action, params)
}

/// `[(name, value.to_string()), ..]` — the parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The `Message` of an awsQuery error answer, with the serializer's entity escaping undone, so
/// the sentence compares as the service worded it.
fn message_of(body: &str) -> String {
    elements(body, "Message")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no <Message> element in {body}"))
}

/// Look again until `probe` answers, so a wait is for the CONDITION rather than for a span.
fn poll_until(case: &str, mut probe: impl FnMut() -> Option<String>) -> String {
    for _ in 0..POLL_LOOKS {
        if let Some(answer) = probe() {
            return answer;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the state never arrived over {POLL_LOOKS} looks");
}

/// One export this suite starts: the destination it names and what that destination is to the
/// role's grant.
struct Row {
    /// What the row is about, quoted by every assertion of it.
    case: &'static str,
    /// The export task identifier the row uses, which is also its folder in the bucket.
    task: &'static str,
    /// The `S3BucketName` the row passes.
    bucket: &'static str,
    /// Whether the role's policy grants the export's calls on that bucket.
    granted: bool,
}

/// An export role's inline policy, as the user guide's export role carries it: the five S3
/// actions on the bucket and on the objects in it, and the two KMS actions on the key the
/// exported data is encrypted under.
fn export_policy(bucket: &str, key_arn: &str) -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": [
                    "s3:PutObject*",
                    "s3:ListBucket",
                    "s3:GetObject*",
                    "s3:DeleteObject*",
                    "s3:GetBucketLocation",
                ],
                "Resource": [
                    format!("arn:aws:s3:::{bucket}"),
                    format!("arn:aws:s3:::{bucket}/*"),
                ],
            },
            {
                "Effect": "Allow",
                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                "Resource": [key_arn],
            },
        ],
    })
    .to_string()
}

/// A role scoped to one bucket exports to that bucket and to no other, and each refusal is the
/// missing-permissions fault naming the export's first destination call and the bucket of the
/// request.
#[test]
fn an_export_role_scoped_to_one_bucket_is_refused_on_every_other() {
    std::thread::Builder::new()
        .name("rds-s3-export-scope".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            // `enable_all`, which is what the emulator's own boot path builds: a DB instance
            // create opens the instance's engine listener through the core, and binding a
            // socket needs the runtime's I/O driver.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");

            // ---- the destinations: every bucket this suite names EXISTS, so no row is about
            // a bucket the Region holds nothing under ----
            for bucket in [
                GRANTED_BUCKET,
                UNGRANTED_BUCKET,
                OTHER_UNGRANTED_BUCKET,
                PREFIXED_UNGRANTED_BUCKET,
            ] {
                dispatch(
                    &router,
                    &runtime,
                    "s3",
                    "PUT",
                    &format!("/{bucket}"),
                    &[],
                    format!(
                        "<CreateBucketConfiguration><LocationConstraint>{REGION}\
                         </LocationConstraint></CreateBucketConfiguration>"
                    ),
                )
                .served(&format!("create the bucket {bucket}"));
            }

            // ---- the key the exported data is encrypted under ----
            let key = dispatch(
                &router,
                &runtime,
                "kms",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", "TrentService.CreateKey"),
                ],
                serde_json::json!({
                    "KeySpec": "SYMMETRIC_DEFAULT",
                    "KeyUsage": "ENCRYPT_DECRYPT",
                })
                .to_string(),
            )
            .served("create the export's KMS key");
            let key: Value = serde_json::from_str(&key).expect("KMS answers JSON");
            let key_arn = key["KeyMetadata"]["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("KMS reports the ARN of the key it minted: {key}"))
                .to_string();

            // ---- the role, scoped to the granted bucket only ----
            let created = iam(
                &router,
                &runtime,
                "CreateRole",
                &params![
                    "RoleName" => ROLE,
                    "AssumeRolePolicyDocument" => EXPORT_TRUST,
                ],
            )
            .served("create the export role");
            let role_arn = element(&created, "Arn");
            iam(
                &router,
                &runtime,
                "PutRolePolicy",
                &params![
                    "RoleName" => ROLE,
                    "PolicyName" => "export-to-one-bucket",
                    "PolicyDocument" => export_policy(GRANTED_BUCKET, &key_arn),
                ],
            )
            .served("attach the export role's inline policy");

            // ---- the network the source instance's subnet group is over ----
            let vpc = query(
                &router,
                &runtime,
                "ec2",
                "2016-11-15",
                "CreateVpc",
                &params!["CidrBlock" => "10.43.0.0/16"],
            )
            .served("create the VPC");
            let vpc_id = element(&vpc, "vpcId");
            let mut subnets = Vec::new();
            for (index, zone) in ["us-west-2a", "us-west-2b"].iter().enumerate() {
                let subnet = query(
                    &router,
                    &runtime,
                    "ec2",
                    "2016-11-15",
                    "CreateSubnet",
                    &params![
                        "VpcId" => vpc_id,
                        "CidrBlock" => format!("10.43.{index}.0/24"),
                        "AvailabilityZone" => zone,
                    ],
                )
                .served("create a subnet");
                subnets.push(element(&subnet, "subnetId"));
            }
            rds(
                &router,
                &runtime,
                "CreateDBSubnetGroup",
                &params![
                    "DBSubnetGroupName" => "rds-export-scope-subnets",
                    "DBSubnetGroupDescription" => "the export scope suite's subnets",
                    "SubnetIds.SubnetIdentifier.1" => subnets[0],
                    "SubnetIds.SubnetIdentifier.2" => subnets[1],
                ],
            )
            .served("create the DB subnet group");

            // ---- the source: a DB instance and a snapshot of it ----
            rds(
                &router,
                &runtime,
                "CreateDBInstance",
                &params![
                    "DBInstanceIdentifier" => INSTANCE,
                    "Engine" => "mysql",
                    "DBInstanceClass" => "db.t3.micro",
                    "AllocatedStorage" => "20",
                    "BackupRetentionPeriod" => "0",
                    "MultiAZ" => "false",
                    "DBSubnetGroupName" => "rds-export-scope-subnets",
                    "MasterUsername" => "scopeadmin",
                    "MasterUserPassword" => "scope-Secret-99",
                ],
            )
            .served("create the source DB instance");
            poll_until("the source instance becomes available", || {
                let described = rds(
                    &router,
                    &runtime,
                    "DescribeDBInstances",
                    &params!["DBInstanceIdentifier" => INSTANCE],
                )
                .served("describe the source DB instance");
                (element(&described, "DBInstanceStatus") == "available").then_some(described)
            });
            rds(
                &router,
                &runtime,
                "CreateDBSnapshot",
                &params![
                    "DBSnapshotIdentifier" => SNAPSHOT,
                    "DBInstanceIdentifier" => INSTANCE,
                ],
            )
            .served("snapshot the source DB instance");
            let snapshot = poll_until("the source snapshot becomes available", || {
                let described = rds(
                    &router,
                    &runtime,
                    "DescribeDBSnapshots",
                    &params!["DBSnapshotIdentifier" => SNAPSHOT],
                )
                .served("describe the source DB snapshot");
                (element(&described, "Status") == "available").then_some(described)
            });
            let snapshot_arn = element(&snapshot, "DBSnapshotArn");

            // ---- one export per destination ----
            // The rows differ in the destination the request names, which is the one thing the
            // role's grant is matched against.
            let rows = [
                Row {
                    case: "a destination the role's grant says nothing about",
                    task: "scope-elsewhere",
                    bucket: UNGRANTED_BUCKET,
                    granted: false,
                },
                Row {
                    case: "a second destination outside the grant",
                    task: "scope-third-party",
                    bucket: OTHER_UNGRANTED_BUCKET,
                    granted: false,
                },
                Row {
                    case: "a destination whose name extends the granted bucket's",
                    task: "scope-prefixed",
                    bucket: PREFIXED_UNGRANTED_BUCKET,
                    granted: false,
                },
                Row {
                    case: "the destination the grant covers",
                    task: "scope-granted",
                    bucket: GRANTED_BUCKET,
                    granted: true,
                },
            ];
            for row in &rows {
                let case = row.case;
                let answered = rds(
                    &router,
                    &runtime,
                    "StartExportTask",
                    &params![
                        "ExportTaskIdentifier" => row.task,
                        "SourceArn" => snapshot_arn,
                        "S3BucketName" => row.bucket,
                        "IamRoleArn" => role_arn,
                        "KmsKeyId" => key_arn,
                    ],
                );
                if row.granted {
                    let started = answered.served(&format!("case {case:?}: start the export"));
                    assert!(
                        ["STARTING", "IN_PROGRESS", "COMPLETE"]
                            .contains(&element(&started, "Status").as_str()),
                        "case {case:?}: an accepted export reports a started status, got \
                         {started}"
                    );
                    // Read back through the operation that reports a task, independently of the
                    // answer the start call gave.
                    let described = rds(
                        &router,
                        &runtime,
                        "DescribeExportTasks",
                        &params!["ExportTaskIdentifier" => row.task],
                    )
                    .served(&format!("case {case:?}: describe the export"));
                    assert!(
                        ["STARTING", "IN_PROGRESS", "COMPLETE"]
                            .contains(&element(&described, "Status").as_str()),
                        "case {case:?}: the reported task carries a started status, got \
                         {described}"
                    );
                    assert_eq!(
                        element(&described, "S3Bucket"),
                        row.bucket,
                        "case {case:?}: the task names the destination it was started for, got \
                         {described}"
                    );
                    continue;
                }
                assert_eq!(
                    answered.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with {}",
                    answered.status, answered.body
                );
                let code = element(&answered.body, "Code");
                assert_eq!(
                    code, "IamRoleMissingPermissions",
                    "case {case:?}: expected IamRoleMissingPermissions, got {code:?} in {}",
                    answered.body
                );
                let expected = format!(
                    "The IAM role {role_arn} isn't authorized to call s3:GetBucketLocation on \
                     the S3 bucket {}.",
                    row.bucket
                );
                let message = message_of(&answered.body);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected the message {expected:?}, got {message:?}"
                );
                // A refused export records no task and leaves nothing in the destination.
                let described = rds(
                    &router,
                    &runtime,
                    "DescribeExportTasks",
                    &params!["ExportTaskIdentifier" => row.task],
                )
                .served(&format!("case {case:?}: describe the refused export"));
                assert_eq!(
                    opt_element(&described, "ExportTaskIdentifier"),
                    None,
                    "case {case:?}: a refused export records no task, got {described}"
                );
                let listed = dispatch(
                    &router,
                    &runtime,
                    "s3",
                    "GET",
                    &format!("/{}?list-type=2&prefix={}%2F", row.bucket, row.task),
                    &[],
                    String::new(),
                )
                .served(&format!("case {case:?}: list the destination's folder"));
                let keys = elements(&listed, "Key");
                assert!(
                    keys.is_empty(),
                    "case {case:?}: a refused export writes no object, got {keys:?}"
                );
            }
        })
        .expect("the sized thread starts")
        .join()
        .expect("the suite runs to its assertions");
}
