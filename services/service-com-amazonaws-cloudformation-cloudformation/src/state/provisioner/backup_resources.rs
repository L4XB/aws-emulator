// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the AWS Backup resources beyond the vault, the plan and
//! the selection [`super::platform_services`] carries: the LOGICALLY AIR-GAPPED vault, the
//! audit REPORT PLAN, the RESTORE TESTING plan and one of its selections, and the TIERING
//! configuration. One file of [`super`]'s per-type arms and of its catalogue, dispatched to by
//! its `Provisioner::BackupResource` variant, which carries which of the five the declaration
//! is ([`Resource`]).
//!
//! Each is created by that service's own call — `CreateLogicallyAirGappedBackupVault`,
//! `CreateReportPlan`, `CreateRestoreTestingPlan`, `CreateRestoreTestingSelection`,
//! `CreateTieringConfiguration` — read back by its own
//! `DescribeBackupVault`/`DescribeReportPlan`/`GetRestoreTestingPlan`/
//! `GetRestoreTestingSelection`/`GetTieringConfiguration`, changed by its own `Update…` where
//! that service publishes one, and removed by its own delete, on the `restJson1` wire that
//! service's model declares (each operation bound to a method and a URI of its own rather than
//! to an `X-Amz-Target` header). So a resource a stack creates is the same resource a client's
//! own call would have created, and that service's own read reports it.
//!
//! ## What addresses one resource
//!
//! A vault, a restore testing plan and a tiering configuration are each addressed by the NAME
//! their declaration states: that service mints no identifier for any of them, every call that
//! names one takes that name as an `@httpLabel`, and so the resource's physical id is that
//! name — the value the type's `Ref` returns. A declaration that names the resource nowhere
//! takes the generated `<stack>-<logical id>-<unique id>`, fitted to that service's own name
//! rules ([`super::super::template::naming_rules`]).
//!
//! A REPORT PLAN is the one of the five whose primary identifier is the ARN AWS Backup MINTED
//! (its `Ref` returns the report plan ARN, which carries a uniquifier after the name), so the
//! ARN that service answered becomes the resource's physical id; the name the plan was created
//! under — the `@httpLabel` its read, its update and its delete take — is the declaration's own
//! where it states one, and otherwise read back off that service's own list of plans by the ARN
//! the stack published ([`report_plan_name`]).
//!
//! A SELECTION is a resource OF a restore testing plan: every call about one addresses it by the
//! plan's name and the selection's own, which is the pair that type's primary identifier is
//! ([`super::super::template::composite_identity_properties`]) and what its `Ref` returns.
//!
//! ## What travels onto the call
//!
//! A declared property IS the member of the same name, which that model spells exactly as the
//! resource type spells the property, nested structures included. The three types whose create
//! takes its body WRAPPED in one member send the declared properties inside it
//! (`RestoreTestingPlan`, `RestoreTestingSelection`, `TieringConfiguration`), which is the one
//! difference between those requests and the flat ones. A declared property no arm maps onto the
//! request is REFUSED rather than dropped ([`refuse_unmapped_properties`]), so a stack never
//! reports a resource configured with less than its declaration asked for.
//!
//! The tags CloudFormation gives a resource travel beside the declaration's own on the create
//! itself, as the MAP of tag key to value each of those creates takes. Each type publishes its
//! tag set under the name that create's own tag member carries ([`Calls::tags_property`]), which
//! is `Tags` for a restore testing plan and the resource's own noun for the other three. A
//! SELECTION publishes none at all: `CreateRestoreTestingSelection` takes no tags and AWS Backup
//! holds none on a selection, so there is no tag set for CloudFormation to carry onto one.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value. A retention window an air-gapped vault may not be
//! created with, a tiering configuration naming a resource type that feature does not support, a
//! plan whose name another plan already holds and a selection naming a plan that does not exist
//! are all AWS Backup's own refusals, which fail the resource and roll the stack back rather
//! than publishing a handle for a resource nothing holds. One check in one place, worded as the
//! side that owns it words it.

use super::*;

/// Which of the five AWS Backup resources a declaration is, carried by the one `Provisioner`
/// variant these arms are reached through so the five share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::Backup::LogicallyAirGappedBackupVault`.
    LogicallyAirGappedBackupVault,
    /// `AWS::Backup::ReportPlan`.
    ReportPlan,
    /// `AWS::Backup::RestoreTestingPlan`.
    RestoreTestingPlan,
    /// `AWS::Backup::RestoreTestingSelection`.
    RestoreTestingSelection,
    /// `AWS::Backup::TieringConfiguration`.
    TieringConfiguration,
}

/// The LOGICALLY AIR-GAPPED vault: "a logical container to where backups may be copied",
/// immutable from the instant it is created and bounded by the retention window its create
/// fixes.
pub(in crate::state) const BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT: &str =
    "AWS::Backup::LogicallyAirGappedBackupVault";

/// The audit REPORT PLAN: the Backup Audit Manager plan that builds a report from a template
/// and delivers it to an Amazon S3 bucket.
pub(in crate::state) const BACKUP_REPORT_PLAN: &str = "AWS::Backup::ReportPlan";

/// The RESTORE TESTING plan: the schedule on which AWS Backup restores recovery points chosen
/// out of the vaults the plan includes.
pub(in crate::state) const BACKUP_RESTORE_TESTING_PLAN: &str = "AWS::Backup::RestoreTestingPlan";

/// One SELECTION of such a plan: the protected resources of one type the plan's restores are
/// run against, and the role AWS Backup restores them with.
pub(in crate::state) const BACKUP_RESTORE_TESTING_SELECTION: &str =
    "AWS::Backup::RestoreTestingSelection";

/// The TIERING configuration: the resource selections whose backups move to the lower-cost tier
/// after the day count each selection states.
pub(in crate::state) const BACKUP_TIERING_CONFIGURATION: &str =
    "AWS::Backup::TieringConfiguration";

/// Which of the five a resource type is, or `None` for a type that is not one of this family's —
/// the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the naming rules and the
/// provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => Some(Resource::LogicallyAirGappedBackupVault),
        BACKUP_REPORT_PLAN => Some(Resource::ReportPlan),
        BACKUP_RESTORE_TESTING_PLAN => Some(Resource::RestoreTestingPlan),
        BACKUP_RESTORE_TESTING_SELECTION => Some(Resource::RestoreTestingSelection),
        BACKUP_TIERING_CONFIGURATION => Some(Resource::TieringConfiguration),
        _ => None,
    }
}

/// Every type this file provisions, in one list: the catalogue of recognised types
/// ([`crate::state::resource_types`]) is checked against it, so a type this file registers is
/// recognised at submit AND provisioned.
#[cfg(test)]
pub(in crate::state) const EVERY_BACKUP_RESOURCE_TYPE: &[&str] = &[
    BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT,
    BACKUP_REPORT_PLAN,
    BACKUP_RESTORE_TESTING_PLAN,
    BACKUP_RESTORE_TESTING_SELECTION,
    BACKUP_TIERING_CONFIGURATION,
];

/// The URI prefixes AWS Backup binds these resources' operations to
/// (`PUT /logically-air-gapped-backup-vaults/{BackupVaultName}`, `POST /audit/report-plans`,
/// `PUT /restore-testing/plans`, `PUT /tiering-configurations`).
const AIR_GAPPED_VAULTS_URI: &str = "/logically-air-gapped-backup-vaults";
const REPORT_PLANS_URI: &str = "/audit/report-plans";
const RESTORE_TESTING_PLANS_URI: &str = "/restore-testing/plans";
const TIERING_CONFIGURATIONS_URI: &str = "/tiering-configurations";

