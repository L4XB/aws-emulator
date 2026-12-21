// SPDX-License-Identifier: CC0-1.0

//! `RestoreFromSnapshot`, end to end over the wire, with the Data API mounted beside the
//! control plane so a restore can be shown to have moved real data.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than the one request
//! the issue quoted:
//!
//! 1. A snapshot holds the namespace's databases as they stood when it was taken, and
//!    `RestoreFromSnapshot` makes the workgroup it names hold exactly that — so a
//!    statement submitted against the restored workgroup afterwards reads the rows that
//!    were written before the snapshot, whatever those rows are, in whatever database,
//!    and whether the snapshot is addressed by name or by ARN.
//! 2. What the restore writes back is the SNAPSHOT, not the live namespace: work done
//!    after the snapshot was taken — more rows, fewer rows, another table — is not in the
//!    restored workgroup.
//! 3. The call answers `{snapshotName, ownerAccount, namespace}` out of the stored
//!    records, so a later `GetNamespace` reports the same namespace; a `namespaceName`
//!    that resolves to nothing is restored into a namespace minted from the snapshot's
//!    own properties.
//! 4. A request that addresses no single snapshot, or names a snapshot, an owner or a
//!    workgroup that resolves to nothing, or a namespace with a change already in flight,
//!    is refused with the operation's own modelled error and restores nothing.
//! 5. A restored database is the engine's own: a restore copies PAGES into a connection
//!    the engine opened, so every bound that connection carries — its storage bound and
//!    the limits on one value, one expression and one compound statement — still holds on
//!    the restored database.
//!
//! The control-plane harness (the signed call, the error-code reader, the create helpers)
//! is shared with `namespace_workgroup_lifecycle`, which owns it; only the two-service
//! emulator and the Data API calls are new here.
//!
//! Every statement's outcome here is the ENGINE's verdict, polled for through
//! `DescribeStatement` ([`wait_for_statement`]): the `WaitTimeSeconds` a submit carries
//! bounds that submit's response alone, so a verdict read out of the submit's own body
//! would be a verdict about how much work the host got through inside that wait. For the
//! same reason the poll's own give-up deadline is the bound the emulator holds an
//! execution to ([`TERMINAL_STATUS_BUDGET`]) rather than a span this suite picked: a
//! statement that stops only once the engine has written its storage bound full takes as
//! long as the host needs to write it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_redshiftdata_redshiftdata::state::MAX_ENGINE_DEADLINE;
use smithy_server_runtime::MultiServiceRouter;

use crate::namespace_workgroup_lifecycle::{
    call, create_namespace, create_workgroup, error_code, is_uuid, ACCOUNT,
};

/// How long [`wait_until_namespace_available`] gives a namespace whose change is in
/// flight to settle, and how long it waits between two looks at it.
///
/// A clock-owed transition falls due a span after the call that started it, so the test
/// looks again until the namespace reports it has settled rather than sleeping for a span
/// of its own. Generous, so a poll gives up because the transition never fell due and
/// never because the machine running the test was slow.
const SETTLED_BUDGET: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(20);

/// The `WaitTimeSeconds` every statement asks for: the longest wait the model admits
/// (`WaitTimeSeconds` carries the range 1..30), so a statement the engine finishes
/// quickly is answered inside its own submit. It bounds the submit's RESPONSE and
/// nothing else, so no outcome here is read out of that response: the verdict is the
/// engine's and is polled for with [`wait_for_statement`].
const WAIT_SECONDS: i32 = 30;

/// The statuses a statement's lifecycle ends at
/// (`smithy_query(query="shape",shape="StatusString")`).
const TERMINAL_STATUSES: [&str; 3] = ["FINISHED", "FAILED", "ABORTED"];

/// The shortest wait the model admits (`WaitTimeSeconds`, range 1..30), which is the least
/// patience a submit can carry.
const SHORTEST_MODELLED_WAIT_SECONDS: i32 = 1;

/// Every status a statement of this service reports
/// (`smithy_query(query="shape",shape="StatementStatusString")`).
const MODELLED_STATUSES: [&str; 6] = [
    "ABORTED", "FAILED", "FINISHED", "PICKED", "STARTED", "SUBMITTED",
];

/// The statuses a statement that has not stopped is in, in lifecycle order: the query was
/// submitted, it has been chosen to be run, its run has started.
const RUNNING_STATUSES: [&str; 3] = ["SUBMITTED", "PICKED", "STARTED"];

/// How long a poll of a statement waits between two looks at it. This suite's own pacing
/// and not a duration anything publishes: it decides only how promptly the test notices
/// that the execution has reported.
const STATEMENT_POLL: Duration = Duration::from_millis(20);

/// How long [`wait_for_statement`] gives a submitted statement to reach a terminal
/// status: as long as the emulator itself may run one execution for, and room to spare.
///
/// An execution runs independently of the request that submitted it, and what ends it is
/// one of the engine's own bounds — its storage bound, its deadline, its step budget —
/// which it reaches after however much work the host got through in the meantime. A span
/// shorter than the longest an execution may legitimately run for is therefore a bet on
/// the host's throughput: a case whose statement stops only once the engine has written
/// as many pages as its storage bound admits takes as long as that host needs to write
/// them. Derived from the bound the emulator holds an execution to, so this poll gives up
/// only when a statement never settled at all.
const TERMINAL_STATUS_BUDGET: Duration =
    MAX_ENGINE_DEADLINE.saturating_add(Duration::from_secs(30));

/// A poll no longer than the emulator's own execution bound can give up on a statement
/// that emulator is still legitimately running, and which of the two ran out first would
/// then depend on the instruction rate the host sustains — so the suite would pass on one
/// machine and fail on another. Checked here so the two cannot drift back together
/// unnoticed.
const _: () = assert!(
    TERMINAL_STATUS_BUDGET.as_secs() > MAX_ENGINE_DEADLINE.as_secs(),
    "the poll for a statement's verdict must outlast the engine's own execution bound"
);

/// The `DbUser` every statement authenticates as. Any name does: the Data API's engine
/// addresses a database by workgroup and database name.
const DB_USER: &str = "awsuser";

