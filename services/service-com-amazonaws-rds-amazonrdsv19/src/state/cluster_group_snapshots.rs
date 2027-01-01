// SPDX-License-Identifier: CC0-1.0

//! The SNAPSHOT of a DB CLUSTER GROUP: the record `CreateDBClusterGroupSnapshot` writes, the
//! projection every operation that reports one answers with, and the sentences its faults are
//! worded as.
//!
//! "Creates a snapshot of a DB cluster group. The snapshot contains a consistent snapshot of
//! each member DB cluster" — so a snapshot is a resource of its own, with its own identifier,
//! status and ARN, carrying the group's backup settings as they stood when it was taken and one
//! entry per member DB cluster. It is held beside the groups it is taken of
//! ([`ComAmazonawsRdsAmazonrdsv19State::db_cluster_group_snapshots`]), which is also what bounds
//! it: [`DB_CLUSTER_GROUP_SNAPSHOT_QUOTA_PER_REGION`] records per Region, each carrying at most
//! [`MAX_TAGS_PER_RESOURCE`] tags and at most [`MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP`]
//! member snapshots — the bound the group's own member list already carries.
//!
//! `DescribeDBClusterGroupSnapshots` reports what is here and `DeleteDBClusterGroupSnapshot`
//! removes it, so every read answers from the record a create really stored.

use super::*;

/// How many DB cluster group snapshots one Region of this emulator holds.
///
/// `DBClusterGroupSnapshotQuotaExceededFault` is "the request would result in you exceeding the
/// allowed number of DB cluster group snapshots", so the allowance exists; AWS publishes no
/// number for it, and this one is the per-Region cap this store keeps the family under — the
/// allowance Amazon RDS publishes for the manual snapshots of a DB CLUSTER
/// ([`DB_CLUSTER_SNAPSHOT_QUOTA_PER_REGION`]), the family a group's snapshot is the composite
/// of.
pub const DB_CLUSTER_GROUP_SNAPSHOT_QUOTA_PER_REGION: usize = DB_CLUSTER_SNAPSHOT_QUOTA_PER_REGION;

/// `DBClusterGroupSnapshot$Status` while the snapshot is being taken: "`creating` - Amazon RDS
/// is creating the snapshot".
pub const DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING: &str = "creating";

/// `DBClusterGroupSnapshot$Status` once it can be used: "`available` - The snapshot is ready to
/// use".
pub const DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE: &str = "available";

/// `DBClusterGroupSnapshot$Status` while it is being removed: "`deleting` - Amazon RDS is
/// deleting the snapshot".
pub const DB_CLUSTER_GROUP_SNAPSHOT_STATUS_DELETING: &str = "deleting";

/// `DBClusterGroupSnapshot$SnapshotType` for a snapshot a caller asked for: "`manual` - You
/// created the snapshot".
pub const DB_CLUSTER_GROUP_SNAPSHOT_TYPE_MANUAL: &str = "manual";

/// `DBClusterGroupSnapshot$SnapshotType` for one Amazon RDS took itself: "`automated` - Amazon
/// RDS created the snapshot as an automated backup". The automated backups of a DB cluster
/// group are reported as backups of their own
/// ([`super::cluster_group_automated_backups`]) rather than as snapshots, so no record here
/// carries this type and a report asking for it selects none.
pub const DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AUTOMATED: &str = "automated";

/// `DBClusterGroupSnapshot$SnapshotType` for one taken by Amazon Web Services Backup:
/// "`awsbackup` - Amazon Web Services Backup created the snapshot". Nothing in this emulator
/// takes a backup on that service's behalf, so no record here carries this type either.
pub const DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AWSBACKUP: &str = "awsbackup";

/// The ARN resource type a DB cluster group snapshot carries, as
/// `DBClusterGroupSnapshotArn`'s own pattern states it
/// (`^arn:aws[a-z\-]*:rds:[a-z0-9\-]*:[0-9]*:cluster-group-snapshot:[a-zA-Z0-9:\-]+$`):
/// `cluster-group-snapshot`.
pub const DB_CLUSTER_GROUP_SNAPSHOT_ARN_RESOURCE_TYPE: &str = "cluster-group-snapshot";

