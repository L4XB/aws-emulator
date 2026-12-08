// SPDX-License-Identifier: CC0-1.0

//! The five `AWS::Backup::*` types beyond the vault, the plan and the selection — the LOGICALLY
//! AIR-GAPPED vault, the audit REPORT PLAN, the RESTORE TESTING plan and one of its SELECTIONS,
//! and the TIERING configuration — are resource types a template may DECLARE: every operation
//! that submits a template admits a body declaring one, and the catalogue entries behind that
//! say what a resource of each type reports.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted and the type
//! reports the identity and the return values its own "Return values" section publishes**. It is
//! the mirror of `unrecognized_resource_types.rs`, which pins the other direction: a type
//! CloudFormation does NOT know is refused `Template format error: Unrecognized resource types:
//! [<types>]`, and that refusal must never be the answer for a type AWS publishes.
//!
//! What a stack then DOES with each declaration — the call to AWS Backup's own create, the ARN
//! that service mints, the resource's removal with the stack and the refusal it answers for a
//! retention window or a resource type it will not accept — needs that service mounted beside
//! this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_backup_vault_reporting_and_testing.rs`).
//! This suite asserts admission and the catalogue alone, which is what a client sees before any
//! resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the five types the body
//! declares, the declared properties (the required members alone, those plus the optional ones,
//! those plus the type's own tag set in either spelling), the template spelling (JSON and YAML),
//! how many resources of the family one body declares, and whether the declaration stands beside
//! a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, published_attribute_names, replacement_properties,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The five types this suite is about, as a template spells them.
const AIR_GAPPED_VAULT: &str = "AWS::Backup::LogicallyAirGappedBackupVault";
const REPORT_PLAN: &str = "AWS::Backup::ReportPlan";
const RESTORE_TESTING_PLAN: &str = "AWS::Backup::RestoreTestingPlan";
const RESTORE_TESTING_SELECTION: &str = "AWS::Backup::RestoreTestingSelection";
const TIERING_CONFIGURATION: &str = "AWS::Backup::TieringConfiguration";

/// The IAM role a restore testing selection names, as the literal ARN a declaration carries.
const BACKUP_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AWSBackupDefaultServiceRole";

