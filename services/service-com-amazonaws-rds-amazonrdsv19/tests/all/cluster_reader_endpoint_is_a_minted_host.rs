// SPDX-License-Identifier: CC0-1.0

//! The two HOST NAMES a DB cluster mints for its own endpoints, and WHICH PATH each of them
//! reaches.
//!
//! The rule under test: a DB cluster publishes each of its two endpoints as a DNS HOST NAME it
//! MINTS from its own `DBClusterIdentifier` — `<identifier>.cluster-<label>` for the write path
//! (`DBCluster$Endpoint`, "the connection endpoint for the primary instance of the DB cluster")
//! and `<identifier>.cluster-ro-<label>` for the read path (`DBCluster$ReaderEndpoint`, which
//! "load-balances connections across the Aurora Replicas that are available in a DB cluster")
//! — over ONE server-assigned label and ONE shared DNS suffix, with the connection port
//! reported only in the Integer `DBCluster$Port` ("the port that the database engine is
//! listening on") and the zone only in `DBCluster$HostedZoneId`
//! (`smithy_query(query="shape",shape="DBCluster")`). So neither member ever carries a
//! `:<port>`, the writer is never the `cluster-ro-` name, and both names are minted by the
//! CLUSTER — they exist whatever its membership is, a cluster with no Aurora Replica at all
//! included, there being no member instance to read a name off.
//!
//! The names are also what tells the two PATHS apart, so each has to reach the path it stands
//! for: the last test opens a session on each published pair through the register an in-process
//! client of this emulator dials through, and the reader's pair is answered by the read-only
//! plane — it reports itself read-only and refuses a write the writer's pair takes — while both
//! read the same rows, over the one cluster volume.
//!
//! The rows span what the rule generalises over: the MEMBERSHIP the cluster has (no DB instance
//! at all — the Aurora Serverless v2 cluster nobody created an instance in — one member, and a
//! writer beside a replica), the engines and so the wires (Aurora PostgreSQL, Aurora MySQL) and
//! the other cluster type (a Multi-AZ DB cluster of a community engine), and the identifier
//! SHAPES a request can name (the shortest `DBClusterIdentifier` admits, one of the published
//! maximum length written in another case — "stored as a lowercase string", so the names follow
//! the STORED spelling — and a hyphenated one). Every row is read through each operation that
//! answers with a cluster envelope: the create, the describe, and `DescribeDBClusterEndpoints`,
//! which publishes the same two names under their own entries.

use std::sync::Arc;

use crate::db_clusters::the_cluster;
use crate::db_instance_engine_endpoint::{
    postgres_login_on, Transport, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator, emulator_with_engine, expect_ok, subtrees, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The instance class a member of an Aurora cluster is created with here.
const AURORA_MEMBER_CLASS: &str = "db.r5.large";

/// The four settings a Multi-AZ DB cluster is required to be created with, with an `Iops`
/// inside the documented ratio of the allocated storage.
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "400"),
    ("DBClusterInstanceClass", "db.m5d.large"),
    ("Iops", "3000"),
    ("StorageType", "gp3"),
];

/// The label a cluster's WRITER endpoint carries in front of its server-assigned one, and the
/// label its READER endpoint carries in that same position: the published forms of the two names
/// AWS mints for a cluster (Amazon Aurora User Guide, "Amazon Aurora connection management").
const WRITER_LABEL: &str = ".cluster-";
const READER_LABEL: &str = ".cluster-ro-";

