// SPDX-License-Identifier: CC0-1.0

//! The PORT every endpoint of a cache cluster or a replication group publishes, and that the
//! pair it publishes is one a connection to that cache is accepted at.
//!
//! RULE: every `Endpoint` ElastiCache publishes for a cache cluster or a replication group —
//! `CacheNode$Endpoint`, a shard's `PrimaryEndpoint` and `ReaderEndpoint`, each
//! `NodeGroupMember$ReadEndpoint` and a group's `ConfigurationEndpoint` — carries the port that
//! cache's ENGINE accepts connections on: the `Port` the create configured ("the port number on
//! which each of the cache nodes accepts connections" / "the port number on which each member of
//! the replication group accepts connections"), or the engine's own default where the create
//! named none, reported identically on every endpoint of that cache because it is one property of
//! the cache. `Endpoint$Port` is "the port number that the cache engine is listening on", so a
//! client reading a cache back is handed the setting it configured and not a figure of the
//! process serving it. What tells the endpoints of one account apart is then the ADDRESS each
//! carries, one per node, and the pair a client dials is served that node's own engine out of that
//! cache's own keyspace.
//!
//! The rows span what the rule generalises over: whether the create NAMED a `Port` and whether
//! that port is the engine's own default or one of the client's choosing, which ENGINE the cache
//! runs (both spellings of the engine this emulator serves a RESP wire for), which kind of record
//! publishes the endpoint (a cache cluster's node endpoint, a replication group member's node
//! endpoint and the group's own primary and reader endpoints), and whether the cache was PLACED in
//! a VPC of the account (a cache subnet group over the account's own subnets, guarded by a
//! security group Amazon EC2 minted) or in no VPC at all. The recorded case — a replication group
//! created with `Port=6379`, read back through `DescribeReplicationGroups` and
//! `DescribeCacheClusters` — is one row of it.
//!
//! The second test is the other half of the rule: the published port carries nothing of the RUN
//! serving the cache — two boots of the emulator, each binding its own sockets, publish the same
//! configured port for the same cache.
//!
//! Every session here is opened at the EXACT pair the control plane published, through the
//! register of the planes this emulator serves ([`crate::cache_data_plane::open_in_vpc`], which
//! asserts that the published authority is the one this cache's own plane is held under) — the way
//! the code this emulator runs inside the cache's VPC, the vantage point an ElastiCache cache
//! endpoint is reachable from, opens one. Nothing reaches into the service's state, and nothing
//! waits a fixed time for a status.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, endpoint_of, node_endpoint, open_in_vpc, Resp, Session};
use crate::harness::{
    every_pending_change_due_in, params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed rows of this suite sit in.
const SUBNET_GROUP: &str = "configured-port-subnets";

/// Whether a row creates a replication group or a standalone cache cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Cluster,
    Group,
}

/// One row: the cache to stand up, and what it has to publish.
struct Row {
    case: &'static str,
    kind: Kind,
    /// The `CacheClusterId` / `ReplicationGroupId` it is created with.
    id: &'static str,
    /// The engine it runs, which decides the port its clients reach it on when the create names
    /// none.
    engine: &'static str,
    /// The `Port` the create names — the port the cache's ENGINE accepts connections on — or
    /// `None` for a create that names none and takes the engine's own.
    port: Option<i32>,
    /// What the create sends beside the identity, the node type, the engine and the placement.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// How many member nodes the cache runs.
    nodes: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single-node redis cluster in the account's VPC on the engine's own port",
        kind: Kind::Cluster,
        id: "configured-port-cluster",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1"), ("TransitEncryptionEnabled", "false")],
        placed: true,
        nodes: 1,
    },
    Row {
        case: "a redis cluster in the account's VPC on a port the client chose",
        kind: Kind::Cluster,
        id: "configured-port-own-port",
        engine: "redis",
        port: Some(6380),
        extra: &[("NumCacheNodes", "1")],
        placed: true,
        nodes: 1,
    },
    Row {
        case: "a valkey cluster in the account's VPC naming no port",
        kind: Kind::Cluster,
        id: "configured-port-valkey",
        engine: "valkey",
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: true,
        nodes: 1,
    },
    Row {
        case: "a redis cluster in no VPC of the account",
        kind: Kind::Cluster,
        id: "configured-port-vpc-less",
        engine: "redis",
        port: Some(6379),
        extra: &[("NumCacheNodes", "1")],
        placed: false,
        nodes: 1,
    },
    Row {
        case: "a replication group with a replica, in the account's VPC",
        kind: Kind::Group,
        id: "configured-port-group",
        engine: "redis",
        port: None,
        extra: &[("NumCacheClusters", "2")],
        placed: true,
        nodes: 2,
    },
    Row {
        case: "a replication group created with a port of the client's choosing",
        kind: Kind::Group,
        id: "configured-port-group-own",
        engine: "redis",
        port: Some(6381),
        extra: &[("NumCacheClusters", "2")],
        placed: false,
        nodes: 2,
    },
];

