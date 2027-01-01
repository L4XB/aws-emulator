// SPDX-License-Identifier: CC0-1.0

//! What a BACKTRACK of an Aurora MySQL DB cluster does to the writes its DATA API door
//! committed.
//!
//! RULE: a DB cluster is one storage behind several doors, so every instant a statement
//! CHANGED the cluster's data is an instant the cluster can be rewound to, whichever door
//! wrote it — `ExecuteStatement` "runs a SQL statement against a database" of the cluster the
//! call addresses. `BacktrackDBCluster` "rewinds the DB cluster to the time you specify", and
//! "if the specified time isn't a consistent time for the DB cluster, Aurora automatically
//! chooses the nearest possible consistent time", so after a backtrack the cluster holds
//! exactly what was committed AT OR BEFORE the instant asked for: a table created before it
//! is still there with the rows it held then, and everything committed after it is gone. A
//! backtrack is ASYNCHRONOUS, so the call that asks for one is answered while it is still
//! PENDING and the clock owes it the terminal status; the report of the backtracks performed
//! on the cluster is where that terminal status and the time it was taken back to are read.
//!
//! The rule spans the storage and the door: the cluster, its backtrack window and the rewind
//! are Amazon RDS's, the door the writes go through is this service's, and the credential those
//! calls authenticate with is the one RDS asked Secrets Manager to manage — so the suite drives
//! the emulator [`crate::call_preconditions`] assembles, which mounts those owners beside this
//! service over one engine, exactly as the production router mounts them.
//!
//! The rows span what the rule generalises over: WHERE in the cluster's history the instant
//! asked for falls — before the table existed at all, after the schema change and before the
//! rows that followed it, between two rows, and after every write — each asserted on the
//! SCHEMA as well as on the rows, because the two are rewound together. They walk the history
//! BACKWARDS on one cluster, so each row is also a second backtrack of a cluster that has
//! already taken one.
//!
//! Every instant the table names is the ENGINE's own clock, read through the Data API
//! (`UTC_TIMESTAMP(6)`, which MySQL renders with a space between the date and the time), which
//! is what a client that means to undo its last change reads. Nothing here waits out a span of
//! wall clock: each wait is a loop over the CONDITION it needs under a generous deadline.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::call_preconditions::{Cloud, DATABASE};

/// The engine the cluster runs: `UTC_TIMESTAMP` and the rewind below are read in MySQL's own
/// dialect.
const ENGINE: &str = "aurora-mysql";

/// The cluster this suite drives.
const CLUSTER: &str = "emu-backtrack-dataapi";

/// The `BacktrackWindow` the cluster is created with, in seconds: a day, well past the span of
/// one test, so no instant it records ages out of the window.
const BACKTRACK_WINDOW: i64 = 86_400;

/// The status a backtrack reports once it has been applied, which is the terminal status a
/// client polling for the rewind to settle waits for.
const COMPLETED: &str = "COMPLETED";

/// The status a backtrack is ACCEPTED in: a backtrack is asynchronous, so the call that asks
/// for one is answered while it is "currently pending application to or rollback from the DB
/// cluster" and the clock owes it [`COMPLETED`].
const PENDING: &str = "PENDING";

/// How often a poll looks again, and how long it keeps looking: what a poll waits for is owed
/// by the CLOCK, so it looks for the condition under a generous deadline rather than waiting
/// out a span.
const LOOK: Duration = Duration::from_millis(50);
const DEADLINE: Duration = Duration::from_secs(60);

/// How far apart an instant the table names and the next write have to be for the consistent
/// point a backtrack picks to be decided by their ORDER alone: twice the millisecond Amazon
/// RDS's emulated control plane compares a target with a consistent point at. Two writes
/// closer together than that are one consistent time as far as the API is concerned, which is
/// what "the nearest possible consistent time" allows.
const POINT_RESOLUTION: Duration = Duration::from_millis(2);

