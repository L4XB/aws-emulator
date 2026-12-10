// SPDX-License-Identifier: CC0-1.0

//! The AUTOMATED BACKUP of a DB CLUSTER: what `DescribeDBClusterAutomatedBackups` reports
//! and `DeleteDBClusterAutomatedBackup` removes.
//!
//! `DBClusterAutomatedBackup` is "an automated backup of a DB cluster … and the database
//! cluster properties that existed at the time you deleted the source cluster", and the one
//! status its member publishes says which clusters have one that OUTLIVES them: `retained`
//! — "automated backups for deleted clusters". So, exactly as on the DB instance side
//! ([`super::instance_automated_backups`]), one report has two sources and one projection
//! over both:
//!
//! * a LIVE cluster that keeps continuous backups has an `active` backup, projected from the
//!   cluster's own record ([`DbClusterRecord::automated_backup_to_wire`]), so the two can
//!   never disagree about the cluster's properties;
//! * a DELETED cluster leaves a [`RetainedClusterBackupRecord`] behind — the properties it
//!   had when the delete was accepted — which the store keeps until
//!   `DeleteDBClusterAutomatedBackup` removes it.
//!
//! The retained records are bounded: at most [`RETAINED_CLUSTER_BACKUP_QUOTA_PER_REGION`]
//! per Region, which is the quota `DeleteDBCluster`'s own
//! `DBClusterAutomatedBackupQuotaExceededFault` reports.

use super::*;

/// `retained` — "automated backups for deleted clusters", the status of the backup a delete
/// kept after the cluster itself is gone (`DBClusterAutomatedBackup$Status`).
pub const DB_CLUSTER_AUTOMATED_BACKUP_STATUS_RETAINED: &str = "retained";

/// The status the automated backup reports once a delete of it has been accepted: the
/// backup is on its way out, so it is no longer one a restore can read. It is what
/// `DeleteDBClusterAutomatedBackup` answers with, the same way `DeleteDBSnapshot` answers
/// with the `deleted` of a DB snapshot ([`SNAPSHOT_STATUS_DELETED`]).
pub const DB_CLUSTER_AUTOMATED_BACKUP_STATUS_DELETED: &str = "deleted";

/// How many RETAINED cluster automated backups one Region may hold.
///
/// `DeleteDBCluster` models `DBClusterAutomatedBackupQuotaExceededFault` — "the quota for
/// retained automated backups was exceeded" — so the bound is the Region's DB cluster quota
/// ([`DB_CLUSTER_QUOTA_PER_REGION`]), and reaching it is that fault rather than a store that
/// grows without end.
pub const RETAINED_CLUSTER_BACKUP_QUOTA_PER_REGION: usize = DB_CLUSTER_QUOTA_PER_REGION;

/// How many `DbClusterResourceId`s one Region remembers having HELD a cluster automated
/// backup for after it holds that backup no more
/// ([`ComAmazonawsRdsAmazonrdsv19State::forget_cluster_automated_backup`]).
///
/// A Region retires more clusters over its life than it holds backups of at once, so the
/// bound is not the retained-backup quota itself but that quota's worth of clusters retired
/// many times over; once it is reached the OLDEST id a Region remembers makes way for the
/// newest, so what a caller stores here cannot grow without end.
pub const FORGOTTEN_CLUSTER_BACKUP_IDS_PER_REGION: usize =
    RETAINED_CLUSTER_BACKUP_QUOTA_PER_REGION * 16;