/// The port the cache of `row` accepts its clients' connections on: the `Port` the create named,
/// or the engine's own default where it named none — the service's own figure, so the rule a
/// client writes on the security group guarding the cache names the port the cache really answers
/// on, and so does every endpoint the cache publishes.
fn engine_port(row: &Row) -> i32 {
    row.port.unwrap_or_else(|| state::default_port(row.engine))
}

/// Open a RESP session at the endpoint the control plane published, through the register of the
/// planes this emulator serves — the client the code this emulator runs inside the cache's VPC
/// has, and the one vantage point a cache endpoint is reachable from.
///
/// The dial is held to exactly what that client requires: the EXACT published authority must be
/// the one this cache's own plane is held under, so an endpoint carrying a pair nothing answers at
/// fails there, naming the address and the port it published. `what` says WHICH endpoint was
/// dialled, so such a failure names it.
async fn dial(emulator: &Emulator, case: &str, what: &str, address: &str, port: &str) -> Session {
    open_in_vpc(emulator, &format!("{case:?}: {what}"), address, port).await
}

/// Create the cache of `row`, make the transition the clock owes it due, and read it back until
/// it reports itself `available` — which is the moment a client takes its endpoint and dials it.
async fn available_cache(emulator: &Emulator, row: &Row, security_group: &str) -> Reply {
    let (create, read, request, status_path) = match row.kind {
        Kind::Cluster => (
            "CreateCacheCluster",
            "DescribeCacheClusters",
            params(&[("CacheClusterId", row.id), ("ShowCacheNodeInfo", "true")]),
            "CacheCluster/CacheClusterStatus",
        ),
        Kind::Group => (
            "CreateReplicationGroup",
            "DescribeReplicationGroups",
            params(&[("ReplicationGroupId", row.id)]),
            "ReplicationGroup/Status",
        ),
    };
    let mut pairs = match row.kind {
        Kind::Cluster => params(&[("CacheClusterId", row.id)]),
        Kind::Group => params(&[
            ("ReplicationGroupId", row.id),
            ("ReplicationGroupDescription", "a cache of this suite"),
        ]),
    };
    pairs.extend(params(&[
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", row.engine),
    ]));
    if let Some(port) = row.port {
        pairs.extend(params(&[("Port", &port.to_string())]));
    }
    pairs.extend(params(row.extra));
    if row.placed {
        pairs.extend(params(&[
            ("CacheSubnetGroupName", SUBNET_GROUP),
            ("SecurityGroupIds.SecurityGroupId.1", security_group),
        ]));
    }
    let created = emulator.call(create, &pairs).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {create} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    // The create reports the transient status, and the clock owes the cache the settled one; a
    // suite drives that clock rather than waiting for it to pass.
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_until(
        emulator,
        REGION,
        row.case,
        "the cache reaching available",
        read,
        &request,
        |reply| reply.text(status_path) == Some("available"),
    )
    .await
}

/// The member cache clusters of `row`'s cache, in the order the control plane reports them.
fn members_of(row: &Row, reply: &Reply) -> Vec<String> {
    match row.kind {
        Kind::Group => reply
            .all("NodeGroupMember/CacheClusterId")
            .into_iter()
            .map(str::to_string)
            .collect(),
        Kind::Cluster => vec![row.id.to_string()],
    }
}

