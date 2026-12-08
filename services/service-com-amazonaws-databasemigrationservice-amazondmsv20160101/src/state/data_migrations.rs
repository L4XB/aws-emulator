// SPDX-License-Identifier: CC0-1.0

//! The data migrations the account holds: the record `CreateDataMigration` persists and
//! `DescribeDataMigrations` reports, plus the readings every operation that names one
//! shares.
//!
//! A data migration belongs to ONE migration project — `CreateDataMigration` takes a
//! `MigrationProjectIdentifier`, "an identifier for the migration project" — so the record
//! holds the project's ARN and nothing else about it, and every reading resolves the project
//! out of the store that OWNS it ([`super::migration_projects`]).
//!
//! A later operation names a migration by its `DataMigrationIdentifier`, which is "the
//! identifier (name or ARN) of the data migration" (`DeleteDataMigration`), so both handles
//! are resolved in ONE place ([`DataMigrationRecord::named_by`]) and a name can name at most
//! one migration of the account.
//!
//! The create allocates nothing that runs: a data migration moves data only while
//! `StartDataMigration` has it running, so it is complete from the call that created it and
//! carries no statistics until something has run ([`DataMigrationRecord::to_shape`]). There
//! is therefore no transition the clock owes a created migration.

use std::time::SystemTime;

use crate::ops::types::{
    DataMigration, DataMigrationSettings, SourceDataSetting, Tag, TargetDataSetting,
};

use super::{tstamp, ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State};

/// The resource-type field a DMS data migration's ARN carries, which is the one the IAM
/// resource type for it publishes:
/// `arn:aws:dms:<region>:<account>:data-migration:<id>`.
pub const DATA_MIGRATION_RESOURCE_TYPE: &str = "data-migration";

/// How many data migrations this emulator holds at once.
///
/// The emulator keeps every migration in memory for the life of the process and
/// `CreateDataMigration` is the only operation that adds one, so the store keeps a ceiling
/// on itself and reports reaching it as the quota the operation models
/// (`ResourceQuotaExceededFault`). DMS publishes no number for this resource, so the ceiling
/// is this emulator's own.
pub const MAX_DATA_MIGRATIONS: usize = 100;

/// The longest `DataMigrationName` DMS accepts: "Length must be from 1 to 255 characters"
/// (`CreateDataMigration$DataMigrationName`).
pub const DATA_MIGRATION_NAME_MAX_LEN: usize = 255;

/// The status a data migration that is not moving data carries, which is what a created one
/// is reported in.
///
/// A data migration runs only while `StartDataMigration` has it running — the create
/// allocates nothing and starts nothing — so a migration nobody has started yet is not
/// running, and the status it is reported in is the one it returns to when a run of it is
/// stopped (`StopDataMigration`). The `DataMigrationStatus` member is a plain string that
/// publishes no catalog of values, so this is the one value this emulator reports until an
/// operation that runs a migration is implemented.
pub const DATA_MIGRATION_STOPPED: &str = "STOPPED";

/// What DMS answers a `DataMigrationName` another data migration of the account already
/// holds.
///
/// A name is one of the two handles a `DataMigrationIdentifier` resolves, so it names ONE
/// migration of the account: the refusal reports the name the caller sent and the migration
/// that holds it. DMS words this verdict per resource KIND and publishes no template to
/// derive one sentence from another — the data provider's quotes the identifier
/// ([`super::data_provider_identifier_in_use_message`]) where the instance profile's quotes
/// nothing ([`super::INSTANCE_PROFILE_NAME_IN_USE_MESSAGE`]) — so this one is worded as the
/// migration project's sibling sentence is
/// ([`super::migration_project_name_in_use_message`]) until a recorded answer says what DMS
/// answers for a data migration.
pub fn data_migration_name_in_use_message(name: &str, existing_arn: &str) -> String {
    format!("data migration {name} already exists as {existing_arn}")
}

/// What DMS answers a `DescribeDataMigrations` whose `Filters` select no data migration of
/// the account.
///
/// Fixed text, with no variable part: the filters the request carried are not quoted back,
/// and neither is the identifier one of them named — the same shape as the sentence the
/// sibling reports answer ([`super::NO_MIGRATION_PROJECT_MATCHES_MESSAGE`],
/// [`super::NO_DATA_PROVIDER_MATCHES_MESSAGE`]), worded for the resource this one is about.
pub const NO_DATA_MIGRATION_MATCHES_MESSAGE: &str =
    "DMS can't find data migration that match the provided filters. Change the filter \
     values, and try again.";

