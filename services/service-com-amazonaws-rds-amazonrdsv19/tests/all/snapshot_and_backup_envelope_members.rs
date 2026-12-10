// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ENVELOPES the snapshot, cluster-automated-backup and
//! export-task planes answer with, and for the lifecycle statuses the calls that change
//! them report.
//!
//! The rules these pin:
//!
//! * A record of a resource reports every member it carries a value for: a DB snapshot
//!   reports the settings of the instance it was taken of that `DBSnapshot` declares members
//!   for — the VPC it answered in, the IOPS its storage delivers, its IAM-authentication
//!   posture, its dedicated log volume, its tenancy, where the snapshot is stored — and a
//!   snapshot that was COPIED reports where it came from (the source snapshot's ARN, that
//!   snapshot's Region and the creation time of the snapshot the copy chain started from),
//!   which a snapshot taken of an instance carries none of. The full size of the data a
//!   snapshot holds is known once it has been taken, so it is reported from then on and not
//!   while the snapshot is still being made.
//! * A call that changes a resource answers the record in the state it LEAVES it in: a copy
//!   is answered in the transient status its own `Status` member publishes for a snapshot
//!   whose data is still being written (`creating` for a DB snapshot, which publishes no
//!   `copying`) and a delete answers the `deleted` that member documents for it, with what
//!   the delete released — the tags of a resource that is gone, the restore window of a
//!   backup nothing can be restored from — reported empty.
//! * An automated backup is a system record of a deleted cluster rather than a resource of
//!   the account's own: it carries none of the source cluster's tags, and its ARN is a
//!   function of that cluster's own immutable resource id.
//! * Every export-task record reports the format the export writes its data in, on each of
//!   the three surfaces that answer one.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over: three engine
//! families on three storage types (one with no provisioned IOPS, one that runs on its
//! type's baseline and one the request provisioned), a snapshot taken of an instance and a
//! copy of that snapshot, the three surfaces a DB snapshot envelope is answered on (the
//! copy, the report and the delete), a cluster snapshot copy before and after the clock has
//! made it, and the start, the report and the cancellation of one export.
//!
//! Every call goes over the wire through `db_instances::emulator` (and, for the export,
//! through the four-service router `rds_s3_integration::emulator` mounts), as a real
//! awsQuery form POST. Every wait is the poll loop this test target shares
//! (`lifecycle_poll_loops::poll_until`) on a REPORTING call, so only a transition this
//! service's own clock owes can end it.

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, emulator, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The master user the resources below are created with, and its password: test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// How many characters an automated backup's OWN id carries behind its `ab-` prefix, and the
/// alphabet it is written in: the width and the alphabet the recorded rds automated-backup
/// ARN carries — the lowercase base32 alphabet, `a`-`z` and the digits `2`-`7`, so none of
/// `0`, `1`, `8` or `9`. The particular characters of one id are a per-run minted value; the
/// width and the alphabet are the form a client parsing the ARN reads.
const AUTOMATED_BACKUP_ID_TOKEN_LEN: usize = 64;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One row of the DB snapshot table: an instance whose storage differs from the others', and
/// what its snapshots must report for it.
struct SnapshotCase {
    case: &'static str,
    instance: &'static str,
    engine: &'static str,
    /// The storage members the create names beyond the required ones.
    storage: &'static [(&'static str, &'static str)],
    /// `AllocatedStorage` the create asks for: the Provisioned IOPS types have a floor of
    /// their own.
    allocated: u32,
    /// `Iops` the snapshot reports: the IOPS the instance's storage DELIVERS, which is the
    /// value the request provisioned, the baseline of a type that has one, and nothing for a
    /// type with none.
    iops: Option<&'static str>,
    /// Whether the create turns IAM database authentication on.
    iam_authentication: bool,
    /// Whether the create provisions a dedicated log volume.
    dedicated_log_volume: bool,
}