/// Assert every `Port` the read `reply` reports anywhere is the port `row`'s cache engine accepts
/// connections on, and that the read reported any at all.
///
/// `where_from` names the read, so a failure says WHICH projection published the wrong port.
fn assert_every_port_is_the_engines(row: &Row, where_from: &str, reply: &Reply) {
    let expected = engine_port(row).to_string();
    let ports = reply.all("Port");
    assert!(
        !ports.is_empty(),
        "case {:?} ({where_from}): the read must publish the cache's endpoints, got {}",
        row.case,
        reply.body
    );
    for port in &ports {
        assert_eq!(
            *port, expected,
            "case {:?} ({where_from}): every endpoint must carry the port the cache's engine \
             accepts connections on ({expected}), got {ports:?}",
            row.case
        );
    }
}

/// Drive the counter surface a client of a cache uses on the session just opened, under a key of
/// this endpoint's own, and assert each reply.
///
/// What the engine answers is what makes the dial worth making: the pair accepted the connection
/// AND what is behind it is this cache's own engine over its own keyspace, which a counter read
/// back through a SECOND connection to the same endpoint is the proof of.
async fn counter_round_trip(case: &str, session: &mut Session, key: &str) {
    for expected in 1..=2 {
        let answered = command(case, session, &["INCR", key]).await;
        assert_eq!(
            answered,
            Resp::Integer(expected),
            "case {case:?}: INCR {key} must answer the counter's next value {expected}, got \
             {answered:?}"
        );
    }
    for (sent, expected) in [
        (vec!["GET", key], Resp::Bulk("2".to_string())),
        (vec!["STRLEN", key], Resp::Integer(1)),
        (vec!["INCRBY", key, "100"], Resp::Integer(102)),
        (
            vec!["OBJECT", "ENCODING", key],
            Resp::Bulk("int".to_string()),
        ),
    ] {
        let answered = command(case, session, &sent).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: {sent:?} must answer {expected:?}, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn every_published_cache_endpoint_carries_the_port_its_engine_was_configured_on() {
    let emulator = Emulator::new();
    let subnets = account_subnet_ids(&emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the caches of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: the cache subnet group must be created, got {} {}",
        created.status, created.body
    );
    let security_group = emulator.security_group_named("configured-port-cache").await;
    // The rules a client writes so the clients of the caches this group guards may open a
    // connection to them at all: one per PORT the engines of this suite accept connections on.
    let ports: BTreeSet<i32> = ROWS.iter().map(engine_port).collect();
    for port in &ports {
        emulator
            .authorize_tcp_ingress_from_anywhere(&security_group, *port)
            .await;
    }

    // Every endpoint the caches of this suite published, so no two of them are reached at one
    // endpoint while they are all reachable.
    let mut endpoints: BTreeMap<String, String> = BTreeMap::new();
    for row in ROWS {
        let described = available_cache(&emulator, row, &security_group).await;
        // The port is the cache's, reported identically on every endpoint of the read that
        // published it — a group's shard endpoints and its members' read endpoints included.
        assert_every_port_is_the_engines(row, "the cache's own read", &described);
        let members = members_of(row, &described);
        assert_eq!(
            members.len(),
            row.nodes,
            "case {:?}: the cache must report {} member node(s), got {members:?}",
            row.case,
            row.nodes
        );

        // Each MEMBER's own node endpoint, as `DescribeCacheClusters` publishes it, dialled
        // exactly as the control plane published it.
        let mut node_endpoints: Vec<(String, String, String)> = Vec::new();
        for member in &members {
            let read = emulator
                .call(
                    "DescribeCacheClusters",
                    &params(&[("CacheClusterId", member), ("ShowCacheNodeInfo", "true")]),
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {:?}: {member} must be a cluster of this account, got {} {}",
                row.case, read.status, read.body
            );
            assert_every_port_is_the_engines(row, &format!("the cluster read of {member}"), &read);
            let (address, port) = node_endpoint(&emulator, row.case, member).await;
            let what = format!("the node endpoint of {member}");
            let mut session = dial(&emulator, row.case, &what, &address, &port).await;
            let answered = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answered,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
                row.case
            );
            // Every endpoint of the account is its own: the port is a property of the cache, so
            // the ADDRESS is what tells one node's endpoint from another's.
            let owner = endpoints.insert(format!("{address}:{port}"), what.clone());
            assert!(
                owner.is_none(),
                "case {:?}: {what} is {address}:{port}, which {owner:?} already publishes",
                row.case
            );
            node_endpoints.push((member.clone(), address, port));
        }

        // The endpoint a client of this cache WRITES through: a standalone cluster's own node
        // endpoint, and the primary endpoint of a replication group's shard — which is the other
        // endpoint such a group publishes, and the one its writers use, because a replica answers
        // a read and refuses a write.
        let (what, address, port) = match row.kind {
            Kind::Cluster => {
                let (member, address, port) = node_endpoints
                    .first()
                    .cloned()
                    .expect("the cluster reported its node");
                (format!("the node endpoint of {member}"), address, port)
            }
            Kind::Group => {
                let (address, port) = endpoint_of(
                    &described,
                    "NodeGroup/PrimaryEndpoint/Address",
                    "NodeGroup/PrimaryEndpoint/Port",
                    row.id,
                );
                (format!("the primary endpoint of {}", row.id), address, port)
            }
        };
        let key = format!("{}:hits", row.id);
        let mut writer = dial(&emulator, row.case, &what, &address, &port).await;
        let answered = command(row.case, &mut writer, &["PING"]).await;
        assert_eq!(
            answered,
            Resp::Status("PONG".to_string()),
            "case {:?}: {what}, {address}:{port}, must answer PING, got {answered:?}",
            row.case
        );
        counter_round_trip(row.case, &mut writer, &key).await;

        // And a SECOND connection to EVERY node endpoint this cache published reads what that
        // write left: each of them is served out of THIS cache's own keyspace, not a fresh one
        // per connection.
        for (member, address, port) in &node_endpoints {
            let what = format!("the node endpoint of {member}");
            let mut again = dial(&emulator, row.case, &what, address, port).await;
            let read = command(row.case, &mut again, &["GET", &key]).await;
            assert_eq!(
                read,
                Resp::Bulk("102".to_string()),
                "case {:?}: a session at {what}, {address}:{port}, must read what was written to \
                 {key} through {what}, got {read:?}",
                row.case
            );
        }
    }
}

/// The two rows the per-run test stands up: a cache cluster whose create names no `Port` and a
/// replication group created on a port of the client's choosing.
const ACROSS_BOOTS: &[Row] = &[
    Row {
        case: "a valkey cluster naming no port",
        kind: Kind::Cluster,
        id: "per-run-cluster",
        engine: "valkey",
        port: None,
        extra: &[("NumCacheNodes", "1")],
        placed: false,
        nodes: 1,
    },
    Row {
        case: "a replication group on a port of the client's choosing",
        kind: Kind::Group,
        id: "per-run-group",
        engine: "redis",
        port: Some(6381),
        extra: &[("NumCacheClusters", "2")],
        placed: false,
        nodes: 2,
    },
];

/// RULE, the other half: the port a cache publishes is a property of the CACHE and carries nothing
/// of the run serving it. Two boots of the emulator each open their own listeners, on ports the
/// core assigns per boot — the difference between one run and the next for a client that captured
/// a cache's endpoint once — and the port both of them publish for the same cache is the port its
/// create configured.
#[tokio::test]
async fn the_published_port_is_the_configured_one_on_every_boot() {
    // Each boot builds its own engine, so each binds its own sockets.
    let boots = [
        ("the first boot", Emulator::new()),
        ("the second boot", Emulator::new()),
    ];
    for (boot, emulator) in &boots {
        let security_group = emulator.security_group_named("per-run-cache").await;
        for row in ACROSS_BOOTS {
            let described = available_cache(emulator, row, &security_group).await;
            assert_every_port_is_the_engines(row, boot, &described);
            // And the same figure on the per-NODE read, which is the other projection of the
            // same stored port.
            for member in members_of(row, &described) {
                let read = emulator
                    .call(
                        "DescribeCacheClusters",
                        &params(&[("CacheClusterId", &member), ("ShowCacheNodeInfo", "true")]),
                    )
                    .await;
                assert_eq!(
                    read.status, 200,
                    "case {:?} ({boot}): {member} must be a cluster of this account, got {} {}",
                    row.case, read.status, read.body
                );
                assert_every_port_is_the_engines(
                    row,
                    &format!("{boot}, the cluster read of {member}"),
                    &read,
                );
            }
        }
    }
}
