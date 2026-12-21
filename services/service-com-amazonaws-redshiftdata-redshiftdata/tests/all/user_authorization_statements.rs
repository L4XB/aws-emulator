// SPDX-License-Identifier: CC0-1.0

//! The USER statements of Amazon Redshift's dialect, over the Data API: `CREATE
//! USER`, `ALTER USER` and `DROP USER`.
//!
//! RULE: a Redshift database runs its account DDL against its own catalogue of
//! principals — no SQL engine's grammar is involved, because a database user is
//! not a relation — so each statement of the family FINISHES when what it names
//! is there, is refused in the warehouse's own words when it is not, and the
//! account it wrote is the principal the next statement, the catalog of users and
//! a connection naming that database user all read.
//!
//! The rows span what the rule generalises over rather than repeating one
//! statement: the password form a statement names (`DISABLE`, which is the form
//! an IAM-federated login is provisioned with, and a clear-text literal), the
//! optional `WITH`, every option clause each form's grammar admits, the case a
//! name is written in, and the whole family rather than its first verb. The one
//! statement the issue recorded (`create user <name> password disable`) is one
//! row of the first table.
//!
//! Every row runs against a cluster whose own control plane created it with an
//! admin account, because that is the warehouse a client provisions a federated
//! database user on.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

use super::emulator::{Warehouses, ADMIN_USER};

/// The database the cluster of each test is created with.
const HOME_DATABASE: &str = "homedb";

/// How long a submitted statement is given to reach a terminal status. Generous:
/// what ends the wait is the statement's own status, polled for, never the clock.
const TERMINAL_BUDGET: Duration = Duration::from_secs(60);

/// How long each look at a statement's status waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// A cluster of `identifier` holding exactly the admin account it was created
/// with, on the database its control plane provisioned it with.
async fn cluster(identifier: &str) -> Warehouses {
    let warehouses = Warehouses::new();
    warehouses
        .create_cluster_with_database(identifier, Some(HOME_DATABASE))
        .await;
    warehouses
}

