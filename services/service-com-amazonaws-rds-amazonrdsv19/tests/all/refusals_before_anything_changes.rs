// SPDX-License-Identifier: CC0-1.0

//! Three REFUSALS Amazon RDS makes on a request before it changes anything, each read off a
//! different part of the request and each leaving no resource behind.
//!
//! The rules this suite pins, each over a TABLE spanning what it generalises over:
//!
//! 1. An `ExportOnly` entry may name no more path components than the SOURCE's engine family
//!    has. `ExportOnly` publishes the `database.schema.table` form "only for RDS for PostgreSQL
//!    and Aurora PostgreSQL", and a MySQL-family source has no schema layer between a database
//!    and its tables, so a three-part path names nothing exportable from one: the call is
//!    refused `InvalidParameterValue` naming the entry, and no export task is recorded. The
//!    rows span both engine families and the three published path depths.
//! 2. A tag key or value a caller's own RESTORE carries may not begin with a prefix AWS reserves
//!    for the tags it assigns itself (`Tag$Key`: "can't be prefixed with `aws:` or `rds:`"): the
//!    restore is refused `InvalidParameterValue` with the sentence that states the prefix, and
//!    the target identifier afterwards names no cluster at all — while the identical restore
//!    with an unreserved key succeeds and carries its tags. The rows span both reserved
//!    prefixes, the key and the value, and both restore doors of a DB cluster.
//! 3. A `DBInstanceIdentifier` naming "the customer-assigned name of the DB instance" — the
//!    member the log reads publish, which takes no ARN form — is held to the identifier's own
//!    63-character length rule BEFORE any instance is looked for: a value past it is refused
//!    `InvalidParameterValue` (HTTP 400) naming the member and the bound, where a value inside
//!    it that names no instance is the modelled not-found fault. The rows span both log reads
//!    and the lengths either side of the published bound.
//!
//! Every call goes over the wire, through the same `MultiServiceRouter` the production router
//! uses, and nothing here waits on the clock: a transition this service owes is waited for by
//! polling a REPORTING call.

use std::time::{Duration, Instant};

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use tokio::time::sleep;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts, REGION};
use crate::rds_s3_integration::{create_bucket, emulator as s3_emulator, export_role_policy, kms, role};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The master user every source below is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The database an `ExportOnly` entry of this suite names.
const DATABASE: &str = "appdb";