/// A RETAINED cluster automated backup: the properties of a DB cluster that has been deleted
/// with `DeleteAutomatedBackups` turned off, kept after the cluster itself is gone.
///
/// Every member is copied from the cluster at the instant its delete was accepted — "the
/// database cluster properties that existed at the time you deleted the source cluster" —
/// because the cluster record is dropped from the store once the delete runs its course and
/// the backup must still report the cluster it was taken of.
#[derive(Debug, Clone)]
pub struct RetainedClusterBackupRecord {
    /// `DbClusterResourceId`: "the resource ID for the source DB cluster, which can't be
    /// changed and which is unique to an Amazon Web Services Region" — what this record is
    /// keyed by, and the one member `DeleteDBClusterAutomatedBackup` names it by.
    pub resource_id: String,
    /// `DBClusterIdentifier`: "the identifier for the source DB cluster".
    pub identifier: String,
    /// The Region the source cluster was created in: the scope of the backup and of the ARNs
    /// it reports.
    pub region: String,
    /// When the delete that retained this backup was accepted: the LATEST instant the backup
    /// covers, since nothing was written to the cluster after it.
    pub retained_at: ::aws_smithy_types::DateTime,
    /// `ClusterCreateTime`, `BackupRetentionPeriod`, `Engine`, … — the rest of the source
    /// cluster's properties this backup reports, each copied from its record.
    pub cluster_create_time: ::aws_smithy_types::DateTime,
    pub backup_retention_period: i32,
    pub preferred_backup_window: String,
    pub engine: String,
    pub engine_version: Option<String>,
    pub engine_mode: String,
    pub master_username: Option<String>,
    pub availability_zones: Vec<String>,
    pub port: i32,
    pub allocated_storage: Option<i32>,
    pub storage_encrypted: bool,
    pub storage_encryption_type: String,
    pub storage_type: Option<String>,
    pub iops: Option<i32>,
    pub kms_key_id: Option<String>,
    pub iam_database_authentication_enabled: bool,
}

impl RetainedClusterBackupRecord {
    /// The properties of `cluster` as of NOW: the instant a delete that keeps its automated
    /// backup was accepted.
    pub fn of(cluster: &DbClusterRecord) -> Self {
        Self {
            resource_id: cluster.resource_id.clone(),
            identifier: cluster.identifier.clone(),
            region: cluster.region.clone(),
            retained_at: now_as_wire_timestamp(),
            cluster_create_time: cluster.cluster_create_time,
            backup_retention_period: cluster.backup_retention_period,
            preferred_backup_window: cluster.preferred_backup_window.clone(),
            engine: cluster.engine.clone(),
            engine_version: cluster.engine_version.clone(),
            engine_mode: cluster.engine_mode.clone(),
            master_username: cluster.master_username.clone(),
            availability_zones: cluster.availability_zones.clone(),
            port: cluster.port,
            allocated_storage: cluster.reported_allocated_storage(),
            storage_encrypted: cluster.storage_encrypted,
            storage_encryption_type: cluster.storage_encryption_type().to_string(),
            storage_type: cluster.storage_type.clone(),
            iops: cluster.iops,
            kms_key_id: cluster.kms_key_id.clone(),
            iam_database_authentication_enabled: cluster.iam_database_authentication_enabled,
        }
    }

    /// `DBClusterAutomatedBackupsArn`: the ARN of THIS backup, which is a function of the
    /// source cluster's Region and immutable resource id — the same function the live
    /// cluster's own backup publishes ([`cluster_automated_backup_arn`]), so the ARN a
    /// caller read before the delete still names the backup after it.
    pub fn automated_backup_arn(&self) -> String {
        cluster_automated_backup_arn(&self.region, &self.resource_id)
    }

    /// `DBClusterArn`: the ARN of the cluster this backup was taken of, which is still the
    /// name a caller knows that cluster by.
    pub fn cluster_arn(&self) -> String {
        db_cluster_arn(&self.region, &self.identifier)
    }