/// The property each of the four taggable types publishes its tag set under, which is the member
/// that type's create takes the map as.
const VAULT_TAGS_PROPERTY: &str = "BackupVaultTags";
const REPORT_PLAN_TAGS_PROPERTY: &str = "ReportPlanTags";
const RESTORE_TESTING_PLAN_TAGS_PROPERTY: &str = "Tags";
const TIERING_CONFIGURATION_TAGS_PROPERTY: &str = "TieringConfigurationTags";

/// The properties the name of a vault, a report plan, a restore testing plan, one of its
/// selections and a tiering configuration is declared in — each the `@httpLabel` or the request
/// member the owning operation takes the name as.
const VAULT_NAME_PROPERTY: &str = "BackupVaultName";
const REPORT_PLAN_NAME_PROPERTY: &str = "ReportPlanName";
const RESTORE_TESTING_PLAN_NAME_PROPERTY: &str = "RestoreTestingPlanName";
const RESTORE_TESTING_SELECTION_NAME_PROPERTY: &str = "RestoreTestingSelectionName";
const TIERING_CONFIGURATION_NAME_PROPERTY: &str = "TieringConfigurationName";

/// The property carrying an air-gapped vault's minimum retention period, whose floor AWS Backup
/// itself enforces ("the minimum value accepted is 7 days", that member's own documentation),
/// its maximum, and the two properties its create has no member for.
const VAULT_MIN_RETENTION_DAYS: &str = "MinRetentionDays";
const VAULT_MAX_RETENTION_DAYS: &str = "MaxRetentionDays";
const VAULT_ACCESS_POLICY_PROPERTY: &str = "AccessPolicy";
const VAULT_NOTIFICATIONS_PROPERTY: &str = "Notifications";

/// The two properties whose values ARE a selection's physical resource id, in the order they are
/// joined in: a selection carries no identity of its own, so what identifies it is the plan it
/// belongs to and its own name ([`crate::state::template::composite_identity_properties`] reads
/// this row, and `Ref` returns the joined pair).
pub(in crate::state) const BACKUP_RESTORE_TESTING_SELECTION_IDENTITY: &[&str] = &[
    RESTORE_TESTING_PLAN_NAME_PROPERTY,
    RESTORE_TESTING_SELECTION_NAME_PROPERTY,
];

/// The members AWS Backup answers a created resource's ARN in, which are also the `Fn::GetAtt`
/// attributes the types publish for them.
const VAULT_ARN_MEMBER: &str = "BackupVaultArn";
const REPORT_PLAN_ARN_MEMBER: &str = "ReportPlanArn";
const RESTORE_TESTING_PLAN_ARN_MEMBER: &str = "RestoreTestingPlanArn";
const TIERING_CONFIGURATION_ARN_MEMBER: &str = "TieringConfigurationArn";

/// The other three members an air-gapped vault's read reports that its type publishes as
/// `Fn::GetAtt` attributes: the key AWS Backup encrypts the vault with, the state the vault is
/// in and the kind of vault it is.
const VAULT_ENCRYPTION_KEY_MEMBER: &str = "EncryptionKeyArn";
const VAULT_STATE_MEMBER: &str = "VaultState";
const VAULT_TYPE_MEMBER: &str = "VaultType";

/// The `Fn::GetAtt` attributes each type publishes, in the sorted order a resource's own
/// attribute map holds them in — the catalogue
/// [`crate::state::template::published_attribute_names`] reports for the type. A SELECTION
/// publishes none: its schema declares no read-only property at all.
pub(in crate::state) const BACKUP_AIR_GAPPED_VAULT_ATTRIBUTES: &[&str] = &[
    VAULT_ARN_MEMBER,
    VAULT_ENCRYPTION_KEY_MEMBER,
    VAULT_STATE_MEMBER,
    VAULT_TYPE_MEMBER,
];
pub(in crate::state) const BACKUP_REPORT_PLAN_ATTRIBUTES: &[&str] = &[REPORT_PLAN_ARN_MEMBER];
pub(in crate::state) const BACKUP_RESTORE_TESTING_PLAN_ATTRIBUTES: &[&str] =
    &[RESTORE_TESTING_PLAN_ARN_MEMBER];
pub(in crate::state) const BACKUP_TIERING_CONFIGURATION_ATTRIBUTES: &[&str] =
    &[TIERING_CONFIGURATION_ARN_MEMBER];

/// The state an air-gapped vault SERVES in, and the one no wait brings it out of: "the current
/// state of the vault", one of `AVAILABLE | CREATING | FAILED`
/// (`CreateLogicallyAirGappedBackupVault`'s own `VaultState`). A create answers it `CREATING`,
/// in which the vault holds no recovery point yet.
const VAULT_AVAILABLE: &str = "AVAILABLE";
const VAULT_FAILED: &str = "FAILED";

/// The member a report plan's read reports its deployment in, and the status a plan that has
/// finished deploying rests in: "the deployment status of a report plan. The statuses are
/// `CREATE_IN_PROGRESS | UPDATE_IN_PROGRESS | DELETE_IN_PROGRESS | COMPLETED`" (`ReportPlan`'s
/// own `DeploymentStatus`). A create answers the plan `CREATE_IN_PROGRESS`, in which no report
/// job of it would run.
const DEPLOYMENT_STATUS_MEMBER: &str = "DeploymentStatus";
const DEPLOYMENT_COMPLETED: &str = "COMPLETED";

/// The member each of the three WRAPPED creates carries its body in, and the member each of
/// their reads answers the resource's record in — the same name on both sides for all three.
const RESTORE_TESTING_PLAN_MEMBER: &str = "RestoreTestingPlan";
const RESTORE_TESTING_SELECTION_MEMBER: &str = "RestoreTestingSelection";
const TIERING_CONFIGURATION_MEMBER: &str = "TieringConfiguration";

/// The member `DescribeReportPlan` answers the plan's record in, and the member
/// `ListReportPlans` answers the account's plans in.
const REPORT_PLAN_MEMBER: &str = "ReportPlan";
const REPORT_PLANS_MEMBER: &str = "ReportPlans";

/// The member every tag write of that service takes the set in (`TagResource` takes a `Tags`
/// map, which is also the member its tag read answers), and the member its untag takes the keys
/// to drop in.
const TAGS_MEMBER: &str = "Tags";
const TAG_KEY_LIST_MEMBER: &str = "TagKeyList";

/// The segment that addresses one vault's RESOURCE POLICY and one vault's NOTIFICATION
/// configuration, under the vault's own URI (`PUT`/`DELETE
/// /backup-vaults/{BackupVaultName}/access-policy` and `…/notification-configuration`).
const VAULT_ACCESS_POLICY_SEGMENT: &str = "access-policy";
const VAULT_NOTIFICATIONS_SEGMENT: &str = "notification-configuration";

/// Everything one of these types needs from these arms that differs only in a NAME: the
/// properties the arms map at all, the members that travel onto the create and the update, the
/// properties a reported record carries, and the tag property the type publishes.
#[derive(Debug, Clone, Copy)]
struct Calls {
    /// The properties these arms map onto the owning API's requests, which is what a
    /// declaration may state: a property the type publishes that no arm here maps is REFUSED
    /// rather than dropped ([`refuse_unmapped_properties`]).
    mapped_properties: &'static [&'static str],
    /// The properties that travel onto the CREATE, as the member each pair names.
    create_members: &'static [(&'static str, &'static str)],
    /// The properties that travel onto the UPDATE — the subset the owning API's own `Update…`
    /// takes — or an empty row for the vault, the one of the five that service publishes no
    /// update of.
    update_members: &'static [(&'static str, &'static str)],
    /// The scalar properties a reported record carries, as `(property, member)` pairs, for
    /// drift detection.
    reported: &'static [(&'static str, &'static str)],
    /// The property the type publishes its own tag set under, or `None` for a type that
    /// publishes none.
    tags_property: Option<&'static str>,
}

