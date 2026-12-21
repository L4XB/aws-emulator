// SPDX-License-Identifier: CC0-1.0

//! A backup of a CloudFormation STACK is a COMPOSITE backup, and the template it captures is
//! restored by proposing it back to CloudFormation as a change set.
//!
//! The rule under test: **a backup of a protected resource that CONTAINS other resources is a
//! composite backup — the recovery point the job reports is the composite parent (`IsParent`
//! true) and the same job mints one NESTED recovery point per member of the composite in the
//! same vault, each carrying `ParentRecoveryPointArn` equal to the parent's ARN, the member's
//! own `ResourceType` and `CompositeMemberIdentifier`, and the member's own restore metadata
//! read from the service that owns the composite resource; a backup of a resource that
//! composes nothing mints exactly one point, which is nobody's parent.** For an application
//! stack the member is the stack's TEMPLATE, captured with the parameter values in force, and
//! the restore of that nested point is CloudFormation's own `CreateChangeSet` carrying both.
//!
//! Two crates have to agree for that to hold (AWS Backup takes the backup and performs the
//! restore, CloudFormation holds the stack, its template and the change set), so the suite
//! lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: how many parameters the stack carries
//! (none, one, several), whether one of them is masked by `NoEcho`, the Region deployed in,
//! and — for the contrast row — a protected resource that composes NOTHING. The restore rows
//! differ along the kind of change set the proposal is (one against the stack that was backed
//! up, one against a stack that does not exist yet) and along which required metadata key a
//! refused start leaves out.
//!
//! Every expected value is computed here from what the row declares, never read back out of
//! the answer being checked, except the identifiers AWS Backup and CloudFormation MINT.
//!
//! The CloudFormation awsQuery wire, the stack wait and the emulator are the ones the sibling
//! legal-hold suite builds ([`crate::cloudformation_provisions_backup_legal_holds`]), not
//! another copy.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_provisions_backup_legal_holds::{
    build_router, cloudformation, settled_stack, ACCOUNT, CREATE_COMPLETE,
};
use crate::query_wire::{blocks_of, element, elements, opt_element};

/// How long a wait for a condition may run before the suite calls it a failure. What is waited
/// for is the CONDITION — a recovery point out of `CREATING`, a restore job out of its
/// non-terminal statuses — and the deadline is only a safety net so a wait that will never be
/// satisfied still ends. It is far above every clock-owed span involved, so a loaded host
/// cannot decide the outcome, and nothing here is asserted about elapsed time.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// AWS Backup's `ResourceType` for an application stack, and the statuses a recovery point and
/// a restore job of this suite are waited out of.
const RESOURCE_TYPE_CLOUDFORMATION: &str = "CloudFormation";
const RECOVERY_POINT_COMPLETED: &str = "COMPLETED";
const RESTORE_JOB_COMPLETED: &str = "COMPLETED";