/// The table: three engine families over the three storage shapes a DB instance's volume can
/// be in — general purpose with no provisioned IOPS, general purpose running on its type's
/// own baseline, and Provisioned IOPS SSD with the value the request named — each with its
/// own authentication posture and log-volume configuration.
///
/// Source for the storage types and their IOPS: `CreateDBInstanceMessage$StorageType` ("Valid
/// Values: gp2 | gp3 | io1 | io2 | standard") and `CreateDBInstanceMessage$Iops`, whose
/// baseline for `gp3` is [`st::GP3_BASELINE_IOPS`].
const SNAPSHOT_CASES: &[SnapshotCase] = &[
    SnapshotCase {
        case: "general purpose SSD with no provisioned IOPS",
        instance: "emu-sbe-gp2",
        engine: "mysql",
        storage: &[("StorageType", "gp2")],
        allocated: 20,
        iops: None,
        iam_authentication: false,
        dedicated_log_volume: false,
    },
    SnapshotCase {
        case: "general purpose SSD running on its type's baseline IOPS",
        instance: "emu-sbe-gp3",
        engine: "postgres",
        storage: &[("StorageType", "gp3")],
        allocated: 20,
        iops: Some("3000"),
        iam_authentication: true,
        dedicated_log_volume: true,
    },
    SnapshotCase {
        case: "Provisioned IOPS SSD with the IOPS the request named",
        instance: "emu-sbe-io1",
        engine: "mariadb",
        storage: &[("StorageType", "io1"), ("Iops", "3000")],
        allocated: 100,
        iops: Some("3000"),
        iam_authentication: false,
        dedicated_log_volume: false,
    },
];

/// The ARN of an RDS resource of this Region, as this service mints one.
fn rds_arn(resource: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:{resource}")
}

/// `DescribeDBInstances` naming one instance.
async fn read_instance(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBInstances",
        &params!["DBInstanceIdentifier" => identifier],
    )
    .await
}

/// `DescribeDBSnapshots` naming one snapshot.
async fn read_snapshot(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBSnapshots",
        &params!["DBSnapshotIdentifier" => identifier],
    )
    .await
}

/// Poll the snapshot report until `identifier` reports `available`, and answer the one
/// `<DBSnapshot>` record it settled on.
async fn available_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let (body, _polls) = poll_until(
        case,
        &format!("{identifier} reaching available"),
        || read_snapshot(router, identifier),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::SNAPSHOT_STATUS_AVAILABLE)
        },
    )
    .await;
    one(case, &body, "DBSnapshot")
}

/// The one `<element>` record a body carries.
fn one(case: &str, body: &str, element: &str) -> String {
    let found = subtrees(body, element);
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one <{element}>, got {body}"
    );
    found.into_iter().next().expect("checked just above")
}

/// Assert the members a snapshot carries OFF THE INSTANCE it was taken of, which every
/// surface that answers with the snapshot reports alike.
fn assert_instance_members(case: &str, row: &SnapshotCase, snapshot: &str) {
    let vpc = text(snapshot, "VpcId");
    assert!(
        vpc.starts_with("vpc-"),
        "case {case:?}: the snapshot reports the VPC it was taken in, got {vpc:?} in {snapshot}"
    );
    for (member, expected) in [
        (
            "IAMDatabaseAuthenticationEnabled",
            row.iam_authentication.to_string(),
        ),
        ("DedicatedLogVolume", row.dedicated_log_volume.to_string()),
        // "Indicates whether the snapshot is of a DB instance using the multi-tenant
        // configuration (TRUE) or the single-tenant configuration (FALSE)": only the engines
        // that hold tenant databases run the multi-tenant one, and none of these does.
        ("MultiTenant", "false".to_string()),
        // "Specifies where manual snapshots are stored": the backup target of the instance
        // the snapshot was taken of, which is the Region itself.
        ("SnapshotTarget", st::DEFAULT_BACKUP_TARGET.to_string()),
    ] {
        let actual = text(snapshot, member);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in {snapshot}"
        );
    }
    assert_eq!(
        optional_text(snapshot, "Iops").as_deref(),
        row.iops,
        "case {case:?}: the snapshot reports the IOPS its storage delivers, got {snapshot}"
    );
}