/// The cluster both services address: the emulator it lives on and the members every statement
/// on it carries.
struct Cluster<'a> {
    cloud: &'a Cloud,
    call: &'a dyn Fn(Value) -> Value,
}

impl Cluster<'_> {
    /// Run `sql` through the Data API, answered with the HTTP status and the parsed body.
    async fn statement(&self, sql: &str) -> (u16, Value) {
        self.cloud.execute((self.call)(json!({"sql": sql}))).await
    }

    /// Run `sql` through the Data API, which must be served, and answer the parsed body.
    async fn served(&self, case: &str, sql: &str) -> Value {
        let (status, answered) = self.statement(sql).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {sql:?} must be served, got {status} with {answered}"
        );
        answered
    }

    /// The ONE string value a Data API statement answered with.
    async fn value(&self, case: &str, sql: &str) -> String {
        let answered = self.served(case, sql).await;
        let records = answered["records"].as_array().cloned().unwrap_or_default();
        let field = records
            .first()
            .and_then(|record| record.as_array())
            .and_then(|fields| fields.first())
            .and_then(|field| field.get("stringValue"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: {sql:?} answers one string value, got {answered}")
            });
        field.to_string()
    }

    /// The values of the first column of a Data API result set, in the order it reported them.
    async fn column(&self, case: &str, sql: &str) -> Vec<String> {
        let answered = self.served(case, sql).await;
        answered["records"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|record| {
                record
                    .as_array()
                    .and_then(|fields| fields.first())
                    .and_then(|field| field.get("stringValue"))
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every record carries its column, got {answered}")
                    })
                    .to_string()
            })
            .collect()
    }

    /// The ENGINE's own clock, in the form `BacktrackTo` takes ("must contain a valid ISO 8601
    /// timestamp"): the engine renders a date and time with a space between the two, which an
    /// ISO 8601 timestamp writes as `T`, and the reading is UTC.
    async fn clock(&self, case: &str) -> String {
        let read = self.value(case, "SELECT UTC_TIMESTAMP(6)").await;
        assert_eq!(
            read.len(),
            "0000-00-00 00:00:00.000000".len(),
            "case {case:?}: the engine's clock answers a date and time to microseconds, got \
             {read:?}"
        );
        format!("{}Z", read.replace(' ', "T"))
    }

    /// Drive the engine with READS until the clock has left the present behind by more than
    /// [`POINT_RESOLUTION`], so the next write lands at an instant the API tells apart from it.
    ///
    /// A loop over a CONDITION — the clock having advanced — and never a sleep: each turn runs
    /// a statement the engine really serves, and a read changes nothing, so the cluster's
    /// history is exactly the writes this suite makes.
    async fn past_the_point_resolution(&self, case: &str) {
        let noted = SystemTime::now();
        let deadline = Instant::now() + DEADLINE;
        while SystemTime::now()
            .duration_since(noted)
            .unwrap_or_default()
            <= POINT_RESOLUTION
        {
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the clock must advance past {POINT_RESOLUTION:?}"
            );
            self.served(case, "SELECT 1").await;
        }
    }
}

/// The writes the cluster takes through its Data API door, in order: a schema change and then
/// one row at a time. The instant AFTER each of them is noted, so a row below can name any
/// instant of this history.
const WRITES: &[&str] = &[
    "CREATE TABLE rewound (label VARCHAR(32) NOT NULL)",
    "INSERT INTO rewound (label) VALUES ('first')",
    "INSERT INTO rewound (label) VALUES ('second')",
];

/// What a read of the table answers for a table the rewind took away: MySQL's own
/// missing-table error, which the Data API passes through as its database error.
const MISSING_TABLE: &str = "rewound";

