// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SNAPSHOTS of a DB CLUSTER GROUP: `CreateDBClusterGroupSnapshot` ->
//! `DescribeDBClusterGroupSnapshots` -> `DeleteDBClusterGroupSnapshot`, over groups built by
//! `CreateDBClusterGroup` and `AddDBClusterToDBClusterGroup`.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter` exactly as
//! the production router mounts it (through `db_instances::emulator`, the one mounting helper
//! this test target has), and each request is a real awsQuery form POST carrying the SigV4
//! credential scope the router keys on. The assertions read the XML the emulator answers with,
//! so a handler that computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * a snapshot of a DB cluster group is PERSISTED, carrying the group's settings as they stood
//!   when it was taken — its identifier and immutable resource id, the engine, the backup
//!   retention period and the preferred backup window — and "the snapshot contains a consistent
//!   snapshot of each member DB cluster", so it reports one member snapshot per member DB
//!   cluster the group held, read off those clusters' own records;
//! * both identifiers are "stored as a lowercase string", so every envelope reports them folded
//!   and a later read spelled in any case — or by ARN — addresses the one stored record;
//! * the snapshot is `creating` when the create answers and reaches `available` on its own, and
//!   while it is still being taken the state errors that go with that status hold;
//! * `DescribeDBClusterGroupSnapshots` reports what the create stored, selected by snapshot
//!   identifier, by group identifier and by `SnapshotType` — every snapshot a caller asked for
//!   is `manual`, so `automated` and `awsbackup` select none;
//! * `DeleteDBClusterGroupSnapshot` removes the record and answers the snapshot as it leaves it,
//!   after which every read of that identifier is the modelled `DBClusterGroupSnapshotNotFound`;
//! * a snapshot can only be taken of a group that is ready to be read consistently, and a
//!   refused create writes nothing: the identifier it named holds no snapshot afterwards.
//!
//! The table below spans what those rules generalise over: both engines the model publishes for
//! a DB cluster group, the published floor and ceiling of `BackupRetentionPeriod` and a value
//! between them, snapshot identifiers spelled in mixed and upper case, groups that copy their
//! tags to their snapshots and groups that do not, a group holding a member DB cluster and
//! groups holding none, and reads addressed by identifier as well as by ARN.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    db_cluster_group_not_available_for_snapshot_message, db_cluster_group_snapshot_state_message,
    unrecognized_filter_name_message, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE,
    DB_CLUSTER_GROUP_SNAPSHOT_ALREADY_EXISTS_MESSAGE, DB_CLUSTER_GROUP_SNAPSHOT_NOT_FOUND_MESSAGE,
    DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE, DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING,
    DB_CLUSTER_GROUP_SNAPSHOT_STATUS_DELETING, DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AUTOMATED,
    DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AWSBACKUP, DB_CLUSTER_GROUP_SNAPSHOT_TYPE_MANUAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_engine_versions::all_versions_of;