#[tokio::test]
async fn every_db_snapshot_envelope_reports_the_source_and_the_state_it_was_left_in() {
    let router = emulator();

    for row in SNAPSHOT_CASES {
        let case = row.case;
        // The source instance, with the storage shape this row is about.
        let mut create: Vec<(&str, String)> = params![
            "DBInstanceIdentifier" => row.instance,
            "Engine" => row.engine,
            "DBInstanceClass" => "db.t3.micro",
            "AllocatedStorage" => row.allocated,
            "MasterUsername" => MASTER_USER,
            "MasterUserPassword" => MASTER_PASSWORD,
            "EnableIAMDatabaseAuthentication" => row.iam_authentication,
            "DedicatedLogVolume" => row.dedicated_log_volume,
        ]
        .to_vec();
        create.extend(
            row.storage
                .iter()
                .map(|(member, value)| (*member, (*value).to_string())),
        );
        expect_ok(case, call(&router, "CreateDBInstance", &create).await);
        let (instance_body, _polls) = poll_until(
            case,
            &format!("{} reaching available", row.instance),
            || read_instance(&router, row.instance),
            |status, body| {
                status == 200
                    && optional_text(body, "DBInstanceStatus").as_deref()
                        == Some(st::DB_INSTANCE_STATUS_AVAILABLE)
            },
        )
        .await;
        // The IOPS the snapshot reports is the one the INSTANCE reports: one reading of what
        // that storage delivers, so the two records can never disagree.
        assert_eq!(
            optional_text(&instance_body, "Iops").as_deref(),
            row.iops,
            "case {case:?}: the instance reports the IOPS its storage delivers, got \
             {instance_body}"
        );

        // The snapshot taken OF it, with a tag of its own so the delete below has one to
        // release.
        let source = format!("{}-snap", row.instance);
        expect_ok(
            case,
            call(
                &router,
                "CreateDBSnapshot",
                &params![
                    "DBInstanceIdentifier" => row.instance,
                    "DBSnapshotIdentifier" => source,
                    "Tags.Tag.1.Key" => "owner",
                    "Tags.Tag.1.Value" => "platform",
                ],
            )
            .await,
        );
        let taken = available_snapshot(&router, case, &source).await;
        assert_instance_members(case, row, &taken);
        // A snapshot TAKEN of an instance was copied from nothing, so it names no source
        // snapshot, no source Region and no earlier creation time.
        for member in [
            "SourceDBSnapshotIdentifier",
            "SourceRegion",
            "OriginalSnapshotCreateTime",
        ] {
            assert_eq!(
                optional_text(&taken, member),
                None,
                "case {case:?}: a snapshot taken of an instance carries no {member}, got {taken}"
            );
        }
        // "The full size of the DB snapshot, in bytes": known once the snapshot has been
        // taken, so the report of an available snapshot carries it.
        let size = text(&taken, "FullSnapshotSizeInBytes");
        assert!(
            size.parse::<i64>().is_ok_and(|bytes| bytes >= 0),
            "case {case:?}: an available snapshot reports the size of the data it holds, got \
             {size:?} in {taken}"
        );
        assert_eq!(
            texts(&taken, "Key"),
            vec!["owner".to_string()],
            "case {case:?}: the report carries the tag the create named, got {taken}"
        );

        // The COPY of it, answered while it is still being made.
        let copy = format!("{source}-copy");
        let copied = expect_ok(
            case,
            call(
                &router,
                "CopyDBSnapshot",
                &params![
                    "SourceDBSnapshotIdentifier" => source,
                    "TargetDBSnapshotIdentifier" => copy,
                    "CopyTags" => true,
                ],
            )
            .await,
        );
        assert_instance_members(case, row, &copied);
        for (member, expected) in [
            // `DBSnapshot$Status` publishes no `copying`: a snapshot whose data is still
            // being written is `creating` — "Amazon RDS is creating the DB snapshot or
            // copying data into it".
            ("Status", st::SNAPSHOT_STATUS_CREATING.to_string()),
            ("PercentProgress", "0".to_string()),
            // Where the copy came from: the ARN of the snapshot it was copied from and the
            // Region that snapshot lives in.
            (
                "SourceDBSnapshotIdentifier",
                rds_arn(&format!("snapshot:{source}")),
            ),
            ("SourceRegion", REGION.to_string()),
            // "Specifies the time of the CreateDBSnapshot operation ... Doesn't change when
            // the snapshot is copied": the instant the snapshot this copy descends from was
            // taken.
            (
                "OriginalSnapshotCreateTime",
                text(&taken, "SnapshotCreateTime"),
            ),
        ] {
            let actual = text(&copied, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the copy's {member} {expected:?}, got {actual:?} in \
                 {copied}"
            );
        }
        // A copy that has not been made yet holds no data, so its full size is not reported
        // until it has.
        assert_eq!(
            optional_text(&copied, "FullSnapshotSizeInBytes"),
            None,
            "case {case:?}: a copy still being made reports no size, got {copied}"
        );
        // The single-snapshot envelope a call that changes a snapshot answers with carries
        // the processor configuration the snapshot captured, EMPTY for an instance running
        // its class's own.
        assert_eq!(
            optional_text(&copied, "ProcessorFeatures").as_deref(),
            Some(""),
            "case {case:?}: the copy's envelope carries the processor-feature list, got \
             {copied}"
        );

        // The clock makes the copy, and from then on it reports the size of the data it
        // holds — the same data the source holds.
        let settled = available_snapshot(&router, case, &copy).await;
        assert_eq!(
            text(&settled, "FullSnapshotSizeInBytes"),
            size,
            "case {case:?}: a copy holds the data its source held, got {settled}"
        );
        assert_instance_members(case, row, &settled);

        // And the DELETE answers the record in the state it left it in.
        let deleted = expect_ok(
            case,
            call(
                &router,
                "DeleteDBSnapshot",
                &params!["DBSnapshotIdentifier" => copy],
            )
            .await,
        );
        assert_instance_members(case, row, &deleted);
        for (member, expected) in [
            // "deleted - Amazon RDS is deleting the DB snapshot. The DeleteDBSnapshot
            // operation returns this status."
            ("Status", st::SNAPSHOT_STATUS_DELETED.to_string()),
            // The data was taken, so the progress of the copy stands at 100 whatever becomes
            // of the snapshot afterwards.
            ("PercentProgress", "100".to_string()),
        ] {
            let actual = text(&deleted, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the deleted snapshot's {member} {expected:?}, got \
                 {actual:?} in {deleted}"
            );
        }
        assert!(
            texts(&deleted, "Key").is_empty(),
            "case {case:?}: the tags of a snapshot the delete removed go with it, got \
             {deleted}"
        );
        assert_eq!(
            optional_text(&deleted, "FullSnapshotSizeInBytes"),
            None,
            "case {case:?}: a snapshot that is no longer available reports no size, got \
             {deleted}"
        );
        // The copy is gone; the snapshot it was made from is untouched by its delete.
        let (status, _body) = read_snapshot(&router, &copy).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted copy must be gone from the report"
        );
        assert_eq!(
            text(&available_snapshot(&router, case, &source).await, "Status"),
            st::SNAPSHOT_STATUS_AVAILABLE,
            "case {case:?}: deleting the copy leaves its source available"
        );
    }
}

