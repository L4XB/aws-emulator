// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the AWS Backup vault-protection, audit-reporting,
//! restore-testing and tiering resource types really creates them in AWS Backup, and the
//! handles the stack hands back are the ones that service answers to.
//!
//! The rule under test: **a resource type AWS publishes for a service this emulator ships is
//! admitted by the template's type registry and created, when a stack declares it, in the
//! service that OWNS it, through that service's own public API, under the identifier that
//! type's published return values define — so the handle a stack's output carries is one
//! `backup describe-backup-vault`, `backup describe-report-plan`,
//! `backup get-restore-testing-plan`, `backup get-restore-testing-selection` and
//! `backup get-tiering-configuration` resolve to the resource the template declared, and a
//! declaration that service REFUSES fails its resource and rolls the stack back with that
//! service's own sentence.** Two crates have to agree for that to hold (CloudFormation makes
//! the call, AWS Backup serves it), so the suite lives here rather than in either crate.
//!
//! The rows differ along what the rule generalises over: which of the five types the template
//! declares, whether the resource is NAMED or left for CloudFormation to generate a name,
//! which optional members the declaration states (a tag set in either spelling, a notification
//! configuration the create has no member for, a schedule timezone, a start window, resource
//! conditions against a wildcard ARN list, more than one tiering selection), the Region
//! deployed in, both template spellings, which intrinsic an output reads a resource with
//! (`Ref`, `Fn::GetAtt`), and — for the refusals — which of AWS Backup's own validations the
//! declaration breaks.
//!
//! Every expected value is computed here from what the row declares, never read back out of
//! the answer being checked, except the ARN AWS Backup MINTS a uniquifier into (a report
//! plan's and a restore testing plan's) and the GENERATED name of the row that declares none,
//! which are checked for their FORM and then against what that service resolves.
//!
//! The awsQuery form encoder and the XML readers are the test crate's own
//! ([`crate::query_wire`]), not another copy.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cfn_pipes_pipe_stabilisation_failure_class::CREATE_FAILED;
use crate::query_wire::{
    elements, form_encode, members_of, opt_element, outputs_of, physical_ids_of,
};

/// How long a wait for a stack to reach a TERMINAL status may run before the suite calls it a
/// failure. What is waited for is the CONDITION — the stack out of its `_IN_PROGRESS`
/// statuses — and the deadline is only a safety net so a wait that will never be satisfied
/// still ends. It is far above every clock-owed span involved, so a loaded host cannot decide
/// the outcome, and nothing here is asserted about elapsed time.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The two terminal stack statuses the rows below expect.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The `VaultType` AWS Backup reports for a vault this resource type declares, and the state
/// such a vault serves in once that service has finished creating it (its own `VaultType` and
/// `VaultState` enumerations).
const LOGICALLY_AIR_GAPPED: &str = "LOGICALLY_AIR_GAPPED_BACKUP_VAULT";
const VAULT_AVAILABLE: &str = "AVAILABLE";

/// The status a report plan that has finished deploying rests in (`ReportPlan`'s own
/// `DeploymentStatus`).
const DEPLOYMENT_COMPLETED: &str = "COMPLETED";

/// The IAM role every restore testing selection names. A literal ARN: the role itself is no
/// part of what this suite is about, and AWS Backup takes the ARN the declaration states.
const BACKUP_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSBackupDefaultServiceRole";

/// The topic the one row that declares a notification configuration publishes to, stated as
/// the literal ARN the declaration carries.
const SNS_TOPIC_ARN: &str = "arn:aws:sns:us-west-2:000000000000:backup-vault-events";

/// The sentence AWS Backup words for a logically air-gapped vault whose retention window is
/// not a span inside the one its lock admits — the minimum below the floor, the maximum above
/// the ceiling, or the maximum below the minimum. Fixed text naming the two limits of that span
/// and the ordering its ends must keep, and nothing of the request: neither the member that
/// broke it nor the day count submitted.
const RETENTION_WINDOW_MESSAGE: &str =
    "LogicallyAirGappedBackup vault Lock configuration retention days must be between 7 and \
     36,500, and minimum must be less than or equal to maximum.";