/// The LOGICALLY AIR-GAPPED vault. Every property of the type is a member of
/// `CreateLogicallyAirGappedBackupVault` under the same name except the two that are no member
/// of it at all: the vault's `AccessPolicy` is the `PutBackupVaultAccessPolicy` a client makes
/// next on the vault just created, and its `Notifications` the `PutBackupVaultNotifications`
/// ([`apply_vault_configuration`]) — the same split [`super::platform_services`] applies to an
/// `AWS::Backup::BackupVault`.
///
/// The vault's key, its state and the kind of vault it is are the type's READ-ONLY properties:
/// AWS Backup decides each, and the type publishes all three as `Fn::GetAtt` attributes
/// ([`BACKUP_AIR_GAPPED_VAULT_ATTRIBUTES`]) rather than as properties a declaration states. The
/// retention window is create-only — an air-gapped vault is immutable from the instant it is
/// created — so a declaration restating either bound replaces the vault
/// ([`super::super::template::replacement_properties`]).
const AIR_GAPPED_VAULT_CALLS: Calls = Calls {
    mapped_properties: &[
        VAULT_ACCESS_POLICY_PROPERTY,
        VAULT_NAME_PROPERTY,
        VAULT_TAGS_PROPERTY,
        VAULT_MAX_RETENTION_DAYS,
        VAULT_MIN_RETENTION_DAYS,
        VAULT_NOTIFICATIONS_PROPERTY,
    ],
    create_members: &[
        (VAULT_MAX_RETENTION_DAYS, VAULT_MAX_RETENTION_DAYS),
        (VAULT_MIN_RETENTION_DAYS, VAULT_MIN_RETENTION_DAYS),
    ],
    update_members: &[],
    reported: &[
        (VAULT_NAME_PROPERTY, VAULT_NAME_PROPERTY),
        (VAULT_MAX_RETENTION_DAYS, VAULT_MAX_RETENTION_DAYS),
        (VAULT_MIN_RETENTION_DAYS, VAULT_MIN_RETENTION_DAYS),
    ],
    tags_property: Some(VAULT_TAGS_PROPERTY),
};

/// The members `PutBackupVaultNotifications` takes, as (property, member) pairs — identical on
/// both sides (that operation's own `BackupVaultEvents` and `SNSTopicArn`).
const VAULT_NOTIFICATION_MEMBERS: &[(&str, &str)] = &[
    ("BackupVaultEvents", "BackupVaultEvents"),
    ("SNSTopicArn", "SNSTopicArn"),
];

/// The audit REPORT PLAN: every property of the type is a member of `CreateReportPlan` under the
/// same name, the nested `ReportDeliveryChannel` and `ReportSetting` structures included — that
/// model spells each of their members exactly as the property types spell them.
///
/// `UpdateReportPlan` takes the description, the delivery channel and the report setting, so a
/// changed declaration of any of them reaches the plan AWS Backup already holds. The plan's NAME
/// is the one property that call cannot change — it is the `@httpLabel` addressing the plan — so
/// a declaration restating it replaces the plan
/// ([`super::super::template::name_is_create_only`]), and the tags travel through that service's
/// own tagging calls ([`retag_backup_resource`]).
const REPORT_PLAN_CALLS: Calls = Calls {
    mapped_properties: &[
        "ReportDeliveryChannel",
        "ReportPlanDescription",
        REPORT_PLAN_NAME_PROPERTY,
        REPORT_PLAN_TAGS_PROPERTY,
        "ReportSetting",
    ],
    create_members: &[
        ("ReportDeliveryChannel", "ReportDeliveryChannel"),
        ("ReportPlanDescription", "ReportPlanDescription"),
        ("ReportSetting", "ReportSetting"),
    ],
    update_members: &[
        ("ReportDeliveryChannel", "ReportDeliveryChannel"),
        ("ReportPlanDescription", "ReportPlanDescription"),
        ("ReportSetting", "ReportSetting"),
    ],
    reported: &[
        (REPORT_PLAN_NAME_PROPERTY, REPORT_PLAN_NAME_PROPERTY),
        ("ReportPlanDescription", "ReportPlanDescription"),
    ],
    tags_property: Some(REPORT_PLAN_TAGS_PROPERTY),
};

/// The RESTORE TESTING plan: every property of the type but its tag set is a member of the
/// `RestoreTestingPlanForCreate` body `CreateRestoreTestingPlan` takes, under the same name.
///
/// `UpdateRestoreTestingPlan` takes every one of them except the plan's NAME, which "cannot be
/// changed after creation" (that member's own documentation) and is the `@httpLabel` addressing
/// the plan — so a declaration restating the name replaces the plan, and a changed schedule, a
/// changed window or a changed recovery-point selection reaches the plan that exists.
const RESTORE_TESTING_PLAN_CALLS: Calls = Calls {
    mapped_properties: &[
        "RecoveryPointSelection",
        RESTORE_TESTING_PLAN_NAME_PROPERTY,
        "ScheduleExpression",
        "ScheduleExpressionTimezone",
        "StartWindowHours",
        RESTORE_TESTING_PLAN_TAGS_PROPERTY,
    ],
    create_members: &[
        ("RecoveryPointSelection", "RecoveryPointSelection"),
        ("ScheduleExpression", "ScheduleExpression"),
        ("ScheduleExpressionTimezone", "ScheduleExpressionTimezone"),
        ("StartWindowHours", "StartWindowHours"),
    ],
    update_members: &[
        ("RecoveryPointSelection", "RecoveryPointSelection"),
        ("ScheduleExpression", "ScheduleExpression"),
        ("ScheduleExpressionTimezone", "ScheduleExpressionTimezone"),
        ("StartWindowHours", "StartWindowHours"),
    ],
    reported: &[
        (
            RESTORE_TESTING_PLAN_NAME_PROPERTY,
            RESTORE_TESTING_PLAN_NAME_PROPERTY,
        ),
        ("ScheduleExpression", "ScheduleExpression"),
        ("ScheduleExpressionTimezone", "ScheduleExpressionTimezone"),
        ("StartWindowHours", "StartWindowHours"),
    ],
    tags_property: None,
};