/// `arn:aws:rds:<region>:<account>:cluster-group-snapshot:<identifier>` — the ARN form
/// `DBClusterGroupSnapshot$DBClusterGroupSnapshotArn` reports, over the account this emulator
/// presents.
///
/// The resource segment is the snapshot's own identifier, the way a DB cluster snapshot's ARN
/// carries its identifier ([`DbClusterSnapshotRecord::arn`]) — that member's pattern admits
/// exactly the alphabet `DBClusterGroupSnapshotIdentifier` is written in, and a snapshot is
/// never renamed, so the ARN of one is stable for its whole life.
pub fn db_cluster_group_snapshot_arn(region: &str, identifier: &str) -> String {
    emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{DB_CLUSTER_GROUP_SNAPSHOT_ARN_RESOURCE_TYPE}:{identifier}"),
    )
}

/// The key a DB cluster group snapshot is stored and looked up under within its Region.
///
/// `DBClusterGroupSnapshotIdentifier` "is stored as a lowercase string", so one fold serves the
/// write and every later read: a create and a describe that spell the identifier differently
/// address the one record, exactly as a DB cluster group's own identifier is folded
/// ([`db_cluster_group_key`]).
pub fn db_cluster_group_snapshot_key(identifier: &str) -> String {
    identifier.to_ascii_lowercase()
}

/// The message a `DBClusterGroupSnapshotNotFoundFault` carries, at every front door that
/// answers it.
///
/// Worded as this front door words the not-found fault of the other resource a DB cluster group
/// OWNS, its automated backups ([`DB_CLUSTER_GROUP_AUTOMATED_BACKUP_NOT_FOUND_MESSAGE`]) — the
/// one sibling of this resource: what Aurora can't do, the resource named as its own ARN
/// resource type names it (`cluster-group-snapshot`, the snapshot "for cluster group"), and
/// what to check.
///
/// The sentence has NO variable part: it names neither the identifier nor the ARN the request
/// carried, so a caller matching on it reads one text rather than one per identifier, the read
/// and the delete cannot drift from one another, and no identifier is disclosed.
pub const DB_CLUSTER_GROUP_SNAPSHOT_NOT_FOUND_MESSAGE: &str =
    "Aurora can't find the specified snapshot for cluster group. Verify that the resource \
     exists and is available in your account.";

/// The message a `DBClusterGroupSnapshotAlreadyExistsFault` carries.
///
/// "A DB cluster group snapshot with the specified identifier already exists": the state of
/// affairs the create found and the way out of it, in the voice this front door words the same
/// collision for the group itself in ([`DB_CLUSTER_GROUP_ALREADY_EXISTS_MESSAGE`]), with no
/// variable part.
pub const DB_CLUSTER_GROUP_SNAPSHOT_ALREADY_EXISTS_MESSAGE: &str =
    "Aurora can't create the DB cluster group snapshot because a DB cluster group snapshot with \
     the specified identifier already exists. Specify a different DB cluster group snapshot \
     identifier and try again.";

/// The message a `DBClusterGroupSnapshotQuotaExceededFault` carries: the fault itself states
/// "the request would result in you exceeding the allowed number of DB cluster group
/// snapshots", and the sentence names the allowance that was reached and the Region it was
/// reached in, both read off this store rather than the request — as
/// [`db_cluster_group_quota_message`] does for the group.
pub fn db_cluster_group_snapshot_quota_message(region: &str) -> String {
    format!(
        "Cannot create more than {DB_CLUSTER_GROUP_SNAPSHOT_QUOTA_PER_REGION} DB cluster group \
         snapshots in {region}"
    )
}

/// What a call that needs a DB cluster group snapshot that is not ready is refused with: the
/// `status` the snapshot reports, which is the fact the refusal rests on.
///
/// `InvalidDBClusterGroupSnapshotStateFault` is "the DB cluster group snapshot isn't in a valid
/// state" — a snapshot still being taken cannot be deleted as a finished one — and the sentence
/// is worded as this service words the same refusal for a DB cluster snapshot
/// ([`db_snapshot_state_message`]): the status it is in and the status it must reach, which is
/// what tells a caller whether waiting will clear the refusal.
pub fn db_cluster_group_snapshot_state_message(
    identifier: &str,
    status: &str,
    attempted: &str,
) -> String {
    format!(
        "DB cluster group snapshot {identifier} is in {status} state but must be \
         {DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE} to be {attempted}"
    )
}