/// The sentence it words for a tiering configuration whose selections name a resource type
/// tiering does not support: fixed text naming neither the type submitted nor the
/// configuration.
const UNSUPPORTED_TIERING_TYPE_MESSAGE: &str = "Tiering configuration is only supported for S3";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other
/// suite here; the in-process callback CloudFormation makes signs its request either way (the
/// credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from. The signature is never
/// checked: this router runs with request authentication off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Read one AWS Backup resource over its restJson1 wire, signed for `region`: the `GET` and
/// the URI its model binds the read to.
async fn backup_get(router: &MultiServiceRouter, region: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("backup.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("backup", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The ARN of an AWS Backup resource in `region`: the same total function of the Region and
/// the resource path both services compute it from.
fn backup_arn(region: &str, resource: &str) -> String {
    format!("arn:aws:backup:{region}:{ACCOUNT}:{resource}")
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks({stack_name}) must answer 200, got {status} with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one deployed row leaves behind: the stack's outputs and the physical id the stack
/// published for each logical resource.
struct Deployed {
    outputs: BTreeMap<String, String>,
    physical_ids: BTreeMap<String, String>,
}

/// The `(logical id, reason)` of every resource whose create the stack recorded as FAILED, so
/// an assertion about a stack that did not reach the status it was expected to names WHY.
async fn failure_reasons(
    router: &MultiServiceRouter,
    region: &str,
    stack_name: &str,
) -> Vec<(String, String)> {
    let (_, events) = cloudformation(
        router,
        region,
        "DescribeStackEvents",
        &[("StackName", stack_name)],
    )
    .await;
    members_of(&events)
        .into_iter()
        .filter(|event| {
            elements(event, "ResourceStatus").first().map(String::as_str) == Some(CREATE_FAILED)
        })
        .map(|event| {
            (
                elements(event, "LogicalResourceId")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
                elements(event, "ResourceStatusReason")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
            )
        })
        .collect()
}

/// Deploy one row's template and assert the stack reached `CREATE_COMPLETE`, answering what it
/// published for the resources it created.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack_name: &str,
    template: &str,
) -> Deployed {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (reached, described) = settled_stack(router, region, stack_name).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, the failures it recorded \
         were {:?} and it reported {described}",
        failure_reasons(router, region, stack_name).await
    );
    let (status, resources) = cloudformation(
        router,
        region,
        "DescribeStackResources",
        &[("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with body \
         {resources}"
    );
    Deployed {
        outputs: outputs_of(&described),
        physical_ids: physical_ids_of(&resources),
    }
}

impl Deployed {
    /// The physical id the stack published for one logical resource.
    fn physical(&self, case: &str, logical_id: &str) -> String {
        self.physical_ids
            .get(logical_id)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no physical id for {logical_id:?}"))
    }

    /// One output the stack published.
    fn output(&self, case: &str, key: &str) -> String {
        self.outputs
            .get(key)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no output {key:?} in {:?}", self.outputs))
    }
}

/// The tags AWS Backup holds on one resource, read by the ARN its tagging calls address it by.
async fn held_tags(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (status, answered) = backup_get(router, region, &format!("/tags/{arn}")).await;
    assert_eq!(
        status, 200,
        "ListTags({arn}) must answer 200, got {status} with body {answered}"
    );
    answered
        .get("Tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `name` is inside the name form AWS Backup publishes for a vault
/// (`^[a-zA-Z0-9\-\_]{2,50}$`): 2 to 50 letters, digits, hyphens and underscores.
fn is_vault_name(name: &str) -> bool {
    (2..=50).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// One LOGICALLY AIR-GAPPED vault row: a template, and what AWS Backup must then hold.
struct VaultRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    /// The name the template gives the vault — `None` for a template that names none, whose
    /// vault carries the name CloudFormation generated.
    declared_name: Option<&'static str>,
    min_retention_days: i64,
    max_retention_days: i64,
    /// The tags the declaration asks the vault to carry, beside the ones CloudFormation
    /// propagates to every resource it creates.
    declared_tags: &'static [(&'static str, &'static str)],
    /// The topic the declaration's notification configuration publishes to, where it states
    /// one — a configuration `CreateLogicallyAirGappedBackupVault` has no member for.
    notifications_topic: Option<&'static str>,
}

fn vault_rows() -> Vec<VaultRow> {
    vec![
        VaultRow {
            case: "a named vault with the type's own tag map, in JSON",
            region: "us-west-2",
            stack_name: "airgap-vault-named",
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Description": "a logically air-gapped backup vault",
                    "Resources": {
                        "Vault": {
                            "Type": "AWS::Backup::LogicallyAirGappedBackupVault",
                            "Properties": {
                                "BackupVaultName": "airgap-vault-one",
                                "MinRetentionDays": 7,
                                "MaxRetentionDays": 365,
                                "BackupVaultTags": {"Owner": "platform"}
                            }
                        }
                    },
                    "Outputs": {
                        "VaultRef": {"Value": {"Ref": "Vault"}},
                        "VaultArn": {"Value": {"Fn::GetAtt": ["Vault", "BackupVaultArn"]}},
                        "VaultState": {"Value": {"Fn::GetAtt": ["Vault", "VaultState"]}},
                        "VaultType": {"Value": {"Fn::GetAtt": ["Vault", "VaultType"]}},
                        "VaultKey": {"Value": {"Fn::GetAtt": ["Vault", "EncryptionKeyArn"]}}
                    }
                })
                .to_string()
            },
            declared_name: Some("airgap-vault-one"),
            min_retention_days: 7,
            max_retention_days: 365,
            declared_tags: &[("Owner", "platform")],
            notifications_topic: None,
        },
        VaultRow {
            case: "a vault with the notification configuration the create has no member for, \
                   in YAML",
            region: "us-west-2",
            stack_name: "airgap-vault-notified",
            template: || {
                [
                    "Resources:",
                    "  Vault:",
                    "    Type: AWS::Backup::LogicallyAirGappedBackupVault",
                    "    Properties:",
                    "      BackupVaultName: airgap_vault_two",
                    "      MinRetentionDays: 30",
                    "      MaxRetentionDays: 2555",
                    "      Notifications:",
                    &format!("        SNSTopicArn: {SNS_TOPIC_ARN}"),
                    "        BackupVaultEvents:",
                    "          - BACKUP_JOB_COMPLETED",
                    "          - RESTORE_JOB_COMPLETED",
                    "Outputs:",
                    "  VaultRef:",
                    "    Value: !Ref Vault",
                    "  VaultArn:",
                    "    Value: !GetAtt Vault.BackupVaultArn",
                    "  VaultState:",
                    "    Value: !GetAtt Vault.VaultState",
                    "  VaultType:",
                    "    Value: !GetAtt Vault.VaultType",
                    "  VaultKey:",
                    "    Value: !GetAtt Vault.EncryptionKeyArn",
                ]
                .join("\n")
            },
            declared_name: Some("airgap_vault_two"),
            min_retention_days: 30,
            max_retention_days: 2555,
            declared_tags: &[],
            notifications_topic: Some(SNS_TOPIC_ARN),
        },
        VaultRow {
            case: "a vault CloudFormation names, at the ceiling of the retention window, in \
                   another Region",
            region: "eu-west-1",
            stack_name: "airgap-vault-generated",
            template: || {
                json!({
                    "Resources": {
                        "Vault": {
                            "Type": "AWS::Backup::LogicallyAirGappedBackupVault",
                            "Properties": {
                                "MinRetentionDays": 14,
                                "MaxRetentionDays": 36500
                            }
                        }
                    },
                    "Outputs": {
                        "VaultRef": {"Value": {"Ref": "Vault"}},
                        "VaultArn": {"Value": {"Fn::GetAtt": ["Vault", "BackupVaultArn"]}},
                        "VaultState": {"Value": {"Fn::GetAtt": ["Vault", "VaultState"]}},
                        "VaultType": {"Value": {"Fn::GetAtt": ["Vault", "VaultType"]}},
                        "VaultKey": {"Value": {"Fn::GetAtt": ["Vault", "EncryptionKeyArn"]}}
                    }
                })
                .to_string()
            },
            declared_name: None,
            min_retention_days: 14,
            max_retention_days: 36500,
            declared_tags: &[],
            notifications_topic: None,
        },
    ]
}

/// A declared `AWS::Backup::LogicallyAirGappedBackupVault` is a vault AWS Backup holds, under
/// the name the stack published, with the retention window and the configurations the
/// declaration asked for — and the stack publishes the values only that service can report.
#[tokio::test]
async fn a_declared_logically_air_gapped_vault_is_created_in_aws_backup() {
    let router = build_router();
    for row in vault_rows() {
        let case = row.case;
        let region = row.region;
        let deployed =
            deployed(&router, case, region, row.stack_name, &(row.template)()).await;

        // "Ref returns the backup vault name": the vault's physical id is the name the
        // template asked for, or the one CloudFormation generated for a template that named
        // none — which has to be a name AWS Backup accepts, or the vault could not have been
        // created there at all.
        let name = deployed.physical(case, "Vault");
        if let Some(declared) = row.declared_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the vault's physical id to be the declared name \
                 {declared:?}, got {name:?}"
            );
        }
        assert!(
            is_vault_name(&name),
            "case {case:?}: expected a vault name inside the published name form, got {name:?}"
        );
        assert_eq!(
            deployed.output(case, "VaultRef"),
            name,
            "case {case:?}: expected the Ref output to be the vault name {name:?}"
        );
        let expected_arn = backup_arn(region, &format!("backup-vault:{name}"));
        assert_eq!(
            deployed.output(case, "VaultArn"),
            expected_arn,
            "case {case:?}: expected the vault ARN {expected_arn:?}"
        );
        // The state and the key are values only AWS Backup can report, so the stack publishes
        // what that service answered once the vault was up rather than the transient state its
        // create answered or a stand-in for a key nothing had resolved.
        assert_eq!(
            deployed.output(case, "VaultState"),
            VAULT_AVAILABLE,
            "case {case:?}: expected the vault to be published {VAULT_AVAILABLE}"
        );
        assert_eq!(
            deployed.output(case, "VaultType"),
            LOGICALLY_AIR_GAPPED,
            "case {case:?}: expected the vault type {LOGICALLY_AIR_GAPPED}"
        );
        let key = deployed.output(case, "VaultKey");
        assert!(
            key.starts_with(&format!("arn:aws:kms:{region}:")),
            "case {case:?}: expected the key AWS Backup resolved for the vault, got {key:?}"
        );

        // ...and AWS Backup itself resolves that name to the vault the template declared.
        let (status, answered) =
            backup_get(&router, region, &format!("/backup-vaults/{name}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeBackupVault on the name the stack \
             published, got {status} with body {answered}"
        );
        for (member, expected) in [
            ("BackupVaultName", Value::String(name.clone())),
            ("BackupVaultArn", Value::String(expected_arn.clone())),
            ("VaultType", Value::String(LOGICALLY_AIR_GAPPED.to_string())),
            ("VaultState", Value::String(VAULT_AVAILABLE.to_string())),
            ("MinRetentionDays", json!(row.min_retention_days)),
            ("MaxRetentionDays", json!(row.max_retention_days)),
            ("Locked", json!(true)),
        ] {
            assert_eq!(
                answered.get(member),
                Some(&expected),
                "case {case:?}: expected the read to report {member} as {expected}, got \
                 {answered}"
            );
        }

        // The declaration's own tags are on the vault beside the three CloudFormation records
        // on every resource it provisions.
        let held = held_tags(&router, region, &expected_arn).await;
        for (key, value) in row.declared_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}={value:?} on the vault, got \
                 {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:logical-id").map(String::as_str),
            Some("Vault"),
            "case {case:?}: expected CloudFormation's own logical-id tag on the vault, got \
             {held:?}"
        );

        // A declared notification configuration is no member of the create at all: it is the
        // call a client makes next on the vault just created, so a vault declared with one is
        // deployed with it.
        let (status, notifications) = backup_get(
            &router,
            region,
            &format!("/backup-vaults/{name}/notification-configuration"),
        )
        .await;
        match row.notifications_topic {
            Some(topic) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the declared notifications to be readable, got \
                     {status} with body {notifications}"
                );
                assert_eq!(
                    notifications.get("SNSTopicArn").and_then(Value::as_str),
                    Some(topic),
                    "case {case:?}: expected the declared topic {topic:?}, got {notifications}"
                );
                assert_eq!(
                    notifications.get("BackupVaultEvents"),
                    Some(&json!(["BACKUP_JOB_COMPLETED", "RESTORE_JOB_COMPLETED"])),
                    "case {case:?}: expected the declared events, got {notifications}"
                );
            }
            None => assert_ne!(
                status, 200,
                "case {case:?}: expected no notification configuration on a vault declared \
                 without one, the read answered {notifications}"
            ),
        }

        // Deleting the stack deletes the vault there.
        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, gone) =
            backup_get(&router, region, &format!("/backup-vaults/{name}")).await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected no backup vault named {name:?} once the stack deleted it, \
             the read answered {status} with body {gone}"
        );
    }
}