/// The role every backup and restore of this suite runs as.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// Call one AWS Backup operation over its restJson1 wire, signed for `region`: the method and
/// the URI its model binds the operation to.
async fn backup(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("backup.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{region}/backup/aws4_request, \
                 SignedHeaders=host, Signature=00"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// One stack row: the template it deploys, the parameters it is deployed with, and the
/// parameter document the backup of it must capture.
struct Row {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    vault: &'static str,
    /// The parameters the template DECLARES, as `(key, default, no_echo)`.
    declared: &'static [(&'static str, &'static str, bool)],
    /// The values the stack is created with, as `(key, value)`; a key the create does not
    /// state keeps the declaration's default.
    supplied: &'static [(&'static str, &'static str)],
}

/// The template a row deploys: its declared parameters, one resource CloudFormation serves
/// itself (so the stack needs no other service mounted), and an output per parameter.
fn template(declared: &[(&str, &str, bool)]) -> String {
    let parameters: serde_json::Map<String, Value> = declared
        .iter()
        .map(|(key, default, no_echo)| {
            (
                (*key).to_string(),
                json!({"Type": "String", "Default": default, "NoEcho": no_echo}),
            )
        })
        .collect();
    json!({
        "Parameters": Value::Object(parameters),
        "Resources": {
            "Marker": {"Type": "AWS::CloudFormation::WaitConditionHandle"}
        }
    })
    .to_string()
}

/// The `StackParameters` document a backup of the row's stack must capture: the value in force
/// for each declared key — the supplied one where the create stated it and the declaration's
/// default otherwise — with a `NoEcho` parameter MASKED exactly as CloudFormation masks it
/// wherever it echoes one back.
fn expected_parameters(row: &Row) -> Value {
    let values: serde_json::Map<String, Value> = row
        .declared
        .iter()
        .map(|(key, default, no_echo)| {
            let supplied = row
                .supplied
                .iter()
                .find(|(named, _)| named == key)
                .map(|(_, value)| *value)
                .unwrap_or(default);
            let reported = match no_echo {
                true => "****",
                false => supplied,
            };
            ((*key).to_string(), json!(reported))
        })
        .collect();
    Value::Object(values)
}

fn rows() -> Vec<Row> {
    vec![
        // One parameter, supplied by the create: the value in force is the supplied one.
        Row {
            case: "a stack with one supplied parameter",
            region: "us-east-1",
            stack_name: "composite-one-parameter",
            vault: "composite-one-parameter-vault",
            declared: &[("Flavour", "vanilla", false)],
            supplied: &[("Flavour", "original-flavour")],
        },
        // No parameters at all: the capture is the empty document rather than nothing.
        Row {
            case: "a stack with no parameters",
            region: "us-west-2",
            stack_name: "composite-no-parameters",
            vault: "composite-no-parameters-vault",
            declared: &[],
            supplied: &[],
        },
        // Several parameters, one of them left at its default and one masked by `NoEcho`.
        Row {
            case: "a stack with several parameters, one defaulted and one masked",
            region: "eu-west-1",
            stack_name: "composite-several-parameters",
            vault: "composite-several-parameters-vault",
            declared: &[
                ("Size", "small", false),
                ("Shape", "round", false),
                ("Secret", "unset", true),
            ],
            supplied: &[("Size", "large"), ("Secret", "s3cret")],
        },
    ]
}

/// The recovery points one vault holds, once the point `parent` names has settled out of
/// `CREATING` or [`TERMINAL_DEADLINE`] passes: looked at again until the CONDITION holds, so
/// no span of the host's clock decides the outcome.
async fn settled_points(
    router: &MultiServiceRouter,
    region: &str,
    vault: &str,
    parent: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, listed) = backup(
            router,
            region,
            "GET",
            &format!("/backup-vaults/{vault}/recovery-points"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "ListRecoveryPointsByBackupVault({vault}) must answer 200, got {status} with body \
             {listed}"
        );
        let points = listed
            .get("RecoveryPoints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let settled = points
            .iter()
            .find(|point| point.get("RecoveryPointArn").and_then(Value::as_str) == Some(parent))
            .and_then(|point| point.get("Status").and_then(Value::as_str))
            == Some(RECOVERY_POINT_COMPLETED);
        if settled || Instant::now() >= deadline {
            return points;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The restore job `id` names, once its status is terminal or [`TERMINAL_DEADLINE`] passes.
async fn settled_restore(router: &MultiServiceRouter, region: &str, id: &str) -> Value {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, job) = backup(router, region, "GET", &format!("/restore-jobs/{id}"), None).await;
        assert_eq!(
            status, 200,
            "DescribeRestoreJob({id}) must answer 200, got {status} with body {job}"
        );
        let reached = job.get("Status").and_then(Value::as_str).unwrap_or_default();
        if reached == RESTORE_JOB_COMPLETED || reached == "FAILED" || Instant::now() >= deadline {
            return job;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deploy the row's stack and answer the `StackId` CloudFormation minted for it.
async fn given_stack(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let body = template(row.declared);
    let mut members: Vec<(String, String)> = vec![
        ("StackName".to_string(), row.stack_name.to_string()),
        ("TemplateBody".to_string(), body),
    ];
    for (index, (key, value)) in row.supplied.iter().enumerate() {
        let position = index + 1;
        members.push((
            format!("Parameters.member.{position}.ParameterKey"),
            (*key).to_string(),
        ));
        members.push((
            format!("Parameters.member.{position}.ParameterValue"),
            (*value).to_string(),
        ));
    }
    let stated: Vec<(&str, &str)> = members
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let (status, created) = cloudformation(router, row.region, "CreateStack", &stated).await;
    assert_eq!(
        status, 200,
        "case {case:?}: setup CreateStack must answer 200, got {status} with body {created}"
    );
    let (reached, described) = settled_stack(router, row.region, row.stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: setup expects the stack deployed, got {described}"
    );
    element(&described, "StackId")
}

/// A backup of a stack mints the composite parent and the nested template point beside it, and
/// the nested point carries the parameters the stack was deployed with.
#[tokio::test]
async fn a_stack_backup_mints_a_nested_template_recovery_point() {
    for row in rows() {
        let case = row.case;
        let region = row.region;
        let router = build_router();
        let stack_id = given_stack(&router, &row).await;

        let (status, vault) = backup(
            &router,
            region,
            "PUT",
            &format!("/backup-vaults/{}", row.vault),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup CreateBackupVault must answer 200, got {status} with body \
             {vault}"
        );

        let (status, started) = backup(
            &router,
            region,
            "PUT",
            "/backup-jobs",
            Some(json!({
                "BackupVaultName": row.vault,
                "ResourceArn": stack_id,
                "IamRoleArn": role_arn(),
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartBackupJob 200, got {status} with body {started}"
        );
        assert_eq!(
            started.get("IsParent").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the backup of a stack to be a parent (composite) job, got \
             {started}"
        );
        let parent = started
            .get("RecoveryPointArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !parent.is_empty(),
            "case {case:?}: expected the job to report the recovery point it writes, got {started}"
        );

        let points = settled_points(&router, region, row.vault, &parent).await;
        let children: Vec<&Value> = points
            .iter()
            .filter(|point| {
                point
                    .get("ParentRecoveryPointArn")
                    .and_then(Value::as_str)
                    == Some(parent.as_str())
            })
            .collect();
        assert_eq!(
            children.len(),
            1,
            "case {case:?}: expected exactly one nested recovery point under {parent:?}, got \
             {points:?}"
        );
        let child = children[0];
        assert_eq!(
            child.get("ResourceType").and_then(Value::as_str),
            Some(RESOURCE_TYPE_CLOUDFORMATION),
            "case {case:?}: expected the nested point to be the stack's template, got {child:?}"
        );
        assert_eq!(
            child.get("IsParent").and_then(Value::as_bool),
            Some(false),
            "case {case:?}: expected the nested point to be nobody's parent, got {child:?}"
        );
        assert_eq!(
            child.get("CompositeMemberIdentifier").and_then(Value::as_str),
            Some(row.stack_name),
            "case {case:?}: expected the nested point to name the member it was taken of, got \
             {child:?}"
        );
        assert_eq!(
            child.get("ResourceArn").and_then(Value::as_str),
            Some(stack_id.as_str()),
            "case {case:?}: expected the nested point to protect the stack, got {child:?}"
        );
        let parent_point = points
            .iter()
            .find(|point| point.get("RecoveryPointArn").and_then(Value::as_str) == Some(&parent))
            .unwrap_or_else(|| panic!("case {case:?}: the parent point must be listed"));
        assert_eq!(
            parent_point.get("IsParent").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the job's own point to be the composite parent, got \
             {parent_point:?}"
        );

        let child_arn = child
            .get("RecoveryPointArn")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let (status, metadata) = backup(
            &router,
            region,
            "GET",
            &format!(
                "/backup-vaults/{}/recovery-points/{child_arn}/restore-metadata",
                row.vault
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRecoveryPointRestoreMetadata 200, got {status} with body \
             {metadata}"
        );
        let captured = metadata
            .get("RestoreMetadata")
            .and_then(|metadata| metadata.get("StackParameters"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let captured: Value = serde_json::from_str(captured).unwrap_or(Value::Null);
        assert_eq!(
            captured,
            expected_parameters(&row),
            "case {case:?}: expected the parameters the stack was deployed with, got {metadata}"
        );
    }
}

/// A backup of a resource that composes NOTHING mints exactly one recovery point, which is
/// nobody's parent: the contrast row of the rule above.
#[tokio::test]
async fn a_backup_of_a_resource_that_composes_nothing_mints_no_nested_point() {
    let region = "us-east-1";
    let vault = "composes-nothing-vault";
    let router = build_router();
    let (status, created) = backup(
        &router,
        region,
        "PUT",
        &format!("/backup-vaults/{vault}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup CreateBackupVault must answer 200, got {status} with body {created}"
    );
    // An Amazon EBS volume: a protected resource of a type that contains nothing.
    let resource = format!("arn:aws:ec2:{region}:{ACCOUNT}:volume/vol-0123456789abcdef0");
    let (status, started) = backup(
        &router,
        region,
        "PUT",
        "/backup-jobs",
        Some(json!({
            "BackupVaultName": vault,
            "ResourceArn": resource,
            "IamRoleArn": role_arn(),
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected StartBackupJob 200, got {status} with body {started}"
    );
    assert_eq!(
        started.get("IsParent").and_then(Value::as_bool),
        Some(false),
        "expected the backup of a resource that composes nothing to be no parent job, got \
         {started}"
    );
    let parent = started
        .get("RecoveryPointArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let points = settled_points(&router, region, vault, &parent).await;
    assert_eq!(
        points.len(),
        1,
        "expected the one point the backup wrote and no nested one, got {points:?}"
    );
    assert_eq!(
        points[0].get("ParentRecoveryPointArn"),
        None,
        "expected a point that is no member of a composite, got {:?}",
        points[0]
    );
}

/// One restore row: which stack the captured template is proposed against, and whether that
/// stack already exists — the two kinds of change set a proposal can be.
struct RestoreRow {
    case: &'static str,
    /// Whether the change set is proposed against the stack that was backed up (an UPDATE) or
    /// against a stack that does not exist yet (a CREATE).
    onto_the_backed_up_stack: bool,
    change_set: &'static str,
    description: &'static str,
}

/// The restore of a nested template point proposes the captured template back to
/// CloudFormation as a change set carrying the description the restore asked for and the
/// parameters the backup captured — and a start that names neither the stack nor the change
/// set is refused with nothing stored.
#[tokio::test]
async fn restoring_a_template_point_proposes_a_change_set() {
    let restores = [
        RestoreRow {
            case: "a change set against the stack that was backed up",
            onto_the_backed_up_stack: true,
            change_set: "restored-in-place",
            description: "restored by the backup of the same stack",
        },
        RestoreRow {
            case: "a change set that would create a stack of its own",
            onto_the_backed_up_stack: false,
            change_set: "restored-elsewhere",
            description: "restored into a stack of its own",
        },
    ];
    let row = &rows()[0];
    let region = row.region;
    for restore in restores {
        let case = restore.case;
        let router = build_router();
        let stack_id = given_stack(&router, row).await;
        let (status, created) = backup(
            &router,
            region,
            "PUT",
            &format!("/backup-vaults/{}", row.vault),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: setup CreateBackupVault must answer 200, got {status} with body \
             {created}"
        );
        let (_, started) = backup(
            &router,
            region,
            "PUT",
            "/backup-jobs",
            Some(json!({
                "BackupVaultName": row.vault,
                "ResourceArn": stack_id,
                "IamRoleArn": role_arn(),
            })),
        )
        .await;
        let parent = started
            .get("RecoveryPointArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let points = settled_points(&router, region, row.vault, &parent).await;
        let child = points
            .iter()
            .find(|point| {
                point
                    .get("ParentRecoveryPointArn")
                    .and_then(Value::as_str)
                    == Some(parent.as_str())
            })
            .unwrap_or_else(|| panic!("case {case:?}: the nested template point must be listed"));
        let child_arn = child
            .get("RecoveryPointArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, read) = backup(
            &router,
            region,
            "GET",
            &format!(
                "/backup-vaults/{}/recovery-points/{child_arn}/restore-metadata",
                row.vault
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the point's restore metadata, got {status} with body {read}"
        );
        let mut metadata: serde_json::Map<String, Value> = read
            .get("RestoreMetadata")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();

        // Neither the stack a captured template is proposed against nor the name of the change
        // set is part of the backed-up resource, so the point reports neither and a start
        // carrying neither is refused with nothing stored. The required-key check words each
        // refusal as the key it left out, lower-cased, inside its one fixed sentence.
        for (left_out, sentence) in [
            (
                "ChangeSetName",
                "Invalid restore metadata. Required metadata key(s) 'changesetname' are missing.",
            ),
            (
                "StackName",
                "Invalid restore metadata. Required metadata key(s) 'stackname' are missing.",
            ),
        ] {
            let mut partial = metadata.clone();
            for (key, value) in [
                ("ChangeSetName", restore.change_set),
                ("StackName", row.stack_name),
            ] {
                if key != left_out {
                    partial.insert(key.to_string(), json!(value));
                }
            }
            let (status, refused) = backup(
                &router,
                region,
                "PUT",
                "/restore-jobs",
                Some(json!({
                    "RecoveryPointArn": child_arn,
                    "Metadata": Value::Object(partial),
                    "IamRoleArn": role_arn(),
                })),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected a start without {left_out} to be refused, got {status} \
                 with body {refused}"
            );
            assert_eq!(
                refused.get("__type").and_then(Value::as_str),
                Some("InvalidParameterValueException"),
                "case {case:?}: expected the parameter-value refusal for a missing {left_out}, \
                 got {refused}"
            );
            assert!(
                refused
                    .get("Message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| message == sentence),
                "case {case:?}: expected the refusal for a missing {left_out} to state \
                 {sentence:?}, got {refused}"
            );
        }

        let onto = match restore.onto_the_backed_up_stack {
            true => row.stack_name.to_string(),
            false => format!("{}-restored", row.stack_name),
        };
        metadata.insert("StackName".to_string(), json!(onto));
        metadata.insert("ChangeSetName".to_string(), json!(restore.change_set));
        metadata.insert(
            "ChangeSetDescription".to_string(),
            json!(restore.description),
        );
        let (status, accepted) = backup(
            &router,
            region,
            "PUT",
            "/restore-jobs",
            Some(json!({
                "RecoveryPointArn": child_arn,
                "Metadata": Value::Object(metadata),
                "IamRoleArn": role_arn(),
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartRestoreJob 200, got {status} with body {accepted}"
        );
        let restore_job_id = accepted
            .get("RestoreJobId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let job = settled_restore(&router, region, &restore_job_id).await;
        assert_eq!(
            job.get("Status").and_then(Value::as_str),
            Some(RESTORE_JOB_COMPLETED),
            "case {case:?}: expected the restore to complete, got {job}"
        );
        let created_arn = job
            .get("CreatedResourceArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            !created_arn.is_empty(),
            "case {case:?}: expected the restore to report what it created, got {job}"
        );

        // The change set CloudFormation itself holds: its description is the one the restore
        // asked for, and its parameters are the ones the backup captured.
        let (status, described) = cloudformation(
            &router,
            region,
            "DescribeChangeSet",
            &[
                ("ChangeSetName", restore.change_set),
                ("StackName", &onto),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeChangeSet 200, got {status} with body {described}"
        );
        assert_eq!(
            opt_element(&described, "Description").as_deref(),
            Some(restore.description),
            "case {case:?}: expected the change set to carry the description the restore asked \
             for, got {described}"
        );
        let proposed: BTreeMap<String, String> = blocks_of(&described, "Parameters")
            .into_iter()
            .flat_map(|block| {
                elements(block, "ParameterKey")
                    .into_iter()
                    .zip(elements(block, "ParameterValue"))
            })
            .collect();
        let expected: BTreeMap<String, String> = expected_parameters(row)
            .as_object()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|(key, value)| {
                (
                    key,
                    value.as_str().map(ToString::to_string).unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            proposed, expected,
            "case {case:?}: expected the change set to propose the captured parameters, got \
             {described}"
        );
        assert_eq!(
            opt_element(&described, "ChangeSetId").as_deref(),
            Some(created_arn.as_str()),
            "case {case:?}: expected the restore to report the change set it created, got \
             {described}"
        );
    }
}