/// The database every namespace here is provisioned with: `CreateNamespace` names none, so
/// the control plane names its first database itself. A warehouse holds that database plus
/// the ones statements CREATED in it, so a case using another one creates it first.
const PROVISIONED_DATABASE: &str = "dev";

/// One emulator carrying BOTH services over ONE shared engine, the way the router mounts
/// them in production.
///
/// `namespace_workgroup_lifecycle::emulator` mounts the control plane alone, which cannot
/// show that a restore moved any data: the databases a snapshot copies live in the SQL
/// engine the Redshift Data API runs statements on.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_redshiftserverless_redshiftserverless::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_redshiftdata_redshiftdata::EmulatedService::new(engine),
    );
    router
}

/// Call a Redshift Data API operation and answer its HTTP status and parsed body. The
/// credential scope names `redshift-data`, which is what routes it to the other service.
async fn data_call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("RedshiftData.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDTEST/20260101/us-east-1/redshift-data/aws4_request, \
             SignedHeaders=host, Signature=deadbeef",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Poll the statement `id` until it reports a terminal status, and answer the record it
/// reported.
///
/// A statement's outcome is the ENGINE's: the execution runs independently of the request
/// that submitted it and reports once one of the engine's own bounds has decided it. The
/// `WaitTimeSeconds` a submit carries bounds that submit's RESPONSE alone, so a statement
/// whose execution outlasts it is answered with the non-terminal status it has reached by
/// then. The verdict is therefore polled for here rather than read out of the submit's own
/// response — what the test waits for is the statement settling, not a span of wall clock.
async fn wait_for_statement(router: &MultiServiceRouter, label: &str, id: &str) -> Value {
    let started = Instant::now();
    loop {
        let (status, described) =
            data_call(router, "DescribeStatement", json!({ "Id": id })).await;
        assert_eq!(
            status, 200,
            "DescribeStatement for {label}: expected 200, got {status} with {described}"
        );
        let reported = described["Status"].as_str().unwrap_or_default().to_string();
        if TERMINAL_STATUSES.contains(&reported.as_str()) {
            return described;
        }
        assert!(
            started.elapsed() < TERMINAL_STATUS_BUDGET,
            "{label}: the statement reported {reported:?} for {elapsed:?} and never reached a \
             terminal status: {described}",
            elapsed = started.elapsed()
        );
        tokio::time::sleep(STATEMENT_POLL).await;
    }
}

/// Run `sql` against `workgroup`/`database`, waiting for it to settle, and answer the
/// statement's `Id`. A statement that does not finish fails the test here rather than
/// later.
async fn run_sql(
    router: &MultiServiceRouter,
    workgroup: &str,
    database: &str,
    sql: &str,
) -> String {
    let settled = try_sql(router, workgroup, database, sql).await;
    assert_eq!(
        settled["Status"],
        json!("FINISHED"),
        "statement {sql:?} on {workgroup}/{database}: expected FINISHED, got {settled}"
    );
    settled["Id"].as_str().unwrap_or_default().to_string()
}

/// The `Records` `sql` answers against `workgroup`/`database`.
async fn query(
    router: &MultiServiceRouter,
    workgroup: &str,
    database: &str,
    sql: &str,
) -> Value {
    let id = run_sql(router, workgroup, database, sql).await;
    let (status, body) = data_call(router, "GetStatementResult", json!({ "Id": id })).await;
    assert_eq!(
        status, 200,
        "GetStatementResult for {sql:?} on {workgroup}/{database}: expected 200, got \
         {status} with {body}"
    );
    body["Records"].clone()
}

/// The record `sql` settles at against `workgroup`/`database`, without requiring it to
/// have FINISHED: a statement against a table that is no longer there FAILS, and that
/// failure is what proves the data is gone.
async fn try_sql(
    router: &MultiServiceRouter,
    workgroup: &str,
    database: &str,
    sql: &str,
) -> Value {
    let (status, body) = data_call(
        router,
        "ExecuteStatement",
        json!({
            "WorkgroupName": workgroup,
            "Database": database,
            "DbUser": DB_USER,
            "Sql": sql,
            "WaitTimeSeconds": WAIT_SECONDS,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "statement {sql:?} on {workgroup}/{database}: expected 200, got {status} with {body}"
    );
    let id = body["Id"].as_str().unwrap_or_default().to_string();
    assert!(
        !id.is_empty(),
        "statement {sql:?} on {workgroup}/{database}: the submit must answer with an Id, got \
         {body}"
    );
    let label = format!("statement {sql:?} on {workgroup}/{database}");
    wait_for_statement(router, &label, &id).await
}

/// Poll `namespace` until it reports `AVAILABLE` — the status a namespace with no change
/// in flight stands at — and answer the namespace record that reported it.
///
/// A restore, like any other change to a namespace, reports `MODIFYING` and settles on
/// its own once the clock owes the transition, so what a caller waiting for the change to
/// land waits on is the STATUS and not a span of wall clock.
async fn wait_until_namespace_available(
    router: &MultiServiceRouter,
    label: &str,
    namespace: &str,
) -> Value {
    let started = Instant::now();
    loop {
        let (status, body) = call(
            router,
            "GetNamespace",
            json!({ "namespaceName": namespace }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: GetNamespace expected 200, got {status} with {body}"
        );
        let reported = body["namespace"]["status"].as_str().unwrap_or_default();
        if reported == "AVAILABLE" {
            return body["namespace"].clone();
        }
        assert!(
            started.elapsed() < SETTLED_BUDGET,
            "case {label:?}: {namespace} reported {reported:?} for {elapsed:?} and never \
             settled: {body}",
            elapsed = started.elapsed()
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Snapshot `namespace` under `snapshot`, asserting it succeeded, and answer the snapshot
/// the call stored.
async fn create_snapshot(
    router: &MultiServiceRouter,
    namespace: &str,
    snapshot: &str,
) -> Value {
    let (status, body) = call(
        router,
        "CreateSnapshot",
        json!({ "namespaceName": namespace, "snapshotName": snapshot }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSnapshot {snapshot}: expected 200, got {status} with {body}"
    );
    body["snapshot"].clone()
}

// ---------------------------------------------------------------------------
// Rule 1 — the restore makes the named workgroup serve the snapshot's databases.
// ---------------------------------------------------------------------------

/// One row of the restore table: the data written before the snapshot, how the restore
/// addresses the snapshot, and what the restored workgroup must then serve.
#[derive(Debug, Clone, Copy)]
struct RestoreCase {
    /// What this row varies, named in every assertion.
    label: &'static str,
    /// The database the writes and the read-back run in.
    database: &'static str,
    /// The statements that write the data the snapshot has to capture.
    writes: &'static [&'static str],
    /// Statements run against the TARGET workgroup BEFORE the restore, so the row also
    /// shows what the restore replaced.
    stale_writes: &'static [&'static str],
    /// The read-back, run against the restored workgroup.
    read: &'static str,
    /// The `Records` that read-back must answer.
    expected: fn() -> Value,
    /// Address the snapshot by `snapshotArn` rather than by `snapshotName`.
    by_arn: bool,
}

#[tokio::test]
async fn a_restore_makes_the_named_workgroup_serve_the_snapshots_databases() {
    // The rows differ along what the rule generalises over: the value and type of the
    // data, the number of rows, the number of tables, the database name, whether the
    // target workgroup already held data of its own, and how the snapshot is addressed.
    let cases = [
        RestoreCase {
            label: "integers and text in three rows",
            database: "dev",
            writes: &[
                "CREATE TABLE people (id INTEGER, name VARCHAR(16))",
                "INSERT INTO people (id, name) VALUES (1, 'ada'), (2, 'alan'), (3, 'grace')",
            ],
            stale_writes: &[],
            read: "SELECT id, name FROM people ORDER BY id",
            expected: || {
                json!([
                    [{"longValue": 1}, {"stringValue": "ada"}],
                    [{"longValue": 2}, {"stringValue": "alan"}],
                    [{"longValue": 3}, {"stringValue": "grace"}]
                ])
            },
            by_arn: false,
        },
        RestoreCase {
            label: "two tables, addressed by snapshotArn",
            database: "dev",
            writes: &[
                "CREATE TABLE orders (id INTEGER)",
                "CREATE TABLE items (id INTEGER)",
                "INSERT INTO orders (id) VALUES (1), (2)",
                "INSERT INTO items (id) VALUES (7)",
            ],
            stale_writes: &[],
            read: "SELECT (SELECT COUNT(*) FROM orders), (SELECT COUNT(*) FROM items)",
            expected: || json!([[{"longValue": 2}, {"longValue": 1}]]),
            by_arn: true,
        },
        RestoreCase {
            label: "a hundred rows",
            database: "dev",
            writes: &[
                "CREATE TABLE series (n INTEGER)",
                "INSERT INTO series (n) WITH RECURSIVE counter(n) AS \
                 (SELECT 1 UNION ALL SELECT n + 1 FROM counter WHERE n < 100) \
                 SELECT n FROM counter",
            ],
            stale_writes: &[],
            read: "SELECT COUNT(*), MAX(n) FROM series",
            expected: || json!([[{"longValue": 100}, {"longValue": 100}]]),
            by_arn: false,
        },
        RestoreCase {
            label: "a row of every value kind",
            database: "dev",
            writes: &[
                "CREATE TABLE mixed (i INTEGER, r REAL, t VARCHAR(8), b BLOB, n INTEGER)",
                "INSERT INTO mixed (i, r, t, b, n) VALUES (7, 1.5, 'x', x'6162', NULL)",
            ],
            stale_writes: &[],
            read: "SELECT i, r, t, b, n FROM mixed",
            expected: || {
                json!([[
                    {"longValue": 7},
                    {"doubleValue": 1.5},
                    {"stringValue": "x"},
                    {"blobValue": "YWI="},
                    {"isNull": true}
                ]])
            },
            by_arn: false,
        },
        RestoreCase {
            label: "a database that is not the first one",
            database: "reporting",
            writes: &[
                "CREATE TABLE totals (amount INTEGER)",
                "INSERT INTO totals (amount) VALUES (42)",
            ],
            stale_writes: &[],
            read: "SELECT amount FROM totals",
            expected: || json!([[{"longValue": 42}]]),
            by_arn: false,
        },
        RestoreCase {
            label: "a target workgroup that already held data of its own",
            database: "dev",
            writes: &[
                "CREATE TABLE ledger (entry VARCHAR(16))",
                "INSERT INTO ledger (entry) VALUES ('kept')",
            ],
            stale_writes: &[
                "CREATE TABLE ledger (entry VARCHAR(16))",
                "INSERT INTO ledger (entry) VALUES ('stale'), ('also-stale')",
            ],
            read: "SELECT entry FROM ledger ORDER BY entry",
            expected: || json!([[{"stringValue": "kept"}]]),
            by_arn: false,
        },
    ];

    let router = emulator();
    for (index, case) in cases.iter().enumerate() {
        let source_namespace = format!("restore-src-ns-{index}");
        let source_workgroup = format!("restore-src-wg-{index}");
        let target_namespace = format!("restore-dst-ns-{index}");
        let target_workgroup = format!("restore-dst-wg-{index}");
        let snapshot_name = format!("restore-snap-{index}");

        create_namespace(&router, &source_namespace).await;
        create_workgroup(&router, &source_workgroup, &source_namespace).await;
        // A case that writes to a database other than the one the namespace was
        // provisioned with CREATES that database first: a warehouse holds the database its
        // control plane gave it plus the ones callers created, and nothing else.
        if case.database != PROVISIONED_DATABASE {
            let created = format!("CREATE DATABASE {}", case.database);
            run_sql(&router, &source_workgroup, PROVISIONED_DATABASE, &created).await;
        }
        for sql in case.writes {
            run_sql(&router, &source_workgroup, case.database, sql).await;
        }

        let snapshot = create_snapshot(&router, &source_namespace, &snapshot_name).await;
        let snapshot_arn = snapshot["snapshotArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The compute the restore runs through has to exist first: this operation creates
        // no workgroup, and the workgroup is what serves the restored databases.
        create_namespace(&router, &target_namespace).await;
        create_workgroup(&router, &target_workgroup, &target_namespace).await;
        if !case.stale_writes.is_empty() && case.database != PROVISIONED_DATABASE {
            let created = format!("CREATE DATABASE {}", case.database);
            run_sql(&router, &target_workgroup, PROVISIONED_DATABASE, &created).await;
        }
        for sql in case.stale_writes {
            run_sql(&router, &target_workgroup, case.database, sql).await;
        }

        let mut request = json!({
            "namespaceName": target_namespace,
            "workgroupName": target_workgroup,
        });
        if case.by_arn {
            request["snapshotArn"] = json!(snapshot_arn);
        } else {
            request["snapshotName"] = json!(snapshot_name);
        }
        let (status, body) = call(&router, "RestoreFromSnapshot", request.clone()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: RestoreFromSnapshot {request} expected 200, got {status} with \
             {body}",
            label = case.label
        );
        // The answer names the snapshot that was restored and its owner, out of the
        // stored record — so an ARN-addressed restore reports the snapshot's own NAME.
        assert_eq!(
            body["snapshotName"],
            json!(snapshot_name),
            "case {label:?}: expected snapshotName {snapshot_name}, got {body}",
            label = case.label
        );
        assert_eq!(
            body["ownerAccount"],
            json!(ACCOUNT),
            "case {label:?}: expected ownerAccount {ACCOUNT}, got {body}",
            label = case.label
        );
        assert_eq!(
            body["namespace"]["namespaceName"],
            json!(target_namespace),
            "case {label:?}: expected the restored namespace {target_namespace}, got {body}",
            label = case.label
        );

        // The point of the restore: the rows are served by the workgroup it named.
        let records = query(&router, &target_workgroup, case.database, case.read).await;
        assert_eq!(
            records,
            (case.expected)(),
            "case {label:?}: {read:?} on the restored workgroup expected {expected}, got \
             {records}",
            label = case.label,
            read = case.read,
            expected = (case.expected)()
        );
        // And the source is untouched by its own snapshot being restored elsewhere.
        let source_records = query(&router, &source_workgroup, case.database, case.read).await;
        assert_eq!(
            source_records,
            (case.expected)(),
            "case {label:?}: the source workgroup must still serve its own rows, got \
             {source_records}",
            label = case.label
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2 — what comes back is the snapshot, not the live namespace.
// ---------------------------------------------------------------------------

/// One row of the point-in-time table: work done AFTER the snapshot was taken, and the
/// read-back that must not show it.
#[derive(Debug, Clone, Copy)]
struct AfterCase {
    label: &'static str,
    /// Statements run against the SOURCE workgroup after the snapshot was taken.
    after_snapshot: &'static [&'static str],
    /// The read-back against the restored workgroup.
    read: &'static str,
    /// What that read-back must answer: the pre-snapshot state.
    expected: fn() -> Value,
}

#[tokio::test]
async fn a_restore_brings_back_the_snapshot_and_not_the_later_writes() {
    // The rows differ along the kind of change made after the snapshot: rows added, rows
    // removed, a table dropped, a table created, and a whole second database written.
    let cases = [
        AfterCase {
            label: "rows inserted after the snapshot",
            after_snapshot: &["INSERT INTO facts (n) VALUES (99)"],
            read: "SELECT n FROM facts ORDER BY n",
            expected: || json!([[{"longValue": 1}], [{"longValue": 2}]]),
        },
        AfterCase {
            label: "rows deleted after the snapshot",
            after_snapshot: &["DELETE FROM facts"],
            read: "SELECT n FROM facts ORDER BY n",
            expected: || json!([[{"longValue": 1}], [{"longValue": 2}]]),
        },
        AfterCase {
            label: "the table dropped after the snapshot",
            after_snapshot: &["DROP TABLE facts"],
            read: "SELECT COUNT(*) FROM facts",
            expected: || json!([[{"longValue": 2}]]),
        },
        AfterCase {
            label: "another table created after the snapshot",
            after_snapshot: &["CREATE TABLE later (n INTEGER)"],
            read: "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'later'",
            expected: || json!([[{"longValue": 0}]]),
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        // One emulator per row: the rows change the SOURCE in ways that must not leak
        // into each other.
        let router = emulator();
        let source_namespace = format!("after-src-ns-{index}");
        let source_workgroup = format!("after-src-wg-{index}");
        let target_namespace = format!("after-dst-ns-{index}");
        let target_workgroup = format!("after-dst-wg-{index}");
        let snapshot_name = format!("after-snap-{index}");

        create_namespace(&router, &source_namespace).await;
        create_workgroup(&router, &source_workgroup, &source_namespace).await;
        for sql in [
            "CREATE TABLE facts (n INTEGER)",
            "INSERT INTO facts (n) VALUES (1), (2)",
        ] {
            run_sql(&router, &source_workgroup, "dev", sql).await;
        }
        create_snapshot(&router, &source_namespace, &snapshot_name).await;
        for sql in case.after_snapshot {
            run_sql(&router, &source_workgroup, "dev", sql).await;
        }

        create_namespace(&router, &target_namespace).await;
        create_workgroup(&router, &target_workgroup, &target_namespace).await;
        let (status, body) = call(
            &router,
            "RestoreFromSnapshot",
            json!({
                "namespaceName": target_namespace,
                "workgroupName": target_workgroup,
                "snapshotName": snapshot_name,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: RestoreFromSnapshot expected 200, got {status} with {body}",
            label = case.label
        );

        let records = query(&router, &target_workgroup, "dev", case.read).await;
        assert_eq!(
            records,
            (case.expected)(),
            "case {label:?}: the restore must answer the snapshot's state, expected \
             {expected}, got {records}",
            label = case.label,
            expected = (case.expected)()
        );
    }
}

#[tokio::test]
async fn a_restore_leaves_the_workgroup_holding_only_the_snapshots_databases() {
    // A restore replaces a namespace's contents: a database the snapshot does not hold is
    // not in the restored workgroup either, so a table in it is gone afterwards.
    let router = emulator();
    create_namespace(&router, "only-src-ns").await;
    create_workgroup(&router, "only-src-wg", "only-src-ns").await;
    run_sql(&router, "only-src-wg", "dev", "CREATE TABLE kept (n INTEGER)").await;
    run_sql(&router, "only-src-wg", "dev", "INSERT INTO kept (n) VALUES (5)").await;
    create_snapshot(&router, "only-src-ns", "only-snap").await;

    create_namespace(&router, "only-dst-ns").await;
    create_workgroup(&router, "only-dst-wg", "only-dst-ns").await;
    // The target holds a database the snapshot never had. A database is a database of the
    // warehouse because it was CREATED there, so the statement that creates it runs on the
    // one its namespace was provisioned with.
    run_sql(&router, "only-dst-wg", "dev", "CREATE DATABASE sandbox").await;
    run_sql(
        &router,
        "only-dst-wg",
        "sandbox",
        "CREATE TABLE scratch (n INTEGER)",
    )
    .await;

    let (status, body) = call(
        &router,
        "RestoreFromSnapshot",
        json!({
            "namespaceName": "only-dst-ns",
            "workgroupName": "only-dst-wg",
            "snapshotName": "only-snap",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "RestoreFromSnapshot expected 200, got {status} with {body}"
    );

    let kept = query(&router, "only-dst-wg", "dev", "SELECT n FROM kept").await;
    assert_eq!(
        kept,
        json!([[{"longValue": 5}]]),
        "the snapshot's database must be served after the restore, got {kept}"
    );
    let scratch = try_sql(
        &router,
        "only-dst-wg",
        "sandbox",
        "SELECT n FROM scratch",
    )
    .await;
    assert_eq!(
        scratch["Status"],
        json!("FAILED"),
        "a database the snapshot does not hold must be gone after the restore, got \
         {scratch}"
    );
}

#[tokio::test]
async fn a_restored_database_is_still_bounded_by_the_engines_storage_limit() {
    // The copy moves PAGES, not connection settings, so a restored database is bounded by
    // the same `max_page_count` the engine installs on every database it opens: a
    // statement that would grow it past that bound ends FAILED rather than consuming the
    // emulator, exactly as it does on a database nothing restored into.
    let router = emulator();
    create_namespace(&router, "bound-src-ns").await;
    create_workgroup(&router, "bound-src-wg", "bound-src-ns").await;
    run_sql(&router, "bound-src-wg", "dev", "CREATE TABLE small (n INTEGER)").await;
    run_sql(&router, "bound-src-wg", "dev", "INSERT INTO small (n) VALUES (1)").await;
    create_snapshot(&router, "bound-src-ns", "bound-snap").await;

    create_namespace(&router, "bound-dst-ns").await;
    create_workgroup(&router, "bound-dst-wg", "bound-dst-ns").await;
    let (status, body) = call(
        &router,
        "RestoreFromSnapshot",
        json!({
            "namespaceName": "bound-dst-ns",
            "workgroupName": "bound-dst-wg",
            "snapshotName": "bound-snap",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "RestoreFromSnapshot expected 200, got {status} with {body}"
    );

    // The same statement the Data API's own bound test uses: a table far larger than a
    // database may hold, each row carrying a value just under the engine's own per-value
    // ceiling so the bound is reached in few rows rather than many. The verdict is the
    // ENGINE's, reached once it has written as many pages as the bound admits, so it is
    // polled for (`try_sql`) rather than read out of the submit's own bounded response.
    let overflowing = try_sql(
        &router,
        "bound-dst-wg",
        "dev",
        "CREATE TABLE bulk AS WITH RECURSIVE counter(x) AS (SELECT 1 UNION ALL \
         SELECT x + 1 FROM counter WHERE x < 700) SELECT x, randomblob(900000) AS pad \
         FROM counter",
    )
    .await;
    assert_eq!(
        overflowing["Status"],
        json!("FAILED"),
        "a restored database must still refuse to grow past the engine's storage bound, \
         got {overflowing}"
    );
    assert!(
        overflowing["Error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "the engine's own reason for stopping the statement must say why, got {overflowing}"
    );
    // And the restored rows are still there to read.
    let records = query(&router, "bound-dst-wg", "dev", "SELECT n FROM small").await;
    assert_eq!(
        records,
        json!([[{"longValue": 1}]]),
        "the restored rows must survive a statement that hit the bound, got {records}"
    );
}

/// One row of the engine-bounds table: a statement submitted against a restored
/// workgroup, and the bound of the engine's own confinement it runs into.
#[derive(Debug, Clone)]
struct BoundCase {
    /// What this row varies, named in every assertion.
    label: &'static str,
    /// The statement, sized past the bound this row is about, which the engine has to
    /// stop rather than serve.
    sql: String,
}

#[tokio::test]
async fn a_restored_database_keeps_every_bound_the_engine_opens_a_database_with() {
    // A bound is a property of the CONNECTION a database is opened on, and a restore
    // copies pages into a connection the engine opened itself — so a restored database is
    // held to every bound that connection carries and not only to the storage bound. The
    // rows differ along WHICH bound the statement reaches: the widest value the engine
    // will produce, the depth of a parsed expression, and how many compound terms one
    // statement may chain. The three come from the limits the Data API's engine installs
    // on every database it opens — `SQLITE_LIMIT_LENGTH` (1 MiB), `SQLITE_LIMIT_EXPR_DEPTH`
    // (100) and `SQLITE_LIMIT_COMPOUND_SELECT` (50), named in
    // `services/service-com-amazonaws-redshiftdata-redshiftdata/src/state.rs` — and each
    // statement here is sized past the one it is about. None of them writes anything, so
    // what each row observes is the bound and never how much work the host got through.
    let cases = [
        BoundCase {
            label: "a value wider than the engine will produce",
            sql: "SELECT randomblob(4000000)".to_string(),
        },
        BoundCase {
            label: "an expression nested past the depth bound",
            sql: format!("SELECT {}1{}", "(1 + ".repeat(300), ")".repeat(300)),
        },
        BoundCase {
            label: "a compound select past the chaining bound",
            sql: (0..80)
                .map(|_| "SELECT 1")
                .collect::<Vec<&str>>()
                .join(" UNION ALL "),
        },
    ];

    let router = emulator();
    create_namespace(&router, "limits-src-ns").await;
    create_workgroup(&router, "limits-src-wg", "limits-src-ns").await;
    run_sql(
        &router,
        "limits-src-wg",
        PROVISIONED_DATABASE,
        "CREATE TABLE small (n INTEGER)",
    )
    .await;
    run_sql(
        &router,
        "limits-src-wg",
        PROVISIONED_DATABASE,
        "INSERT INTO small (n) VALUES (1)",
    )
    .await;
    create_snapshot(&router, "limits-src-ns", "limits-snap").await;

    create_namespace(&router, "limits-dst-ns").await;
    create_workgroup(&router, "limits-dst-wg", "limits-dst-ns").await;
    let (status, body) = call(
        &router,
        "RestoreFromSnapshot",
        json!({
            "namespaceName": "limits-dst-ns",
            "workgroupName": "limits-dst-wg",
            "snapshotName": "limits-snap",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "RestoreFromSnapshot expected 200, got {status} with {body}"
    );

    for case in &cases {
        let stopped = try_sql(
            &router,
            "limits-dst-wg",
            PROVISIONED_DATABASE,
            &case.sql,
        )
        .await;
        assert_eq!(
            stopped["Status"],
            json!("FAILED"),
            "case {label:?}: a restored database must hold a statement to the engine's own \
             bound, got {stopped}",
            label = case.label
        );
        assert!(
            stopped["Error"]
                .as_str()
                .is_some_and(|error| !error.is_empty()),
            "case {label:?}: the engine's own reason for stopping the statement must say \
             why, got {stopped}",
            label = case.label
        );
        // And the statement the bound stopped left the restored rows where they were.
        let records = query(
            &router,
            "limits-dst-wg",
            PROVISIONED_DATABASE,
            "SELECT n FROM small",
        )
        .await;
        assert_eq!(
            records,
            json!([[{"longValue": 1}]]),
            "case {label:?}: the restored rows must survive a statement the engine stopped, \
             got {records}",
            label = case.label
        );
    }
}

/// One row of the verdict table: a statement submitted against a restored workgroup, and
/// the terminal status the engine must settle it at.
#[derive(Debug, Clone, Copy)]
struct VerdictCase {
    /// What this row varies, named in every assertion.
    label: &'static str,
    sql: &'static str,
    /// The terminal status the engine's own verdict for `sql` is.
    expected: &'static str,
}

#[tokio::test]
async fn a_statements_verdict_is_the_engines_and_is_read_back_from_describe_statement() {
    // A submit's `WaitTimeSeconds` bounds that submit's RESPONSE and nothing else: the
    // execution runs independently of it, so a submit whose wait runs out first is
    // answered with the non-terminal status the statement has reached by then, and the
    // verdict is read back through `DescribeStatement`. The rows differ along what the
    // rule generalises over — the kind of statement and the verdict the engine reaches for
    // it: a read, a write, a statement whose object does not exist, text the engine cannot
    // parse, and a statement that does real work before it finishes.
    let cases = [
        VerdictCase {
            label: "a read of a table the snapshot held",
            sql: "SELECT n FROM small",
            expected: "FINISHED",
        },
        VerdictCase {
            label: "a write into a table the snapshot held",
            sql: "INSERT INTO small (n) VALUES (2)",
            expected: "FINISHED",
        },
        VerdictCase {
            label: "a read of a table nothing created",
            sql: "SELECT n FROM absent",
            expected: "FAILED",
        },
        VerdictCase {
            label: "text the engine cannot parse",
            sql: "SELECT FROM WHERE",
            expected: "FAILED",
        },
        VerdictCase {
            label: "a count that does real work before it finishes",
            sql: "WITH RECURSIVE counter(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM \
                  counter WHERE x < 200000) SELECT count(*) FROM counter",
            expected: "FINISHED",
        },
    ];

    let router = emulator();
    create_namespace(&router, "verdict-src-ns").await;
    create_workgroup(&router, "verdict-src-wg", "verdict-src-ns").await;
    run_sql(&router, "verdict-src-wg", "dev", "CREATE TABLE small (n INTEGER)").await;
    run_sql(&router, "verdict-src-wg", "dev", "INSERT INTO small (n) VALUES (1)").await;
    create_snapshot(&router, "verdict-src-ns", "verdict-snap").await;

    create_namespace(&router, "verdict-dst-ns").await;
    create_workgroup(&router, "verdict-dst-wg", "verdict-dst-ns").await;
    let (status, body) = call(
        &router,
        "RestoreFromSnapshot",
        json!({
            "namespaceName": "verdict-dst-ns",
            "workgroupName": "verdict-dst-wg",
            "snapshotName": "verdict-snap",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "RestoreFromSnapshot expected 200, got {status} with {body}"
    );

    for case in cases {
        // The SHORTEST wait the model admits, so the submit's own patience is the least
        // it can be and a statement that outlasts it is answered mid-flight.
        let (status, submitted) = data_call(
            &router,
            "ExecuteStatement",
            json!({
                "WorkgroupName": "verdict-dst-wg",
                "Database": PROVISIONED_DATABASE,
                "DbUser": DB_USER,
                "Sql": case.sql,
                "WaitTimeSeconds": SHORTEST_MODELLED_WAIT_SECONDS,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: ExecuteStatement expected 200, got {status} with {submitted}",
            label = case.label
        );
        let reported = submitted["Status"].as_str().unwrap_or_default().to_string();
        assert!(
            MODELLED_STATUSES.contains(&reported.as_str()),
            "case {label:?}: a submit reports a modelled status, got {submitted}",
            label = case.label
        );
        // What the submit may report is either the verdict, when the execution reported
        // inside its wait, or a status the statement is still running at — never the
        // other verdict.
        assert!(
            reported == case.expected || RUNNING_STATUSES.contains(&reported.as_str()),
            "case {label:?}: a submit reports {expected} or a running status, got \
             {submitted}",
            label = case.label,
            expected = case.expected
        );

        let id = submitted["Id"].as_str().unwrap_or_default().to_string();
        let settled = wait_for_statement(&router, case.label, &id).await;
        assert_eq!(
            settled["Status"],
            json!(case.expected),
            "case {label:?}: the engine's verdict must be {expected}, got {settled}",
            label = case.label,
            expected = case.expected
        );
        assert_eq!(
            settled["Id"],
            json!(id),
            "case {label:?}: the record read back must be the statement submitted, got \
             {settled}",
            label = case.label
        );
        // A verdict carries the engine's reason exactly when it is a failure.
        let error = settled["Error"].as_str().unwrap_or_default();
        assert_eq!(
            !error.is_empty(),
            case.expected == "FAILED",
            "case {label:?}: only a failed statement reports why, got {settled}",
            label = case.label
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3 — the namespace the restore answers with, and the one it mints.
// ---------------------------------------------------------------------------
/// One row of the minted-namespace table: the source namespace's own properties, which
/// the snapshot records and the restore has to bring to a namespace that does not exist
/// yet.
#[derive(Debug, Clone, Copy)]
struct MintCase {
    label: &'static str,
    /// `adminUsername` on the source `CreateNamespace`, absent for the default.
    admin_username: Option<&'static str>,
    /// `kmsKeyId` on the source `CreateNamespace`, absent for the AWS owned key.
    kms_key_id: Option<&'static str>,
    /// The `adminUsername` the restored namespace must report.
    expected_admin_username: &'static str,
    /// The `kmsKeyId` the restored namespace must report.
    expected_kms_key_id: &'static str,
}

#[tokio::test]
async fn a_restore_into_an_absent_namespace_mints_it_from_the_snapshot() {
    // The rows differ along the namespace properties the snapshot records: the admin
    // username the namespace had when the snapshot was taken, and its encryption key —
    // including the `AWS_OWNED_KMS_KEY` sentinel a create that names no key reports.
    let cases = [
        MintCase {
            label: "the service-supplied admin username and the AWS owned key",
            admin_username: None,
            kms_key_id: None,
            expected_admin_username: "admin",
            expected_kms_key_id: "AWS_OWNED_KMS_KEY",
        },
        MintCase {
            label: "an admin username and a customer managed key the create named",
            admin_username: Some("dbadmin"),
            kms_key_id: Some(
                "arn:aws:kms:us-east-1:000000000000:key/\
                 11111111-2222-3333-4444-555555555555",
            ),
            expected_admin_username: "dbadmin",
            expected_kms_key_id: "arn:aws:kms:us-east-1:000000000000:key/\
                                  11111111-2222-3333-4444-555555555555",
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let router = emulator();
        let source_namespace = format!("mint-src-ns-{index}");
        let source_workgroup = format!("mint-src-wg-{index}");
        let minted_namespace = format!("mint-dst-ns-{index}");
        let snapshot_name = format!("mint-snap-{index}");

        let mut create = json!({ "namespaceName": source_namespace });
        if let Some(admin_username) = case.admin_username {
            create["adminUsername"] = json!(admin_username);
        }
        if let Some(kms_key_id) = case.kms_key_id {
            create["kmsKeyId"] = json!(kms_key_id);
        }
        let (status, body) = call(&router, "CreateNamespace", create.clone()).await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateNamespace {create} expected 200, got {status} with {body}",
            label = case.label
        );
        create_workgroup(&router, &source_workgroup, &source_namespace).await;
        run_sql(
            &router,
            &source_workgroup,
            "dev",
            "CREATE TABLE seeded (n INTEGER)",
        )
        .await;
        run_sql(
            &router,
            &source_workgroup,
            "dev",
            "INSERT INTO seeded (n) VALUES (3)",
        )
        .await;
        create_snapshot(&router, &source_namespace, &snapshot_name).await;

        // The namespace the restore is pointed at does not exist; the compute does.
        let (status, body) = call(
            &router,
            "RestoreFromSnapshot",
            json!({
                "namespaceName": minted_namespace,
                "workgroupName": source_workgroup,
                "snapshotName": snapshot_name,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: RestoreFromSnapshot expected 200, got {status} with {body}",
            label = case.label
        );
        let namespace = body["namespace"].clone();
        assert_eq!(
            namespace["adminUsername"],
            json!(case.expected_admin_username),
            "case {label:?}: expected adminUsername {expected}, got {namespace}",
            label = case.label,
            expected = case.expected_admin_username
        );
        assert_eq!(
            namespace["kmsKeyId"],
            json!(case.expected_kms_key_id),
            "case {label:?}: expected kmsKeyId {expected}, got {namespace}",
            label = case.label,
            expected = case.expected_kms_key_id
        );
        let namespace_id = namespace["namespaceId"].as_str().unwrap_or_default();
        assert!(
            is_uuid(namespace_id),
            "case {label:?}: the minted namespaceId must be a UUID, got {namespace_id:?}",
            label = case.label
        );
        assert_eq!(
            namespace["namespaceArn"],
            json!(format!(
                "arn:aws:redshift-serverless:us-east-1:{ACCOUNT}:namespace/{namespace_id}"
            )),
            "case {label:?}: the minted namespaceArn must name that id, got {namespace}",
            label = case.label
        );
        // A restore is a change to the namespace, so it reports MODIFYING and settles
        // into AVAILABLE on its own.
        assert_eq!(
            namespace["status"],
            json!("MODIFYING"),
            "case {label:?}: a restored namespace reports MODIFYING, got {namespace}",
            label = case.label
        );

        // The round trip: the namespace the restore answered with is the one stored.
        let (status, read_back) = call(
            &router,
            "GetNamespace",
            json!({ "namespaceName": minted_namespace }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label:?}: GetNamespace expected 200, got {status} with {read_back}",
            label = case.label
        );
        assert_eq!(
            read_back["namespace"]["namespaceId"], namespace["namespaceId"],
            "case {label:?}: GetNamespace must report the minted namespace, got {read_back}",
            label = case.label
        );
        let settled =
            wait_until_namespace_available(&router, case.label, &minted_namespace).await;
        assert_eq!(
            settled["status"],
            json!("AVAILABLE"),
            "case {label:?}: the restored namespace settles into AVAILABLE, got {settled}",
            label = case.label
        );

        // And the minted namespace is a namespace like any other: it lists.
        let (_, listed) = call(&router, "ListNamespaces", json!({})).await;
        let names: Vec<String> = listed["namespaces"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|namespace| namespace["namespaceName"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(
            names.contains(&minted_namespace),
            "case {label:?}: ListNamespaces must report the minted namespace, got {names:?}",
            label = case.label
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4 — the refusals, and that each one restores nothing.
// ---------------------------------------------------------------------------

/// One row of the refusal table: how the request is wrong, and the error the operation
/// models for it.
#[derive(Debug, Clone, Copy)]
struct RefusalCase {
    label: &'static str,
    /// The request, built from the fixture's names.
    request: fn(&str, &str, &str, &str) -> Value,
    expected_status: u16,
    expected_code: &'static str,
}

#[tokio::test]
async fn a_restore_that_addresses_nothing_is_refused_and_restores_nothing() {
    // The rows differ along which part of the request resolves to nothing, and along the
    // two ways a request can fail to address ONE snapshot.
    let cases = [
        RefusalCase {
            label: "both snapshotName and snapshotArn",
            request: |namespace, workgroup, snapshot, snapshot_arn| {
                json!({
                    "namespaceName": namespace,
                    "workgroupName": workgroup,
                    "snapshotName": snapshot,
                    "snapshotArn": snapshot_arn,
                })
            },
            expected_status: 400,
            expected_code: "ValidationException",
        },
        RefusalCase {
            label: "neither snapshotName nor snapshotArn",
            request: |namespace, workgroup, _snapshot, _arn| {
                json!({ "namespaceName": namespace, "workgroupName": workgroup })
            },
            expected_status: 400,
            expected_code: "ValidationException",
        },
        RefusalCase {
            label: "a snapshotName that resolves to nothing",
            request: |namespace, workgroup, _snapshot, _arn| {
                json!({
                    "namespaceName": namespace,
                    "workgroupName": workgroup,
                    "snapshotName": "no-such-snapshot",
                })
            },
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        RefusalCase {
            label: "a snapshotArn that resolves to nothing",
            request: |namespace, workgroup, _snapshot, _arn| {
                json!({
                    "namespaceName": namespace,
                    "workgroupName": workgroup,
                    "snapshotArn": format!(
                        "arn:aws:redshift-serverless:us-east-1:{ACCOUNT}:snapshot/\
                         3f8c1a7e-5b2d-4c6e-9a10-7d4e2f6b8c90"
                    ),
                })
            },
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        RefusalCase {
            label: "an ownerAccount that does not own the snapshot",
            request: |namespace, workgroup, snapshot, _arn| {
                json!({
                    "namespaceName": namespace,
                    "workgroupName": workgroup,
                    "snapshotName": snapshot,
                    "ownerAccount": "999999999999",
                })
            },
            expected_status: 404,
            expected_code: "ResourceNotFoundException",
        },
        RefusalCase {
            label: "a workgroupName that resolves to nothing",
            request: |namespace, _workgroup, snapshot, _arn| {
                json!({
                    "namespaceName": namespace,
                    "workgroupName": "no-such-workgroup",
                    "snapshotName": snapshot,
                })
            },
            // A resource NAME that resolves to nothing carries the modelled
            // `ResourceNotFoundException` with HTTP 400, the status this service answers a
            // name refusal with.
            expected_status: 400,
            expected_code: "ResourceNotFoundException",
        },
    ];

    let router = emulator();
    create_namespace(&router, "refusal-src-ns").await;
    create_workgroup(&router, "refusal-src-wg", "refusal-src-ns").await;
    run_sql(
        &router,
        "refusal-src-wg",
        "dev",
        "CREATE TABLE guarded (n INTEGER)",
    )
    .await;
    run_sql(
        &router,
        "refusal-src-wg",
        "dev",
        "INSERT INTO guarded (n) VALUES (1)",
    )
    .await;
    let snapshot = create_snapshot(&router, "refusal-src-ns", "refusal-snap").await;
    let snapshot_arn = snapshot["snapshotArn"].as_str().unwrap_or_default().to_string();

    create_namespace(&router, "refusal-dst-ns").await;
    create_workgroup(&router, "refusal-dst-wg", "refusal-dst-ns").await;

    for case in cases {
        let request = (case.request)(
            "refusal-dst-ns",
            "refusal-dst-wg",
            "refusal-snap",
            &snapshot_arn,
        );
        let (status, body) = call(&router, "RestoreFromSnapshot", request.clone()).await;
        assert_eq!(
            status, case.expected_status,
            "case {label:?}: {request} expected HTTP {expected}, got {status} with {body}",
            label = case.label,
            expected = case.expected_status
        );
        assert_eq!(
            error_code(&body),
            case.expected_code,
            "case {label:?}: expected {expected}, got {body}",
            label = case.label,
            expected = case.expected_code
        );
        // Nothing was restored: the target workgroup still serves no table of its own.
        let attempted = try_sql(
            &router,
            "refusal-dst-wg",
            "dev",
            "SELECT n FROM guarded",
        )
        .await;
        assert_eq!(
            attempted["Status"],
            json!("FAILED"),
            "case {label:?}: a refused restore must move no data, got {attempted}",
            label = case.label
        );
    }
}

#[tokio::test]
async fn a_restore_into_a_namespace_with_a_change_in_flight_conflicts() {
    let router = emulator();
    create_namespace(&router, "conflict-src-ns").await;
    create_workgroup(&router, "conflict-src-wg", "conflict-src-ns").await;
    run_sql(
        &router,
        "conflict-src-wg",
        "dev",
        "CREATE TABLE t (n INTEGER)",
    )
    .await;
    create_snapshot(&router, "conflict-src-ns", "conflict-snap").await;

    create_namespace(&router, "conflict-dst-ns").await;
    create_workgroup(&router, "conflict-dst-wg", "conflict-dst-ns").await;
    // An update puts the namespace in MODIFYING for the span the clock owes.
    let (status, body) = call(
        &router,
        "UpdateNamespace",
        json!({ "namespaceName": "conflict-dst-ns", "logExports": ["userlog"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "UpdateNamespace expected 200, got {status} with {body}"
    );

    let request = json!({
        "namespaceName": "conflict-dst-ns",
        "workgroupName": "conflict-dst-wg",
        "snapshotName": "conflict-snap",
    });
    let (status, body) = call(&router, "RestoreFromSnapshot", request.clone()).await;
    assert_eq!(
        status, 409,
        "a restore into a namespace being modified expected HTTP 409, got {status} with \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "expected ConflictException, got {body}"
    );

    // Once the change the clock owed has fallen due, the same request is accepted.
    wait_until_namespace_available(&router, "a change in flight", "conflict-dst-ns").await;
    let (status, body) = call(&router, "RestoreFromSnapshot", request).await;
    assert_eq!(
        status, 200,
        "once the namespace is AVAILABLE the restore expected 200, got {status} with {body}"
    );
}