/// One data migration.
#[derive(Debug, Clone)]
pub struct DataMigrationRecord {
    /// The migration's ARN,
    /// `arn:aws:dms:<region>:<account>:data-migration:<resource id>`, which is what
    /// `DataMigrationArn` reports.
    pub arn: String,
    /// The user-friendly name the caller gave the migration, if any. A later operation can
    /// name the migration by it, so at most one migration of the account carries a given
    /// name.
    pub name: Option<String>,
    /// The ARN of the migration project the migration belongs to.
    pub migration_project_arn: String,
    /// "The Amazon Resource Name (ARN) for the service access role that you want to use to
    /// create the data migration", as the request supplied it.
    pub service_access_role_arn: String,
    /// Whether the migration is "full-load only, change data capture (CDC) only, or
    /// full-load and CDC" — one of the `MigrationTypeValue` values the model publishes.
    pub migration_type: String,
    /// "The number of parallel jobs that trigger parallel threads to unload the tables from
    /// the source, and then load them to the target", as the request supplied it. The member
    /// publishes no default, so a migration created without it carries none.
    pub number_of_jobs: Option<i32>,
    /// Whether the caller asked for CloudWatch logs, which is what
    /// `DataMigrationSettings$CloudwatchLogsEnabled` reports. The member publishes no
    /// default, so a migration created without it carries none.
    pub cloudwatch_logs_enabled: Option<bool>,
    /// "An optional JSON string specifying what tables, views, and schemas to include or
    /// exclude from the migration", as the request supplied it.
    pub selection_rules: Option<String>,
    /// "Information about the source data provider", as the request carried them — a
    /// migration created without the member carries none, since the model publishes no
    /// default for it.
    pub source_data_settings: Option<Vec<SourceDataSetting>>,
    /// "Information about the target data provider", as the request carried them — a
    /// migration created without the member carries none, since the model publishes no
    /// default for it.
    pub target_data_settings: Option<Vec<TargetDataSetting>>,
    /// The status the migration is in, which is [`DATA_MIGRATION_STOPPED`] for one nothing
    /// has run.
    pub status: String,
    /// When `CreateDataMigration` minted it, which is what `DataMigrationCreateTime`
    /// reports.
    pub create_time: SystemTime,
    /// The migration's tags, as the create supplied them.
    pub tags: Vec<Tag>,
    /// Bumped once per created resource, so a describe can scan in creation order.
    pub sequence: u64,
}

impl DataMigrationRecord {
    /// Whether `identifier` names THIS migration: "the identifier (name or ARN) of the data
    /// migration" (`DeleteDataMigration$DataMigrationIdentifier`), which is the handle every
    /// operation that takes a `DataMigrationIdentifier` resolves.
    pub fn named_by(&self, identifier: &str) -> bool {
        self.arn == identifier || self.name.as_deref() == Some(identifier)
    }

    /// This record as the modelled `DataMigration` shape: every member that shape declares,
    /// and nothing else.
    ///
    /// `without_settings` is the describe's "option to set to avoid returning information
    /// about settings", which defaults to false — so a reading that does not ask for them to
    /// be left out reports the settings the create resolved. A member the request left out
    /// and DMS publishes no default for is reported only where the migration carries it, and
    /// a migration nothing has run carries neither statistics nor a start or end instant, so
    /// a reading says "it has none" rather than reporting zeroes nothing counted.
    pub fn to_shape(&self, without_settings: bool) -> DataMigration {
        DataMigration {
            data_migration_name: self.name.clone(),
            data_migration_arn: Some(self.arn.clone()),
            data_migration_create_time: Some(tstamp(self.create_time)),
            // A migration nothing has started has neither instant, and nothing this
            // emulator runs sets them yet.
            data_migration_start_time: None,
            data_migration_end_time: None,
            service_access_role_arn: Some(self.service_access_role_arn.clone()),
            migration_project_arn: Some(self.migration_project_arn.clone()),
            data_migration_type: Some(self.migration_type.clone()),
            data_migration_settings: (!without_settings).then(|| DataMigrationSettings {
                number_of_jobs: self.number_of_jobs,
                cloudwatch_logs_enabled: self.cloudwatch_logs_enabled,
                selection_rules: self.selection_rules.clone(),
            }),
            source_data_settings: self.source_data_settings.clone(),
            target_data_settings: self.target_data_settings.clone(),
            // Statistics are the accounting of a RUN: a migration nothing has run has none
            // to report, so a reading gets none whether or not it asked for them to be left
            // out (`DescribeDataMigrations$WithoutStatistics`).
            data_migration_statistics: None,
            data_migration_status: Some(self.status.clone()),
            // The addresses and ranges a running migration occupies, and the two sentences
            // a failed or stopped one carries: nothing has run this migration, so it holds
            // none of them.
            public_ip_addresses: None,
            data_migration_cidr_blocks: None,
            last_failure_message: None,
            stop_reason: None,
        }
    }
}

impl ComAmazonawsDatabasemigrationserviceAmazondmsv20160101State {
    /// The data migrations this emulator holds, oldest first.
    ///
    /// A data migration carries a creation sequence for the same reason a migration project
    /// does: two readings of an unchanged account have to list the same migrations in the
    /// same order, which is what a paged describe resumes against.
    pub fn ordered_data_migrations(&self) -> Vec<&DataMigrationRecord> {
        let mut records: Vec<&DataMigrationRecord> = self.data_migrations.values().collect();
        records.sort_by_key(|record| record.sequence);
        records
    }

    /// The data migration a `DataMigrationIdentifier` names, or `None` when the account
    /// holds none by either handle.
    pub fn data_migration_named(&self, identifier: &str) -> Option<&DataMigrationRecord> {
        self.data_migrations
            .values()
            .find(|record| record.named_by(identifier))
    }
}