use crate::db_instances::{
    call, emulator, expect_error, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARNs below are read against.
const ACCOUNT: &str = "000000000000";

/// `DBClusterGroup$Status` / `DBClusterGroupSnapshot$Status` once the resource is ready to use.
const AVAILABLE: &str = DB_CLUSTER_GROUP_SNAPSHOT_STATUS_AVAILABLE;

/// `DBClusterGroupSnapshot$Status` while Amazon RDS is taking the snapshot.
const CREATING: &str = DB_CLUSTER_GROUP_SNAPSHOT_STATUS_CREATING;

/// `DBClusterGroupSnapshot$Status` while Amazon RDS is deleting it.
const DELETING: &str = DB_CLUSTER_GROUP_SNAPSHOT_STATUS_DELETING;

/// `DBClusterGroupSnapshot$SnapshotType` for a snapshot a caller asked for.
const MANUAL: &str = DB_CLUSTER_GROUP_SNAPSHOT_TYPE_MANUAL;

/// The wire error `<Code>` of `DBClusterGroupSnapshotNotFoundFault`, as its `awsQueryError`
/// trait declares it.
const SNAPSHOT_NOT_FOUND: &str = "DBClusterGroupSnapshotNotFound";

/// The wire error `<Code>` of `DBClusterGroupSnapshotAlreadyExistsFault`, likewise.
const SNAPSHOT_ALREADY_EXISTS: &str = "DBClusterGroupSnapshotAlreadyExists";

/// The wire error `<Code>` of `InvalidDBClusterGroupSnapshotStateFault`, likewise.
const INVALID_SNAPSHOT_STATE: &str = "InvalidDBClusterGroupSnapshotState";

/// The wire error `<Code>` of `InvalidDBClusterGroupStateFault`, likewise.
const INVALID_GROUP_STATE: &str = "InvalidDBClusterGroupState";

/// The wire error `<Code>` of `DBClusterGroupNotFoundFault`, likewise.
const GROUP_NOT_FOUND: &str = "DBClusterGroupNotFound";

/// The Query API common error a value the parameter does not accept is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// How a read NAMES the snapshot it asks for.
#[derive(Debug, Clone, Copy)]
enum NamedBy {
    /// The identifier exactly as the create spelled it, which is not the case it is stored in.
    AsCreated,
    /// The snapshot's ARN, the other form the member accepts.
    Arn,
}

/// One row of the snapshot lifecycle table.
struct SnapshotCase {
    case: &'static str,
    /// The `DBClusterGroupIdentifier` the create names.
    group: &'static str,
    /// The `DBClusterGroupSnapshotIdentifier` the create names, spelled as the request writes
    /// it: "this parameter is stored as a lowercase string", so every envelope reports it
    /// folded.
    snapshot: &'static str,
    /// The engine the group runs — "all member DB clusters must use this engine".
    engine: &'static str,
    /// The `BackupRetentionPeriod` the group is created with: "must be a value from 1 to 35".
    backup_retention_period: i32,
    /// The `PreferredBackupWindow` the group is created with.
    preferred_backup_window: &'static str,
    /// Whether the group copies its own tags to its snapshots
    /// (`DBClusterGroup$CopyTagsToSnapshot`).
    copy_tags_to_snapshot: bool,
    /// Whether a member DB cluster joins the group before the snapshot is taken, so the
    /// snapshot reports a member snapshot for it.
    with_member: bool,
    named_by: NamedBy,
}

/// The rows: the engines, retention bounds, identifier spellings, tag-copy settings, member
/// counts and reference forms the rules generalise over, as the module docs list them.
const SNAPSHOT_CASES: &[SnapshotCase] = &[
    SnapshotCase {
        case: "aurora-mysql, retention floor, tags copied, one member, read by identifier",
        group: "emu-cgs-mysql-floor",
        snapshot: "Emu-CGS-MySQL-Floor-Snap",
        engine: "aurora-mysql",
        // The published floor of `BackupRetentionPeriod`.
        backup_retention_period: 1,
        preferred_backup_window: "03:00-03:30",
        copy_tags_to_snapshot: true,
        with_member: true,
        named_by: NamedBy::AsCreated,
    },
    SnapshotCase {
        case: "aurora-postgresql, retention ceiling, tags not copied, read by ARN",
        group: "emu-cgs-postgres-ceiling",
        snapshot: "EMU-CGS-POSTGRES-CEILING-SNAP",
        engine: "aurora-postgresql",
        // The published ceiling of `BackupRetentionPeriod`.
        backup_retention_period: 35,
        preferred_backup_window: "21:45-22:15",
        copy_tags_to_snapshot: false,
        with_member: false,
        named_by: NamedBy::Arn,
    },
    SnapshotCase {
        case: "aurora-mysql, retention between the bounds, tags copied, read by ARN",
        group: "emu-cgs-mysql-middle",
        snapshot: "emu-cgs-mysql-middle-snap",
        engine: "aurora-mysql",
        backup_retention_period: 7,
        preferred_backup_window: "11:00-11:30",
        copy_tags_to_snapshot: true,
        with_member: false,
        named_by: NamedBy::Arn,
    },
];

/// The tag the GROUP carries, which its snapshots inherit only where it asks for that.
const GROUP_TAG: (&str, &str) = ("owner", "cluster-group-suite");

/// The tag the snapshot's own request carries, which it keeps whatever the group says.
const SNAPSHOT_TAG: (&str, &str) = ("purpose", "lifecycle-row");

/// `arn:aws:rds:<region>:<account>:cluster-group-snapshot:<identifier>` — the ARN form a DB
/// cluster group snapshot reports, as `DBClusterGroupSnapshotArn`'s own pattern publishes it.
fn snapshot_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-group-snapshot:{identifier}")
}

