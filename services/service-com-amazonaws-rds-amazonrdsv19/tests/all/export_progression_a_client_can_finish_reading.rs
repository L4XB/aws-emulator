// SPDX-License-Identifier: CC0-1.0

//! What an export's progression costs the CLIENT that polls it: whether that client can finish
//! reading the walk it was given.
//!
//! The rule under test: **a progression a client reaches by POLLING a reporting call ends
//! BETWEEN two of that client's reads. `ExportTask$Status` is "the progress status of the
//! export task" and `DescribeExportTasks` is the call it is polled with, so observing a
//! progression costs such a client TWO reads: the one it issues straight after the call that
//! started the export, which has to find the task on its way, and the NEXT one, which has to
//! find it finished. So the whole walk outlasts the first of those reads and is over by the
//! second — a task whose terminal status is still owed when the second one arrives leaves the
//! client that already asked twice sleeping for a whole poll interval of its own before it may
//! ask again.**
//!
//! Grounded in the model: `smithy_query(query="shape", shape="ExportTask")` documents `Status`
//! as "The progress status of the export task" over CANCELED, CANCELING, COMPLETE, FAILED,
//! IN_PROGRESS and STARTING, `TaskStartTime` as "the time that the snapshot was started" and
//! `TaskEndTime` as "the time that the snapshot was created" — the two instants the task
//! itself reports the walk between — and `smithy_query(query="operation",
//! operation="DescribeExportTasks")` is the report a client polls them from.
//!
//! The sibling suite [`crate::export_progression_is_observable`] pins the same rule on the span
//! itself; this one pins it on the walk a client really drives, read off the instants the TASK
//! reports rather than off any clock of this test's own.
//!
//! The rows span what the rule generalises over — the SOURCE an export reads (a DB snapshot, a
//! DB cluster snapshot and a live DB cluster), the `S3Prefix` given and omitted, and the
//! family's other polled progression, the `CANCELING` → `CANCELED` walk a cancellation starts
//! — because none of them changes what a polling client can finish reading.
//!
//! Nothing here sleeps and no assertion is on how fast the host runs: every wait is a poll loop
//! over reporting calls with its own generous deadline
//! ([`crate::lifecycle_poll_loops::poll_until`]), and the one duration asserted is the
//! difference between two instants the emulator itself computed.
//!
//! Amazon S3, IAM and KMS are mounted beside this service on ONE engine, exactly as the
//! assembled router mounts them, so each export resolves its destination, role and key against
//! the services that own them and the objects it wrote are listed through Amazon S3's own
//! `ListObjectsV2`.

use std::time::Duration;

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{create_bucket, emulator, export_role_policy, kms, role, s3};

/// The canonical account id every generated emulator presents, which the source ARNs below are
/// read against.
const ACCOUNT: &str = "000000000000";

/// The master user the sources are created with, and its password — test credentials, and the
/// only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// What ONE read of a client out of this process costs: a third of a second for a reporting
/// call that crosses a socket, a signature and a process boundary. Written here as the
/// requirement rather than read from the crate under test.
const A_CLIENT_READ: Duration = Duration::from_millis(300);

/// What the WHOLE walk may take, as the client polling it experiences it: the two reads it
/// observes a progression with — the one that finds the task under way and the next, which has
/// to find it finished.
const TWO_CLIENT_READS: Duration = Duration::from_millis(600);

/// The statuses an export task is still UNDER WAY in, as `ExportTask$Status` publishes them
/// ("CANCELED CANCELING COMPLETE FAILED IN_PROGRESS STARTING"): the two a task that has neither
/// stopped nor been asked to stop reports. AWS publishes these values, so they are written out
/// here rather than read from the crate under test.
const UNDER_WAY: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// The statuses an export task has STOPPED in, likewise written out here.
const STOPPED: [&str; 3] = ["CANCELED", "COMPLETE", "FAILED"];

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Which source a row's export reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// A DB snapshot of a DB instance.
    Snapshot,
    /// A DB cluster snapshot of a DB cluster.
    ClusterSnapshot,
    /// The DB cluster itself, read as it stands.
    Cluster,
}

/// One row: what the export reads, where it writes, and which progression is polled.
struct Row {
    case: &'static str,
    /// `ExportTaskIdentifier`, distinct per row so no row can see another's task.
    task: &'static str,
    source: Source,
    /// `S3Prefix`, given or omitted.
    prefix: Option<&'static str>,
    /// Whether the row CANCELS the export once it has seen it under way, which is the family's
    /// other polled progression.
    cancel: bool,
}