    /// Project the retained backup onto the modelled `DBClusterAutomatedBackup` shape.
    ///
    /// `Status` is `retained` — the value the member documents for "automated backups for
    /// deleted clusters" — and the restore window ENDS at the instant the delete was
    /// accepted: the cluster wrote nothing after it, so no later instant can be restored to.
    pub fn to_wire(&self) -> DBClusterAutomatedBackup {
        DBClusterAutomatedBackup {
            engine: Some(self.engine.clone()),
            vpc_id: Some(region_vpc_id(&self.region)),
            db_cluster_automated_backups_arn: Some(self.automated_backup_arn()),
            db_cluster_identifier: Some(self.identifier.clone()),
            restore_window: Some(super::instance_automated_backups::restore_window(
                self.retained_at,
                self.cluster_create_time,
                self.backup_retention_period,
            )),
            master_username: self.master_username.clone(),
            db_cluster_resource_id: Some(self.resource_id.clone()),
            region: Some(self.region.clone()),
            license_model: cluster_license_model(&self.engine),
            status: Some(DB_CLUSTER_AUTOMATED_BACKUP_STATUS_RETAINED.to_string()),
            iam_database_authentication_enabled: Some(self.iam_database_authentication_enabled),
            cluster_create_time: Some(self.cluster_create_time),
            storage_encrypted: Some(self.storage_encrypted),
            storage_encryption_type: Some(self.storage_encryption_type.clone()),
            allocated_storage: self.allocated_storage,
            engine_version: self.engine_version.clone(),
            db_cluster_arn: Some(self.cluster_arn()),
            backup_retention_period: Some(self.backup_retention_period),
            preferred_backup_window: Some(self.preferred_backup_window.clone()),
            engine_mode: Some(self.engine_mode.clone()),
            availability_zones: Some(self.availability_zones.clone()),
            port: Some(self.port),
            kms_key_id: self.kms_key_id.clone(),
            storage_type: self.storage_type.clone(),
            iops: self.iops,
            // As for a live cluster's backup: the throughput of a cluster's storage is "not
            // configurable" and this service stores none for a cluster, and no automated
            // backup here was taken by Amazon Web Services Backup, so neither member is
            // invented.
            storage_throughput: None,
            aws_backup_recovery_point_arn: None,
            // `TagList`: an automated backup is a SYSTEM record of a cluster that has been
            // deleted — "it consists of system backups, transaction logs, and the database
            // cluster properties that existed at the time you deleted the source cluster" —
            // rather than a resource of the account's own, and the tags a caller put on that
            // cluster went with it. So the member is reported EMPTY, which says the backup
            // carries no tag, rather than echoing the tags of a resource that is gone.
            tag_list: Some(Vec::new()),
            // "Specifies whether the automated backup contains data groups that you
            // created": the source cluster held no data group, so its backup contains none.
            custom_data_group_present: Some(false),
        }
    }

    /// The same projection for the envelope `DeleteDBClusterAutomatedBackup` answers with:
    /// the backup as that call LEAVES it.
    ///
    /// The status is the one a delete puts it in
    /// ([`DB_CLUSTER_AUTOMATED_BACKUP_STATUS_DELETED`]) rather than the `retained` it stood
    /// in a moment ago, so a client confirming the removal by reading the status sees it, and
    /// what the delete RELEASED goes with the record: a deleted backup holds no window a
    /// restore can target, so `RestoreWindow` is reported EMPTY — the member is the backup's
    /// own structure and is reported either way, as it is for one that has nothing to restore
    /// to yet ([`DbInstanceRecord::automated_backup_to_wire`]).
    pub fn to_wire_deleted(&self) -> DBClusterAutomatedBackup {
        DBClusterAutomatedBackup {
            status: Some(DB_CLUSTER_AUTOMATED_BACKUP_STATUS_DELETED.to_string()),
            restore_window: Some(RestoreWindow::default()),
            ..self.to_wire()
        }
    }
}

/// `arn:aws:rds:<region>:<account>:cluster-auto-backup:ab-<the backup's own id>` — the ARN
/// form `DBClusterAutomatedBackupsArn` publishes.
///
/// A function of the source cluster's Region and its resource id, which "can't be changed and
/// … is unique to an Amazon Web Services Region": one cluster has one automated backup, so
/// the ARN is derived rather than minted beside it, and it still names the same backup after
/// the cluster is deleted. The id the ARN carries is the BACKUP's own id, written in the one
/// form an automated backup's id is published in
/// ([`super::instance_automated_backups::automated_backup_own_id`]) rather than in the
/// `cluster-` plus digits-and-uppercase form of the cluster resource id it is derived from —
/// the same relationship the DB INSTANCE side's ARN carries
/// ([`instance_automated_backups_arn`]), so a client that parses an rds automated-backup ARN
/// reads one kind of id whichever resource the backup is of. The source cluster's own id
/// reads back out of it ([`cluster_resource_id_named_by`]).
///
/// The one reading of that form, shared by the live cluster's
/// projection ([`DbClusterRecord::automated_backup_arn`]) and by the retained record above,
/// so a caller that read the ARN from either finds the same backup.
pub fn cluster_automated_backup_arn(region: &str, resource_id: &str) -> String {
    emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!(
            "{CLUSTER_AUTOMATED_BACKUP_RESOURCE}:{}",
            super::instance_automated_backups::automated_backup_own_id(
                CLUSTER_AUTOMATED_BACKUP_RESOURCE,
                region,
                CLUSTER_RESOURCE_ID_PREFIX,
                resource_id,
            )
        ),
    )
}

/// The resource type of a cluster automated backup's ARN.
const CLUSTER_AUTOMATED_BACKUP_RESOURCE: &str = "cluster-auto-backup";