#[tokio::test]
async fn a_cluster_snapshot_copy_reports_no_storage_or_zones_until_it_has_been_made() {
    let router = emulator();
    let case = "an Aurora MySQL cluster with a writer";
    let cluster = "emu-sbe-cluster";

    expect_ok(
        case,
        call(
            &router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => cluster,
                "Engine" => "aurora-mysql",
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => format!("{cluster}-writer"),
                "DBClusterIdentifier" => cluster,
                "Engine" => "aurora-mysql",
                "DBInstanceClass" => "db.r6g.large",
            ],
        )
        .await,
    );
    let read_cluster_members = params!["DBClusterIdentifier" => cluster];
    poll_until(
        case,
        &format!("{cluster} reaching available"),
        || call(&router, "DescribeDBClusters", &read_cluster_members),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::DB_CLUSTER_STATUS_AVAILABLE)
        },
    )
    .await;

    // The snapshot taken OF the cluster reports the cluster's own storage and zones, which
    // Amazon RDS reads off that cluster at the instant the call is accepted.
    let source = format!("{cluster}-snap");
    expect_ok(
        case,
        call(
            &router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => cluster,
                "DBClusterSnapshotIdentifier" => source,
            ],
        )
        .await,
    );
    let read_source = params!["DBClusterSnapshotIdentifier" => source];
    let (taken_body, _polls) = poll_until(
        case,
        &format!("{source} reaching available"),
        || call(&router, "DescribeDBClusterSnapshots", &read_source),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::SNAPSHOT_STATUS_AVAILABLE)
        },
    )
    .await;
    let taken = one(case, &taken_body, "DBClusterSnapshot");
    let source_storage = text(&taken, "AllocatedStorage");
    let source_zones = texts(&taken, "AvailabilityZone");
    assert!(
        !source_zones.is_empty(),
        "case {case:?}: the snapshot of a cluster reports the zones its data can be restored \
         into, got {taken}"
    );

    // The COPY of it, answered while it is still being made: nothing has been written into
    // it, so it has no storage allocated to it and no zone its data can be restored into.
    let copy = format!("{source}-copy");
    let copied = expect_ok(
        case,
        call(
            &router,
            "CopyDBClusterSnapshot",
            &params![
                "SourceDBClusterSnapshotIdentifier" => source,
                "TargetDBClusterSnapshotIdentifier" => copy,
            ],
        )
        .await,
    );
    assert_eq!(
        text(&copied, "Status"),
        st::SNAPSHOT_STATUS_COPYING,
        "case {case:?}: a cluster snapshot copy is answered in the copying status its own \
         Status member publishes, got {copied}"
    );
    assert_eq!(
        text(&copied, "AllocatedStorage"),
        "0",
        "case {case:?}: a copy that has not been made holds no storage, got {copied}"
    );
    assert!(
        texts(&copied, "AvailabilityZone").is_empty(),
        "case {case:?}: a copy that has not been made spans no zone, got {copied}"
    );

    // Once the clock has made it, the copy reports what the snapshot it was copied from
    // reports: it holds that snapshot's data.
    let read_copy = params!["DBClusterSnapshotIdentifier" => copy];
    let (settled_body, _polls) = poll_until(
        case,
        &format!("{copy} reaching available"),
        || call(&router, "DescribeDBClusterSnapshots", &read_copy),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::SNAPSHOT_STATUS_AVAILABLE)
        },
    )
    .await;
    let settled = one(case, &settled_body, "DBClusterSnapshot");
    assert_eq!(
        text(&settled, "AllocatedStorage"),
        source_storage,
        "case {case:?}: the made copy holds the storage its source holds, got {settled}"
    );
    assert_eq!(
        texts(&settled, "AvailabilityZone"),
        source_zones,
        "case {case:?}: the made copy spans the zones its source spans, got {settled}"
    );
}