/// How long a poll loop here is given before it calls a transition unobservable: generous next
/// to the span this service owes one after, so a loaded machine cannot fail the suite.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// The gap between two polls of one loop.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Poll `read` until `settled` holds, answering the body it settled on; panics with the last
/// answer when [`POLL_DEADLINE`] passes first. The loop waits for the CONDITION, so a faster or
/// slower machine only changes how many times it looks.
async fn poll_until<Read, Fut>(
    case: &str,
    what: &str,
    read: Read,
    settled: impl Fn(&str) -> bool,
) -> String
where
    Read: Fn() -> Fut,
    Fut: std::future::Future<Output = (u16, String)>,
{
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut last = String::new();
    while Instant::now() < deadline {
        let (status, body) = read().await;
        if status == 200 && settled(&body) {
            return body;
        }
        last = format!("HTTP {status}: {body}");
        sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: {what} never settled in {POLL_DEADLINE:?}; last answer: {last}")
}

// ---------------------------------------------------------------------------
// RULE 1 — the depth of an `ExportOnly` path, against the source's engine family
// ---------------------------------------------------------------------------

/// One engine family an export source may belong to, and what each published path depth does on
/// it.
struct Family {
    case: &'static str,
    /// The cluster engine the source is taken of.
    engine: &'static str,
    /// Whether a three-part `database.schema.table` entry names a path that family HAS.
    serves_three_parts: bool,
}

/// Both families `ExportOnly` publishes its forms per: the MySQL engines, which have no schema
/// layer between a database and its tables, and the PostgreSQL ones, which do.
const FAMILIES: [Family; 2] = [
    Family {
        case: "an Aurora MySQL cluster snapshot",
        engine: "aurora-mysql",
        serves_three_parts: false,
    },
    Family {
        case: "an Aurora PostgreSQL cluster snapshot",
        engine: "aurora-postgresql",
        serves_three_parts: true,
    },
];

/// The path depths `ExportOnly` publishes, as `(case, the entry, how many components it names)`.
const PATH_DEPTHS: [(&str, &str, usize); 3] = [
    ("a database", DATABASE, 1),
    ("a two-part path", "appdb.orders", 2),
    ("a three-part path", "appdb.sales.orders", 3),
];

/// RULE 1: an `ExportOnly` entry naming more path components than the SOURCE's engine family
/// has is refused, and no export task is recorded; every depth that family serves starts one.
#[tokio::test]
async fn an_export_only_path_deeper_than_the_source_family_is_refused() {
    let (router, _engine) = s3_emulator();
    let bucket = "emu-export-path-depth";
    create_bucket(&router, bucket, REGION).await;
    let key_id = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated KMS creates the key")
        .key_metadata
        .expect("the created key reports its metadata")
        .key_id()
        .to_string();
    let role_arn = role(
        &router,
        "emu-export-path-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(bucket)),
    )
    .await;

    for (index, family) in FAMILIES.iter().enumerate() {
        let cluster = format!("emu-export-depth-{index}");
        let snapshot = format!("emu-export-depth-snap-{index}");
        expect_ok(
            family.case,
            call(
                &router,
                "CreateDBCluster",
                &params![
                    "DBClusterIdentifier" => cluster,
                    "Engine" => family.engine,
                    "MasterUsername" => MASTER_USER,
                    "MasterUserPassword" => MASTER_PASSWORD,
                    "DatabaseName" => DATABASE,
                ],
            )
            .await,
        );
        let reading = params!["DBClusterIdentifier" => cluster];
        poll_until(
            family.case,
            "the source cluster reaching available",
            || call(&router, "DescribeDBClusters", &reading),
            |body| text(body, "Status") == "available",
        )
        .await;
        expect_ok(
            family.case,
            call(
                &router,
                "CreateDBClusterSnapshot",
                &params![
                    "DBClusterIdentifier" => cluster,
                    "DBClusterSnapshotIdentifier" => snapshot,
                ],
            )
            .await,
        );
        let reading = params!["DBClusterSnapshotIdentifier" => snapshot];
        poll_until(
            family.case,
            "the source snapshot reaching available",
            || call(&router, "DescribeDBClusterSnapshots", &reading),
            |body| text(body, "Status") == "available",
        )
        .await;
        let source_arn = format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-snapshot:{snapshot}");

        for (depth_index, (depth_case, entry, components)) in PATH_DEPTHS.iter().enumerate() {
            let case = format!("{}, {depth_case}", family.case);
            let task = format!("emu-export-depth-task-{index}-{depth_index}");
            let answered = call(
                &router,
                "StartExportTask",
                &params![
                    "ExportTaskIdentifier" => task,
                    "SourceArn" => source_arn,
                    "S3BucketName" => bucket,
                    "IamRoleArn" => role_arn,
                    "KmsKeyId" => key_id,
                    "ExportOnly.member.1" => entry,
                ],
            )
            .await;
            let served = *components <= 2 || family.serves_three_parts;
            if served {
                let started = expect_ok(&case, answered);
                assert_eq!(
                    text(&started, "Status"),
                    "STARTING",
                    "case {case:?}: a path the family serves starts the export, got {started}"
                );
                continue;
            }
            let body = expect_error(&case, answered, 400, "InvalidParameterValue");
            assert_eq!(
                text(&body, "Message"),
                format!("{entry} isn't a valid table path."),
                "case {case:?}: expected Amazon RDS's sentence for a path the family has no \
                 room for, got {body}"
            );
            // And NO task was recorded: the report lists nothing under that identifier.
            let listed = call(
                &router,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => task],
            )
            .await;
            let (status, listed) = listed;
            assert_eq!(
                status, 200,
                "case {case:?}: the report of a task that was never started answers, got {listed}"
            );
            assert!(
                texts(&listed, "ExportTaskIdentifier").is_empty(),
                "case {case:?}: the refused export recorded no task, got {listed}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 2 — the reserved prefixes a caller's own tag may not carry
// ---------------------------------------------------------------------------

/// Which half of a tag a row puts the reserved prefix on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Key,
    Value,
}

/// One tag a restore carries, and whether AWS admits it.
struct Tagged {
    case: &'static str,
    /// The tag's key.
    key: &'static str,
    /// Its value.
    value: &'static str,
    /// The half the reserved prefix is on, where the tag carries one at all.
    reserved: Option<(Half, &'static str)>,
}

/// The rows differ along the two reserved prefixes `Tag$Key` publishes, the half of the tag
/// each is on, and the unreserved key that is admitted — including one whose key merely
/// CONTAINS the prefix rather than beginning with it, which is no reserved key.
const TAGS: &[Tagged] = &[
    Tagged {
        case: "a key under the prefix AWS reserves",
        key: "aws:owner",
        value: "ledger",
        reserved: Some((Half::Key, "aws:")),
    },
    Tagged {
        case: "a key under the prefix Amazon RDS reserves",
        key: "rds:owner",
        value: "ledger",
        reserved: Some((Half::Key, "rds:")),
    },
    Tagged {
        case: "a value under the prefix AWS reserves",
        key: "owner",
        value: "aws:ledger",
        reserved: Some((Half::Value, "aws:")),
    },
    Tagged {
        case: "an unreserved key",
        key: "owner",
        value: "ledger",
        reserved: None,
    },
    Tagged {
        case: "a key that carries the prefix without beginning with it",
        key: "team-aws:owner",
        value: "ledger",
        reserved: None,
    },
];

/// The sentence Amazon RDS refuses a reserved `prefix` on `half` with: the member KIND in the
/// plural, the prefix double-quoted with its colon, and nothing of the request beyond it.
fn reserved_prefix_sentence(half: Half, prefix: &str) -> String {
    let member = match half {
        Half::Key => "Tag keys",
        Half::Value => "Tag values",
    };
    format!("{member} cannot start with the reserved prefix \"{prefix}\".")
}

/// RULE 2: a restore carrying a tag under a reserved prefix is refused and restores nothing;
/// the same restore with an unreserved tag succeeds and carries it.
#[tokio::test]
async fn a_restore_is_refused_a_tag_under_a_reserved_prefix() {
    let router = emulator();
    let source = "emu-restore-tag-source";
    expect_ok(
        "the source cluster",
        call(
            &router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => source,
                "Engine" => "aurora-postgresql",
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
                "BackupRetentionPeriod" => 1,
            ],
        )
        .await,
    );
    let reading = params!["DBClusterIdentifier" => source];
    poll_until(
        "the source cluster",
        "the cluster reaching available with a restorable time",
        || call(&router, "DescribeDBClusters", &reading),
        |body| text(body, "Status") == "available" && !text(body, "LatestRestorableTime").is_empty(),
    )
    .await;
    let snapshot = "emu-restore-tag-snapshot";
    expect_ok(
        "the source snapshot",
        call(
            &router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => source,
                "DBClusterSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    let reading = params!["DBClusterSnapshotIdentifier" => snapshot];
    poll_until(
        "the source snapshot",
        "the snapshot reaching available",
        || call(&router, "DescribeDBClusterSnapshots", &reading),
        |body| text(body, "Status") == "available",
    )
    .await;

    // Both doors a DB cluster is restored through, each with the member that names its source.
    let doors: [(&str, Vec<(&str, String)>); 2] = [
        (
            "RestoreDBClusterToPointInTime",
            params![
                "SourceDBClusterIdentifier" => source,
                "UseLatestRestorableTime" => true,
            ]
            .to_vec(),
        ),
        (
            "RestoreDBClusterFromSnapshot",
            params![
                "SnapshotIdentifier" => snapshot,
                "Engine" => "aurora-postgresql",
            ]
            .to_vec(),
        ),
    ];

    for (door, source_members) in doors {
        for (index, tag) in TAGS.iter().enumerate() {
            let case = format!("{door}, {}", tag.case);
            let target = format!("emu-restored-{}-{index}", door.to_ascii_lowercase());
            let mut request = source_members.clone();
            request.push(("DBClusterIdentifier", target.clone()));
            request.push(("Tags.Tag.1.Key", tag.key.to_string()));
            request.push(("Tags.Tag.1.Value", tag.value.to_string()));
            let answered = call(&router, door, &request).await;

            let Some((half, prefix)) = tag.reserved else {
                let restored = expect_ok(&case, answered);
                assert_eq!(
                    text(&restored, "DBClusterIdentifier"),
                    target,
                    "case {case:?}: the restore answers the cluster it created, got {restored}"
                );
                let tagged = expect_ok(
                    &case,
                    call(
                        &router,
                        "ListTagsForResource",
                        &params![
                            "ResourceName" =>
                                format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{target}"),
                        ],
                    )
                    .await,
                );
                assert_eq!(
                    (texts(&tagged, "Key"), texts(&tagged, "Value")),
                    (vec![tag.key.to_string()], vec![tag.value.to_string()]),
                    "case {case:?}: the restored cluster carries the tag it was given, got \
                     {tagged}"
                );
                continue;
            };

            let body = expect_error(&case, answered, 400, "InvalidParameterValue");
            assert_eq!(
                text(&body, "Message"),
                reserved_prefix_sentence(half, prefix),
                "case {case:?}: expected the sentence that states the reserved prefix, got {body}"
            );
            // And the restore did NOT happen: the target identifier names no cluster.
            expect_error(
                &case,
                call(
                    &router,
                    "DescribeDBClusters",
                    &params!["DBClusterIdentifier" => target],
                )
                .await,
                404,
                "DBClusterNotFoundFault",
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 3 — the identifier length a log read is held to before it looks anything up
// ---------------------------------------------------------------------------

/// The two reads whose `DBInstanceIdentifier` is "the customer-assigned name of the DB
/// instance" (`smithy_query(query="doc",shape="DownloadDBLogFilePortionMessage",
/// member="DBInstanceIdentifier")` and the same sentence on `DescribeDBLogFilesMessage`).
const LOG_READS: [&str; 2] = ["DescribeDBLogFiles", "DownloadDBLogFilePortion"];

/// The published length of a DB instance identifier: "1 to 63 letters, numbers, or hyphens".
const IDENTIFIER_LENGTH: usize = 63;

/// An identifier of exactly `length` characters, written out of the alphabet an identifier is
/// drawn from and beginning with a letter, so only its LENGTH can be what a refusal is about.
fn identifier_of(length: usize) -> String {
    let mut identifier = String::from("e");
    while identifier.chars().count() < length {
        identifier.push('a');
    }
    identifier
}

/// RULE 3: a log read refuses a `DBInstanceIdentifier` past the published length before it
/// looks for an instance, and answers the not-found fault for one inside it.
#[tokio::test]
async fn a_log_read_refuses_an_instance_identifier_past_the_published_length() {
    let router = emulator();
    // (case, the identifier the read names, whether the length rule refuses it)
    let rows = [
        (
            "an identifier at the published bound",
            identifier_of(IDENTIFIER_LENGTH),
            false,
        ),
        (
            "an identifier one character past it",
            identifier_of(IDENTIFIER_LENGTH + 1),
            true,
        ),
        (
            "an identifier far past it",
            identifier_of(IDENTIFIER_LENGTH * 2),
            true,
        ),
        (
            "the instance's own ARN, passed where the name belongs",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:emu-log-identifier-length-probe-instance"),
            true,
        ),
    ];

    for action in LOG_READS {
        for (case, identifier, refused) in &rows {
            let case = format!("{action}, {case}");
            let mut request = params!["DBInstanceIdentifier" => identifier].to_vec();
            if action == "DownloadDBLogFilePortion" {
                request.push(("LogFileName", "error/mysql-error.log".to_string()));
            }
            let answered = call(&router, action, &request).await;
            if *refused {
                let body = expect_error(&case, answered, 400, "InvalidParameterValue");
                assert_eq!(
                    text(&body, "Message"),
                    format!(
                        "The parameter DBInstanceIdentifier is not a valid identifier because \
                         it is longer than {IDENTIFIER_LENGTH} characters."
                    ),
                    "case {case:?}: expected the sentence naming the member and the bound, got \
                     {body}"
                );
                continue;
            }
            // Inside the bound the value is a well-formed identifier, so the read gets as far
            // as looking the instance up — and this account holds none of that name.
            expect_error(&case, answered, 404, "DBInstanceNotFound");
        }
    }
}