/// The `cluster-` a DB cluster's resource id begins with, which the backup's own id is read
/// against and written back under ([`cluster_automated_backup_arn`]).
const CLUSTER_RESOURCE_ID_PREFIX: &str = "cluster-";

/// The segment a cluster automated backup's ARN carries its source cluster's resource id
/// behind, which is what that id is read back out of the ARN after.
const CLUSTER_AUTOMATED_BACKUP_ARN_SEGMENT: &str = ":cluster-auto-backup:";

/// The source cluster's `DbClusterResourceId` that `value` names, whichever of the two
/// spellings the operations that resolve a cluster automated backup accept it in: the resource
/// id itself, or the backup's own ARN — "the DbClusterResourceId value of the source DB cluster
/// or the Amazon Resource Name (ARN) of the automated backups"
/// (`DeleteDBClusterAutomatedBackup`), which is also the pair the report's
/// `db-cluster-resource-id` filter matches.
///
/// The ARN carries the BACKUP's own id rather than the cluster's
/// ([`cluster_automated_backup_arn`]), and the source cluster's id reads back out of that id's
/// source field ([`super::instance_automated_backups::source_resource_id_in_automated_backup_id`]);
/// a value that is no such ARN is the id itself, and whether it names a backup is the lookup's
/// question. An ARN whose id carries no readable source field names no backup of this store,
/// so the id segment it carries stands as the value, which resolves to nothing.
pub fn cluster_resource_id_named_by(value: &str) -> String {
    let Some((_, resource)) = value.rsplit_once(CLUSTER_AUTOMATED_BACKUP_ARN_SEGMENT) else {
        return value.to_string();
    };
    if resource.is_empty() {
        return value.to_string();
    }
    super::instance_automated_backups::source_resource_id_in_automated_backup_id(
        resource,
        CLUSTER_RESOURCE_ID_PREFIX,
    )
    .unwrap_or_else(|| resource.to_string())
}