/// What a snapshot of a DB cluster group that is not ready to be read is refused with.
///
/// A snapshot "contains a consistent snapshot of each member DB cluster", so it can only be
/// taken of a group that is up: one still being created, being modified, being upgraded or on
/// its way out is the modelled `InvalidDBClusterGroupStateFault`. Worded as this front door
/// words the same refusal for a modification of a group
/// ([`db_cluster_group_not_available_for_modification_message`]): the STATUS the group is in,
/// and nothing else.
pub fn db_cluster_group_not_available_for_snapshot_message(status: &str) -> String {
    format!("DB cluster group isn't available for a snapshot with status {status}.")
}

/// The snapshot of ONE member DB cluster held inside a DB cluster group snapshot, as
/// `DBClusterGroupMemberSnapshot` publishes it: "the details of the snapshot of a member DB
/// cluster in a DB cluster group snapshot".
///
/// Every member is COPIED off that cluster's own record when the group snapshot is taken,
/// because the snapshot reports the member as it stood at that instant: a later change to the
/// cluster, or its deletion, cannot rewrite what the snapshot holds.
#[derive(Debug, Clone)]
pub struct ClusterGroupMemberSnapshotRecord {
    /// `DBClusterIdentifier`: "the identifier of the DB cluster".
    pub cluster_identifier: String,
    /// `DBClusterResourceId`: "the resource ID of the DB cluster".
    pub cluster_resource_id: String,
    /// `EngineVersion`: "the engine version of the DB cluster", absent for a member whose
    /// record carries none.
    pub engine_version: Option<String>,
    /// `KmsKeyId`: "the Amazon Web Services KMS key identifier for the encrypted DB cluster
    /// snapshot" — the key the member cluster's storage is encrypted with, absent where it
    /// names none of the caller's own.
    pub kms_key_id: Option<String>,
    /// `StorageEncryptionType`: how the data at rest of that member's snapshot is protected,
    /// read through the one reading of the member this service has
    /// ([`storage_encryption_type`]), so a member cluster and the snapshot of it cannot
    /// disagree.
    pub storage_encryption_type: String,
}

impl ClusterGroupMemberSnapshotRecord {
    /// The snapshot of `cluster` as a member of the group being snapshotted: its identity and
    /// the storage protection it stands under, as they stand now.
    pub fn of_cluster(cluster: &DbClusterRecord) -> Self {
        Self {
            cluster_identifier: cluster.identifier.clone(),
            cluster_resource_id: cluster.resource_id.clone(),
            engine_version: cluster.engine_version.clone(),
            kms_key_id: cluster.kms_key_id.clone(),
            storage_encryption_type: cluster.storage_encryption_type().to_string(),
        }
    }

    /// Project the member onto the modelled `DBClusterGroupMemberSnapshot` output shape.
    pub fn to_wire(&self) -> DBClusterGroupMemberSnapshot {
        DBClusterGroupMemberSnapshot {
            db_cluster_identifier: Some(self.cluster_identifier.clone()),
            db_cluster_resource_id: Some(self.cluster_resource_id.clone()),
            kms_key_id: self.kms_key_id.clone(),
            engine_version: self.engine_version.clone(),
            storage_encryption_type: Some(self.storage_encryption_type.clone()),
        }
    }
}

