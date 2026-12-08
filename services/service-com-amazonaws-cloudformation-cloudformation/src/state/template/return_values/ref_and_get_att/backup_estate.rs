// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the AWS Backup resources beyond the vault, the plan and the
//! selection the table in [`super`] carries, and what `Fn::GetAtt` reads off it: the LOGICALLY
//! AIR-GAPPED vault, the audit REPORT PLAN, the RESTORE TESTING plan and the TIERING
//! configuration. One concern of [`super`], carried here so that family's rows live together and
//! the table they came out of stays well inside the line bound this project holds a file to.
//!
//! (A RESTORE TESTING SELECTION carries no row at all: its primary identifier is the pair of the
//! plan's name and its own, which [`super::super::composite_identity_properties`] computes, and
//! its schema declares no read-only property for `Fn::GetAtt` to read.)
//!
//! Source for each row: the AWS CloudFormation resource and property type reference's own
//! "Return values" section for the type, read against AWS Backup's own model for the FORM of each
//! ARN — which is also the form that service's own state module mints
//! (`backup_vault_arn`, `report_plan_arn`, `restore_testing_plan_arn`,
//! `tiering_configuration_arn`).
//!
//! A vault's and a tiering configuration's ARN are built from the one account id this emulator
//! mints and the resource's NAME, so what this computes IS the ARN that service answers. A report
//! plan's and a restore testing plan's carry a UNIQUIFIER after the name — a value only AWS
//! Backup mints — so each of those is a STAND-IN of that form, which
//! [`crate::state::provisioning`] re-points at what the create really answered, exactly as it
//! re-points a minted identifier.

use super::*;

/// The resource paths AWS Backup mints these ARNs under, as its own model spells them: the
/// resource type separated from the name by `:`, which is how that service keys a vault.
const AIR_GAPPED_VAULT_ARN_PATH: &str = "backup-vault";
const REPORT_PLAN_ARN_PATH: &str = "report-plan";
const RESTORE_TESTING_PLAN_ARN_PATH: &str = "restore-testing-plan";
const TIERING_CONFIGURATION_ARN_PATH: &str = "tiering-configuration";

/// What `Ref` returns for a resource of one of these four types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn row(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    match resource_type {
        // "Ref returns the backup vault name" (the type's primary identifier); Fn::GetAtt:
        // BackupVaultArn, EncryptionKeyArn, VaultState, VaultType. The vault is created under
        // the name the declaration states, which is the `@httpLabel` every call of that service
        // on it takes, so the ARN here is the one AWS Backup mints. The KEY is that service's to
        // resolve — a vault declared without one is encrypted with the key it keeps for the
        // account — so it stands in until the vault has been created, and the STATE a created
        // vault is in is the transient one its create answers
        // ([`crate::state::provisioner::backup_resources`] reads both off the vault once that
        // service reports it available). The vault TYPE is fixed by the resource type itself.
        backup::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => {
            attributes.insert(
                "BackupVaultArn".to_string(),
                backup_arn(region, AIR_GAPPED_VAULT_ARN_PATH, name),
            );
            attributes.insert(
                "EncryptionKeyArn".to_string(),
                service_assigned_document(name, "EncryptionKeyArn"),
            );
            attributes.insert(
                "VaultState".to_string(),
                AIR_GAPPED_VAULT_CREATING.to_string(),
            );
            attributes.insert(
                "VaultType".to_string(),
                LOGICALLY_AIR_GAPPED_VAULT_TYPE.to_string(),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the report plan ARN" (the type's primary identifier); Fn::GetAtt:
        // ReportPlanArn. That ARN carries a uniquifier after the plan's name, which only AWS
        // Backup mints, so both the identity and the attribute are the same stand-in and
        // `super::super::provisioning` re-points them at the ARN `CreateReportPlan` answered.
        backup::BACKUP_REPORT_PLAN => {
            let arn = uniquified_backup_arn(resource_type, region, REPORT_PLAN_ARN_PATH, name);
            attributes.insert("ReportPlanArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the restore testing plan name" (the type's primary identifier);
        // Fn::GetAtt: RestoreTestingPlanArn. The plan is created under the name the declaration
        // states — the `@httpLabel` every call of that service on it takes — while the ARN
        // carries a uniquifier after that name, so only the ARN is a stand-in.
        backup::BACKUP_RESTORE_TESTING_PLAN => {
            attributes.insert(
                "RestoreTestingPlanArn".to_string(),
                uniquified_backup_arn(resource_type, region, RESTORE_TESTING_PLAN_ARN_PATH, name),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the tiering configuration name" (the type's primary identifier);
        // Fn::GetAtt: TieringConfigurationArn. The configuration is created under the name the
        // declaration states, which "cannot be changed after creation" and is the `@httpLabel`
        // every call on it takes, so the ARN here is the one AWS Backup mints.
        _ => {
            attributes.insert(
                "TieringConfigurationArn".to_string(),
                backup_arn(region, TIERING_CONFIGURATION_ARN_PATH, name),
            );
            (name.to_string(), attributes)
        }
    }
}

/// The ARN AWS Backup mints for a resource it keys by NAME: its own namespace, the Region the
/// stack belongs to, the one account id this emulator mints, and the resource path and name
/// separated by `:`.
fn backup_arn(region: &str, path: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(BACKUP_ARN_NAMESPACE, region, &format!("{path}:{name}"))
}

/// The same ARN for a resource whose own carries a UNIQUIFIER after the name: a stand-in in the
/// hyphenated UUID form that service mints one in, derived from the type and the name so one
/// declaration resolves to one value on every read.
fn uniquified_backup_arn(resource_type: &str, region: &str, path: &str, name: &str) -> String {
    backup_arn(
        region,
        path,
        &format!("{name}-{}", generated_uuid(resource_type, name)),
    )
}

/// The `VaultState` a created logically air-gapped vault is reported in, and the `VaultType`
/// every vault of this resource type is: both are values of AWS Backup's own enumerations
/// (`VaultState`, `VaultType`), the first the transient state that service's create answers.
const AIR_GAPPED_VAULT_CREATING: &str = "CREATING";
const LOGICALLY_AIR_GAPPED_VAULT_TYPE: &str = "LOGICALLY_AIR_GAPPED_BACKUP_VAULT";