impl DbClusterRecord {
    /// Whether this cluster reports an automated backup OF ITS OWN: it keeps automated
    /// backups at all ([`Self::has_automated_backup`]) and its delete has not been accepted.
    ///
    /// A cluster whose DELETE has been accepted holds none: that call decided what becomes of
    /// its automated backup — dropped, or kept as a [`RetainedClusterBackupRecord`] — so from
    /// then on the retained record is the one backup of that cluster, exactly as it is on the
    /// DB instance side ([`DbInstanceRecord::has_automated_backup`]). Otherwise one backup
    /// would be reported twice for the span between the accepted delete and the cluster's
    /// removal.
    pub fn reports_own_automated_backup(&self) -> bool {
        self.has_automated_backup() && !self.is_deleting()
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// The RETAINED cluster automated backups of `region`, in key order — the order
    /// `DescribeDBClusterAutomatedBackups` pages them in.
    ///
    /// Reads one Region's ordered range, bounded by
    /// [`RETAINED_CLUSTER_BACKUP_QUOTA_PER_REGION`].
    pub fn retained_cluster_backups_in(&self, region: &str) -> Vec<&RetainedClusterBackupRecord> {
        range_in(&self.db_cluster_automated_backups, region)
    }

    /// Whether this store has ROOM to retain the automated backup of the cluster in `region`
    /// whose resource id is `resource_id`. A Region already holding that cluster's backup has
    /// room for it, since keeping it again replaces that one record rather than adding
    /// another.
    ///
    /// Read BEFORE the delete is accepted, so a delete the quota refuses changes nothing: the
    /// refusal is the modelled `DBClusterAutomatedBackupQuotaExceededFault`.
    pub fn has_room_for_retained_cluster_backup(&self, region: &str, resource_id: &str) -> bool {
        self.db_cluster_automated_backups
            .contains_key(&(region.to_string(), resource_id.to_string()))
            || self.retained_cluster_backups_in(region).len()
                < RETAINED_CLUSTER_BACKUP_QUOTA_PER_REGION
    }

    /// Keep `backup` after the cluster it was taken of is gone: what `DeleteDBCluster` with
    /// `DeleteAutomatedBackups` turned off does.
    ///
    /// Call it with [`Self::has_room_for_retained_cluster_backup`] already answered, which is
    /// where the Region's quota is enforced.
    pub fn retain_cluster_automated_backup(&mut self, backup: RetainedClusterBackupRecord) {
        self.db_cluster_automated_backups.insert(
            (backup.region.clone(), backup.resource_id.clone()),
            backup,
        );
    }

    /// The retained cluster automated backup of `region` whose source cluster's resource id is
    /// `resource_id`. "This parameter isn't case-sensitive."
    pub fn retained_cluster_backup_named(
        &self,
        region: &str,
        resource_id: &str,
    ) -> Option<&RetainedClusterBackupRecord> {
        self.retained_cluster_backups_in(region)
            .into_iter()
            .find(|backup| backup.resource_id.eq_ignore_ascii_case(resource_id))
    }

    /// The DB cluster of `region` whose own `active` automated backup is the one
    /// `resource_id` names — the backup that goes with a LIVE cluster, which
    /// `DeleteDBCluster` is what removes.
    pub fn cluster_with_automated_backup_named(
        &self,
        region: &str,
        resource_id: &str,
    ) -> Option<&DbClusterRecord> {
        self.clusters_in(region).into_iter().find(|cluster| {
            cluster.reports_own_automated_backup()
                && cluster.resource_id.eq_ignore_ascii_case(resource_id)
        })
    }

    /// Remove that backup, answering the record removed: what
    /// `DeleteDBClusterAutomatedBackup` does, after which the backup reads as gone.
    ///
    /// The id the removed record was keyed by stays one this Region KNOWS it held a backup
    /// for ([`Self::forget_cluster_automated_backup`]), which is what a later call naming
    /// the same id is refused about.
    pub fn remove_retained_cluster_backup(
        &mut self,
        region: &str,
        resource_id: &str,
    ) -> Option<RetainedClusterBackupRecord> {
        let key = self
            .retained_cluster_backup_named(region, resource_id)
            .map(|backup| (region.to_string(), backup.resource_id.clone()))?;
        let removed = self.db_cluster_automated_backups.remove(&key)?;
        self.forget_cluster_automated_backup(region, &removed.resource_id);
        Some(removed)
    }

    /// Record that `region` HELD the cluster automated backup of `resource_id` and holds it
    /// no more: what every path that stops holding one does — the reclamation above, and a
    /// `DeleteDBCluster` that was not asked to keep the backup of a cluster that had one.
    ///
    /// A resource id is "unique to an Amazon Web Services Region" and is never minted twice,
    /// so this record only ever grows more certain: the id named a cluster of this Region
    /// whose backup is gone, which is a different answer to give than for an id the Region
    /// never held a backup under at all
    /// ([`Self::once_held_cluster_automated_backup`]). Bounded by
    /// [`FORGOTTEN_CLUSTER_BACKUP_IDS_PER_REGION`]: the oldest id the Region remembers makes
    /// way for this one.
    pub fn forget_cluster_automated_backup(&mut self, region: &str, resource_id: &str) {
        let mint = self.next_mint();
        self.forgotten_cluster_automated_backups
            .insert((region.to_string(), resource_id.to_string()), mint);
        let mut remembered = self.forgotten_cluster_backup_ids_in(region);
        if remembered.len() <= FORGOTTEN_CLUSTER_BACKUP_IDS_PER_REGION {
            return;
        }
        remembered.sort_by_key(|(_, mint)| *mint);
        let excess = remembered.len() - FORGOTTEN_CLUSTER_BACKUP_IDS_PER_REGION;
        for (resource_id, _) in remembered.into_iter().take(excess) {
            self.forgotten_cluster_automated_backups
                .remove(&(region.to_string(), resource_id));
        }
    }

    /// Whether `region` HELD the cluster automated backup of `resource_id` and holds it no
    /// more; see [`Self::forget_cluster_automated_backup`]. "This parameter isn't
    /// case-sensitive."
    pub fn once_held_cluster_automated_backup(&self, region: &str, resource_id: &str) -> bool {
        self.forgotten_cluster_backup_ids_in(region)
            .into_iter()
            .any(|(remembered, _)| remembered.eq_ignore_ascii_case(resource_id))
    }

    /// The ids `region` remembers holding a cluster automated backup for, each with the mint
    /// it stopped being held at: one Region's ordered range, bounded by
    /// [`FORGOTTEN_CLUSTER_BACKUP_IDS_PER_REGION`].
    fn forgotten_cluster_backup_ids_in(&self, region: &str) -> Vec<(String, u64)> {
        self.forgotten_cluster_automated_backups
            .range((region.to_string(), String::new())..)
            .take_while(|((stored, _), _)| stored == region)
            .map(|((_, resource_id), mint)| (resource_id.clone(), *mint))
            .collect()
    }
}