/// One REPORT PLAN row.
struct ReportPlanRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    plan_name: &'static str,
    description: Option<&'static str>,
    report_template: &'static str,
    bucket: &'static str,
    declared_tags: &'static [(&'static str, &'static str)],
}

fn report_plan_rows() -> Vec<ReportPlanRow> {
    vec![
        ReportPlanRow {
            case: "a report plan with a description, a prefix, two formats and the type's tag \
                   list, in JSON",
            region: "us-east-1",
            stack_name: "report-plan-full",
            template: || {
                json!({
                    "Resources": {
                        "Plan": {
                            "Type": "AWS::Backup::ReportPlan",
                            "Properties": {
                                "ReportPlanName": "refarch_report_plan",
                                "ReportPlanDescription": "every backup job of the account",
                                "ReportDeliveryChannel": {
                                    "S3BucketName": "refarch-bkp-reports",
                                    "S3KeyPrefix": "audit",
                                    "Formats": ["CSV", "JSON"]
                                },
                                "ReportSetting": {
                                    "ReportTemplate": "BACKUP_JOB_REPORT",
                                    "Regions": ["us-east-1"]
                                },
                                "ReportPlanTags": [{"Key": "Owner", "Value": "platform"}]
                            }
                        }
                    },
                    "Outputs": {
                        "PlanRef": {"Value": {"Ref": "Plan"}},
                        "PlanArn": {"Value": {"Fn::GetAtt": ["Plan", "ReportPlanArn"]}}
                    }
                })
                .to_string()
            },
            plan_name: "refarch_report_plan",
            description: Some("every backup job of the account"),
            report_template: "BACKUP_JOB_REPORT",
            bucket: "refarch-bkp-reports",
            declared_tags: &[("Owner", "platform")],
        },
        ReportPlanRow {
            case: "a report plan with the two required members alone, in YAML, in another \
                   Region",
            region: "ap-southeast-2",
            stack_name: "report-plan-minimal",
            template: || {
                [
                    "Resources:",
                    "  Plan:",
                    "    Type: AWS::Backup::ReportPlan",
                    "    Properties:",
                    "      ReportPlanName: minimal_report_plan",
                    "      ReportDeliveryChannel:",
                    "        S3BucketName: minimal-bkp-reports",
                    "      ReportSetting:",
                    "        ReportTemplate: RESTORE_JOB_REPORT",
                    "Outputs:",
                    "  PlanRef:",
                    "    Value: !Ref Plan",
                    "  PlanArn:",
                    "    Value: !GetAtt Plan.ReportPlanArn",
                ]
                .join("\n")
            },
            plan_name: "minimal_report_plan",
            description: None,
            report_template: "RESTORE_JOB_REPORT",
            bucket: "minimal-bkp-reports",
            declared_tags: &[],
        },
    ]
}