/// `CreateDBClusterGroup` with the row's settings and the group's own tag.
async fn create_group(router: &MultiServiceRouter, row: &SnapshotCase) -> (u16, String) {
    call(
        router,
        "CreateDBClusterGroup",
        &params![
            "DBClusterGroupIdentifier" => row.group,
            "Engine" => row.engine,
            "BackupRetentionPeriod" => row.backup_retention_period,
            "PreferredBackupWindow" => row.preferred_backup_window,
            "CopyTagsToSnapshot" => row.copy_tags_to_snapshot,
            "Tags.Tag.1.Key" => GROUP_TAG.0,
            "Tags.Tag.1.Value" => GROUP_TAG.1,
        ],
    )
    .await
}

/// `DescribeDBClusterGroups` for one group.
async fn read_group(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterGroups",
        &params!["DBClusterGroupIdentifier" => named],
    )
    .await
}

/// Wait until the DB cluster group `named` reports `available`, the one status a snapshot can be
/// taken in. The poll makes only REPORTING calls, so only a transition this service's clock owes
/// can end it.
async fn group_available(router: &MultiServiceRouter, case: &str, named: &str) {
    poll_until(
        case,
        "the DB cluster group to become available",
        || read_group(router, named),
        |status, body| status == 200 && text(body, "Status") == AVAILABLE,
    )
    .await;
}

/// `CreateDBClusterGroupSnapshot` with the snapshot's own tag.
async fn create_snapshot(
    router: &MultiServiceRouter,
    group: &str,
    snapshot: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBClusterGroupSnapshot",
        &params![
            "DBClusterGroupIdentifier" => group,
            "DBClusterGroupSnapshotIdentifier" => snapshot,
            "Tags.Tag.1.Key" => SNAPSHOT_TAG.0,
            "Tags.Tag.1.Value" => SNAPSHOT_TAG.1,
        ],
    )
    .await
}

/// `DescribeDBClusterGroupSnapshots` with `request`.
async fn read_snapshots(
    router: &MultiServiceRouter,
    request: &[(&str, String)],
) -> (u16, String) {
    call(router, "DescribeDBClusterGroupSnapshots", request).await
}

/// `DescribeDBClusterGroupSnapshots` for one snapshot, named as `named`.
async fn read_snapshot(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    read_snapshots(
        router,
        &params!["DBClusterGroupSnapshotIdentifier" => named],
    )
    .await
}

/// Assert the envelope `body` reports `member` as `expected`.
fn assert_member(case: &str, body: &str, member: &str, expected: &str) {
    let reported = text(body, member);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {member} {expected:?}, got {reported:?} in {body}"
    );
}

/// Assert the message a refusal carries.
fn assert_message(case: &str, body: &str, expected: &str) {
    let message = text(body, "Message");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?} in {body}"
    );
}

/// The `(key, value)` pairs a `TagList` reports, in the order it reports them. `Key` and
/// `Value` appear only inside a snapshot's tag list, so the two readings line up pairwise.
fn reported_tags(body: &str) -> Vec<(String, String)> {
    texts(body, "Key")
        .into_iter()
        .zip(texts(body, "Value"))
        .collect()
}