/// One cluster of the table.
struct Row {
    case: &'static str,
    /// The `DBClusterIdentifier` the create names.
    identifier: &'static str,
    /// What the service stores and reports it as — "this parameter is stored as a lowercase
    /// string" — which is the spelling the two names are minted from.
    stored: &'static str,
    engine: &'static str,
    /// How many DB instances the row creates in the cluster.
    members: usize,
    /// Whether `DescribeDBClusterEndpoints`, which "only applies to Aurora DB clusters", reports
    /// this row's cluster.
    aurora: bool,
    /// What the create sends beyond the identity, the engine, the database and the master user.
    extra: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        // The shape the reader endpoint has to exist for: no DB instance in the cluster at all,
        // so `DBClusterMembers` is empty and no member could be read for a name.
        case: "an Aurora PostgreSQL Serverless v2 cluster with no member instance at all",
        identifier: "emu-crm-zero-members",
        stored: "emu-crm-zero-members",
        engine: "aurora-postgresql",
        members: 0,
        aurora: true,
        extra: &[
            ("ServerlessV2ScalingConfiguration.MinCapacity", "0.5"),
            ("ServerlessV2ScalingConfiguration.MaxCapacity", "1.0"),
        ],
    },
    Row {
        case: "an Aurora MySQL cluster with one member, on the other wire",
        identifier: "emu-crm-one-member",
        stored: "emu-crm-one-member",
        engine: "aurora-mysql",
        members: 1,
        aurora: true,
        extra: &[],
    },
    Row {
        case: "an Aurora PostgreSQL cluster with a writer beside a replica",
        identifier: "emu-crm-two-members",
        stored: "emu-crm-two-members",
        engine: "aurora-postgresql",
        members: 2,
        aurora: true,
        extra: &[],
    },
    Row {
        case: "a Multi-AZ DB cluster of a community engine, the other cluster type",
        identifier: "emu-crm-multiaz",
        stored: "emu-crm-multiaz",
        engine: "postgres",
        members: 0,
        aurora: false,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        // The shortest identifier a request can name (`DBClusterIdentifier` is 1..63
        // characters), which leaves the two labels nothing to lean on.
        case: "the shortest identifier a request can name",
        identifier: "c",
        stored: "c",
        engine: "aurora-postgresql",
        members: 0,
        aurora: true,
        extra: &[],
    },
    Row {
        // The other bound: 63 characters, hyphenated, and written in another case — so the
        // names follow the spelling the service STORED.
        case: "an identifier of the published maximum length, written in another case",
        identifier: "EMU-CRM-Aurora-Cluster-With-A-Very-Long-Identifier-000000000002",
        stored: "emu-crm-aurora-cluster-with-a-very-long-identifier-000000000002",
        engine: "aurora-postgresql",
        members: 0,
        aurora: true,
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
        ("DatabaseName", DATABASE.to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
    ];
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
                    (
                        "DBInstanceIdentifier",
                        format!("{}-m{member}", row.stored),
                    ),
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

/// Poll the cluster until it reports `available`, which is the state the issue's own flow reads
/// its connection coordinates in.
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

/// The server-assigned LABEL and the SUFFIX the name `published` carries behind `label`, after
/// asserting the whole form: the stored identifier, the role label, one label of the cluster's
/// own, and the region and suffix the pair shares — and no port anywhere in it.
fn minted_tail(case: &str, member: &str, stored: &str, label: &str, published: &str) -> String {
    let head = format!("{stored}{label}");
    let tail = published.strip_prefix(head.as_str()).unwrap_or_else(|| {
        panic!("case {case:?}: expected a <{member}> of the form {head}<label>.<suffix>, got {published:?}")
    });
    let (server_label, suffix) = tail.split_once('.').unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a server-assigned label and a DNS suffix behind {head:?} in \
             <{member}>, got {published:?}"
        )
    });
    assert!(
        !server_label.is_empty(),
        "case {case:?}: expected ONE server-assigned label in <{member}>, got {published:?}"
    );
    assert!(
        suffix.starts_with(&format!("{REGION}.")) && suffix.len() > REGION.len() + 1,
        "case {case:?}: expected the Region and a non-empty DNS suffix behind the label in \
         <{member}>, got {published:?}"
    );
    assert!(
        !published.contains(':'),
        "case {case:?}: an endpoint member carries no port of its own — the cluster's one <Port> \
         carries it — got {published:?}"
    );
    tail.to_string()
}