/// A declared `AWS::Backup::ReportPlan` is a plan Backup Audit Manager holds, under the name
/// the declaration states, and the stack publishes the ARN that service MINTED for it — which
/// is what the type's `Ref` returns.
#[tokio::test]
async fn a_declared_report_plan_is_created_in_backup_audit_manager() {
    let router = build_router();
    for row in report_plan_rows() {
        let case = row.case;
        let region = row.region;
        let deployed =
            deployed(&router, case, region, row.stack_name, &(row.template)()).await;

        // "Ref returns the report plan ARN": the plan's physical id is the ARN AWS Backup
        // minted, which carries a uniquifier after the name the declaration states.
        let arn = deployed.physical(case, "Plan");
        let prefix = backup_arn(region, &format!("report-plan:{}-", row.plan_name));
        assert!(
            arn.starts_with(&prefix),
            "case {case:?}: expected the minted plan ARN to open with {prefix:?}, got {arn:?}"
        );
        for key in ["PlanRef", "PlanArn"] {
            assert_eq!(
                deployed.output(case, key),
                arn,
                "case {case:?}: expected output {key:?} to be the minted plan ARN {arn:?}"
            );
        }

        // ...and AWS Backup itself resolves the plan's NAME to the plan the stack created,
        // under that same ARN.
        let (status, answered) = backup_get(
            &router,
            region,
            &format!("/audit/report-plans/{}", row.plan_name),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeReportPlan on the declared name, got \
             {status} with body {answered}"
        );
        let plan = answered
            .get("ReportPlan")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            plan.get("ReportPlanArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: expected the read to report the ARN the stack published, got {plan}"
        );
        assert_eq!(
            plan.get("ReportPlanName").and_then(Value::as_str),
            Some(row.plan_name),
            "case {case:?}: expected the declared plan name, got {plan}"
        );
        // A report plan's create leaves it `CREATE_IN_PROGRESS`, in which no report job of it
        // would run, so a stack that reports the resource created has waited for the plan to
        // finish deploying.
        assert_eq!(
            plan.get("DeploymentStatus").and_then(Value::as_str),
            Some(DEPLOYMENT_COMPLETED),
            "case {case:?}: expected the plan to be deployed, got {plan}"
        );
        assert_eq!(
            plan.get("ReportPlanDescription").and_then(Value::as_str),
            row.description,
            "case {case:?}: expected the declared description, got {plan}"
        );
        assert_eq!(
            plan.pointer("/ReportSetting/ReportTemplate")
                .and_then(Value::as_str),
            Some(row.report_template),
            "case {case:?}: expected the declared report template, got {plan}"
        );
        assert_eq!(
            plan.pointer("/ReportDeliveryChannel/S3BucketName")
                .and_then(Value::as_str),
            Some(row.bucket),
            "case {case:?}: expected the declared delivery bucket, got {plan}"
        );

        // The type's own tag LIST reaches that service as the tag map its create takes, beside
        // the ones CloudFormation records on every resource it provisions.
        let held = held_tags(&router, region, &arn).await;
        for (key, value) in row.declared_tags {
            assert_eq!(
                held.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}={value:?} on the plan, got \
                 {held:?}"
            );
        }
        assert_eq!(
            held.get("aws:cloudformation:logical-id").map(String::as_str),
            Some("Plan"),
            "case {case:?}: expected CloudFormation's own logical-id tag on the plan, got \
             {held:?}"
        );

        // Deleting the stack deletes the plan there, by the name it was created under.
        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, gone) = backup_get(
            &router,
            region,
            &format!("/audit/report-plans/{}", row.plan_name),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected no report plan named {:?} once the stack deleted it, the \
             read answered {status} with body {gone}",
            row.plan_name
        );
    }
}