/// One SELECTION of such a plan: every property of the type but the plan's name is a member of
/// the `RestoreTestingSelectionForCreate` body `CreateRestoreTestingSelection` takes, under the
/// same name; the plan's name is that call's own `@httpLabel`.
///
/// `UpdateRestoreTestingSelection` takes the role, either resource filter, the metadata
/// overrides and the validation window, so a changed declaration of one of those reaches the
/// selection that exists. The plan, the selection's own name and the protected resource TYPE are
/// create-only — each is part of what identifies the selection or what it may never be
/// re-pointed at — so a declaration restating one replaces the selection
/// ([`super::super::template::replacement_properties`]). The type publishes no tag set.
const RESTORE_TESTING_SELECTION_CALLS: Calls = Calls {
    mapped_properties: &[
        "IamRoleArn",
        "ProtectedResourceArns",
        "ProtectedResourceConditions",
        "ProtectedResourceType",
        "RestoreMetadataOverrides",
        RESTORE_TESTING_PLAN_NAME_PROPERTY,
        RESTORE_TESTING_SELECTION_NAME_PROPERTY,
        "ValidationWindowHours",
    ],
    create_members: &[
        ("IamRoleArn", "IamRoleArn"),
        ("ProtectedResourceArns", "ProtectedResourceArns"),
        ("ProtectedResourceConditions", "ProtectedResourceConditions"),
        ("ProtectedResourceType", "ProtectedResourceType"),
        ("RestoreMetadataOverrides", "RestoreMetadataOverrides"),
        ("ValidationWindowHours", "ValidationWindowHours"),
    ],
    update_members: &[
        ("IamRoleArn", "IamRoleArn"),
        ("ProtectedResourceArns", "ProtectedResourceArns"),
        ("ProtectedResourceConditions", "ProtectedResourceConditions"),
        ("RestoreMetadataOverrides", "RestoreMetadataOverrides"),
        ("ValidationWindowHours", "ValidationWindowHours"),
    ],
    reported: &[
        (
            RESTORE_TESTING_PLAN_NAME_PROPERTY,
            RESTORE_TESTING_PLAN_NAME_PROPERTY,
        ),
        (
            RESTORE_TESTING_SELECTION_NAME_PROPERTY,
            RESTORE_TESTING_SELECTION_NAME_PROPERTY,
        ),
        ("IamRoleArn", "IamRoleArn"),
        ("ProtectedResourceType", "ProtectedResourceType"),
        ("ValidationWindowHours", "ValidationWindowHours"),
    ],
    tags_property: None,
};

/// The TIERING configuration: every property of the type but its tag set is a member of the
/// `TieringConfigurationInputForCreate` body `CreateTieringConfiguration` takes, under the same
/// name, the nested `ResourceSelection` entries included.
///
/// `UpdateTieringConfiguration` takes the vault the configuration applies to and the resource
/// selections, so a changed declaration of either reaches the configuration that exists. Its
/// NAME "cannot be changed after creation" (that member's own documentation) and is the
/// `@httpLabel` addressing it, so a declaration restating it replaces the configuration.
const TIERING_CONFIGURATION_CALLS: Calls = Calls {
    mapped_properties: &[
        VAULT_NAME_PROPERTY,
        "ResourceSelection",
        TIERING_CONFIGURATION_NAME_PROPERTY,
        TIERING_CONFIGURATION_TAGS_PROPERTY,
    ],
    create_members: &[
        (VAULT_NAME_PROPERTY, VAULT_NAME_PROPERTY),
        ("ResourceSelection", "ResourceSelection"),
    ],
    update_members: &[
        (VAULT_NAME_PROPERTY, VAULT_NAME_PROPERTY),
        ("ResourceSelection", "ResourceSelection"),
    ],
    reported: &[
        (
            TIERING_CONFIGURATION_NAME_PROPERTY,
            TIERING_CONFIGURATION_NAME_PROPERTY,
        ),
        (VAULT_NAME_PROPERTY, VAULT_NAME_PROPERTY),
    ],
    tags_property: Some(TIERING_CONFIGURATION_TAGS_PROPERTY),
};

impl Resource {
    /// The properties, members and reported record of one of the five.
    fn calls(self) -> &'static Calls {
        match self {
            Self::LogicallyAirGappedBackupVault => &AIR_GAPPED_VAULT_CALLS,
            Self::ReportPlan => &REPORT_PLAN_CALLS,
            Self::RestoreTestingPlan => &RESTORE_TESTING_PLAN_CALLS,
            Self::RestoreTestingSelection => &RESTORE_TESTING_SELECTION_CALLS,
            Self::TieringConfiguration => &TIERING_CONFIGURATION_CALLS,
        }
    }

    /// The property the type publishes the NAME of the resource in — the name every call of
    /// that service on it is addressed by, which is also the resource's physical id for the
    /// four types whose identity is that name.
    ///
    /// Read by this module's own tests, which hold every type's mapped set to carrying it: a
    /// type whose name property the arms do not map could be declared with a name that went
    /// nowhere.
    #[cfg(test)]
    fn name_property(self) -> &'static str {
        match self {
            Self::LogicallyAirGappedBackupVault => VAULT_NAME_PROPERTY,
            Self::ReportPlan => REPORT_PLAN_NAME_PROPERTY,
            Self::RestoreTestingPlan => RESTORE_TESTING_PLAN_NAME_PROPERTY,
            Self::RestoreTestingSelection => RESTORE_TESTING_SELECTION_NAME_PROPERTY,
            Self::TieringConfiguration => TIERING_CONFIGURATION_NAME_PROPERTY,
        }
    }

    /// The member AWS Backup answers this resource's ARN in, which is the one `Fn::GetAtt`
    /// attribute the type publishes for it — `None` for a SELECTION, which publishes none.
    fn arn_member(self) -> Option<&'static str> {
        match self {
            Self::LogicallyAirGappedBackupVault => Some(VAULT_ARN_MEMBER),
            Self::ReportPlan => Some(REPORT_PLAN_ARN_MEMBER),
            Self::RestoreTestingPlan => Some(RESTORE_TESTING_PLAN_ARN_MEMBER),
            Self::TieringConfiguration => Some(TIERING_CONFIGURATION_ARN_MEMBER),
            Self::RestoreTestingSelection => None,
        }
    }
}

