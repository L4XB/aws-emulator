// SPDX-License-Identifier: CC0-1.0

//! The TWO FRONT ENDS of one provisioned cluster's database: the Redshift Data
//! API, and a PostgreSQL session on the endpoint the cluster publishes.
//!
//! The rule under test: **a provisioned cluster has ONE database, and the
//! Redshift Data API and a direct connection to `Cluster$Endpoint` are two front
//! ends onto it — so a schema, a table, a row, a group and a grant made through
//! either is there for the other, and the privileges a session holds are decided
//! against that one catalogue of principals.**
//!
//! Source: `smithy_query(query="shape", shape="Endpoint")` —
//! `Endpoint$Address` is "The DNS address of the Cluster" and `Endpoint$Port`
//! "The port that the database engine is listening on", the one engine of the one
//! cluster — beside `GetClusterCredentials`, whose `AutoCreate` "create[s] a
//! database user with the name specified for the user named in DbUser if one does
//! not exist" and whose `DbGroups` are "the names of existing database groups
//! that the user named in DbUser will join for the current session". The groups
//! and the grants a session's privileges are read from are the DATABASE's, so a
//! `CREATE GROUP` and a `GRANT` submitted through one front end decide what a
//! session opened on the other may reach.
//!
//! The rows span what the rule generalises over: WHICH FRONT END wrote the
//! objects (either one), the schema and relation names, the column types and the
//! values, and how many rows the relation holds. The clients are the ones the
//! sibling suites drive each surface with — a real `POST` through the router for
//! the Data API and a socket speaking the PostgreSQL protocol for the endpoint —
//! so both halves of every case are the emulator's own wire behaviour, in one
//! process.

use serde_json::{json, Value};

use crate::cluster_engine_endpoint::{
    available_cluster, endpoint_of, postgres_login, PostgresSession, Rows, Transport,
    MASTER_PASSWORD, MASTER_USER,
};
use crate::cluster_lifecycle::Emulator;
use crate::snapshot_data::{query as data_api_query, run_sql};

/// The database every case below runs on: the one the create names, which is the
/// database both front ends address.
const DATABASE: &str = "devdb";

/// One row of the front-end table: the objects one front end builds, and what the
/// OTHER front end must read back out of them.
struct Row {
    /// What the case is.
    case: &'static str,
    /// The cluster the case creates, which is also the identifier the Data API
    /// addresses.
    identifier: &'static str,
    /// Whether the DATA API is the front end that writes; the endpoint's session
    /// reads it back, and the other way round when this is false.
    data_api_writes: bool,
    /// The statements that build the objects, in order.
    built: &'static [&'static str],
    /// The read both front ends make.
    read: &'static str,
    /// The rows that read must answer, as the PostgreSQL wire renders them.
    expected: &'static [&'static [&'static str]],
    /// The same rows as the Data API's `Records` render them.
    records: fn() -> Value,
}

/// The cases: each builds its objects through one front end and reads them back
/// through the other.
///
/// They differ along what the rule generalises over — which front end writes,
/// the schema and relation names, the declared types, the values and the row
/// count — and a case whose relation is in no schema of its own is there too,
/// because an unqualified name is resolved in the same one database.
const ROWS: &[Row] = &[
    Row {
        case: "the Data API builds a schema, a table and a row; the endpoint reads them",
        identifier: "front-ends-data-api",
        data_api_writes: true,
        built: &[
            "CREATE SCHEMA reporting",
            "CREATE TABLE reporting.totals (id INT, v VARCHAR(16))",
            "INSERT INTO reporting.totals (id, v) VALUES (1, 'seed')",
        ],
        read: "SELECT id, v FROM reporting.totals ORDER BY id",
        expected: &[&["1", "seed"]],
        records: || json!([[{"longValue": 1}, {"stringValue": "seed"}]]),
    },
    Row {
        case: "the endpoint builds them; the Data API reads them",
        identifier: "front-ends-endpoint",
        data_api_writes: false,
        built: &[
            "CREATE SCHEMA staging",
            "CREATE TABLE staging.loaded (id INT, v VARCHAR(16)) DISTSTYLE EVEN",
            "INSERT INTO staging.loaded (id, v) VALUES (7, 'wire')",
            "INSERT INTO staging.loaded (id, v) VALUES (8, 'wire')",
        ],
        read: "SELECT id, v FROM staging.loaded ORDER BY id",
        expected: &[&["7", "wire"], &["8", "wire"]],
        records: || {
            json!([
                [{"longValue": 7}, {"stringValue": "wire"}],
                [{"longValue": 8}, {"stringValue": "wire"}]
            ])
        },
    },
    Row {
        case: "a relation of no schema of its own, built over the Data API",
        identifier: "front-ends-default-schema",
        data_api_writes: true,
        built: &[
            "CREATE TABLE ledger (entry BIGINT, note VARCHAR(8))",
            "INSERT INTO ledger (entry, note) VALUES (42, 'kept')",
        ],
        read: "SELECT entry, note FROM ledger ORDER BY entry",
        expected: &[&["42", "kept"]],
        records: || json!([[{"longValue": 42}, {"stringValue": "kept"}]]),
    },
];