/// Poll `id` until it reports a terminal status, and answer that record.
async fn terminal(warehouses: &Warehouses, case: &str, id: &Value) -> Value {
    let started = Instant::now();
    loop {
        let described = warehouses
            .data_ok("DescribeStatement", &json!({"Id": id}))
            .await;
        let status = described["Status"].as_str().unwrap_or_default().to_string();
        if ["FINISHED", "FAILED", "ABORTED"].contains(&status.as_str()) {
            return described;
        }
        assert!(
            started.elapsed() < TERMINAL_BUDGET,
            "case {case:?}: the statement reported {status:?} and never reached a terminal \
             status: {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Submit `sql` against the cluster's database as `db_user` and answer the
/// terminal record of the statement.
async fn run_as(
    warehouses: &Warehouses,
    case: &str,
    cluster: &str,
    db_user: &str,
    sql: &str,
) -> Value {
    let submitted = warehouses
        .data_ok(
            "ExecuteStatement",
            &json!({
                "ClusterIdentifier": cluster,
                "Database": HOME_DATABASE,
                "DbUser": db_user,
                "Sql": sql,
            }),
        )
        .await;
    terminal(warehouses, case, &submitted["Id"]).await
}

/// Run `sql` as the cluster's admin and require that it FINISHED.
async fn finishes(warehouses: &Warehouses, case: &str, cluster: &str, sql: &str) {
    let described = run_as(warehouses, case, cluster, ADMIN_USER, sql).await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {case:?}: {sql} must finish, got status {} error {}",
        described["Status"], described["Error"]
    );
}

/// Run `sql` as the cluster's admin, require that it FAILED, and answer the
/// message it failed with.
async fn fails(warehouses: &Warehouses, case: &str, cluster: &str, sql: &str) -> String {
    let described = run_as(warehouses, case, cluster, ADMIN_USER, sql).await;
    assert_eq!(
        described["Status"], "FAILED",
        "case {case:?}: {sql} must fail, got {described}"
    );
    described["Error"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a failed statement reports why: {described}"))
        .to_string()
}

/// The names `PG_USER` reports for the database, in the order its catalog
/// numbers the accounts.
async fn catalog_users(warehouses: &Warehouses, case: &str, cluster: &str) -> Vec<String> {
    let described = run_as(
        warehouses,
        case,
        cluster,
        ADMIN_USER,
        "SELECT usename FROM pg_user ORDER BY usesysid",
    )
    .await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {case:?}: the catalog read must finish, got {described}"
    );
    let fetched = warehouses
        .data_ok("GetStatementResult", &json!({"Id": described["Id"]}))
        .await;
    fetched["Records"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .map(|record| {
                    record[0]["stringValue"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: every form of the user family runs on the database's own catalogue of
/// principals, and FINISHES.
///
/// The rows are the whole family and every optional clause its grammar admits,
/// run in an order where the groups each one names are already there.
#[tokio::test]
async fn every_user_statement_runs_on_the_databases_own_catalogue() {
    let identifier = "user-statements-forms";
    let warehouses = cluster(identifier).await;
    for (case, sql) in [
        (
            "the groups the accounts below join",
            "CREATE GROUP tagreaders",
        ),
        ("a second group", "CREATE GROUP loaders"),
        // The statement the issue recorded, as it recorded it.
        (
            "an account provisioned for a federated login",
            "create user tagreader password disable",
        ),
        (
            "an account with a clear-text password and the optional WITH",
            "CREATE USER analyst WITH PASSWORD 'Analyst1pass'",
        ),
        (
            "an account created into the groups it belongs to",
            "CREATE USER reporter PASSWORD DISABLE IN GROUP tagreaders, loaders",
        ),
        (
            "an account created with every option clause CREATE USER admits",
            "CREATE USER loader PASSWORD 'Loader12pass' CREATEDB NOCREATEUSER SYSLOG ACCESS \
             RESTRICTED IN GROUP loaders VALID UNTIL '2030-01-01' CONNECTION LIMIT 5 SESSION \
             TIMEOUT 3600 EXTERNALID 'idp-abc'",
        ),
        (
            "a superuser",
            "CREATE USER opsadmin PASSWORD 'Opsadmin1pass' CREATEUSER CONNECTION LIMIT UNLIMITED",
        ),
        (
            "an account named in mixed case",
            "CREATE USER MixedCase PASSWORD DISABLE",
        ),
        (
            "an account whose options ALTER USER writes separated",
            "ALTER USER loader CONNECTION LIMIT 10, SESSION TIMEOUT 1800, NOCREATEDB",
        ),
        (
            "a password set with an expiry",
            "ALTER USER loader PASSWORD 'Loader34pass' VALID UNTIL '2031-01-01'",
        ),
        ("a password taken away", "ALTER USER loader PASSWORD DISABLE"),
        (
            "a session default set",
            "ALTER USER loader SET search_path TO public",
        ),
        (
            "a session default reset",
            "ALTER USER loader RESET search_path",
        ),
        (
            "a session timeout reset",
            "ALTER USER loader RESET SESSION TIMEOUT",
        ),
        ("an account made a superuser", "ALTER USER loader CREATEUSER"),
        ("an account renamed", "ALTER USER analyst RENAME TO reader"),
        // The accounts a group statement and a grant name are the ones these
        // created.
        (
            "a created account added to a group",
            "ALTER GROUP tagreaders ADD USER tagreader",
        ),
        ("the schema the grant below names", "CREATE SCHEMA reporting"),
        (
            "usage on a schema, to a created account",
            "GRANT USAGE ON SCHEMA reporting TO reader",
        ),
        ("an account dropped", "DROP USER opsadmin"),
        (
            "an account dropped in another case than it was created in",
            "DROP USER mixedcase",
        ),
        (
            "accounts dropped where one of them is not there",
            "DROP USER IF EXISTS reporter, nosuchuser",
        ),
    ] {
        finishes(&warehouses, case, identifier, sql).await;
    }

    // What the database's own catalog of users reports is exactly the accounts
    // these statements left, under the names they left them with, beside the
    // admin account the cluster was created with.
    let reported = catalog_users(&warehouses, "the catalog of users", identifier).await;
    assert_eq!(
        reported,
        vec![
            ADMIN_USER.to_string(),
            "tagreader".to_string(),
            "reader".to_string(),
            "loader".to_string(),
        ],
        "case the catalog of users: expected the accounts these statements left, got {reported:?}"
    );
}

/// RULE: the catalogue a user statement wrote is what the next statement reads —
/// so an account that is there is refused a second time, one that is not there
/// cannot be altered or dropped, a group that is not there cannot be joined, and
/// a password the warehouse's own rule refuses creates nothing.
#[tokio::test]
async fn the_catalogue_is_read_back_by_the_family_that_wrote_it() {
    let identifier = "user-statements-refusals";
    let warehouses = cluster(identifier).await;
    for (case, sql) in [
        ("the group an account joins", "CREATE GROUP tagreaders"),
        (
            "the account this suite reads back",
            "CREATE USER tagreader PASSWORD DISABLE",
        ),
    ] {
        finishes(&warehouses, case, identifier, sql).await;
    }
    for (case, sql, expected) in [
        (
            "an account the database already holds",
            "CREATE USER tagreader PASSWORD DISABLE",
            "ERROR: user \"tagreader\" already exists",
        ),
        (
            "the same name in another case",
            "CREATE USER TagReader PASSWORD DISABLE",
            "ERROR: user \"TagReader\" already exists",
        ),
        (
            "the admin account the cluster was created with",
            "CREATE USER awsuser PASSWORD DISABLE",
            "ERROR: user \"awsuser\" already exists",
        ),
        (
            "an account created into a group that was never created",
            "CREATE USER joiner PASSWORD DISABLE IN GROUP nosuchgroup",
            "ERROR: group \"nosuchgroup\" does not exist",
        ),
        (
            "an account that was never created, altered",
            "ALTER USER nosuchuser PASSWORD DISABLE",
            "ERROR: user \"nosuchuser\" does not exist",
        ),
        (
            "an account that was never created, dropped",
            "DROP USER nosuchuser",
            "ERROR: user \"nosuchuser\" does not exist",
        ),
        (
            "an account dropped beside one that was never created",
            "DROP USER tagreader, nosuchuser",
            "ERROR: user \"nosuchuser\" does not exist",
        ),
        // A password one character short of the documented minimum, and the
        // sentence the warehouse refuses it with, which carries no value of the
        // request at all.
        (
            "a password shorter than the warehouse accepts",
            "CREATE USER shortpw PASSWORD 'Abc123!'",
            "ERROR: password must contain at least 8 characters",
        ),
        (
            "a password shorter than that, set on an account that is there",
            "ALTER USER tagreader PASSWORD 'short'",
            "ERROR: password must contain at least 8 characters",
        ),
    ] {
        let reported = fails(&warehouses, case, identifier, sql).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
    // A password of exactly the documented minimum is accepted, which is the
    // other side of the same bound.
    finishes(
        &warehouses,
        "a password of exactly the shortest length accepted",
        identifier,
        "CREATE USER shortestpw PASSWORD 'Abc1234!'",
    )
    .await;
    // And nothing a refused statement named is in the catalogue, while the
    // account a refused drop named is still exactly where it was.
    let reported = catalog_users(&warehouses, "the catalog after the refusals", identifier).await;
    assert_eq!(
        reported,
        vec![
            ADMIN_USER.to_string(),
            "tagreader".to_string(),
            "shortestpw".to_string(),
        ],
        "case the catalog after the refusals: a refused statement created nothing and dropped \
         nothing, got {reported:?}"
    );
}

/// RULE: a user statement is read as this DIALECT reads one — off the token
/// stream the dialect's own tokenizer produced — so the keyword `USER` inside a
/// string literal, a comment or a quoted identifier starts no statement, and a
/// statement of this family is not confused with the `current_user` a read
/// projects.
#[tokio::test]
async fn the_user_keyword_is_read_as_this_dialect_reads_it() {
    let identifier = "user-statements-tokens";
    let warehouses = cluster(identifier).await;
    for (case, sql) in [
        (
            "a table whose rows carry the word",
            "CREATE TABLE audit (note VARCHAR(32), id INT)",
        ),
        (
            "the word inside a string literal",
            "INSERT INTO audit (note, id) VALUES ('CREATE USER x', 1)",
        ),
        (
            "the word inside a comment",
            "SELECT count(*) FROM audit -- CREATE USER x",
        ),
        (
            "the word as a quoted identifier",
            "CREATE TABLE \"user\" (id INT)",
        ),
        ("the session function that spells it", "SELECT current_user"),
    ] {
        finishes(&warehouses, case, identifier, sql).await;
    }
    // The literal really went in as written, so nothing re-read it as a
    // statement of the family.
    let described = run_as(
        &warehouses,
        "the stored literal",
        identifier,
        ADMIN_USER,
        "SELECT note FROM audit WHERE id = 1",
    )
    .await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case the stored literal: the read must finish, got {described}"
    );
    let fetched = warehouses
        .data_ok("GetStatementResult", &json!({"Id": described["Id"]}))
        .await;
    assert_eq!(
        fetched["Records"][0][0],
        json!({"stringValue": "CREATE USER x"}),
        "case the stored literal: expected the row as written, got {fetched}"
    );
}

/// RULE: the account a `CREATE USER` creates is a real database user of the
/// warehouse from that statement on — so a connection naming it as its `DbUser`
/// is admitted where one naming a name nothing created is ended with the
/// backend's own fatal line, and a `DROP USER` takes that away again.
#[tokio::test]
async fn a_created_account_is_a_database_user_of_the_warehouse() {
    let identifier = "user-statements-roundtrip";
    let warehouses = cluster(identifier).await;

    // Nothing has created it yet, so a connection naming it is ended by the
    // backend.
    let before = run_as(
        &warehouses,
        "before the account exists",
        identifier,
        "tagreader",
        "SELECT current_user",
    )
    .await;
    assert_eq!(
        before["Status"], "FAILED",
        "case before the account exists: a statement naming a user the cluster holds none of \
         must fail, got {before}"
    );
    assert_eq!(
        before["Error"],
        json!("FATAL: user \"IAM:tagreader\" does not exist"),
        "case before the account exists: expected the backend's fatal line, got {before}"
    );

    for (case, sql) in [
        ("the group the account joins", "CREATE GROUP tagreaders"),
        (
            "the account itself",
            "create user tagreader password disable",
        ),
        (
            "the membership it is given",
            "ALTER GROUP tagreaders ADD USER tagreader",
        ),
    ] {
        finishes(&warehouses, case, identifier, sql).await;
    }

    // And now it is a database user: the connection is admitted.
    let after = run_as(
        &warehouses,
        "after the account exists",
        identifier,
        "tagreader",
        "SELECT current_user",
    )
    .await;
    assert_eq!(
        after["Status"], "FINISHED",
        "case after the account exists: a statement naming the created user must run, got {after}"
    );
    assert_eq!(
        after["Error"],
        Value::Null,
        "case after the account exists: a statement that ran reports no error, got {after}"
    );

    // Dropping it takes that away again, which is the catalogue answering for
    // both halves of its own state.
    finishes(
        &warehouses,
        "the account dropped",
        identifier,
        "DROP USER tagreader",
    )
    .await;
    let gone = run_as(
        &warehouses,
        "after the account is gone",
        identifier,
        "tagreader",
        "SELECT current_user",
    )
    .await;
    assert_eq!(
        gone["Status"], "FAILED",
        "case after the account is gone: a dropped user is no database user, got {gone}"
    );
}