/// Create the resource one of these declarations asks for, in AWS Backup itself — so a client
/// that deployed the stack reads it back through that service's own read for the handle the
/// stack published, rather than a `ResourceNotFoundException` for a resource nothing created.
///
/// The declaration IS the request ([`Calls::create_members`]), with the tag set CloudFormation
/// gives the resource beside the declaration's own sent as the tag map that create takes. The
/// resource is recorded in the service that OWNS it, so everything the declaration states is
/// resolved there exactly as it is for a client's own call.
pub(super) async fn create_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let calls = resource_kind.calls();
    refuse_unmapped_properties(resource, calls.mapped_properties)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut body = Map::new();
    copy_members(&properties, calls.create_members, &mut body);
    // The name the resource is created under is the physical id the naming rules computed for
    // every type whose identity IS that name: the one the declaration asked for, or the
    // generated one where it names the resource nowhere.
    let name = resource.physical_resource_id.clone();
    match resource_kind {
        Resource::LogicallyAirGappedBackupVault => {
            create_air_gapped_vault(ctx, region, resource, body, propagated).await
        }
        Resource::ReportPlan => {
            // The plan's physical id is the ARN AWS Backup mints, so the NAME it is created
            // under is the one the declaration asked for — or the one CloudFormation generated
            // for it, which the record's own name attribute carries ([`declared_name`]) — and
            // never that id.
            body.insert(
                REPORT_PLAN_NAME_PROPERTY.to_string(),
                Value::String(declared_name(resource)),
            );
            insert_tag_map(
                &mut body,
                REPORT_PLAN_TAGS_PROPERTY,
                &resource.properties,
                REPORT_PLAN_TAGS_PROPERTY,
                propagated,
            );
            let answered = call_backup(ctx, region, "POST", REPORT_PLANS_URI, Some(&body)).await?;
            // The plan's IDENTITY is that service's to mint: the ARN it answered carries a
            // uniquifier after the name, is the type's primary identifier — what its `Ref`
            // returns — and is what the stack publishes for the plan.
            let Some(arn) = reported_text(&answered, REPORT_PLAN_ARN_MEMBER) else {
                return Err(Refusal {
                    code: "InternalFailure".to_string(),
                    message: "AWS Backup answered a created report plan without an ARN"
                        .to_string(),
                });
            };
            Ok(Created {
                physical_resource_id: Some(arn.clone()),
                attributes: [(REPORT_PLAN_ARN_MEMBER.to_string(), arn)]
                    .into_iter()
                    .collect(),
            })
        }
        Resource::RestoreTestingPlan => {
            body.insert(
                RESTORE_TESTING_PLAN_NAME_PROPERTY.to_string(),
                Value::String(name),
            );
            let mut request = Map::new();
            request.insert(RESTORE_TESTING_PLAN_MEMBER.to_string(), Value::Object(body));
            insert_tag_map(
                &mut request,
                TAGS_MEMBER,
                &resource.properties,
                RESTORE_TESTING_PLAN_TAGS_PROPERTY,
                propagated,
            );
            let answered =
                call_backup(ctx, region, "PUT", RESTORE_TESTING_PLANS_URI, Some(&request)).await?;
            Ok(Created::attributes(reported_attribute(
                &answered,
                RESTORE_TESTING_PLAN_ARN_MEMBER,
            )))
        }
        Resource::RestoreTestingSelection => {
            let (plan, selection) = selection_address(&resource.properties, &resource.resource_type)?;
            body.insert(
                RESTORE_TESTING_SELECTION_NAME_PROPERTY.to_string(),
                Value::String(selection),
            );
            let mut request = Map::new();
            request.insert(
                RESTORE_TESTING_SELECTION_MEMBER.to_string(),
                Value::Object(body),
            );
            call_backup(
                ctx,
                region,
                "PUT",
                &restore_testing_selections_uri(&plan),
                Some(&request),
            )
            .await?;
            // The type publishes no `Fn::GetAtt` attribute: the pair that identifies the
            // selection is the whole of what the stack publishes for it.
            Ok(Created::attributes(BTreeMap::new()))
        }
        Resource::TieringConfiguration => {
            body.insert(
                TIERING_CONFIGURATION_NAME_PROPERTY.to_string(),
                Value::String(name),
            );
            let mut request = Map::new();
            request.insert(TIERING_CONFIGURATION_MEMBER.to_string(), Value::Object(body));
            insert_tag_map(
                &mut request,
                TIERING_CONFIGURATION_TAGS_PROPERTY,
                &resource.properties,
                TIERING_CONFIGURATION_TAGS_PROPERTY,
                propagated,
            );
            let answered = call_backup(
                ctx,
                region,
                "PUT",
                TIERING_CONFIGURATIONS_URI,
                Some(&request),
            )
            .await?;
            Ok(Created::attributes(reported_attribute(
                &answered,
                TIERING_CONFIGURATION_ARN_MEMBER,
            )))
        }
    }
}

/// Create the LOGICALLY AIR-GAPPED vault a declaration asks for, under the name it states (or
/// the one CloudFormation generated for it), which is the `@httpLabel` the create takes and the
/// handle every later call of that service on the vault addresses it by.
///
/// The declared resource policy and notification configuration are no members of the create at
/// all: each is a call of AWS Backup's own that a client makes next on the vault just created
/// ([`apply_vault_configuration`]), so a vault declared with one is deployed with it rather than
/// created without it. Where one of those calls is refused, the vault the create had already
/// made is removed again — the stack records no resource for it, so nothing else ever would.
async fn create_air_gapped_vault(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    mut body: Map<String, Value>,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let name = resource.physical_resource_id.clone();
    insert_tag_map(
        &mut body,
        VAULT_TAGS_PROPERTY,
        &resource.properties,
        VAULT_TAGS_PROPERTY,
        propagated,
    );
    let answered = call_backup(
        ctx,
        region,
        "PUT",
        &format!("{AIR_GAPPED_VAULTS_URI}/{}", percent_encoded(&name)),
        Some(&body),
    )
    .await?;
    if let Err(refusal) = apply_vault_configuration(ctx, region, &name, &resource.properties).await
    {
        let _ = delete_backup_vault(ctx, region, &name).await;
        return Err(refusal);
    }
    // The ARN AWS Backup minted and the state it answered the vault in are what it reported; the
    // key and the vault type are read off the vault once that service reports it available
    // ([`backup_resource_ready_attributes`]), those being values the create does not carry.
    let mut attributes = BTreeMap::new();
    for member in [VAULT_ARN_MEMBER, VAULT_STATE_MEMBER] {
        if let Some(value) = reported_text(&answered, member) {
            attributes.insert(member.to_string(), value);
        }
    }
    Ok(Created::attributes(attributes))
}

/// Apply the configurations a vault's declaration states that the create has no member for, each
/// through the call of AWS Backup's own that carries it, on the vault the create just made.
///
/// A property the declaration does not state asks for nothing, so nothing is called about it: a
/// vault declared without a policy carries none and one declared without notifications publishes
/// none, which is the state a vault a client created with the bare create is in.
async fn apply_vault_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    if let Some(declared) = properties.get(VAULT_ACCESS_POLICY_PROPERTY) {
        call_backup(
            ctx,
            region,
            "PUT",
            &vault_configuration_uri(name, VAULT_ACCESS_POLICY_SEGMENT),
            Some(&vault_access_policy(declared)),
        )
        .await?;
    }
    if let Some(declared) = properties.get(VAULT_NOTIFICATIONS_PROPERTY) {
        call_backup(
            ctx,
            region,
            "PUT",
            &vault_configuration_uri(name, VAULT_NOTIFICATIONS_SEGMENT),
            Some(&declared_notifications(declared)),
        )
        .await?;
    }
    Ok(())
}

/// The declared resource policy as the body `PutBackupVaultAccessPolicy` takes.
///
/// Its `Policy` member is modelled a STRING carrying "the backup vault access policy document in
/// JSON format", and CloudFormation accepts such a document as an inline object (JSON or YAML)
/// or as the text of one — so a document is rendered and text passes through
/// ([`document_text`]). A value that is no document at all is sent exactly as declared: that
/// service's own validation is what judges it.
fn vault_access_policy(declared: &Value) -> Map<String, Value> {
    let policy = document_text(declared).map_or_else(|| declared.clone(), Value::String);
    [("Policy".to_string(), policy)].into_iter().collect()
}

/// The declared notification configuration as the body `PutBackupVaultNotifications` takes: its
/// two members, each spelled as the property is ([`VAULT_NOTIFICATION_MEMBERS`]).
fn declared_notifications(declared: &Value) -> Map<String, Value> {
    match mapped_members(declared, VAULT_NOTIFICATION_MEMBERS) {
        Value::Object(members) => members,
        _ => Map::new(),
    }
}

/// Whether AWS Backup has finished bringing up the resource a stack created.
///
/// Two of the five have anything to wait for: an air-gapped vault's create answers it
/// `CREATING`, in which the vault holds no recovery point, and a report plan's answers it
/// `CREATE_IN_PROGRESS`, in which no report job of it would run. A restore testing plan, one of
/// its selections and a tiering configuration are complete the moment their call answers — none
/// of their reads carries a status at all — so each of those is ready with nothing asked of that
/// service.
pub(super) async fn backup_resource_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
    declared: Option<&Value>,
) -> Result<Readiness, Refusal> {
    match resource_kind {
        Resource::LogicallyAirGappedBackupVault => {
            let Some(vault) = read_vault(ctx, region, physical_resource_id).await? else {
                return Ok(Readiness::Failed(format!(
                    "AWS Backup holds no backup vault {physical_resource_id}"
                )));
            };
            let state = reported_text(&vault, VAULT_STATE_MEMBER).unwrap_or_default();
            if state == VAULT_AVAILABLE {
                return Ok(Readiness::Ready);
            }
            if state == VAULT_FAILED {
                return Ok(Readiness::Failed(format!(
                    "backup vault {physical_resource_id} is {VAULT_FAILED}"
                )));
            }
            Ok(Readiness::Pending(state))
        }
        Resource::ReportPlan => {
            let properties = declared.cloned().unwrap_or(Value::Null);
            let Some(plan) =
                read_report_plan(ctx, region, &properties, None, physical_resource_id).await?
            else {
                return Ok(Readiness::Failed(format!(
                    "AWS Backup holds no report plan {physical_resource_id}"
                )));
            };
            let status = reported_text(&plan, DEPLOYMENT_STATUS_MEMBER).unwrap_or_default();
            if status == DEPLOYMENT_COMPLETED {
                return Ok(Readiness::Ready);
            }
            Ok(Readiness::Pending(status))
        }
        Resource::RestoreTestingPlan
        | Resource::RestoreTestingSelection
        | Resource::TieringConfiguration => Ok(Readiness::Ready),
    }
}

