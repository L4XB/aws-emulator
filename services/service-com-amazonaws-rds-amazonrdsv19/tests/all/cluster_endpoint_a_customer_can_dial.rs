// SPDX-License-Identifier: CC0-1.0

//! Can a CUSTOMER of this emulator — a client that has nothing but the control plane's own
//! answer — open a database session on the endpoint a DB cluster publishes?
//!
//! The rule under test: an endpoint member a control plane publishes in front of a data plane
//! this emulator ANSWERS is the ADDRESS that plane is answered at — an own host of this
//! emulator's, the interface the core bound the resource's listeners on — and never a DNS name
//! announced beneath a zone. `DBCluster$Endpoint` is "the connection endpoint for the primary
//! instance of the DB cluster" and `DBCluster$Port` "the port that the database engine is
//! listening on" (`smithy_query(query="shape",shape="DBCluster")`): a client resolves the member,
//! dials it with that port and speaks the engine's own protocol, so a value it cannot resolve to
//! this process is no endpoint at all, however well formed the name is. A cluster this emulator
//! answers NO plane for keeps the two names AWS publishes for it, under the endpoint domain of
//! the control plane that owns its engine, there being no plane of this emulator's to lead a
//! client to.
//!
//! WHY it matters: everything a cluster is for is reached through that one pair — the Amazon S3
//! import of either engine among it — and a consumer that is handed a host it cannot resolve
//! never reaches the engine at all, while the control plane keeps answering 200.
//!
//! What this suite adds beside its siblings: every assertion here is made from the ANSWER ALONE.
//! Nothing is read out of this service's store and no in-process register is consulted, which is
//! the position a client outside this process is in: the published pair is dialled over a real
//! TCP connection the moment the cluster reports `available`, and a row is round-tripped on it.
//!
//! The rows span what the rule generalises over: both engine wires this emulator speaks (the
//! MySQL client/server protocol and the PostgreSQL frontend/backend protocol), both cluster
//! types (an Aurora cluster — including a Serverless v2 one with no member instance at all — and
//! a Multi-AZ DB cluster of a community engine), the MEMBERSHIP a cluster has (none, one member),
//! the identifier SHAPES a request can name (the shortest `DBClusterIdentifier` admits, and one
//! written in another case, which is "stored as a lowercase string"), and — as the contrast row —
//! an engine this emulator answers no plane for at the host these requests reach it on.

use crate::db_clusters::{assert_endpoint_name_pair, assert_served_address_pair, the_cluster};
use crate::db_instance_engine_endpoint::{
    wire_login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The instance class a member of an Aurora cluster is created with here.
const AURORA_MEMBER_CLASS: &str = "db.r5.large";

/// The settings a Multi-AZ DB cluster is required to be created with, with an `Iops` inside the
/// documented ratio of the allocated storage.
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "400"),
    ("DBClusterInstanceClass", "db.m5d.large"),
    ("Iops", "3000"),
    ("StorageType", "gp3"),
];

/// One cluster of the table.
struct Row {
    case: &'static str,
    /// The `DBClusterIdentifier` the create names.
    identifier: &'static str,
    /// What the service stores and reports it as: "this parameter is stored as a lowercase
    /// string".
    stored: &'static str,
    engine: &'static str,
    /// The wire a session is opened on, for a row whose engine this emulator serves one for.
    /// `None` for the contrast row, which has no plane of this emulator's at all.
    wire: Option<Wire>,
    /// The endpoint domain the two MINTED names of the contrast row sit under: the domain the
    /// control plane that owns its engine publishes its endpoints in. `None` for a row whose
    /// plane this emulator answers, which publishes that plane's address.
    unserved_domain: Option<&'static str>,
    /// How many member DB instances the row creates in the cluster.
    members: usize,
    /// What the create sends beyond the identity, the engine, the database and the master user.
    extra: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        // The shape an endpoint has to be published for whatever happens: an Aurora Serverless
        // v2 cluster with no DB instance in it at all, so there is no member to read an address
        // off.
        case: "an Aurora PostgreSQL Serverless v2 cluster with no member instance at all",
        identifier: "emu-ceacd-aurora-pg",
        stored: "emu-ceacd-aurora-pg",
        engine: "aurora-postgresql",
        wire: Some(Wire::Postgres),
        unserved_domain: None,
        members: 0,
        extra: &[
            ("ServerlessV2ScalingConfiguration.MinCapacity", "0.5"),
            ("ServerlessV2ScalingConfiguration.MaxCapacity", "1.0"),
        ],
    },
    Row {
        // The other wire, with a member instance in the cluster: the published pair is the
        // CLUSTER's either way.
        case: "an Aurora MySQL cluster with one member instance, on the other wire",
        identifier: "emu-ceacd-aurora-mysql",
        stored: "emu-ceacd-aurora-mysql",
        engine: "aurora-mysql",
        wire: Some(Wire::MySql),
        unserved_domain: None,
        members: 1,
        extra: &[],
    },
    Row {
        case: "a Multi-AZ DB cluster of a community engine, the other cluster type",
        identifier: "emu-ceacd-multiaz",
        stored: "emu-ceacd-multiaz",
        engine: "postgres",
        wire: Some(Wire::Postgres),
        unserved_domain: None,
        members: 0,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        // One bound of `DBClusterIdentifier` (1..63 characters): the shortest a request can
        // name, which leaves a published value nothing to lean on.
        case: "the shortest identifier a request can name",
        identifier: "k",
        stored: "k",
        engine: "aurora-mysql",
        wire: Some(Wire::MySql),
        unserved_domain: None,
        members: 0,
        extra: &[],
    },
    Row {
        // An identifier written in ANOTHER CASE, which is stored lowercased — and reaching the
        // cluster is no different for it.
        case: "an identifier written in another case",
        identifier: "EMU-CEACD-Mixed-Case",
        stored: "emu-ceacd-mixed-case",
        engine: "aurora-postgresql",
        wire: Some(Wire::Postgres),
        unserved_domain: None,
        members: 0,
        extra: &[],
    },
    Row {
        // The contrast row: an Amazon Neptune cluster's data plane is its graph API, served at
        // the address THIS emulator is reached at — and these requests are addressed to this
        // service's own AWS host, which is no address of this process's, so the cluster has no
        // local plane to lead a client to and keeps the names AWS publishes for it.
        case: "a cluster of an engine this emulator answers no plane for",
        identifier: "emu-ceacd-neptune",
        stored: "emu-ceacd-neptune",
        engine: "neptune",
        wire: None,
        unserved_domain: Some("neptune.amazonaws.com"),
        members: 0,
        extra: &[],
    },
];