/// The rows: the sources an export reads, the prefix given and omitted, and the cancellation.
const ROWS: &[Row] = &[
    Row {
        case: "a DB snapshot, written at the root of the bucket",
        task: "emu-walk-snapshot-rooted",
        source: Source::Snapshot,
        prefix: None,
        cancel: false,
    },
    Row {
        case: "a DB snapshot, written under a prefix",
        task: "emu-walk-snapshot-prefixed",
        source: Source::Snapshot,
        prefix: Some("exports/nightly"),
        cancel: false,
    },
    Row {
        case: "a DB cluster snapshot",
        task: "emu-walk-cluster-snapshot",
        source: Source::ClusterSnapshot,
        prefix: Some("exports"),
        cancel: false,
    },
    Row {
        case: "a live DB cluster",
        task: "emu-walk-cluster",
        source: Source::Cluster,
        prefix: None,
        cancel: false,
    },
    Row {
        case: "an export a client cancels once it has seen it under way",
        task: "emu-walk-cancelled",
        source: Source::Snapshot,
        prefix: None,
        cancel: true,
    },
];

/// Everything one export names, each part held by the service that owns it.
struct Fixture {
    router: MultiServiceRouter,
    bucket: &'static str,
    role_arn: String,
    key_id: String,
    /// The ARN of each source a row may read.
    snapshot_arn: String,
    cluster_snapshot_arn: String,
    cluster_arn: String,
}

impl Fixture {
    /// The ARN the row's export reads.
    fn source_arn(&self, row: &Row) -> &str {
        match row.source {
            Source::Snapshot => &self.snapshot_arn,
            Source::ClusterSnapshot => &self.cluster_snapshot_arn,
            Source::Cluster => &self.cluster_arn,
        }
    }
}

/// Provision the DB instance, the DB cluster and the two snapshots the rows read, and the
/// destination bucket, export role and encryption key they write under — every wait a poll
/// loop over reporting calls.
async fn fixture() -> Fixture {
    const INSTANCE: &str = "emu-walk-instance";
    const SNAPSHOT: &str = "emu-walk-instance-snapshot";
    const CLUSTER: &str = "emu-walk-cluster-source";
    const CLUSTER_MEMBER: &str = "emu-walk-cluster-member";
    const CLUSTER_SNAPSHOT: &str = "emu-walk-cluster-source-snapshot";
    const BUCKET: &str = "emu-walk-export-bucket";
    let case = "the export fixture";

    let (router, _engine) = emulator();
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "Engine" => "mysql",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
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
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => CLUSTER,
                "Engine" => "aurora-mysql",
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    let read_instance = params!["DBInstanceIdentifier" => INSTANCE];
    poll_until(
        case,
        "the source DB instance becoming available",
        || call(&router, "DescribeDBInstances", &read_instance),
        |status, body| {
            status == 200 && text(body, "DBInstanceStatus") == st::DB_INSTANCE_STATUS_AVAILABLE
        },
    )
    .await;
    let read_cluster = params!["DBClusterIdentifier" => CLUSTER];
    poll_until(
        case,
        "the source DB cluster becoming available",
        || call(&router, "DescribeDBClusters", &read_cluster),
        |status, body| status == 200 && text(body, "Status") == st::DB_CLUSTER_STATUS_AVAILABLE,
    )
    .await;
    // An export of a DB cluster reads that cluster through a member, so the cluster a row
    // exports where it stands holds one.
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => CLUSTER_MEMBER,
                "Engine" => "aurora-mysql",
                "DBInstanceClass" => "db.r6g.large",
                "DBClusterIdentifier" => CLUSTER,
            ],
        )
        .await,
    );
    let read_member = params!["DBInstanceIdentifier" => CLUSTER_MEMBER];
    poll_until(
        case,
        "the cluster's member DB instance becoming available",
        || call(&router, "DescribeDBInstances", &read_member),
        |status, body| {
            status == 200 && text(body, "DBInstanceStatus") == st::DB_INSTANCE_STATUS_AVAILABLE
        },
    )
    .await;

    expect_ok(
        case,
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    expect_ok(
        case,
        call(
            &router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => CLUSTER,
                "DBClusterSnapshotIdentifier" => CLUSTER_SNAPSHOT,
            ],
        )
        .await,
    );
    let read_snapshot = params!["DBSnapshotIdentifier" => SNAPSHOT];
    let (snapshot, _polls) = poll_until(
        case,
        "the exported DB snapshot becoming available",
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| status == 200 && text(body, "Status") == st::SNAPSHOT_STATUS_AVAILABLE,
    )
    .await;
    let read_cluster_snapshot = params!["DBClusterSnapshotIdentifier" => CLUSTER_SNAPSHOT];
    poll_until(
        case,
        "the exported DB cluster snapshot becoming available",
        || call(&router, "DescribeDBClusterSnapshots", &read_cluster_snapshot),
        |status, body| status == 200 && text(body, "Status") == st::SNAPSHOT_STATUS_AVAILABLE,
    )
    .await;

    create_bucket(&router, BUCKET, REGION).await;
    let key_id = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated KMS creates the export key")
        .key_metadata()
        .map(|metadata| metadata.key_id().to_string())
        .expect("the created key reports its id");
    let role_arn = role(
        &router,
        "emu-walk-export-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(BUCKET)),
    )
    .await;

    Fixture {
        bucket: BUCKET,
        role_arn,
        key_id,
        snapshot_arn: text(&snapshot, "DBSnapshotArn"),
        cluster_snapshot_arn: format!(
            "arn:aws:rds:{REGION}:{ACCOUNT}:cluster-snapshot:{CLUSTER_SNAPSHOT}"
        ),
        cluster_arn: format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{CLUSTER}"),
        router,
    }
}