/// The values a resource of one of these types publishes once AWS Backup reports it up.
///
/// Only an air-gapped vault has any: its key, its state and the kind of vault it is are all
/// values that service decides, and the state its create answered was the transient one — so the
/// four attributes the type publishes are read off the vault again once it is `AVAILABLE`, which
/// is what a stack output reading one publishes. Every other type publishes only what its create
/// answered.
pub(super) async fn backup_resource_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    if resource_kind != Resource::LogicallyAirGappedBackupVault {
        return Ok(BTreeMap::new());
    }
    let Some(vault) = read_vault(ctx, region, physical_resource_id).await? else {
        return Ok(BTreeMap::new());
    };
    let mut attributes = BTreeMap::new();
    for member in BACKUP_AIR_GAPPED_VAULT_ATTRIBUTES {
        if let Some(value) = reported_text(&vault, member) {
            attributes.insert((*member).to_string(), value);
        }
    }
    Ok(attributes)
}

/// Apply a CHANGED declaration to the resource the stack already has, through the one call of
/// AWS Backup's own that rewrites it — `UpdateReportPlan`, `UpdateRestoreTestingPlan`,
/// `UpdateRestoreTestingSelection` or `UpdateTieringConfiguration`, each addressed by the name
/// the resource was created under.
///
/// Every property each of those calls takes is a member of it under the same name
/// ([`Calls::update_members`]); every other property of the type is create-only, so a
/// declaration restating one replaces the resource rather than reaching here
/// ([`super::super::template::replacement_properties`]). The tags travel separately
/// ([`retag_backup_resource`]).
///
/// An air-gapped VAULT is the one of the five AWS Backup publishes no update for: what a vault
/// that exists can be given a new value for is exactly its resource policy and its
/// notifications, each carried by its own call ([`update_air_gapped_vault`]).
pub(super) async fn update_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let calls = resource_kind.calls();
    if let Value::Object(properties) = declared {
        if let Some(property) = unmapped_property(properties, calls.mapped_properties) {
            return Err(Refusal {
                code: NOT_IMPLEMENTED.to_string(),
                message: format!(
                    "this emulator does not apply the {property} property of {}",
                    resource.resource_type
                ),
            });
        }
    }
    if resource_kind == Resource::LogicallyAirGappedBackupVault {
        return update_air_gapped_vault(ctx, region, resource, declared).await;
    }
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut body = Map::new();
    copy_members(&properties, calls.update_members, &mut body);
    let uri = match resource_kind {
        Resource::ReportPlan => {
            let name = report_plan_name(
                ctx,
                region,
                declared,
                recorded_report_plan_name(resource).as_deref(),
                &resource.physical_resource_id,
            )
            .await?;
            report_plan_uri(&name)
        }
        Resource::RestoreTestingPlan => {
            let request = wrapped(RESTORE_TESTING_PLAN_MEMBER, body);
            body = request;
            restore_testing_plan_uri(&resource.physical_resource_id)
        }
        Resource::RestoreTestingSelection => {
            let request = wrapped(RESTORE_TESTING_SELECTION_MEMBER, body);
            body = request;
            let (plan, selection) = selection_address(declared, &resource.resource_type)?;
            restore_testing_selection_uri(&plan, &selection)
        }
        Resource::TieringConfiguration | Resource::LogicallyAirGappedBackupVault => {
            let request = wrapped(TIERING_CONFIGURATION_MEMBER, body);
            body = request;
            tiering_configuration_uri(&resource.physical_resource_id)
        }
    };
    let answered = call_backup(ctx, region, "PUT", &uri, Some(&body)).await?;
    // Each of those updates answers the resource's ARN again, which is the one attribute each of
    // these types publishes; a change cannot move it, so this reports what that service answered
    // rather than computing anything.
    let attributes = resource_kind
        .arn_member()
        .map(|member| reported_attribute(&answered, member))
        .unwrap_or_default();
    Ok(Some(Created::attributes(attributes)))
}

/// Apply a changed declaration to the air-gapped vault the stack already has: its resource
/// policy and its notification configuration, the two configurations AWS Backup carries on a
/// call of its own, re-applied where the declarations differ and REMOVED through that
/// configuration's own delete where this declaration no longer states them.
async fn update_air_gapped_vault(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let name = &resource.physical_resource_id;
    for (property, segment) in [
        (VAULT_ACCESS_POLICY_PROPERTY, VAULT_ACCESS_POLICY_SEGMENT),
        (VAULT_NOTIFICATIONS_PROPERTY, VAULT_NOTIFICATIONS_SEGMENT),
    ] {
        if resource.properties.get(property) == declared.get(property) {
            continue;
        }
        let uri = vault_configuration_uri(name, segment);
        match declared.get(property) {
            Some(wanted) if property == VAULT_ACCESS_POLICY_PROPERTY => {
                call_backup(ctx, region, "PUT", &uri, Some(&vault_access_policy(wanted))).await?;
            }
            Some(wanted) => {
                call_backup(
                    ctx,
                    region,
                    "PUT",
                    &uri,
                    Some(&declared_notifications(wanted)),
                )
                .await?;
            }
            None => {
                call_backup(ctx, region, "DELETE", &uri, None).await?;
            }
        }
    }
    // The vault's name, its ARN, its key, its state and its type are all values a change cannot
    // move, so the update reports no attribute of its own.
    Ok(Some(Created::attributes(BTreeMap::new())))
}

/// Bring the tags of a resource one of these types declares to the ones this deployment gives
/// it, through AWS Backup's own `TagResource` and `UntagResource`.
///
/// Each create's tag map applies to the resource that call creates and to no resource that
/// already exists, so this is where the set a resource is to end up carrying — the stack's own
/// tags included — is reconciled. Where the two already agree nothing is called, which is what
/// makes this safe to ask on every deployment; a resource that service no longer holds has no
/// tags to reconcile.
///
/// Those calls address a resource of that service by its ARN rather than by the name its own
/// operations take, which is why the ARN the stack published for the resource is resolved first
/// ([`backup_resource_arn`]). A SELECTION publishes no tag set, so it has nothing to reconcile.
pub(super) async fn retag_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(tags_property) = resource_kind.calls().tags_property else {
        return Ok(());
    };
    let Some(arn) = backup_resource_arn(ctx, region, resource_kind, resource).await? else {
        return Ok(());
    };
    let answered = match call_backup(
        ctx,
        region,
        "GET",
        &backup_tags_uri(BACKUP_TAGS_URI, &arn),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That service answers a resource's tags as the MAP its tag write takes them in, so one
    // reader serves both sides.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(&backup_declared_tags(declared, tags_property), propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let request: Map<String, Value> =
            [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                .into_iter()
                .collect();
        call_backup(
            ctx,
            region,
            "POST",
            &backup_tags_uri(BACKUP_TAGS_URI, &arn),
            Some(&request),
        )
        .await?;
    }
    if !removed.is_empty() {
        let request: Map<String, Value> =
            [(TAG_KEY_LIST_MEMBER.to_string(), tag_keys_as_list(&removed))]
                .into_iter()
                .collect();
        call_backup(
            ctx,
            region,
            "POST",
            &backup_tags_uri(BACKUP_UNTAG_URI, &arn),
            Some(&request),
        )
        .await?;
    }
    Ok(())
}