/// One RESTORE TESTING row: a plan and one selection of it.
struct RestoreTestingRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    plan_name: &'static str,
    schedule: &'static str,
    timezone: Option<&'static str>,
    start_window_hours: i64,
    selection_name: &'static str,
    protected_resource_type: &'static str,
    validation_window_hours: i64,
}

fn restore_testing_rows() -> Vec<RestoreTestingRow> {
    vec![
        RestoreTestingRow {
            case: "a plan with a timezone and a start window, and a wildcard selection, in JSON",
            region: "us-west-2",
            stack_name: "restore-testing-wildcard",
            template: || {
                json!({
                    "Resources": {
                        "TestPlan": {
                            "Type": "AWS::Backup::RestoreTestingPlan",
                            "Properties": {
                                "RestoreTestingPlanName": "refarch_restore_plan",
                                "ScheduleExpression": "cron(0 5 ? * * *)",
                                "ScheduleExpressionTimezone": "Etc/UTC",
                                "StartWindowHours": 2,
                                "RecoveryPointSelection": {
                                    "Algorithm": "LATEST_WITHIN_WINDOW",
                                    "IncludeVaults": ["*"],
                                    "RecoveryPointTypes": ["SNAPSHOT"],
                                    "SelectionWindowDays": 30
                                },
                                "Tags": [{"Key": "Owner", "Value": "platform"}]
                            }
                        },
                        "TestSelection": {
                            "Type": "AWS::Backup::RestoreTestingSelection",
                            "Properties": {
                                "RestoreTestingPlanName": {"Ref": "TestPlan"},
                                "RestoreTestingSelectionName": "refarch_selection",
                                "ProtectedResourceType": "EBS",
                                "IamRoleArn": BACKUP_ROLE_ARN,
                                "ProtectedResourceArns": ["*"],
                                "ValidationWindowHours": 24
                            }
                        }
                    },
                    "Outputs": {
                        "PlanRef": {"Value": {"Ref": "TestPlan"}},
                        "PlanArn": {
                            "Value": {"Fn::GetAtt": ["TestPlan", "RestoreTestingPlanArn"]}
                        },
                        "SelectionRef": {"Value": {"Ref": "TestSelection"}}
                    }
                })
                .to_string()
            },
            plan_name: "refarch_restore_plan",
            schedule: "cron(0 5 ? * * *)",
            timezone: Some("Etc/UTC"),
            start_window_hours: 2,
            selection_name: "refarch_selection",
            protected_resource_type: "EBS",
            validation_window_hours: 24,
        },
        RestoreTestingRow {
            case: "a plan with the required members alone, and a selection filtered by \
                   resource conditions, in YAML",
            region: "eu-central-1",
            stack_name: "restore-testing-conditions",
            template: || {
                [
                    "Resources:",
                    "  TestPlan:",
                    "    Type: AWS::Backup::RestoreTestingPlan",
                    "    Properties:",
                    "      RestoreTestingPlanName: conditional_restore_plan",
                    "      ScheduleExpression: cron(0 3 ? * SUN *)",
                    "      RecoveryPointSelection:",
                    "        Algorithm: RANDOM_WITHIN_WINDOW",
                    "        IncludeVaults:",
                    "          - '*'",
                    "        RecoveryPointTypes:",
                    "          - SNAPSHOT",
                    "          - CONTINUOUS",
                    "  TestSelection:",
                    "    Type: AWS::Backup::RestoreTestingSelection",
                    "    Properties:",
                    "      RestoreTestingPlanName: !Ref TestPlan",
                    "      RestoreTestingSelectionName: conditional_selection",
                    "      ProtectedResourceType: S3",
                    &format!("      IamRoleArn: {BACKUP_ROLE_ARN}"),
                    "      ProtectedResourceArns:",
                    "        - '*'",
                    "      ProtectedResourceConditions:",
                    "        StringEquals:",
                    "          - Key: backup",
                    "            Value: daily",
                    "Outputs:",
                    "  PlanRef:",
                    "    Value: !Ref TestPlan",
                    "  PlanArn:",
                    "    Value: !GetAtt TestPlan.RestoreTestingPlanArn",
                    "  SelectionRef:",
                    "    Value: !Ref TestSelection",
                ]
                .join("\n")
            },
            plan_name: "conditional_restore_plan",
            schedule: "cron(0 3 ? * SUN *)",
            // The two members the declaration leaves out carry AWS Backup's own defaults:
            // "by default, ScheduleExpressions are in UTC" and "defaults to 24 hours" (the
            // model docs for `ScheduleExpressionTimezone` and `StartWindowHours`).
            timezone: Some("Etc/UTC"),
            start_window_hours: 24,
            selection_name: "conditional_selection",
            protected_resource_type: "S3",
            validation_window_hours: 0,
        },
    ]
}