/// The instant `reported` names, read with the same reader an SDK reads a date-time member
/// with.
fn instant_of(case: &str, member: &str, reported: &str) -> f64 {
    ::aws_smithy_types::DateTime::from_str(
        reported,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| {
        panic!("case {case:?}: {member} {reported:?} must be an RFC 3339 instant, got {error}")
    })
    .as_secs_f64()
}

/// How long the task says its walk took: `TaskEndTime` less `TaskStartTime`, the two instants
/// the task itself reports — so what is asserted is the emulator's own arithmetic and not how
/// fast this host ran the poll loop.
fn reported_walk(case: &str, task: &str) -> Duration {
    let started = instant_of(case, "TaskStartTime", &text(task, "TaskStartTime"));
    let ended = instant_of(case, "TaskEndTime", &text(task, "TaskEndTime"));
    assert!(
        ended >= started,
        "case {case:?}: a task cannot have ended before it started, got TaskStartTime \
         {started} and TaskEndTime {ended}"
    );
    Duration::from_secs_f64(ended - started)
}

/// RULE: see the module docs — whatever an export reads and wherever it writes, the whole walk
/// it was given is over within the two reads the client polling it observes it with, and the
/// first of those reads still finds the task on its way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_export_walk_is_over_within_the_two_reads_a_polling_client_makes() {
    let fixture = fixture().await;

    for row in ROWS {
        let case = row.case;
        let mut request: Vec<(&str, String)> = params![
            "ExportTaskIdentifier" => row.task,
            "SourceArn" => fixture.source_arn(row),
            "S3BucketName" => fixture.bucket,
            "IamRoleArn" => fixture.role_arn,
            "KmsKeyId" => fixture.key_id,
        ]
        .to_vec();
        if let Some(prefix) = row.prefix {
            request.push(("S3Prefix", prefix.to_string()));
        }

        let started = expect_ok(case, call(&fixture.router, "StartExportTask", &request).await);
        let accepted = text(&started, "Status");
        assert!(
            UNDER_WAY.contains(&accepted.as_str()),
            "case {case:?}: an accepted export answers a status it is still under way in \
             ({UNDER_WAY:?}), got {accepted:?} in {started}"
        );

        // The FIRST of the two reads: it finds the task on its way, which is what makes the
        // walk one the client can see at all.
        let describe = params!["ExportTaskIdentifier" => row.task];
        let first = expect_ok(
            case,
            call(&fixture.router, "DescribeExportTasks", &describe).await,
        );
        let reported = text(&first, "Status");
        assert!(
            UNDER_WAY.contains(&reported.as_str()),
            "case {case:?}: the read issued straight after the start must find the task under \
             way ({UNDER_WAY:?}), got {reported:?} in {first}"
        );
        assert_eq!(
            optional_text(&first, "TaskEndTime"),
            None,
            "case {case:?}: a task that has not stopped carries no end time, got {first}"
        );

        if row.cancel {
            // The family's OTHER polled progression, walked the same way: the read after the
            // cancel finds the task winding down, and the walk ends in the status the client
            // is polling for.
            let cancelled = expect_ok(
                case,
                call(
                    &fixture.router,
                    "CancelExportTask",
                    &params!["ExportTaskIdentifier" => row.task],
                )
                .await,
            );
            let accepted = text(&cancelled, "Status");
            assert_eq!(
                accepted,
                st::EXPORT_TASK_STATUS_CANCELING,
                "case {case:?}: an accepted cancellation answers {}, got {accepted:?} in \
                 {cancelled}",
                st::EXPORT_TASK_STATUS_CANCELING
            );
            let after_the_cancel = expect_ok(
                case,
                call(&fixture.router, "DescribeExportTasks", &describe).await,
            );
            let winding_down = text(&after_the_cancel, "Status");
            assert_eq!(
                winding_down,
                st::EXPORT_TASK_STATUS_CANCELING,
                "case {case:?}: the read issued straight after the cancel must still find the \
                 task winding down, got {winding_down:?} in {after_the_cancel}"
            );
            let (ended, _polls) = poll_until(
                case,
                "the cancelled export reaching the status it stopped in",
                || call(&fixture.router, "DescribeExportTasks", &describe),
                |status, body| status == 200 && STOPPED.contains(&text(body, "Status").as_str()),
            )
            .await;
            let stopped = text(&ended, "Status");
            assert_eq!(
                stopped,
                st::EXPORT_TASK_STATUS_CANCELED,
                "case {case:?}: an export a client cancelled stops as {}, got {stopped:?} in \
                 {ended}",
                st::EXPORT_TASK_STATUS_CANCELED
            );
            assert!(
                optional_text(&ended, "TaskEndTime").is_some(),
                "case {case:?}: a task that has stopped reports when it stopped, got {ended}"
            );
            continue;
        }

        // The SECOND read: the clock has taken the task to the status the client polls for by
        // the time it arrives, and the instants the task reports say so — the walk between
        // them fits inside the two reads, and is not so short that the first read could have
        // missed it.
        let (settled, _polls) = poll_until(
            case,
            "the export reaching the status it stopped in",
            || call(&fixture.router, "DescribeExportTasks", &describe),
            |status, body| status == 200 && STOPPED.contains(&text(body, "Status").as_str()),
        )
        .await;
        let stopped = text(&settled, "Status");
        assert_eq!(
            stopped,
            st::EXPORT_TASK_STATUS_COMPLETE,
            "case {case:?}: an export that was performed stops as {}, got {stopped:?} in \
             {settled}",
            st::EXPORT_TASK_STATUS_COMPLETE
        );
        let walk = reported_walk(case, &settled);
        assert!(
            walk <= TWO_CLIENT_READS,
            "case {case:?}: the whole walk must be over by the next read such a client makes, \
             which arrives after {TWO_CLIENT_READS:?}, and the task reports one of {walk:?} in \
             {settled}"
        );
        assert!(
            walk > A_CLIENT_READ,
            "case {case:?}: the walk must still be running when the read after the start call \
             arrives, which costs {A_CLIENT_READ:?}, and the task reports one of {walk:?} in \
             {settled}"
        );
        assert_eq!(
            text(&settled, "PercentProgress"),
            st::COMPLETE_PERCENT_PROGRESS.to_string(),
            "case {case:?}: an export that finished reports all of its progress, got {settled}"
        );

        // And the objects are in the destination at the instant that status is reported: the
        // walk the client finished reading stands for an export that really ran.
        let under = match row.prefix {
            Some(prefix) => format!("{prefix}/{}/", row.task),
            None => format!("{}/", row.task),
        };
        let keys: Vec<String> = s3(&fixture.router)
            .list_objects_v2()
            .bucket(fixture.bucket)
            .prefix(&under)
            .send()
            .await
            .expect("Amazon S3 lists the destination bucket")
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        assert!(
            !keys.is_empty(),
            "case {case:?}: an export reported as finished has written its objects under \
             {under:?}, got {keys:?}"
        );
    }
}