/// The ARN AWS Backup minted for the resource a record names: the value the type publishes as
/// its own ARN attribute, which the stack already records, and otherwise that service's own
/// report of the resource. `None` for a resource it no longer holds, which is nothing to
/// reconcile, and for a SELECTION, which no ARN of its own identifies.
async fn backup_resource_arn(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<String>, Refusal> {
    let Some(member) = resource_kind.arn_member() else {
        return Ok(None);
    };
    if let Some(arn) = resource.attributes.get(member) {
        return Ok(Some(arn.clone()));
    }
    Ok(read_backup_resource(ctx, region, resource_kind, resource)
        .await?
        .and_then(|record| reported_text(&record, member)))
}

/// Delete the resource a stack created, by the handle it was created under: a name for four of
/// the five types, and the plan-and-selection pair for a selection. A resource AWS Backup no
/// longer holds is already in the state the delete asks for, judged on the error CODE and never
/// on a message, which carries the request's own values.
pub(super) async fn delete_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = match resource_kind {
        Resource::LogicallyAirGappedBackupVault => {
            // Every vault operation but the create addresses a vault under the one
            // `/backup-vaults/{BackupVaultName}` label, whatever kind of vault it is, so the
            // delete is the one [`super::platform_services`] already makes.
            return delete_backup_vault(ctx, region, &resource.physical_resource_id).await;
        }
        Resource::ReportPlan => report_plan_uri(
            &report_plan_name(
                ctx,
                region,
                &resource.properties,
                recorded_report_plan_name(resource).as_deref(),
                &resource.physical_resource_id,
            )
            .await?,
        ),
        Resource::RestoreTestingPlan => restore_testing_plan_uri(&resource.physical_resource_id),
        Resource::RestoreTestingSelection => {
            let (plan, selection) =
                selection_address(&resource.properties, &resource.resource_type)?;
            restore_testing_selection_uri(&plan, &selection)
        }
        Resource::TieringConfiguration => tiering_configuration_uri(&resource.physical_resource_id),
    };
    match call_backup(ctx, region, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as AWS Backup reports it, for drift detection: that service's
/// own read of the handle the stack published, projected onto the property names the type
/// declares ([`Calls::reported`]). A resource it no longer holds was deleted, which is what
/// `None` reports.
pub(super) async fn describe_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    Ok(read_backup_resource(ctx, region, resource_kind, resource)
        .await?
        .map(|record| reported_as_properties(&record, resource_kind.calls().reported)))
}

/// The record AWS Backup holds for ONE of these resources, or `None` where it holds none
/// (`ResourceNotFoundException`, judged on the CODE and never on a message).
///
/// Each read answers the record under a member of its own for the three WRAPPED types and the
/// report plan, and flat for a vault, so the record this answers is the resource's own either
/// way.
async fn read_backup_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (uri, member) = match resource_kind {
        Resource::LogicallyAirGappedBackupVault => {
            return read_vault(ctx, region, &resource.physical_resource_id).await;
        }
        Resource::ReportPlan => {
            return read_report_plan(
                ctx,
                region,
                &resource.properties,
                recorded_report_plan_name(resource).as_deref(),
                &resource.physical_resource_id,
            )
            .await;
        }
        Resource::RestoreTestingPlan => (
            restore_testing_plan_uri(&resource.physical_resource_id),
            RESTORE_TESTING_PLAN_MEMBER,
        ),
        Resource::RestoreTestingSelection => {
            let (plan, selection) =
                selection_address(&resource.properties, &resource.resource_type)?;
            (
                restore_testing_selection_uri(&plan, &selection),
                RESTORE_TESTING_SELECTION_MEMBER,
            )
        }
        Resource::TieringConfiguration => (
            tiering_configuration_uri(&resource.physical_resource_id),
            TIERING_CONFIGURATION_MEMBER,
        ),
    };
    match call_backup(ctx, region, "GET", &uri, None).await {
        Ok(answered) => Ok(answered.get(member).cloned()),
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The vault record `DescribeBackupVault` holds under `name`, whose members it answers FLAT, or
/// `None` where that service holds no such vault.
async fn read_vault(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
) -> Result<Option<Value>, Refusal> {
    match call_backup(ctx, region, "GET", &backup_vault_uri(name), None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The report plan record `DescribeReportPlan` holds for the plan a resource names, or `None`
/// where that service holds none.
async fn read_report_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
    recorded: Option<&str>,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let name = report_plan_name(ctx, region, properties, recorded, physical_resource_id).await?;
    match call_backup(ctx, region, "GET", &report_plan_uri(&name), None).await {
        Ok(answered) => Ok(answered.get(REPORT_PLAN_MEMBER).cloned()),
        Err(refusal) if refusal.code == BACKUP_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The NAME the report plan a resource record names was created under: the `@httpLabel` its
/// read, its update and its delete each take.
///
/// The plan's physical id is the ARN AWS Backup minted for it, which carries a uniquifier after
/// the name, so the name is the declaration's own where it states one — a `ReportPlanName` is
/// create-only, so the value the declaration carries is the name in force. A declaration that
/// states none was created under the name CloudFormation generated, which the stack's own
/// record of the resource carries (`recorded`); where neither is at hand it is read off that
/// service's own list of the account's plans, by that ARN. A plan the list does not carry is one
/// that service no longer holds, so the ARN is passed through for the read or the delete to
/// answer not-found for.
async fn report_plan_name(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    properties: &Value,
    recorded: Option<&str>,
    physical_resource_id: &str,
) -> Result<String, Refusal> {
    if let Some(declared) = declared_text(properties, REPORT_PLAN_NAME_PROPERTY) {
        return Ok(declared);
    }
    if let Some(recorded) = recorded.filter(|recorded| !recorded.is_empty()) {
        return Ok(recorded.to_string());
    }
    let answered = call_backup(ctx, region, "GET", REPORT_PLANS_URI, None).await?;
    let named = answered
        .get(REPORT_PLANS_MEMBER)
        .and_then(Value::as_array)
        .and_then(|plans| {
            plans
                .iter()
                .find(|plan| {
                    reported_text(plan, REPORT_PLAN_ARN_MEMBER).as_deref()
                        == Some(physical_resource_id)
                })
                .and_then(|plan| reported_text(plan, REPORT_PLAN_NAME_PROPERTY))
        });
    Ok(named.unwrap_or_else(|| physical_resource_id.to_string()))
}

/// The name the STACK recorded for a report plan: the `ReportPlanName` the uniform return-value
/// convention reads off a resource's computed name, which for this type is the name the plan was
/// created under rather than its physical id
/// ([`super::super::template::name_attributes`]).
fn recorded_report_plan_name(resource: &StoredResource) -> Option<String> {
    resource
        .attributes
        .get(REPORT_PLAN_NAME_PROPERTY)
        .filter(|name| !name.is_empty())
        .cloned()
}

/// The plan and the selection one SELECTION record is addressed by: the two properties its
/// declaration states, which are also the two halves of its physical id. A declaration carrying
/// neither names no selection any call of that service could address, so it is refused here.
fn selection_address(properties: &Value, resource_type: &str) -> Result<(String, String), Refusal> {
    let plan = declared_text(properties, RESTORE_TESTING_PLAN_NAME_PROPERTY);
    let selection = declared_text(properties, RESTORE_TESTING_SELECTION_NAME_PROPERTY);
    match (plan, selection) {
        (Some(plan), Some(selection)) => Ok((plan, selection)),
        (plan, _) => Err(Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "Property {} cannot be empty for resource of type {resource_type}",
                match plan {
                    Some(_) => RESTORE_TESTING_SELECTION_NAME_PROPERTY,
                    None => RESTORE_TESTING_PLAN_NAME_PROPERTY,
                }
            ),
        }),
    }
}

/// One evaluated scalar property of a property document as the text an API member takes, with an
/// empty string read as a property the declaration did not really state — the same rule
/// [`property`] applies to a stored resource's own document.
fn declared_text(properties: &Value, name: &str) -> Option<String> {
    properties
        .get(name)
        .and_then(crate::state::scalar_text)
        .filter(|text| !text.is_empty())
}

/// A request body WRAPPED in the one member the owning operation takes it under.
fn wrapped(member: &str, body: Map<String, Value>) -> Map<String, Value> {
    [(member.to_string(), Value::Object(body))]
        .into_iter()
        .collect()
}

/// The URI that addresses ONE report plan (`/audit/report-plans/{ReportPlanName}`), ONE restore
/// testing plan (`/restore-testing/plans/{RestoreTestingPlanName}`), the SELECTIONS of such a
/// plan, ONE of those selections and ONE tiering configuration
/// (`/tiering-configurations/{TieringConfigurationName}`) — each `@httpLabel` percent-encoded as
/// a non-greedy label is sent, so a name outside the called model's own pattern is refused by
/// that operation rather than addressing a different resource.
fn report_plan_uri(name: &str) -> String {
    format!("{REPORT_PLANS_URI}/{}", percent_encoded(name))
}

fn restore_testing_plan_uri(name: &str) -> String {
    format!("{RESTORE_TESTING_PLANS_URI}/{}", percent_encoded(name))
}

fn restore_testing_selections_uri(plan: &str) -> String {
    format!("{}/selections", restore_testing_plan_uri(plan))
}

fn restore_testing_selection_uri(plan: &str, selection: &str) -> String {
    format!(
        "{}/{}",
        restore_testing_selections_uri(plan),
        percent_encoded(selection)
    )
}

fn tiering_configuration_uri(name: &str) -> String {
    format!("{TIERING_CONFIGURATIONS_URI}/{}", percent_encoded(name))
}

/// The URI that addresses ONE configuration of a vault: the segment under the vault's own URI
/// that call binds ([`VAULT_ACCESS_POLICY_SEGMENT`], [`VAULT_NOTIFICATIONS_SEGMENT`]).
fn vault_configuration_uri(name: &str, segment: &str) -> String {
    format!("{}/{segment}", backup_vault_uri(name))
}

/// One attribute read off what a create or an update answered, or the empty set where that
/// service answered no value for it — the stack publishes what the resource really has or
/// nothing at all, never a guess.
fn reported_attribute(answered: &Value, member: &str) -> BTreeMap<String, String> {
    reported_text(answered, member)
        .map(|value| (member.to_string(), value))
        .into_iter()
        .collect()
}

/// The tag MAP one of these creates takes, written into `request` under `member` — the
/// declaration's own tags beside the ones CloudFormation gives the resource ([`tags_of`]).
///
/// Each of those maps is modelled with at least one entry, so an untagged resource carries no
/// map at all rather than an empty one.
fn insert_tag_map(
    request: &mut Map<String, Value>,
    member: &str,
    properties: &Value,
    tags_property: &str,
    propagated: &[(String, String)],
) {
    let tags = tags_of(&backup_declared_tags(properties, tags_property), propagated);
    if tags.is_empty() {
        return;
    }
    request.insert(member.to_string(), Value::Object(tags_as_map(&tags)));
}

/// Call one AWS Backup operation in process, on the `restJson1` wire that service publishes:
/// every operation binds to a method and a URI of its own, and the calls are signed under the
/// one signing name that service's model declares.
async fn call_backup(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Map<String, Value>>,
) -> Result<Value, Refusal> {
    let body = body.map(|body| Value::Object(body.clone()));
    call_rest_json(
        ctx,
        BACKUP_SIGNING_NAME,
        region,
        method,
        uri,
        body.as_ref(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this family registers is a type a template may DECLARE: a registered type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms that provision it.
    #[test]
    fn every_registered_type_is_recognized() {
        for resource_type in EVERY_BACKUP_RESOURCE_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
                 it does not"
            );
        }
    }

    /// And it is a type something PROVISIONS: a recognised type with no provisioner would deploy
    /// as declared-only, and a client that deployed it would read nothing back from the control
    /// plane that is supposed to own it.
    #[test]
    fn every_registered_type_has_a_provisioner() {
        for resource_type in EVERY_BACKUP_RESOURCE_TYPE {
            assert!(
                resource_of(resource_type).is_some()
                    && crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected a provisioner, got none"
            );
        }
    }

    /// Every property an arm maps onto a create or an update, every property it reports back,
    /// every tag property it reads and the name property it addresses the resource by is one the
    /// type publishes — so the request a declaration builds and the configuration drift compares
    /// cannot drift from the mapped list.
    #[test]
    fn mapped_members_are_published_properties() {
        for resource_type in EVERY_BACKUP_RESOURCE_TYPE {
            let resource_kind =
                resource_of(resource_type).expect("every registered type has a kind");
            let calls = resource_kind.calls();
            for (property, _) in calls
                .create_members
                .iter()
                .chain(calls.update_members)
                .chain(calls.reported)
            {
                assert!(
                    calls.mapped_properties.contains(property),
                    "case {resource_type:?}: expected {property:?} to be a property the type \
                     publishes, the mapped list is {:?}",
                    calls.mapped_properties
                );
            }
            for property in calls
                .tags_property
                .into_iter()
                .chain([resource_kind.name_property()])
            {
                assert!(
                    calls.mapped_properties.contains(&property),
                    "case {resource_type:?}: expected {property:?} to be a property the type \
                     publishes, the mapped list is {:?}",
                    calls.mapped_properties
                );
            }
        }
    }

    /// One resource is addressed by its OWN label, percent-encoded as a non-greedy label is
    /// sent: a name carrying a character that would otherwise be read as URI structure addresses
    /// the resource the declaration named rather than another one.
    #[test]
    fn one_resource_is_addressed_by_its_own_label() {
        for (built, expected) in [
            (report_plan_uri("A_b1"), "/audit/report-plans/A_b1"),
            (
                restore_testing_plan_uri("plan one"),
                "/restore-testing/plans/plan%20one",
            ),
            (
                restore_testing_selection_uri("plan", "sel/ection"),
                "/restore-testing/plans/plan/selections/sel%2Fection",
            ),
            (
                tiering_configuration_uri("cfg_1"),
                "/tiering-configurations/cfg_1",
            ),
            (
                vault_configuration_uri("vault", VAULT_ACCESS_POLICY_SEGMENT),
                "/backup-vaults/vault/access-policy",
            ),
        ] {
            assert_eq!(
                built, expected,
                "case {expected:?}: expected the operation's own URI, got {built:?}"
            );
        }
    }
}