/// Create the cluster `identifier`, wait for it to serve, and open an ADMIN
/// session on the endpoint it publishes.
async fn cluster_with_session(
    emulator: &Emulator,
    identifier: &str,
) -> (PostgresSession, String, u16) {
    let described = available_cluster(
        emulator,
        identifier,
        &[("ClusterType", "single-node"), ("DBName", DATABASE)],
    )
    .await;
    let (address, port) = endpoint_of(identifier, &described);
    let session = postgres_login(
        identifier,
        emulator,
        &address,
        port,
        Transport::Plaintext,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("case {identifier}: the admin user must be admitted, got {refusal:?}")
    });
    (session, address, port)
}

/// Run a statement on the endpoint that must be served.
async fn on_the_wire(session: &mut PostgresSession, case: &str, sql: &str) -> Rows {
    session
        .query(sql)
        .await
        .unwrap_or_else(|refusal| panic!("case {case:?}: {sql:?} must be served, got {refusal:?}"))
}

/// The rows a read answered on the endpoint, as plain text.
fn rendered(rows: &Rows) -> Vec<Vec<String>> {
    rows.rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|value| value.clone().unwrap_or_default())
                .collect()
        })
        .collect()
}

/// The rows a case expects, as plain text.
fn expected(row: &Row) -> Vec<Vec<String>> {
    row.expected
        .iter()
        .map(|values| values.iter().map(|value| (*value).to_string()).collect())
        .collect()
}

/// RULE: what one front end of a cluster's database builds, the other reads —
/// whichever of the two wrote it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_front_end_reads_what_the_other_built() {
    let emulator = Emulator::with_data_api();
    for row in ROWS {
        let case = row.case;
        let (mut session, _address, _port) = cluster_with_session(&emulator, row.identifier).await;
        for sql in row.built {
            if row.data_api_writes {
                run_sql(&emulator, case, row.identifier, DATABASE, sql).await;
            } else {
                on_the_wire(&mut session, case, sql).await;
            }
        }

        // The ENDPOINT's read of the one database.
        let read = on_the_wire(&mut session, case, row.read).await;
        assert_eq!(
            rendered(&read),
            expected(row),
            "case {case:?}: expected the endpoint's session to read {:?} for {:?}, got {read:?}",
            expected(row),
            row.read
        );

        // The DATA API's read of the same database, which has to be the same
        // rows: there is one database, so there is one answer.
        let records = data_api_query(&emulator, case, row.identifier, DATABASE, row.read).await;
        assert_eq!(
            records,
            (row.records)(),
            "case {case:?}: expected the Data API to read {} for {:?}, got {records}",
            (row.records)(),
            row.read
        );
    }
}