/// A stored DB CLUSTER GROUP snapshot: the group's settings as they stood when the snapshot was
/// taken, which is why they are copied rather than re-read later.
#[derive(Debug, Clone)]
pub struct DbClusterGroupSnapshotRecord {
    /// `DBClusterGroupSnapshotIdentifier`, folded to lower case — "this parameter is stored as
    /// a lowercase string" — which is also this record's key within its Region.
    pub snapshot_identifier: String,
    /// The Region the snapshot lives in: the scope of its ARN and of every report of it.
    pub region: String,
    /// `DBClusterGroupIdentifier`: "the identifier of the DB cluster group that the snapshot
    /// was created from", in the folded spelling that group is stored under.
    pub group_identifier: String,
    /// `DBClusterGroupResourceId`: "the resource ID of the DB cluster group that the snapshot
    /// was created from" — the group's immutable id, so the snapshot still names the group it
    /// was taken of after a rename.
    pub group_resource_id: String,
    /// `Engine`: "the database engine of the DB cluster group that the snapshot was created
    /// from".
    pub engine: String,
    /// `BackupRetentionPeriod`: "the backup retention period of the DB cluster group when the
    /// snapshot was taken".
    pub backup_retention_period: i32,
    /// `PreferredBackupWindow`: "the preferred backup window of the DB cluster group when the
    /// snapshot was taken".
    pub preferred_backup_window: String,
    /// `AdminUsername`: "the name of the admin user of the DB cluster group when the snapshot
    /// was taken", absent for a group that had none.
    pub admin_username: Option<String>,
    /// `SnapshotType`: [`DB_CLUSTER_GROUP_SNAPSHOT_TYPE_MANUAL`] for every snapshot a caller
    /// asked for.
    pub snapshot_type: String,
    /// `Status`: [`DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING`] while it is being taken,
    /// [`DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE`] once the clock has made it due.
    pub status: String,
    /// The status this record owes the clock, and when; see [`PendingStatus`].
    pub pending_status: Option<PendingStatus>,
    /// The instant the clock makes — or made — this snapshot ready for the first time, as
    /// [`DbClusterSnapshotRecord::ready_at`] records it for a DB cluster snapshot: what a
    /// resource provisioned FROM this snapshot charges its own span from
    /// ([`provisioning_to`]).
    pub ready_at: Instant,
    /// `SnapshotCreateTime`: "the time when the snapshot was taken, in Universal Coordinated
    /// Time (UTC)", which is also the point in time the data it holds reflects; see
    /// [`Self::to_wire`].
    pub snapshot_create_time: ::aws_smithy_types::DateTime,
    /// `DBClusterGroupMemberSnapshots`: "the snapshots of the member DB clusters", one per
    /// member the group held when the snapshot was taken — an EMPTY list for a group that held
    /// none, rather than an invented member. Bounded by
    /// [`MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP`], the bound the group's own member list
    /// carries.
    pub members: Vec<ClusterGroupMemberSnapshotRecord>,
    /// `TagList`: "the tags assigned to the DB cluster group snapshot" — the request's own
    /// `Tags`, over the group's tags where the group asked for them to be copied
    /// ([`snapshot_tags_of_source`]).
    pub tags: Vec<Tag>,
}

impl DbClusterGroupSnapshotRecord {
    /// Take a snapshot OF `group`: its settings as they stand now, copied onto the snapshot so a
    /// later change to the group cannot rewrite what the snapshot reports.
    ///
    /// `SnapshotType` is `manual` — the class AWS gives every snapshot a caller asked for — and
    /// the snapshot answers [`DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING`] with the clock owing it
    /// [`DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE`], so a caller that reads the create's answer
    /// sees the snapshot still being taken.
    ///
    /// The span runs from THIS call rather than from the instant the group became ready, unlike
    /// the snapshot of a DB cluster ([`DbClusterSnapshotRecord::from_cluster`]): taking the
    /// snapshot is the work this call starts, and the group it is taken of is already available
    /// — `CreateDBClusterGroupSnapshot` refuses every other status — so the group's own ready
    /// instant has always passed and charging the span from it would leave no span at all.
    ///
    /// `members` are the snapshots of the member DB clusters, read off those clusters' own
    /// records by the caller under the store's guard, and `tags` the list it resolved there:
    /// this constructor holds no store.
    pub fn of_group(
        group: &DbClusterGroupRecord,
        snapshot_identifier: &str,
        members: Vec<ClusterGroupMemberSnapshotRecord>,
        tags: Vec<Tag>,
    ) -> Self {
        let (pending_status, ready_at) =
            provisioning_to(DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE, None);
        Self {
            snapshot_identifier: snapshot_identifier.to_string(),
            region: group.region.clone(),
            group_identifier: group.identifier.clone(),
            group_resource_id: group.resource_id.clone(),
            engine: group.engine.clone(),
            backup_retention_period: group.backup_retention_period,
            preferred_backup_window: group.preferred_backup_window.clone(),
            admin_username: group.admin_username.clone(),
            snapshot_type: DB_CLUSTER_GROUP_SNAPSHOT_TYPE_MANUAL.to_string(),
            status: DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING.to_string(),
            pending_status: Some(pending_status),
            ready_at,
            snapshot_create_time: now_as_wire_timestamp(),
            members,
            tags,
        }
    }