/// One row of the rewind table: which instant of the cluster's history the backtrack names,
/// and what the cluster holds afterwards.
struct Row {
    case: &'static str,
    /// How many of [`WRITES`] had been committed when the instant this row names was noted: 0
    /// is the instant before the table existed at all.
    committed_by_then: usize,
    /// Whether the table exists after the rewind.
    table_exists: bool,
    /// The labels it holds then.
    labels: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "an instant after every write",
        committed_by_then: 3,
        table_exists: true,
        labels: &["first", "second"],
    },
    Row {
        case: "an instant between the two rows",
        committed_by_then: 2,
        table_exists: true,
        labels: &["first"],
    },
    Row {
        case: "an instant after the schema change and before the rows",
        committed_by_then: 1,
        table_exists: true,
        labels: &[],
    },
    Row {
        case: "an instant before the first write of all",
        committed_by_then: 0,
        table_exists: false,
        labels: &[],
    },
];

/// The instant `target` names, as the timestamp member `BacktrackTo` takes.
fn as_timestamp(target: &str) -> aws_smithy_types::DateTime {
    aws_smithy_types::DateTime::from_str(target, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("{target} is an ISO 8601 timestamp: {error}"))
}

/// Poll the cluster until it reports `available` and the secret RDS minted for it reports
/// `active`: a rewind is refused while the cluster is still coming up, and a statement cannot
/// authenticate before the credentials can be used. Both are owed by the CLOCK, so this looks
/// again until they hold rather than waiting out a span.
async fn await_usable(cloud: &Cloud) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = cloud
            .rds()
            .describe_db_clusters()
            .db_cluster_identifier(CLUSTER)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "setup: DescribeDBClusters must be served: {}",
                    aws_smithy_types::error::display::DisplayErrorContext(&error)
                )
            });
        let cluster = read
            .db_clusters()
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("setup: the report carries the cluster: {read:?}"));
        let secret_status = cluster
            .master_user_secret()
            .and_then(aws_sdk_rds::types::MasterUserSecret::secret_status)
            .unwrap_or_default();
        if cluster.status() == Some("available") && secret_status == "active" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the cluster and its managed secret must become usable, last answer was \
             {cluster:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

#[tokio::test]
async fn a_backtrack_rewinds_the_writes_a_data_api_statement_committed() {
    let cloud = Cloud::new();
    // The cluster is created HERE rather than through the shared helper because the
    // `BacktrackWindow` is what makes a cluster backtrackable at all, and the window the create
    // asked for is the first thing the rule needs.
    let created = cloud
        .rds()
        .create_db_cluster()
        .db_cluster_identifier(CLUSTER)
        .engine(ENGINE)
        .master_username("clusteradmin")
        .manage_master_user_password(true)
        .database_name(DATABASE)
        .enable_http_endpoint(true)
        .backtrack_window(BACKTRACK_WINDOW)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "setup: CreateDBCluster {CLUSTER} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
    let cluster = created
        .db_cluster()
        .unwrap_or_else(|| panic!("setup: CreateDBCluster reports its cluster"));
    assert_eq!(
        cluster.backtrack_window(),
        Some(BACKTRACK_WINDOW),
        "setup: the cluster must keep the backtrack window asked for, got {cluster:?}"
    );
    let resource_arn = cluster
        .db_cluster_arn()
        .unwrap_or_else(|| panic!("setup: a created cluster carries its ARN"))
        .to_string();
    let secret_arn = cluster
        .master_user_secret()
        .and_then(aws_sdk_rds::types::MasterUserSecret::secret_arn)
        .unwrap_or_else(|| panic!("setup: a managed-password cluster reports its secret"))
        .to_string();
    // A Data API call is RUN by a DB instance of the cluster, so the cluster is given the
    // writer AWS needs before any statement is sent.
    cloud.add_writer(CLUSTER, ENGINE).await;
    await_usable(&cloud).await;
    let call = |members: Value| {
        let mut members = members;
        members["resourceArn"] = json!(resource_arn);
        members["secretArn"] = json!(secret_arn);
        members["database"] = json!(DATABASE);
        members
    };
    let db = Cluster {
        cloud: &cloud,
        call: &call,
    };

    // The history: every write is committed on its own through the Data API, and the engine's
    // clock is read after each one, exactly as a client that means to undo its last change
    // reads it.
    let mut noted: Vec<String> = vec![db.clock("the history").await];
    db.past_the_point_resolution("the history").await;
    for statement in WRITES {
        db.served("the history", statement).await;
        noted.push(db.clock("the history").await);
        db.past_the_point_resolution("the history").await;
    }

    for row in ROWS {
        let case = row.case;
        let target = noted[row.committed_by_then].clone();

        let backtracked = cloud
            .rds()
            .backtrack_db_cluster()
            .db_cluster_identifier(CLUSTER)
            .backtrack_to(as_timestamp(&target))
            // "Specifies whether to force the DB cluster to backtrack when binary logging is
            // enabled", which a client undoing a write asks for.
            .force(true)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: BacktrackDBCluster must be served: {}",
                    aws_smithy_types::error::display::DisplayErrorContext(&error)
                )
            });
        assert_eq!(
            backtracked.status(),
            Some(PENDING),
            "case {case:?}: a backtrack is asynchronous, so the call that asks for one reports \
             the pending status, got {backtracked:?}"
        );
        let identifier = backtracked
            .backtrack_identifier()
            .unwrap_or_else(|| panic!("case {case:?}: a backtrack carries its identifier"))
            .to_string();

        // The report of the backtracks performed on the cluster carries that same rewind, in
        // the same status vocabulary, and states the instant it took the cluster back to —
        // which is the instant asked for, stated to the second. The status it settles on is
        // owed by the CLOCK, so this looks again until it holds rather than waiting out a
        // span.
        let settle_by = Instant::now() + DEADLINE;
        let reported = loop {
            let read = cloud
                .rds()
                .describe_db_cluster_backtracks()
                .db_cluster_identifier(CLUSTER)
                .backtrack_identifier(&identifier)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: DescribeDBClusterBacktracks must be served: {}",
                        aws_smithy_types::error::display::DisplayErrorContext(&error)
                    )
                });
            let backtrack = read
                .db_cluster_backtracks()
                .first()
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the report carries the rewind just asked for: {read:?}")
                });
            if backtrack.status() == Some(COMPLETED) {
                break backtrack;
            }
            assert!(
                Instant::now() < settle_by,
                "case {case:?}: the rewind must settle, last answer was {backtrack:?}"
            );
            tokio::time::sleep(LOOK).await;
        };
        assert_eq!(
            reported.status(),
            Some(COMPLETED),
            "case {case:?}: the report must carry the settled status of the rewind, got \
             {reported:?}"
        );
        let to_the_second = format!("{}Z", &target[.."0000-00-00T00:00:00".len()]);
        let stated = reported
            .backtrack_to()
            .unwrap_or_else(|| panic!("case {case:?}: the report states the instant rewound to"))
            .fmt(aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_else(|error| panic!("case {case:?}: that instant is renderable: {error}"));
        assert_eq!(
            stated, to_the_second,
            "case {case:?}: the report must state the instant asked for to the second, got \
             {reported:?}"
        );

        // And the cluster now holds what its Data API door had committed at or before that
        // instant: a table the rewind took away is answered by the engine's own missing-table
        // error, which is what a client sees for a table that is not there.
        let read = format!("SELECT label FROM {MISSING_TABLE} ORDER BY label");
        if !row.table_exists {
            let (status, refused) = db.statement(&read).await;
            assert_eq!(
                status, 400,
                "case {case:?}: the table was created after {target}, so the rewind takes it \
                 away, got {status} with {refused}"
            );
            let message = refused["message"].as_str().unwrap_or_default();
            assert!(
                message.contains(MISSING_TABLE),
                "case {case:?}: the refusal must name the table that is not there, got {refused}"
            );
            continue;
        }
        let labels = db.column(case, &read).await;
        assert_eq!(
            labels,
            row.labels
                .iter()
                .map(|label| (*label).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the rows committed at or before {target}, got {labels:?}"
        );
    }
}