/// A declared `AWS::Backup::RestoreTestingPlan` and the `AWS::Backup::RestoreTestingSelection`
/// of it are a plan and a selection AWS Backup holds, each under the handle the stack
/// published — the plan's name, and the plan-and-selection pair that identifies a selection.
#[tokio::test]
async fn a_declared_restore_testing_plan_and_selection_are_created_in_aws_backup() {
    let router = build_router();
    for row in restore_testing_rows() {
        let case = row.case;
        let region = row.region;
        let deployed =
            deployed(&router, case, region, row.stack_name, &(row.template)()).await;

        // "Ref returns the restore testing plan name", and a SELECTION is identified by the
        // pair of the plan's name and its own.
        let plan = deployed.physical(case, "TestPlan");
        assert_eq!(
            plan, row.plan_name,
            "case {case:?}: expected the plan's physical id to be the declared name"
        );
        assert_eq!(
            deployed.output(case, "PlanRef"),
            row.plan_name,
            "case {case:?}: expected the Ref output to be the plan's name"
        );
        let selection = deployed.physical(case, "TestSelection");
        let expected_selection_id = format!("{}|{}", row.plan_name, row.selection_name);
        assert_eq!(
            selection, expected_selection_id,
            "case {case:?}: expected the selection to be identified by the pair \
             {expected_selection_id:?}"
        );
        assert_eq!(
            deployed.output(case, "SelectionRef"),
            expected_selection_id,
            "case {case:?}: expected the Ref output to be that same pair"
        );
        // The plan's ARN carries a uniquifier after its name, which only AWS Backup mints.
        let plan_arn = deployed.output(case, "PlanArn");
        let prefix = backup_arn(region, &format!("restore-testing-plan:{}-", row.plan_name));
        assert!(
            plan_arn.starts_with(&prefix),
            "case {case:?}: expected the minted plan ARN to open with {prefix:?}, got \
             {plan_arn:?}"
        );

        // ...and AWS Backup itself resolves the plan's name to the plan the template declared.
        let (status, answered) = backup_get(
            &router,
            region,
            &format!("/restore-testing/plans/{}", row.plan_name),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetRestoreTestingPlan on the name the stack \
             published, got {status} with body {answered}"
        );
        let held = answered
            .get("RestoreTestingPlan")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            held.get("RestoreTestingPlanArn").and_then(Value::as_str),
            Some(plan_arn.as_str()),
            "case {case:?}: expected the read to report the ARN the stack published, got {held}"
        );
        assert_eq!(
            held.get("ScheduleExpression").and_then(Value::as_str),
            Some(row.schedule),
            "case {case:?}: expected the declared schedule, got {held}"
        );
        assert_eq!(
            held.get("ScheduleExpressionTimezone").and_then(Value::as_str),
            row.timezone,
            "case {case:?}: expected the declared timezone, got {held}"
        );
        assert_eq!(
            held.get("StartWindowHours").and_then(Value::as_i64),
            Some(row.start_window_hours),
            "case {case:?}: expected the declared start window, got {held}"
        );

        // ...and the selection the plan holds is the one the template declared.
        let (status, answered) = backup_get(
            &router,
            region,
            &format!(
                "/restore-testing/plans/{}/selections/{}",
                row.plan_name, row.selection_name
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetRestoreTestingSelection on the pair the \
             stack published, got {status} with body {answered}"
        );
        let held = answered
            .get("RestoreTestingSelection")
            .cloned()
            .unwrap_or(Value::Null);
        for (member, expected) in [
            (
                "RestoreTestingPlanName",
                Value::String(row.plan_name.to_string()),
            ),
            (
                "RestoreTestingSelectionName",
                Value::String(row.selection_name.to_string()),
            ),
            (
                "ProtectedResourceType",
                Value::String(row.protected_resource_type.to_string()),
            ),
            ("IamRoleArn", Value::String(BACKUP_ROLE_ARN.to_string())),
            ("ValidationWindowHours", json!(row.validation_window_hours)),
            ("ProtectedResourceArns", json!(["*"])),
        ] {
            assert_eq!(
                held.get(member),
                Some(&expected),
                "case {case:?}: expected the selection's {member} to be {expected}, got {held}"
            );
        }

        // Deleting the stack removes both there — the selection before the plan that holds it.
        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, gone) = backup_get(
            &router,
            region,
            &format!("/restore-testing/plans/{}", row.plan_name),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected no restore testing plan named {:?} once the stack deleted \
             it, the read answered {status} with body {gone}",
            row.plan_name
        );
    }
}

/// One TIERING CONFIGURATION row.
struct TieringRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    configuration_name: &'static str,
    backup_vault_name: &'static str,
    selections: fn() -> Value,
    declared_tags: &'static [(&'static str, &'static str)],
}