    /// `arn:aws:rds:<region>:<account>:cluster-group-snapshot:<identifier>`.
    pub fn arn(&self) -> String {
        db_cluster_group_snapshot_arn(&self.region, &self.snapshot_identifier)
    }

    /// Whether the snapshot is in the one status another request can be taken in.
    pub fn is_available(&self) -> bool {
        self.status == DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE
    }

    /// Apply a change whose due instant has passed. Returns whether the record is now gone,
    /// exactly as [`DbClusterSnapshotRecord::settle`] does.
    pub(super) fn settle(&mut self, now: Instant) -> bool {
        let due = self
            .pending_status
            .as_ref()
            .is_some_and(|pending| now >= pending.due_at);
        if !due {
            return false;
        }
        match self.pending_status.take().map(|pending| pending.change) {
            Some(PendingChange::Status(status)) => self.status = status,
            Some(PendingChange::Removal) => return true,
            // Unreachable: the change was there a line ago, under this one `&mut self`.
            // Answered as "nothing was due" rather than with a panic in a request path.
            None => {}
        }
        false
    }

    /// Project the stored record onto the modelled `DBClusterGroupSnapshot` output shape — the
    /// ONE projection every operation that reports a DB cluster group snapshot answers with, so
    /// the create, the report and the delete cannot disagree about what it publishes.
    pub fn to_wire(&self) -> DBClusterGroupSnapshot {
        DBClusterGroupSnapshot {
            db_cluster_group_snapshot_identifier: Some(self.snapshot_identifier.clone()),
            db_cluster_group_identifier: Some(self.group_identifier.clone()),
            db_cluster_group_resource_id: Some(self.group_resource_id.clone()),
            db_cluster_group_snapshot_arn: Some(self.arn()),
            snapshot_type: Some(self.snapshot_type.clone()),
            snapshot_create_time: Some(self.snapshot_create_time),
            engine: Some(self.engine.clone()),
            status: Some(self.status.clone()),
            // "The point in time that the data in the snapshot reflects": the snapshot holds "a
            // consistent snapshot of each member DB cluster" as of the instant it was taken, so
            // the data it holds reflects that instant and nothing later — nothing is written to
            // a snapshot after it is taken.
            snapshot_database_time: Some(self.snapshot_create_time),
            db_cluster_group_member_snapshots: Some(
                self.members.iter().map(|member| member.to_wire()).collect(),
            ),
            backup_retention_period: Some(self.backup_retention_period),
            preferred_backup_window: Some(self.preferred_backup_window.clone()),
            admin_username: self.admin_username.clone(),
            tag_list: Some(self.tags.clone()),
        }
    }