/// Assert the whole rule on ONE cluster envelope, answering with the pair and the port it
/// published.
fn assert_the_minted_pair(case: &str, row: &Row, which: &str, cluster: &str) -> (String, String, String) {
    let case = format!("{case} ({which})");
    let writer = text(cluster, "Endpoint");
    let reader = text(cluster, "ReaderEndpoint");
    let port = text(cluster, "Port");

    // The READ path's name: the identifier, the `cluster-ro-` label, one label of the cluster's
    // own and the suffix the pair shares.
    let reader_tail = minted_tail(&case, "ReaderEndpoint", row.stored, READER_LABEL, &reader);
    // The WRITE path's: the same, under its own label — and never the reader's, which is the one
    // thing in the answer that tells a read path from a write path.
    let writer_tail = minted_tail(&case, "Endpoint", row.stored, WRITER_LABEL, &writer);
    assert!(
        !writer.contains(READER_LABEL),
        "case {case:?}: the writer endpoint is never the read path's name, got {writer:?}"
    );
    assert_ne!(
        writer, reader,
        "case {case:?}: the two endpoints of a cluster are distinct names, got {writer:?} for both"
    );
    // ONE server-assigned label and ONE suffix behind the role labels, so the role label is all
    // that differs.
    assert_eq!(
        writer_tail, reader_tail,
        "case {case:?}: both names carry the cluster's own label and one shared suffix, got \
         {writer:?} and {reader:?}"
    );

    // The port is the pair's, reported as an Integer of its own, and the zone is reported beside
    // the names rather than glued into either.
    assert!(
        port.parse::<u16>().is_ok_and(|port| port != 0),
        "case {case:?}: expected the port the cluster's engine is listening on, got {port:?}"
    );
    let zone = text(cluster, "HostedZoneId");
    assert!(
        zone.starts_with('Z') && zone.len() > 1,
        "case {case:?}: expected the hosted zone the cluster's endpoints live in, got {zone:?}"
    );
    (writer, reader, port)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_cluster_publishes_a_minted_name_for_each_of_its_two_paths() {
    let router = emulator();
    for row in ROWS {
        let created = create_cluster(&router, row).await;
        let from_create = assert_the_minted_pair(row.case, row, "CreateDBCluster", &created);

        let settled = available_cluster(&router, row.case, row.identifier).await;
        let from_describe = assert_the_minted_pair(row.case, row, "DescribeDBClusters", &settled);
        assert_eq!(
            from_create, from_describe,
            "case {:?}: the pair the create published must be the one the describe reports",
            row.case
        );

        // The membership the row stood up, which the rule holds ACROSS: the names are the
        // CLUSTER's, so neither is read off a member instance.
        let members = subtrees(&settled, "DBClusterMember").len();
        assert_eq!(
            members, row.members,
            "case {:?}: expected the {} member(s) the row created in the cluster, got {members}",
            row.case, row.members
        );
        if row.members == 0 {
            assert!(
                crate::db_instances::texts(&settled, "ReadReplicaIdentifier").is_empty(),
                "case {:?}: a cluster with no member has no read replica either, got {settled}",
                row.case
            );
        }

        // And the endpoint REPORT publishes the same two names under their own entries, for the
        // cluster class it "only applies to".
        if !row.aurora {
            continue;
        }
        let reported = expect_ok(
            row.case,
            call(
                &router,
                "DescribeDBClusterEndpoints",
                &[("DBClusterIdentifier", row.identifier)],
            )
            .await,
        );
        for (endpoint_type, expected) in
            [("WRITER", &from_describe.0), ("READER", &from_describe.1)]
        {
            let found: Vec<String> = subtrees(&reported, "DBClusterEndpointList")
                .into_iter()
                .filter(|entry| text(entry, "EndpointType") == endpoint_type)
                .map(|entry| text(&entry, "Endpoint"))
                .collect();
            assert_eq!(
                found,
                vec![expected.clone()],
                "case {:?}: expected the {endpoint_type} entry to publish {expected:?} in \
                 {reported}",
                row.case
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_published_name_reaches_the_path_it_stands_for() {
    let (router, engine) = emulator_with_engine();
    // The row the issue's own flow creates: an Aurora PostgreSQL Serverless v2 cluster with no
    // member instance at all, so both names exist with nothing to read them off.
    let row = &ROWS[0];
    let identifier = row.identifier;
    create_cluster(&router, row).await;
    let settled = available_cluster(&router, row.case, identifier).await;
    let (writer, reader, published_port) =
        assert_the_minted_pair(row.case, row, "DescribeDBClusters", &settled);
    let port: u16 = published_port.parse().unwrap_or_else(|_| {
        panic!(
            "case {:?}: expected the port a client composes the address with, got \
             {published_port:?}",
            row.case
        )
    });

    // What a client does with a published name: compose it with the one `Port` and open a
    // session. Both pairs are opened through the register of the planes this emulator serves in
    // process, which resolves the address exactly as the control plane published it.
    let mut writes = session_on(&engine, row.case, "the writer's name", &writer, port).await;
    for statement in [
        "CREATE TABLE ledger (id integer PRIMARY KEY, note text)",
        "INSERT INTO ledger (id, note) VALUES (1, 'written through the writer name')",
    ] {
        writes.query(statement).await.unwrap_or_else(|refusal| {
            panic!(
                "case {:?}: {statement:?} must run on the write path, got {refusal:?}",
                row.case
            )
        });
    }

    let mut reads = session_on(&engine, row.case, "the reader's name", &reader, port).await;
    // The read path reports itself read-only — PostgreSQL's `transaction_read_only`, which a
    // session on a standby is in and cannot leave — and refuses the write the writer took.
    let reported = reads
        .query("SHOW transaction_read_only")
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {:?}: the read path must answer its own read-only setting, got {refusal:?}",
                row.case
            )
        });
    assert_eq!(
        reported.only(),
        Some("on"),
        "case {:?}: expected the session on the reader's name to be read-only, got {reported:?}",
        row.case
    );
    let refused = reads
        .query("INSERT INTO ledger (id, note) VALUES (2, 'written through the reader name')")
        .await
        .expect_err("a write on the read path is refused");
    assert!(
        !refused.message.is_empty() && !refused.code.is_empty(),
        "case {:?}: expected the engine's own refusal of a write on the read path, got \
         {refused:?}",
        row.case
    );
    // And what it SERVES is the writer's committed rows: one cluster volume behind both names.
    let read = reads
        .query("SELECT note FROM ledger WHERE id = 1")
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {:?}: the read path must serve the writer's rows, got {refusal:?}",
                row.case
            )
        });
    assert_eq!(
        read.only(),
        Some("written through the writer name"),
        "case {:?}: expected the row the write path committed, got {read:?}",
        row.case
    );
    // The row the read path refused is not there either, so the refusal was a refusal.
    let count = reads
        .query("SELECT count(*) FROM ledger")
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {:?}: the read path must serve a count of the rows, got {refusal:?}",
                row.case
            )
        });
    assert_eq!(
        count.only(),
        Some("1"),
        "case {:?}: expected the refused write to have left the one committed row, got {count:?}",
        row.case
    );
}