/// RULE: the transaction a session of one front end opens is the DATABASE's own
/// — so what it has not committed reaches neither front end, a read made
/// meanwhile does not stop it from committing, and what it commits is visible to
/// both.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_transaction_one_front_end_opens_is_the_databases_own() {
    let emulator = Emulator::with_data_api();
    let identifier = "front-ends-transaction";
    let (mut writer, address, port) = cluster_with_session(&emulator, identifier).await;
    let read = "SELECT id FROM tx ORDER BY id";
    for (case, sql) in [
        (
            "the table both front ends read",
            "CREATE TABLE tx (id INT NOT NULL)",
        ),
        ("the committed row", "INSERT INTO tx (id) VALUES (1)"),
    ] {
        run_sql(&emulator, case, identifier, DATABASE, sql).await;
    }
    // A second session of the same endpoint, which reads across the transaction.
    let mut observer = postgres_login(
        identifier,
        &emulator,
        &address,
        port,
        Transport::Plaintext,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| panic!("case {identifier}: a second session, got {refusal:?}"));

    // Each row: the id the transaction writes, how it ends, what both front ends
    // read while it is open, and what they read once it has ended.
    for (case, written, ending, open, ended) in [
        (
            "a transaction that commits",
            2,
            "COMMIT",
            vec!["1"],
            vec!["1", "2"],
        ),
        (
            "a transaction that rolls back",
            3,
            "ROLLBACK",
            vec!["1", "2"],
            vec!["1", "2"],
        ),
    ] {
        let rows = |ids: &[&str]| -> Vec<Vec<String>> {
            ids.iter().map(|id| vec![(*id).to_string()]).collect()
        };
        on_the_wire(&mut writer, case, "BEGIN").await;
        on_the_wire(
            &mut writer,
            case,
            &format!("INSERT INTO tx (id) VALUES ({written})"),
        )
        .await;
        // READS made while the transaction is open, through both front ends:
        // neither sees its uncommitted row, and neither may stop it from
        // committing — a read changes nothing.
        let seen = on_the_wire(&mut observer, case, read).await;
        assert_eq!(
            rendered(&seen),
            rows(&open),
            "case {case:?}: the other session must see only the committed rows {open:?}, got \
             {seen:?}"
        );
        let through_the_api = data_api_query(&emulator, case, identifier, DATABASE, read).await;
        assert_eq!(
            through_the_api.as_array().map(Vec::len),
            Some(open.len()),
            "case {case:?}: the Data API must see only the committed rows {open:?}, got \
             {through_the_api}"
        );

        on_the_wire(&mut writer, case, ending).await;
        for (whose, seen) in [
            (
                "the writer",
                rendered(&on_the_wire(&mut writer, case, read).await),
            ),
            (
                "the other session",
                rendered(&on_the_wire(&mut observer, case, read).await),
            ),
        ] {
            assert_eq!(
                seen,
                rows(&ended),
                "case {case:?}: after {ending} {whose} must read {ended:?}, got {seen:?}"
            );
        }
        let through_the_api = data_api_query(&emulator, case, identifier, DATABASE, read).await;
        assert_eq!(
            through_the_api.as_array().map(Vec::len),
            Some(ended.len()),
            "case {case:?}: after {ending} the Data API must read {ended:?}, got \
             {through_the_api}"
        );
    }
}
const GUARDED_SCHEMA: &str = "guarded_schema";
const GUARDED_TABLE: &str = "guarded";
const GUARDED_GROUP: &str = "readers";