    /// The same projection for the envelope `DeleteDBClusterGroupSnapshot` answers with: the
    /// snapshot as that call LEAVES it.
    ///
    /// The status is the one a delete puts it in
    /// ([`DB_CLUSTER_GROUP_SNAPSHOT_STATUS_DELETING`] — "Amazon RDS is deleting the snapshot")
    /// rather than the `available` it stood in a moment ago, so a client confirming the removal
    /// by reading the status off the answer sees it; every other member is the snapshot as it
    /// stood, since a delete changes nothing else about it.
    pub fn to_wire_deleting(&self) -> DBClusterGroupSnapshot {
        DBClusterGroupSnapshot {
            status: Some(DB_CLUSTER_GROUP_SNAPSHOT_STATUS_DELETING.to_string()),
            ..self.to_wire()
        }
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// Every DB cluster group snapshot stored in `region`, in key order — the order
    /// `DescribeDBClusterGroupSnapshots` reports and pages them in.
    pub fn cluster_group_snapshots_in(
        &self,
        region: &str,
    ) -> Vec<&DbClusterGroupSnapshotRecord> {
        range_in(&self.db_cluster_group_snapshots, region)
    }

    /// Whether `region` already holds a DB cluster group snapshot under `key`, which is the
    /// modelled `DBClusterGroupSnapshotAlreadyExistsFault`.
    pub fn holds_cluster_group_snapshot(&self, region: &str, key: &str) -> bool {
        self.db_cluster_group_snapshots
            .contains_key(&(region.to_string(), key.to_string()))
    }

    /// Whether another DB cluster group snapshot can be stored for `region` at all: the
    /// Region's own allowance ([`DB_CLUSTER_GROUP_SNAPSHOT_QUOTA_PER_REGION`]) and the number
    /// of Regions this store keeps records for ([`MAX_REGIONS`]).
    ///
    /// Reaching either is the modelled `DBClusterGroupSnapshotQuotaExceededFault`, worded by
    /// [`db_cluster_group_snapshot_quota_message`].
    pub fn cluster_group_snapshot_room_is_exhausted(&self, region: &str) -> bool {
        self.cluster_group_snapshots_in(region).len()
            >= DB_CLUSTER_GROUP_SNAPSHOT_QUOTA_PER_REGION
            || !self.has_room_for_region(region)
    }

    /// The KEY of the DB cluster group snapshot `named` names in `region`, resolved as every
    /// member that names one resolves it: by identifier or by ARN, and case-insensitively,
    /// since the identifier "is stored as a lowercase string".
    pub fn resolve_cluster_group_snapshot_key(&self, region: &str, named: &str) -> Option<String> {
        let key = db_cluster_group_snapshot_key(arn_resource_name_of(named));
        self.holds_cluster_group_snapshot(region, &key).then_some(key)
    }

    /// The DB cluster group snapshot `named` names in `region`, or `None` where it names none.
    pub fn resolve_cluster_group_snapshot(
        &self,
        region: &str,
        named: &str,
    ) -> Option<&DbClusterGroupSnapshotRecord> {
        let key = self.resolve_cluster_group_snapshot_key(region, named)?;
        self.db_cluster_group_snapshots
            .get(&(region.to_string(), key))
    }

    /// The snapshots of the MEMBER DB clusters of `group`, read off those clusters' own
    /// records: "the snapshot contains a consistent snapshot of each member DB cluster".
    ///
    /// A member whose cluster this store no longer holds contributes none — the snapshot
    /// reports the members it could really read, never one nothing is backing — the same
    /// reading the group's own report of its members' engine versions takes
    /// ([`Self::db_cluster_group_member_engine_versions`]).
    pub fn cluster_group_member_snapshots(
        &self,
        group: &DbClusterGroupRecord,
    ) -> Vec<ClusterGroupMemberSnapshotRecord> {
        group
            .members
            .iter()
            .filter_map(|member| self.resolve_db_cluster(&group.region, &member.cluster_arn))
            .map(ClusterGroupMemberSnapshotRecord::of_cluster)
            .collect()
    }

    /// Materialise the transitions the DB cluster group snapshots of `region` owe at `now`, and
    /// drop the records whose pending change was their removal.
    ///
    /// `pub(super)` because it is one step of [`Self::settle_due_transitions`], which is the one
    /// place a handler settles a Region's clock from.
    pub(super) fn settle_cluster_group_snapshots(&mut self, region: &str, now: Instant) {
        let mut gone: Vec<RegionalKey> = Vec::new();
        for (key, snapshot) in self
            .db_cluster_group_snapshots
            .range_mut((region.to_string(), String::new())..)
        {
            if key.0 != region {
                break;
            }
            if snapshot.settle(now) {
                gone.push(key.clone());
            }
        }
        for key in gone {
            self.db_cluster_group_snapshots.remove(&key);
        }
    }
}