/// Put one member DB cluster in `group`, at the engine version the group stands on: the LATEST
/// release its engine publishes, read off `DescribeDBEngineVersions` rather than written here,
/// because that is the floor a cluster has to reach to join a group holding no member yet.
async fn add_one_member(router: &MultiServiceRouter, row: &SnapshotCase) -> String {
    let published = all_versions_of(router, row.engine).await;
    let newest = published
        .last()
        .unwrap_or_else(|| panic!("case {:?}: the catalogue publishes no version", row.case))
        .engine_version
        .clone();
    let cluster = format!("{}-member", row.group);
    expect_ok(
        row.case,
        call(
            router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => cluster.clone(),
                "Engine" => row.engine,
                "EngineVersion" => newest,
                "BackupRetentionPeriod" => row.backup_retention_period,
            ],
        )
        .await,
    );
    poll_until(
        row.case,
        "the member DB cluster to become available",
        || async {
            call(
                router,
                "DescribeDBClusters",
                &params!["DBClusterIdentifier" => cluster.clone()],
            )
            .await
        },
        |status, body| status == 200 && text(body, "Status") == AVAILABLE,
    )
    .await;
    expect_ok(
        row.case,
        call(
            router,
            "AddDBClusterToDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => row.group,
                "DBClusterIdentifier" => cluster.clone(),
            ],
        )
        .await,
    );
    // The add puts the group back through `modifying`, so the snapshot below waits for the one
    // status it can be taken in.
    group_available(router, row.case, row.group).await;
    cluster
}