fn tiering_rows() -> Vec<TieringRow> {
    vec![
        TieringRow {
            case: "a configuration over every vault, one selection, with the type's tag map, \
                   in JSON",
            region: "us-west-2",
            stack_name: "tiering-wildcard-vault",
            template: || {
                json!({
                    "Resources": {
                        "Tiering": {
                            "Type": "AWS::Backup::TieringConfiguration",
                            "Properties": {
                                "TieringConfigurationName": "refarch_tiering",
                                "BackupVaultName": "*",
                                "ResourceSelection": [{
                                    "Resources": ["*"],
                                    "ResourceType": "S3",
                                    "TieringDownSettingsInDays": 90
                                }],
                                "TieringConfigurationTags": {"Owner": "platform"}
                            }
                        }
                    },
                    "Outputs": {
                        "TieringRef": {"Value": {"Ref": "Tiering"}},
                        "TieringArn": {
                            "Value": {"Fn::GetAtt": ["Tiering", "TieringConfigurationArn"]}
                        }
                    }
                })
                .to_string()
            },
            configuration_name: "refarch_tiering",
            backup_vault_name: "*",
            selections: || {
                json!([{
                    "Resources": ["*"],
                    "ResourceType": "S3",
                    "TieringDownSettingsInDays": 90
                }])
            },
            declared_tags: &[("Owner", "platform")],
        },
        TieringRow {
            case: "a configuration over one named vault with two selections, in YAML, in \
                   another Region",
            region: "ap-southeast-2",
            stack_name: "tiering-named-vault",
            template: || {
                [
                    "Resources:",
                    "  Tiering:",
                    "    Type: AWS::Backup::TieringConfiguration",
                    "    Properties:",
                    "      TieringConfigurationName: named_vault_tiering",
                    "      BackupVaultName: tiering-target-vault",
                    "      ResourceSelection:",
                    "        - Resources:",
                    "            - arn:aws:s3:::refarch-bkp-data",
                    "          ResourceType: S3",
                    "          TieringDownSettingsInDays: 60",
                    "        - Resources:",
                    "            - arn:aws:s3:::refarch-bkp-archive",
                    "          ResourceType: S3",
                    "          TieringDownSettingsInDays: 36500",
                    "Outputs:",
                    "  TieringRef:",
                    "    Value: !Ref Tiering",
                    "  TieringArn:",
                    "    Value: !GetAtt Tiering.TieringConfigurationArn",
                ]
                .join("\n")
            },
            configuration_name: "named_vault_tiering",
            backup_vault_name: "tiering-target-vault",
            selections: || {
                json!([
                    {
                        "Resources": ["arn:aws:s3:::refarch-bkp-data"],
                        "ResourceType": "S3",
                        "TieringDownSettingsInDays": 60
                    },
                    {
                        "Resources": ["arn:aws:s3:::refarch-bkp-archive"],
                        "ResourceType": "S3",
                        "TieringDownSettingsInDays": 36500
                    }
                ])
            },
            declared_tags: &[],
        },
    ]
}