/// Open a PostgreSQL session on the pair `name`:`port` as an IN-PROCESS client of this emulator
/// does: through the register of the planes this process has opened
/// (`service_common::dialable_data_planes`), which is where the names the control plane
/// published are recorded — so WHICH plane answers is decided by the name, exactly as it is for
/// a client that resolves it.
async fn session_on(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    which: &str,
    name: &str,
    port: u16,
) -> crate::db_instance_engine_endpoint::PostgresSession {
    let planes = service_common::dialable_data_planes::DialablePlanes::of(&**engine)
        .expect("the engine vends the records of the planes it has opened");
    let dialed = planes.dialable(name, port).unwrap_or_else(|| {
        panic!("case {case:?}: {which} {name}:{port} must resolve to a plane this emulator serves")
    });
    assert_eq!(
        dialed.served_by, "rds",
        "case {case:?}: {which} {name}:{port} must be answered by this service, got {:?}",
        dialed.served_by
    );
    let conn = dialed
        .plane
        .dial(None)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: {which} must accept a connection: {error}"));
    postgres_login_on(
        Box::new(conn),
        // The in-band TLS upgrade this wire negotiates on the connection it was handed, which
        // an RDS for PostgreSQL endpoint of a current version requires.
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("case {case:?}: the master user must be admitted on {which}, got {refusal:?}")
    })
}