/// RULE: a snapshot of a DB cluster group is persisted with the group's settings and members as
/// they stood when it was taken, reaches `available` on its own, is reported by every selector
/// the read publishes, and is gone — as the modelled not-found fault — once it is deleted.
#[tokio::test]
async fn a_db_cluster_group_snapshot_is_stored_reported_and_then_deleted() {
    let router = emulator();

    for row in SNAPSHOT_CASES {
        let folded = row.snapshot.to_ascii_lowercase();
        let arn = snapshot_arn(&folded);
        let created_group = expect_ok(row.case, create_group(&router, row).await);
        let resource_id = text(&created_group, "DBClusterGroupResourceId");
        group_available(&router, row.case, row.group).await;
        let member = match row.with_member {
            true => Some(add_one_member(&router, row).await),
            false => None,
        };

        // The create answers the record it stored: the identifiers folded, the group's settings
        // copied onto the snapshot, and the status the snapshot really stands in.
        let created = expect_ok(row.case, create_snapshot(&router, row.group, row.snapshot).await);
        for (member_name, expected) in [
            ("DBClusterGroupSnapshotIdentifier", folded.clone()),
            ("DBClusterGroupIdentifier", row.group.to_string()),
            ("DBClusterGroupResourceId", resource_id.clone()),
            ("DBClusterGroupSnapshotArn", arn.clone()),
            ("SnapshotType", MANUAL.to_string()),
            ("Status", CREATING.to_string()),
            ("Engine", row.engine.to_string()),
            (
                "BackupRetentionPeriod",
                row.backup_retention_period.to_string(),
            ),
            (
                "PreferredBackupWindow",
                row.preferred_backup_window.to_string(),
            ),
        ] {
            assert_member(row.case, &created, member_name, &expected);
        }
        // The snapshot is taken AT an instant and the data it holds reflects that instant, so
        // both times are the one UTC timestamp the call was accepted at.
        let taken_at = text(&created, "SnapshotCreateTime");
        assert!(
            taken_at.starts_with("20") && taken_at.ends_with('Z'),
            "case {:?}: expected a UTC SnapshotCreateTime, got {taken_at:?}",
            row.case
        );
        assert_member(row.case, &created, "SnapshotDatabaseTime", &taken_at);
        // The tags: the request's own always, the group's only where the group asks for them.
        let mut expected_tags = vec![(SNAPSHOT_TAG.0.to_string(), SNAPSHOT_TAG.1.to_string())];
        if row.copy_tags_to_snapshot {
            expected_tags.insert(0, (GROUP_TAG.0.to_string(), GROUP_TAG.1.to_string()));
        }
        let tags = reported_tags(&created);
        assert_eq!(
            tags, expected_tags,
            "case {:?}: expected the tags {expected_tags:?}, got {tags:?} in {created}",
            row.case
        );

        // While the snapshot is still being taken, the state errors that go with that status
        // hold: a delete of one that is not finished is the modelled snapshot-state fault.
        let refused_delete = expect_error(
            row.case,
            call(
                &router,
                "DeleteDBClusterGroupSnapshot",
                &params!["DBClusterGroupSnapshotIdentifier" => folded.clone()],
            )
            .await,
            400,
            INVALID_SNAPSHOT_STATE,
        );
        assert_message(
            row.case,
            &refused_delete,
            &db_cluster_group_snapshot_state_message(&folded, CREATING, "deleted"),
        );

        // The clock makes it available on its own; a reporting call materialises that.
        let (ready, _polls) = poll_until(
            row.case,
            "the snapshot to become available",
            || read_snapshot(&router, &folded),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        // "The snapshot contains a consistent snapshot of each member DB cluster": one member
        // snapshot per member the group held, naming that cluster and nothing invented.
        let member_snapshots = subtrees(&ready, "DBClusterGroupMemberSnapshot");
        match &member {
            Some(cluster) => {
                assert_eq!(
                    member_snapshots.len(),
                    1,
                    "case {:?}: expected one member snapshot, got {ready}",
                    row.case
                );
                let entry = &member_snapshots[0];
                assert_member(row.case, entry, "DBClusterIdentifier", cluster);
                let resource = text(entry, "DBClusterResourceId");
                assert!(
                    resource.starts_with("cluster-"),
                    "case {:?}: expected the member's own resource id, got {resource:?}",
                    row.case
                );
                assert!(
                    !text(entry, "EngineVersion").is_empty(),
                    "case {:?}: expected the member's engine version, got {entry}",
                    row.case
                );
                assert!(
                    !text(entry, "StorageEncryptionType").is_empty(),
                    "case {:?}: expected the member's storage encryption type, got {entry}",
                    row.case
                );
            }
            None => assert!(
                member_snapshots.is_empty(),
                "case {:?}: a group holding no member has no member snapshot, got {ready}",
                row.case
            ),
        }

        // Every selector the read publishes finds the one stored snapshot: its identifier in the
        // spelling the row names it by, its group's identifier, and the `manual` type.
        let named = match row.named_by {
            NamedBy::AsCreated => row.snapshot.to_string(),
            NamedBy::Arn => arn.clone(),
        };
        let by_name = expect_ok(row.case, read_snapshot(&router, &named).await);
        assert_member(
            row.case,
            &by_name,
            "DBClusterGroupSnapshotIdentifier",
            &folded,
        );
        let by_group = expect_ok(
            row.case,
            read_snapshots(&router, &params!["DBClusterGroupIdentifier" => row.group]).await,
        );
        assert!(
            texts(&by_group, "DBClusterGroupSnapshotIdentifier").contains(&folded),
            "case {:?}: expected the group's snapshot in {by_group}",
            row.case
        );
        for (snapshot_type, selects) in [
            (MANUAL, true),
            (DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AUTOMATED, false),
            (DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AWSBACKUP, false),
        ] {
            let body = expect_ok(
                row.case,
                read_snapshots(
                    &router,
                    &params![
                        "DBClusterGroupSnapshotIdentifier" => folded.clone(),
                        "SnapshotType" => snapshot_type,
                    ],
                )
                .await,
            );
            let reported = texts(&body, "DBClusterGroupSnapshotIdentifier").contains(&folded);
            assert_eq!(
                reported, selects,
                "case {:?}: SnapshotType {snapshot_type:?} selects {selects}, got {body}",
                row.case
            );
        }

        // A second create under the one identifier is the modelled collision rather than a
        // silent overwrite of the snapshot already stored.
        let collided = expect_error(
            row.case,
            create_snapshot(&router, row.group, row.snapshot).await,
            400,
            SNAPSHOT_ALREADY_EXISTS,
        );
        assert_message(
            row.case,
            &collided,
            DB_CLUSTER_GROUP_SNAPSHOT_ALREADY_EXISTS_MESSAGE,
        );

        // The delete answers the snapshot as it leaves it and removes the record, so every later
        // read of the identifier — in any spelling, and the delete itself — is the modelled 404.
        let deleted = expect_ok(
            row.case,
            call(
                &router,
                "DeleteDBClusterGroupSnapshot",
                &params!["DBClusterGroupSnapshotIdentifier" => named.clone()],
            )
            .await,
        );
        assert_member(
            row.case,
            &deleted,
            "DBClusterGroupSnapshotIdentifier",
            &folded,
        );
        assert_member(row.case, &deleted, "Status", DELETING);
        for operation in [
            "DescribeDBClusterGroupSnapshots",
            "DeleteDBClusterGroupSnapshot",
        ] {
            let gone = expect_error(
                row.case,
                call(
                    &router,
                    operation,
                    &params!["DBClusterGroupSnapshotIdentifier" => folded.clone()],
                )
                .await,
                404,
                SNAPSHOT_NOT_FOUND,
            );
            assert_message(row.case, &gone, DB_CLUSTER_GROUP_SNAPSHOT_NOT_FOUND_MESSAGE);
        }
        // ... and the group's own report of its snapshots no longer carries it, while the group
        // itself is untouched by the delete.
        let after = expect_ok(
            row.case,
            read_snapshots(&router, &params!["DBClusterGroupIdentifier" => row.group]).await,
        );
        assert!(
            !texts(&after, "DBClusterGroupSnapshotIdentifier").contains(&folded),
            "case {:?}: the deleted snapshot is still reported in {after}",
            row.case
        );
        let group_after = expect_ok(row.case, read_group(&router, row.group).await);
        assert_member(row.case, &group_after, "Status", AVAILABLE);
    }
}

/// RULE: a snapshot is taken only of a DB cluster group that exists and is ready to be read
/// consistently, and a refused create writes nothing — the identifier it named holds no snapshot
/// afterwards, and the create that follows the group becoming available is the one that stores
/// it.
#[tokio::test]
async fn a_snapshot_of_a_group_that_cannot_be_read_is_refused_and_stores_nothing() {
    let router = emulator();

    // A group no create of this Region ever stored, in the spellings the member admits.
    for group in ["a", "emu-cgs-nothing-created", "Emu-CGS-Mixed-Case-Absent"] {
        let case = format!("a snapshot of the absent group {group:?}");
        let snapshot = "emu-cgs-of-an-absent-group";
        let refused = expect_error(
            &case,
            create_snapshot(&router, group, snapshot).await,
            404,
            GROUP_NOT_FOUND,
        );
        assert_message(&case, &refused, DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE);
        // Nothing was stored under the identifier the refused create named.
        let gone = expect_error(
            &case,
            read_snapshot(&router, snapshot).await,
            404,
            SNAPSHOT_NOT_FOUND,
        );
        assert_message(&case, &gone, DB_CLUSTER_GROUP_SNAPSHOT_NOT_FOUND_MESSAGE);
    }

    // A group that is still being created is not one a consistent snapshot can be taken of: the
    // refusal names the status it is in, and the snapshot asked for a moment later — once the
    // clock has made the group available — is stored.
    let row = &SNAPSHOT_CASES[0];
    let pending_group = "emu-cgs-still-creating";
    let snapshot = "emu-cgs-after-the-group-settles";
    expect_ok(
        "a group still being created",
        call(
            &router,
            "CreateDBClusterGroup",
            &params![
                "DBClusterGroupIdentifier" => pending_group,
                "Engine" => row.engine,
            ],
        )
        .await,
    );
    let refused = expect_error(
        "a group still being created",
        create_snapshot(&router, pending_group, snapshot).await,
        400,
        INVALID_GROUP_STATE,
    );
    assert_message(
        "a group still being created",
        &refused,
        &db_cluster_group_not_available_for_snapshot_message(CREATING),
    );
    expect_error(
        "a group still being created",
        read_snapshot(&router, snapshot).await,
        404,
        SNAPSHOT_NOT_FOUND,
    );
    group_available(&router, "a group still being created", pending_group).await;
    let stored = expect_ok(
        "a group that has become available",
        create_snapshot(&router, pending_group, snapshot).await,
    );
    assert_member(
        "a group that has become available",
        &stored,
        "DBClusterGroupSnapshotIdentifier",
        snapshot,
    );

    // A group whose delete has been accepted is on its way out, so no snapshot is taken of it
    // either — the refusal names THAT status.
    expect_ok(
        "a group on its way out",
        call(
            &router,
            "DeleteDBClusterGroup",
            &params!["DBClusterGroupIdentifier" => pending_group],
        )
        .await,
    );
    let on_its_way_out = expect_error(
        "a group on its way out",
        create_snapshot(&router, pending_group, "emu-cgs-of-a-deleting-group").await,
        400,
        INVALID_GROUP_STATE,
    );
    assert_message(
        "a group on its way out",
        &on_its_way_out,
        &db_cluster_group_not_available_for_snapshot_message(DELETING),
    );
}

/// RULE: the report refuses what it cannot serve rather than answering a page the caller cannot
/// place — a filter whose name it publishes no meaning for, and a `SnapshotType` outside the
/// values the model publishes.
#[tokio::test]
async fn the_snapshot_report_refuses_a_selector_it_publishes_no_meaning_for() {
    let router = emulator();

    for name in ["db-cluster-group-id", "snapshot-type", "engine"] {
        let case = format!("the filter {name:?}");
        let refused = expect_error(
            &case,
            read_snapshots(
                &router,
                &params![
                    "Filters.Filter.1.Name" => name,
                    "Filters.Filter.1.Values.Value.1" => "anything",
                ],
            )
            .await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        assert_message(&case, &refused, &unrecognized_filter_name_message(name));
    }

    // A value outside the set `DBClusterGroupSnapshotType` publishes names no class of snapshot
    // this report could select, and is refused at this service's boundary against the member's
    // own enum rather than silently matching nothing.
    for snapshot_type in ["shared", "public", "Manual", ""] {
        let case = format!("the snapshot type {snapshot_type:?}");
        let refused = expect_error(
            &case,
            read_snapshots(&router, &params!["SnapshotType" => snapshot_type]).await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&refused, "Message");
        assert!(
            message.contains(MANUAL) && message.contains(DB_CLUSTER_GROUP_SNAPSHOT_TYPE_AUTOMATED),
            "case {case:?}: the refusal must name the published values, got {message:?}"
        );
    }

    // A report of a Region that holds no snapshot at all is an EMPTY page rather than a refusal:
    // "no snapshots" and "no such snapshot" are different answers.
    let empty = expect_ok("an empty report", read_snapshots(&router, &[]).await);
    assert!(
        texts(&empty, "DBClusterGroupSnapshotIdentifier").is_empty(),
        "case \"an empty report\": expected no snapshot, got {empty}"
    );
    assert!(
        optional_text(&empty, "Marker").is_none(),
        "case \"an empty report\": an empty page carries no Marker, got {empty}"
    );
}