#[tokio::test]
async fn a_retained_cluster_automated_backup_carries_no_tags_and_is_answered_deleted() {
    let router = emulator();
    let case = "a tagged Aurora MySQL cluster whose delete keeps its backup";
    let cluster = "emu-sbe-backup-cluster";

    expect_ok(
        case,
        call(
            &router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => cluster,
                "Engine" => "aurora-mysql",
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
                "BackupRetentionPeriod" => 1,
                "Tags.Tag.1.Key" => "owner",
                "Tags.Tag.1.Value" => "platform",
            ],
        )
        .await,
    );
    let read_cluster = params!["DBClusterIdentifier" => cluster];
    let (cluster_body, _polls) = poll_until(
        case,
        &format!("{cluster} reaching available"),
        || call(&router, "DescribeDBClusters", &read_cluster),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::DB_CLUSTER_STATUS_AVAILABLE)
        },
    )
    .await;
    let resource_id = text(&cluster_body, "DbClusterResourceId");
    assert_eq!(
        texts(&cluster_body, "Key"),
        vec!["owner".to_string()],
        "case {case:?}: the cluster carries the tag its create named, got {cluster_body}"
    );

    expect_ok(
        case,
        call(
            &router,
            "DeleteDBCluster",
            &params![
                "DBClusterIdentifier" => cluster,
                "SkipFinalSnapshot" => true,
                "DeleteAutomatedBackups" => false,
            ],
        )
        .await,
    );
    // The cluster's removal is the transition the accepted delete OWES, and the backup it
    // kept is what outlives it — waited for by polling the report, never by sleeping.
    let read_backup = params!["DbClusterResourceId" => resource_id];
    let (report, _polls) = poll_until(
        case,
        &format!("the retained backup of {cluster}"),
        || call(&router, "DescribeDBClusterAutomatedBackups", &read_backup),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::DB_CLUSTER_AUTOMATED_BACKUP_STATUS_RETAINED)
        },
    )
    .await;
    let backup = one(case, &report, "DBClusterAutomatedBackup");
    // The ARN carries the BACKUP's own id, in the one form an automated backup's id is
    // published in: the `ab-` prefix and a token of the published width drawn from the
    // lowercase base32 alphabet — not the `cluster-` plus digits-and-uppercase form of the
    // source cluster's resource id it is derived from.
    let arn = text(&backup, "DBClusterAutomatedBackupsArn");
    let published = rds_arn("cluster-auto-backup:ab-");
    let token = arn.strip_prefix(published.as_str()).unwrap_or_else(|| {
        panic!("case {case:?}: expected a cluster-auto-backup ARN carrying an ab- id, got {arn}")
    });
    assert_eq!(
        token.len(),
        AUTOMATED_BACKUP_ID_TOKEN_LEN,
        "case {case:?}: expected a {AUTOMATED_BACKUP_ID_TOKEN_LEN}-character id, got {arn}"
    );
    assert!(
        token
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'2'..=b'7')),
        "case {case:?}: the id is written in the lowercase base32 alphabet, got {arn}"
    );
    // An automated backup is a system record of a deleted cluster, not a resource of the
    // account's own: the tags the cluster carried went with it.
    assert!(
        texts(&backup, "Key").is_empty(),
        "case {case:?}: a cluster automated backup carries no tag, got {backup}"
    );
    // While it is retained there IS a window a restore can target.
    assert!(
        !text(&backup, "RestoreWindow").is_empty(),
        "case {case:?}: a retained backup reports the window it can be restored to, got \
         {backup}"
    );

    // The delete takes "the DbClusterResourceId value of the source DB cluster or the Amazon
    // Resource Name (ARN) of the automated backups": the ARN the report published resolves to
    // the backup it was published for, which is what makes the id inside it the backup's
    // identity rather than an opaque string.
    let removed = expect_ok(
        case,
        call(
            &router,
            "DeleteDBClusterAutomatedBackup",
            &params!["DbClusterResourceId" => arn],
        )
        .await,
    );
    assert_eq!(
        text(&removed, "DbClusterResourceId"),
        resource_id,
        "case {case:?}: the delete answers the backup the ARN named, got {removed}"
    );
    assert_eq!(
        text(&removed, "Status"),
        st::DB_CLUSTER_AUTOMATED_BACKUP_STATUS_DELETED,
        "case {case:?}: the delete answers the backup it removed as deleted, got {removed}"
    );
    assert_eq!(
        text(&removed, "RestoreWindow"),
        "",
        "case {case:?}: a deleted backup holds no window a restore can target, got {removed}"
    );
    assert!(
        texts(&removed, "Key").is_empty(),
        "case {case:?}: the delete reports no tag either, got {removed}"
    );
    assert_eq!(
        text(&removed, "DBClusterAutomatedBackupsArn"),
        arn,
        "case {case:?}: the delete names the backup by the ARN the report named it by, got \
         {removed}"
    );
}