/// Mint a temporary credential for `db_user`, joined to `groups`, and open a
/// session on the endpoint with it.
async fn session_for(
    emulator: &Emulator,
    case: &str,
    identifier: &str,
    address: &str,
    port: u16,
    db_user: &str,
    groups: &[&str],
) -> PostgresSession {
    let mut params: Vec<(String, String)> = vec![
        ("ClusterIdentifier".to_string(), identifier.to_string()),
        ("DbUser".to_string(), db_user.to_string()),
        ("DbName".to_string(), DATABASE.to_string()),
        ("AutoCreate".to_string(), "true".to_string()),
    ];
    for (position, group) in groups.iter().enumerate() {
        params.push((
            format!("DbGroups.DbGroup.{}", position + 1),
            (*group).to_string(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let answer = emulator.call("GetClusterCredentials", &borrowed).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the credential to be issued, got {} with body {}",
        answer.status, answer.body
    );
    let user = answer
        .text("DbUser")
        .unwrap_or_else(|| panic!("case {case:?}: expected a DbUser, got {}", answer.body));
    let password = answer
        .text("DbPassword")
        .unwrap_or_else(|| panic!("case {case:?}: expected a DbPassword, got {}", answer.body));
    postgres_login(
        case,
        emulator,
        address,
        port,
        Transport::Plaintext,
        &user,
        &password,
        Some(DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("case {case:?}: the minted credential must be admitted, got {refusal:?}")
    })
}

/// RULE: the groups and the grants a session's privileges are decided against
/// are the ONE database's — so a `CREATE GROUP` and a `GRANT` submitted through
/// the Data API are what a session opened on the cluster's endpoint holds, a
/// credential scoped to no group is refused, and a membership added through the
/// Data API lets the refused session through.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_grants_one_front_end_makes_decide_what_the_other_may_read() {
    let emulator = Emulator::with_data_api();
    let identifier = "front-ends-privileges";
    let (_admin, address, port) = cluster_with_session(&emulator, identifier).await;
    // Everything the database holds is built through the DATA API, exactly as a
    // client bootstraps a warehouse: the group, the schema, the table, the row
    // and the two grants that let the group read it.
    for (case, sql) in [
        ("the group", format!("CREATE GROUP {GUARDED_GROUP}")),
        ("the schema", format!("CREATE SCHEMA {GUARDED_SCHEMA}")),
        (
            "the table",
            format!("CREATE TABLE {GUARDED_SCHEMA}.{GUARDED_TABLE} (id INT, v VARCHAR(16))"),
        ),
        (
            "the row",
            format!("INSERT INTO {GUARDED_SCHEMA}.{GUARDED_TABLE} (id, v) VALUES (1, 'seed')"),
        ),
        (
            "usage on the schema",
            format!("GRANT USAGE ON SCHEMA {GUARDED_SCHEMA} TO GROUP {GUARDED_GROUP}"),
        ),
        (
            "select on its relation",
            format!(
                "GRANT SELECT ON {GUARDED_SCHEMA}.{GUARDED_TABLE} TO GROUP {GUARDED_GROUP}"
            ),
        ),
    ] {
        run_sql(&emulator, case, identifier, DATABASE, &sql).await;
    }

    let read = format!("SELECT id, v FROM {GUARDED_SCHEMA}.{GUARDED_TABLE} ORDER BY id");

    // A credential scoped to the group reads the row the Data API seeded.
    let mut joined = session_for(
        &emulator,
        "in the group",
        identifier,
        &address,
        port,
        "in_group_user",
        &[GUARDED_GROUP],
    )
    .await;
    let answered = on_the_wire(&mut joined, "in the group", &read).await;
    assert_eq!(
        rendered(&answered),
        vec![vec!["1".to_string(), "seed".to_string()]],
        "case \"in the group\": expected the seeded row, got {answered:?}"
    );

    // A credential scoped to NO group holds nothing on that schema, and the
    // warehouse refuses it under its own condition code and sentence.
    let out_user = "out_group_user";
    let mut outside = session_for(
        &emulator,
        "outside the group",
        identifier,
        &address,
        port,
        out_user,
        &[],
    )
    .await;
    let refusal = outside
        .query(&read)
        .await
        .expect_err("a session holding no privilege on the schema must be refused");
    assert_eq!(
        (refusal.code.as_str(), refusal.message.as_str()),
        ("42501", &format!("permission denied for schema {GUARDED_SCHEMA}")[..]),
        "case \"outside the group\": expected the warehouse's insufficient-privilege refusal, \
         got {refusal:?}"
    );

    // The user the credential auto-created is a user of the ONE database, so the
    // catalogue of users reports it through the Data API.
    let users = data_api_query(
        &emulator,
        "the created user",
        identifier,
        DATABASE,
        &format!("SELECT usename FROM pg_user WHERE usename = '{out_user}'"),
    )
    .await;
    assert_eq!(
        users,
        json!([[{"stringValue": out_user}]]),
        "case \"the created user\": expected the catalogue of users to report the user \
         AutoCreate made, got {users}"
    );

    // A membership added through the Data API lets that same session through:
    // both front ends read one catalogue of principals.
    run_sql(
        &emulator,
        "the membership",
        identifier,
        DATABASE,
        &format!("ALTER GROUP {GUARDED_GROUP} ADD USER \"{out_user}\""),
    )
    .await;
    let restored = on_the_wire(&mut outside, "after the membership", &read).await;
    assert_eq!(
        rendered(&restored),
        vec![vec!["1".to_string(), "seed".to_string()]],
        "case \"after the membership\": expected the session to read the row once its user \
         joined the group, got {restored:?}"
    );
}