/// Create the row's cluster and its members, answering the envelope the create published.
async fn create_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
    ];
    // Amazon Neptune documents `MasterUserPassword` as "Not supported by Neptune", so the row of
    // that engine names no master user.
    if row.engine != "neptune" {
        request.extend([
            ("DatabaseName", DATABASE.to_string()),
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ]);
    }
    request.extend(
        row.extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    let created = the_cluster(
        row.case,
        &expect_ok(row.case, call(router, "CreateDBCluster", &request).await),
    );
    for member in 0..row.members {
        expect_ok(
            row.case,
            call(
                router,
                "CreateDBInstance",
                &[
                    ("DBInstanceIdentifier", format!("{}-m{member}", row.stored)),
                    ("DBClusterIdentifier", row.identifier.to_string()),
                    ("Engine", row.engine.to_string()),
                    ("DBInstanceClass", AURORA_MEMBER_CLASS.to_string()),
                ],
            )
            .await,
        );
    }
    created
}

/// Poll the cluster until it reports `available`, which is the state a client dials it in.
///
/// The CONDITION is waited for rather than a span: the loop is the one this test target shares,
/// whose deadline is generous beside the span a transition this service owes becomes due after.
async fn available_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let params = [("DBClusterIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        "the cluster",
        || call(router, "DescribeDBClusters", &params),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    the_cluster(case, &body)
}

/// The three values a client builds its connection coordinates out of, read off one envelope.
fn published(case: &str, cluster: &str) -> (String, String, u16) {
    let writer = text(cluster, "Endpoint");
    let reader = text(cluster, "ReaderEndpoint");
    let reported = text(cluster, "Port");
    let port: u16 = reported.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: expected the port the engine is listening on, got {reported:?}")
    });
    assert!(
        port != 0,
        "case {case:?}: expected a port a client can dial, got {port}"
    );
    (writer, reader, port)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_published_cluster_endpoint_is_an_own_host_a_customer_dials() {
    let router = emulator();
    for row in ROWS {
        let created = create_cluster(&router, row).await;
        let from_create = published(row.case, &created);
        let settled = available_cluster(&router, row.case, row.identifier).await;
        let from_describe = published(row.case, &settled);
        assert_eq!(
            from_create, from_describe,
            "case {:?}: the coordinates the create published must be the ones the read reports",
            row.case
        );
        let (writer, reader, port) = from_describe;

        // The contrast row: no plane of this emulator's, so the names AWS publishes are what it
        // keeps.
        if let Some(domain) = row.unserved_domain {
            assert_endpoint_name_pair(row.case, row.stored, REGION, domain, &writer, &reader);
            continue;
        }

        // A plane this emulator answers: both members are the ADDRESS it answers that plane at,
        // which is what a client resolves and dials.
        assert_served_address_pair(row.case, &writer, &reader);
        // Nothing of the identifier is read into the published value: a client is handed the
        // address, not a name derived from what it called the cluster.
        assert!(
            !writer.contains(row.stored),
            "case {:?}: expected the address the cluster's plane is answered at, got {writer:?}",
            row.case
        );

        // And the pair really is dialable by a client that has only this answer: a plain TCP
        // connection to the published host and port, the engine's own handshake on it, and a row
        // written and read back. A published host nothing answers on could not pass this.
        let wire = row.wire.expect("a served row names the wire its engine speaks");
        let table = format!("customer_{}", row.stored.replace('-', "_"));
        let mut session = wire_login(row.case, wire, &writer, port, DATABASE).await;
        session
            .run(
                row.case,
                &format!("CREATE TABLE {table} (id integer PRIMARY KEY, note varchar(64))"),
            )
            .await;
        session
            .run(
                row.case,
                &format!("INSERT INTO {table} (id, note) VALUES (1, 'dialled the published pair')"),
            )
            .await;
        let read = session
            .run(row.case, &format!("SELECT note FROM {table} WHERE id = 1"))
            .await;
        assert_eq!(
            read.only(),
            Some("dialled the published pair"),
            "case {:?}: expected the row the session wrote, got {read:?}",
            row.case
        );
    }
}