/// A declared `AWS::Backup::TieringConfiguration` is a configuration AWS Backup holds, under
/// the name the declaration states, with the vault and the selections it asked for.
#[tokio::test]
async fn a_declared_tiering_configuration_is_created_in_aws_backup() {
    let router = build_router();
    for row in tiering_rows() {
        let case = row.case;
        let region = row.region;
        let deployed =
            deployed(&router, case, region, row.stack_name, &(row.template)()).await;

        let name = deployed.physical(case, "Tiering");
        assert_eq!(
            name, row.configuration_name,
            "case {case:?}: expected the configuration's physical id to be the declared name"
        );
        assert_eq!(
            deployed.output(case, "TieringRef"),
            row.configuration_name,
            "case {case:?}: expected the Ref output to be the configuration's name"
        );
        let expected_arn = backup_arn(region, &format!("tiering-configuration:{name}"));
        assert_eq!(
            deployed.output(case, "TieringArn"),
            expected_arn,
            "case {case:?}: expected the configuration ARN {expected_arn:?}"
        );

        let (status, answered) = backup_get(
            &router,
            region,
            &format!("/tiering-configurations/{name}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetTieringConfiguration on the name the \
             stack published, got {status} with body {answered}"
        );
        let held = answered
            .get("TieringConfiguration")
            .cloned()
            .unwrap_or(Value::Null);
        for (member, expected) in [
            (
                "TieringConfigurationName",
                Value::String(name.clone()),
            ),
            (
                "TieringConfigurationArn",
                Value::String(expected_arn.clone()),
            ),
            (
                "BackupVaultName",
                Value::String(row.backup_vault_name.to_string()),
            ),
            ("ResourceSelection", (row.selections)()),
        ] {
            assert_eq!(
                held.get(member),
                Some(&expected),
                "case {case:?}: expected the read to report {member} as {expected}, got {held}"
            );
        }

        let tags = held_tags(&router, region, &expected_arn).await;
        for (key, value) in row.declared_tags {
            assert_eq!(
                tags.get(*key).map(String::as_str),
                Some(*value),
                "case {case:?}: expected the declared tag {key:?}={value:?} on the \
                 configuration, got {tags:?}"
            );
        }
        assert_eq!(
            tags.get("aws:cloudformation:logical-id").map(String::as_str),
            Some("Tiering"),
            "case {case:?}: expected CloudFormation's own logical-id tag on the configuration, \
             got {tags:?}"
        );

        let (status, body) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (status, gone) = backup_get(
            &router,
            region,
            &format!("/tiering-configurations/{name}"),
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected no tiering configuration named {name:?} once the stack \
             deleted it, the read answered {status} with body {gone}"
        );
    }
}

/// One REFUSAL row: a declaration AWS Backup will not accept, and the sentence it words for
/// the condition the declaration breaks.
struct RefusalRow {
    case: &'static str,
    region: &'static str,
    stack_name: &'static str,
    template: fn() -> String,
    /// The logical id of the resource whose create is refused.
    failed: &'static str,
    sentence: &'static str,
    /// The read that must find nothing once the stack has rolled back.
    read: &'static str,
}

fn refusal_rows() -> Vec<RefusalRow> {
    vec![
        RefusalRow {
            case: "an air-gapped vault whose minimum retention is below the floor its lock \
                   admits",
            region: "us-west-2",
            stack_name: "airgap-vault-short-window",
            template: || {
                json!({
                    "Resources": {
                        "Vault": {
                            "Type": "AWS::Backup::LogicallyAirGappedBackupVault",
                            "Properties": {
                                "BackupVaultName": "airgap-vault-short",
                                "MinRetentionDays": 6,
                                "MaxRetentionDays": 365
                            }
                        }
                    }
                })
                .to_string()
            },
            failed: "Vault",
            sentence: RETENTION_WINDOW_MESSAGE,
            read: "/backup-vaults/airgap-vault-short",
        },
        RefusalRow {
            case: "an air-gapped vault whose maximum retention is past the ceiling its lock \
                   admits",
            region: "us-west-2",
            stack_name: "airgap-vault-long-window",
            template: || {
                json!({
                    "Resources": {
                        "Vault": {
                            "Type": "AWS::Backup::LogicallyAirGappedBackupVault",
                            "Properties": {
                                "BackupVaultName": "airgap-vault-long",
                                "MinRetentionDays": 7,
                                "MaxRetentionDays": 36501
                            }
                        }
                    }
                })
                .to_string()
            },
            failed: "Vault",
            sentence: RETENTION_WINDOW_MESSAGE,
            read: "/backup-vaults/airgap-vault-long",
        },
        RefusalRow {
            case: "an air-gapped vault whose retention window admits no lifecycle at all",
            region: "eu-west-1",
            stack_name: "airgap-vault-inverted-window",
            template: || {
                [
                    "Resources:",
                    "  Vault:",
                    "    Type: AWS::Backup::LogicallyAirGappedBackupVault",
                    "    Properties:",
                    "      BackupVaultName: airgap-vault-inverted",
                    "      MinRetentionDays: 90",
                    "      MaxRetentionDays: 30",
                ]
                .join("\n")
            },
            failed: "Vault",
            sentence: RETENTION_WINDOW_MESSAGE,
            read: "/backup-vaults/airgap-vault-inverted",
        },
        RefusalRow {
            case: "a tiering configuration naming a resource type tiering does not support",
            region: "us-west-2",
            stack_name: "tiering-unsupported-type",
            template: || {
                json!({
                    "Resources": {
                        "Tiering": {
                            "Type": "AWS::Backup::TieringConfiguration",
                            "Properties": {
                                "TieringConfigurationName": "unsupported_tiering",
                                "BackupVaultName": "*",
                                "ResourceSelection": [{
                                    "Resources": ["*"],
                                    "ResourceType": "EBS",
                                    "TieringDownSettingsInDays": 90
                                }]
                            }
                        }
                    }
                })
                .to_string()
            },
            failed: "Tiering",
            sentence: UNSUPPORTED_TIERING_TYPE_MESSAGE,
            read: "/tiering-configurations/unsupported_tiering",
        },
    ]
}

/// A declaration AWS Backup REFUSES fails the resource that declared it and rolls the stack
/// back, with that service's own sentence recorded against the failed resource — and nothing
/// is left behind in that service.
#[tokio::test]
async fn aws_backups_own_refusal_fails_the_resource_and_rolls_the_stack_back() {
    let router = build_router();
    for row in refusal_rows() {
        let case = row.case;
        let region = row.region;
        let template = (row.template)();

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", row.stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack — the type is one a template may \
             declare — got {status} with body {body}"
        );

        let (reached, described) = settled_stack(&router, region, row.stack_name).await;
        assert_eq!(
            reached, ROLLBACK_COMPLETE,
            "case {case:?}: expected a refused create to roll the stack back, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        // The failure is recorded against the resource the refused call was about, carrying
        // AWS Backup's own sentence for the condition the declaration broke.
        let (status, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} with body \
             {events}"
        );
        let failed: Vec<(String, String)> = members_of(&events)
            .into_iter()
            .filter(|event| {
                elements(event, "ResourceStatus").first().map(String::as_str)
                    == Some(CREATE_FAILED)
            })
            .map(|event| {
                (
                    elements(event, "LogicalResourceId")
                        .first()
                        .cloned()
                        .unwrap_or_default(),
                    elements(event, "ResourceStatusReason")
                        .first()
                        .cloned()
                        .unwrap_or_default(),
                )
            })
            .filter(|(logical_id, _)| logical_id == row.failed)
            .collect();
        assert!(
            !failed.is_empty(),
            "case {case:?}: expected a {CREATE_FAILED} event for {:?}, got {events}",
            row.failed
        );
        for (logical_id, reason) in &failed {
            assert!(
                reason.contains(row.sentence),
                "case {case:?}: expected the failure of {logical_id:?} to carry AWS Backup's \
                 own sentence {:?}, got {reason:?}",
                row.sentence
            );
        }

        // Nothing was left in that service for the resource that failed.
        let (status, gone) = backup_get(&router, region, row.read).await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected AWS Backup to hold nothing at {:?}, the read answered \
             {status} with body {gone}",
            row.read
        );
    }
}