/// One row: a template body declaring one or more of the five types, and the name of the stack
/// it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The reported case: an air-gapped vault with the three members its create requires,
        // with the published return values read back through `Outputs`.
        Row {
            case: "an air-gapped vault with its required members, reading its return values",
            stack_name: "airgap-vault-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Vault": {{"Type": "{AIR_GAPPED_VAULT}",
                       "Properties": {{"BackupVaultName": "admitted-vault",
                         "MinRetentionDays": 7, "MaxRetentionDays": 365}}}}}},
                     "Outputs": {{"VaultRef": {{"Value": {{"Ref": "Vault"}}}},
                       "VaultArn": {{"Value": {{"Fn::GetAtt": ["Vault", "BackupVaultArn"]}}}},
                       "VaultType": {{"Value": {{"Fn::GetAtt": ["Vault", "VaultType"]}}}}}}}}"#
            ),
        },
        // The same type with the tag MAP it publishes and the two configurations its create has
        // no member for, in YAML.
        Row {
            case: "an air-gapped vault with its tag map and a notification configuration, in YAML",
            stack_name: "airgap-vault-configured",
            template: format!(
                "\
Resources:
  Vault:
    Type: {AIR_GAPPED_VAULT}
    Properties:
      BackupVaultName: configured_vault
      MinRetentionDays: 30
      MaxRetentionDays: 2555
      BackupVaultTags:
        Owner: platform
      Notifications:
        SNSTopicArn: arn:aws:sns:us-east-1:000000000000:vault-events
        BackupVaultEvents:
          - BACKUP_JOB_COMPLETED
Outputs:
  VaultState:
    Value: !GetAtt Vault.VaultState
"
            ),
        },
        // A report plan with its two required members and the tag LIST it publishes.
        Row {
            case: "a report plan with its required members and the type's tag list",
            stack_name: "report-plan-admitted",
            template: format!(
                r#"{{"Resources": {{"Plan": {{"Type": "{REPORT_PLAN}",
                     "Properties": {{"ReportPlanName": "admitted_report_plan",
                       "ReportDeliveryChannel": {{"S3BucketName": "admitted-reports"}},
                       "ReportSetting": {{"ReportTemplate": "BACKUP_JOB_REPORT"}},
                       "ReportPlanTags": [{{"Key": "Owner", "Value": "platform"}}]}}}}}},
                     "Outputs": {{"PlanRef": {{"Value": {{"Ref": "Plan"}}}},
                       "PlanArn": {{"Value": {{"Fn::GetAtt": ["Plan", "ReportPlanArn"]}}}}}}}}"#
            ),
        },
        // A restore testing plan and a selection of it in one body: one type's declaration
        // reads the other through `Ref`.
        Row {
            case: "a restore testing plan and a selection of it in one body",
            stack_name: "restore-testing-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "TestPlan": {{"Type": "{RESTORE_TESTING_PLAN}",
                       "Properties": {{"RestoreTestingPlanName": "admitted_restore_plan",
                         "ScheduleExpression": "cron(0 5 ? * * *)",
                         "RecoveryPointSelection": {{"Algorithm": "LATEST_WITHIN_WINDOW",
                           "IncludeVaults": ["*"], "RecoveryPointTypes": ["SNAPSHOT"]}}}}}},
                     "TestSelection": {{"Type": "{RESTORE_TESTING_SELECTION}",
                       "Properties": {{"RestoreTestingPlanName": {{"Ref": "TestPlan"}},
                         "RestoreTestingSelectionName": "admitted_selection",
                         "ProtectedResourceType": "EBS",
                         "IamRoleArn": "{BACKUP_ROLE_ARN}",
                         "ProtectedResourceArns": ["*"]}}}}}},
                     "Outputs": {{
                       "PlanArn": {{"Value": {{"Fn::GetAtt": ["TestPlan", "RestoreTestingPlanArn"]}}}},
                       "SelectionRef": {{"Value": {{"Ref": "TestSelection"}}}}}}}}"#
            ),
        },
        // A tiering configuration beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "a tiering configuration beside a resource of another type",
            stack_name: "tiering-admitted",
            template: format!(
                r#"{{"Resources": {{
                     "Tiering": {{"Type": "{TIERING_CONFIGURATION}",
                       "Properties": {{"TieringConfigurationName": "admitted_tiering",
                         "BackupVaultName": "*",
                         "ResourceSelection": [{{"Resources": ["*"], "ResourceType": "S3",
                           "TieringDownSettingsInDays": 90}}],
                         "TieringConfigurationTags": {{"Owner": "platform"}}}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "tiering-admitted-topic"}}}}}},
                     "Outputs": {{"TieringRef": {{"Value": {{"Ref": "Tiering"}}}},
                       "TieringArn": {{
                         "Value": {{"Fn::GetAtt": ["Tiering", "TieringConfigurationArn"]}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring one of the
/// five types, and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_backup_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// One catalogue row: a type, the `Fn::GetAtt` attributes it publishes, the properties whose
/// values identify one resource of it, whether its identity is the one AWS Backup assigns, and
/// its create-only properties beyond its name.
struct Catalogued {
    resource_type: &'static str,
    attributes: &'static [&'static str],
    identity: &'static [&'static str],
    service_assigned: bool,
    create_only: &'static [&'static str],
}

/// The catalogue entries the rule rests on: each of the five types is published and recognised,
/// a near-miss spelling of one still is not, and each type reports the identity and the return
/// values its own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_five_backup_types_and_what_they_return() {
    let rows = &[
        // An air-gapped vault is identified by its NAME — the `@httpLabel` every call of that
        // service on a vault takes — and publishes the four values AWS Backup decides for it.
        Catalogued {
            resource_type: AIR_GAPPED_VAULT,
            attributes: &[
                "BackupVaultArn",
                "EncryptionKeyArn",
                "VaultState",
                "VaultType",
            ],
            identity: &["BackupVaultName"],
            service_assigned: false,
            create_only: &["MaxRetentionDays", "MinRetentionDays"],
        },
        // A report plan is identified by the ARN that service MINTED for it, which carries a
        // uniquifier after the plan's name, and publishes that ARN.
        Catalogued {
            resource_type: REPORT_PLAN,
            attributes: &["ReportPlanArn"],
            identity: &["ReportPlanArn"],
            service_assigned: true,
            create_only: &[],
        },
        // A restore testing plan is identified by its name and publishes the ARN that service
        // minted; a SELECTION of one is identified by the PAIR of the plan's name and its own,
        // publishes no attribute at all, and keeps the protected resource TYPE it was created
        // with.
        Catalogued {
            resource_type: RESTORE_TESTING_PLAN,
            attributes: &["RestoreTestingPlanArn"],
            identity: &["RestoreTestingPlanName"],
            service_assigned: false,
            create_only: &[],
        },
        Catalogued {
            resource_type: RESTORE_TESTING_SELECTION,
            attributes: &[],
            identity: &["RestoreTestingPlanName", "RestoreTestingSelectionName"],
            service_assigned: false,
            create_only: &["ProtectedResourceType"],
        },
        // A tiering configuration is identified by its name and publishes the ARN built around
        // it.
        Catalogued {
            resource_type: TIERING_CONFIGURATION,
            attributes: &["TieringConfigurationArn"],
            identity: &["TieringConfigurationName"],
            service_assigned: false,
            create_only: &[],
        },
    ];

    for row in rows {
        let resource_type = row.resource_type;
        let attributes = row.attributes;
        let identity = row.identity;
        let create_only = row.create_only;
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "case {resource_type:?}: expected it in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected a type a template may declare, it is not"
        );
        assert_eq!(
            published_attribute_names(resource_type),
            attributes,
            "case {resource_type:?}: expected the type's published return values {attributes:?}, \
             got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            primary_identifier::properties(resource_type),
            identity
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {resource_type:?}: expected the type's primary identifier {identity:?}, got \
             {:?}",
            primary_identifier::properties(resource_type)
        );
        assert_eq!(
            identity_is_service_assigned(resource_type),
            row.service_assigned,
            "case {resource_type:?}: expected identity_is_service_assigned to be {}, it is not",
            row.service_assigned
        );
        assert_eq!(
            replacement_properties(resource_type),
            create_only,
            "case {resource_type:?}: expected the type's create-only properties {create_only:?}, \
             got {:?}",
            replacement_properties(resource_type)
        );
    }

    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::Backup::LogicallyAirGappedVault",
        "AWS::Backup::LogicallyAirGappedBackupVaults",
        "AWS::Backup::ReportPlans",
        "AWS::Backup::RestoreTesting",
        "AWS::Backup::RestoreTestingSelections",
        "AWS::Backup::Tiering",
        "AWS::Backup::TieringConfigurations",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
