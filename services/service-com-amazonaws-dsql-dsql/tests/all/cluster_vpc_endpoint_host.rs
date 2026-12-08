// SPDX-License-Identifier: CC0-1.0

//! The `clusterVpcEndpoint` of `GetVpcEndpointServiceName`, end to end over the wire.
//!
//! The RULE under test: the VPC connection endpoint a read reports is the DNS name of the ONE
//! cluster the request addressed — that cluster's identifier as the leading label, the `dsql-`
//! label carrying the same per-cluster endpoint-service suffix the `serviceName` of the SAME
//! reply carries, and the cluster's own Region — composed in the zone this emulator answers
//! its own names in. So the member names the cluster it is the connection endpoint FOR, two
//! clusters are never reported under one host, and the name leads back to this process: the
//! zone is never one Amazon Web Services publishes its own endpoints in, and the loopback zone
//! it falls back to is the interface the core bound that cluster's own PostgreSQL listener on.
//!
//! The sibling suite `tests/all/vpc_endpoint_service_name.rs` asserts the operation's whole
//! contract at the one base the harness serves by default. What these cases add is twofold:
//! the reported name is read off the addressed CLUSTER at every base this emulator can be
//! served at, and a client takes the reported name, dials the interface it resolves to and
//! runs SQL on the cluster it names — the end-to-end proof that the announced name leads to
//! the plane this emulator serves that cluster at. The crate's own unit table in
//! `src/state/cluster_addressing.rs` asserts the composition directly; what these rows add is
//! the same composition driven THROUGH the operation — route, label binding, handler and
//! serializer.
//!
//! `ClusterVpcEndpoint` admits a HOSTNAME and nothing else (`^[a-zA-Z0-9.-]+$`), so the
//! member carries no port: the cases below take the cluster's port from the store, which is
//! the only place this emulator can report the port the core assigned, exactly as
//! `cluster_data_plane_session` does.
//!
//! Every control-plane call goes the whole way round — `MultiServiceRouter::dispatch` with a
//! signed-looking restJson1 request — through the `Dsql` harness in `tests/all/harness.rs`,
//! so the route, the `@httpLabel` binding, the boundary constraint check and the handler all
//! run the way a client runs them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_common::data_plane_addressing::{
    names_the_loopback_interface, AWS_ENDPOINT_DNS_SUFFIXES, LOOPBACK_ZONE,
};

use crate::cluster_data_plane_session::{
    auth_token, login, login_at, Cluster, Transport, ADMIN_USER, CLUSTER_DATABASE, POLL_INTERVAL,
    SETTLE_DEADLINE,
};
use crate::harness::{
    is_cluster_id, is_cluster_vpc_endpoint, reported_endpoint_service_suffix, Answer, Dsql,
};

/// The bases this emulator can be served at, the DNS zone it may announce a name of its own
/// in when it is served there, and the host it announces its own data plane at
/// ([`crate::harness::Dsql::served_at`]). Hand-written from
/// `service_common::data_plane_addressing::announced_zone_of_authority`'s and
/// `served_endpoint_authority`'s published rules: the zone is the authority's own host name,
/// and the loopback zone (`service_common::data_plane_addressing::LOOPBACK_ZONE`) wherever
/// that authority is an address literal, a host Amazon Web Services publishes its own
/// endpoints at, or no endpoint at all; the announced host is the authority without its port.
///
/// The rows span the forms that base takes: a loopback literal with a port (the form a bind
/// address is written in), the loopback NAME with another port, a dotted name with a port, a
/// single-label name with no port, a routable address, a bracketed IPv6 literal, the base of
/// an emulator served on no port at all, and a base in a zone Amazon Web Services serves.
const SERVED_BASES: &[(&str, &str, &str, &str)] = &[
    (
        "a loopback literal",
        "https://127.0.0.1:9297",
        LOOPBACK_ZONE,
        "127.0.0.1",
    ),
    (
        "the loopback name",
        "https://localhost:39355",
        LOOPBACK_ZONE,
        "localhost",
    ),
    (
        "a dotted name",
        "https://emulator.test:39355",
        "emulator.test",
        "emulator.test",
    ),
    (
        "a single-label name",
        "https://emulator-host",
        "emulator-host",
        "emulator-host",
    ),
    (
        "a routable address",
        "https://198.51.100.7:8443",
        LOOPBACK_ZONE,
        "198.51.100.7",
    ),
    (
        "a bracketed IPv6 literal",
        "https://[::1]:8443",
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
    (
        "an emulator served on no port",
        ::smithy_server_runtime::UNSERVED_URL_BASE,
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
    (
        "a base in a zone Amazon Web Services serves",
        "https://dsql.us-west-2.on.aws",
        LOOPBACK_ZONE,
        LOOPBACK_ZONE,
    ),
];

/// The Regions the rule is exercised in: the ids differ in length, in their number of
/// hyphens and in their prefix, so the Region label of the reported name is read off the
/// cluster rather than assumed.
const REGIONS: &[&str] = &["us-east-1", "eu-west-1", "ap-southeast-2", "us-gov-west-1"];

/// How long an auth token a case mints is signed for: long enough that no case depends on
/// how fast the host runs.
const TOKEN_LIFETIME: Duration = Duration::from_secs(900);

/// Where the core bound the cluster `identifier`'s own PostgreSQL listener, read out of the
/// store the control plane holds the plane on — the only place this emulator can be asked
/// where it is ACTUALLY answering a cluster.
fn listener_address(engine: &Arc<engine::InMemoryEngine>, identifier: &str) -> (String, u16) {
    let state = service_com_amazonaws_dsql_dsql::state::service_state(&**engine)
        .expect("the shared engine vends this service's store");
    let held = state.lock();
    let plane = held
        .cluster_planes
        .get(identifier)
        .unwrap_or_else(|| panic!("the cluster {identifier:?} must have an open data plane"));
    let served = plane.served_endpoint();
    (
        served.address.clone(),
        u16::try_from(served.port).expect("a listener port fits"),
    )
}

/// `GET /clusters/{identifier}/vpc-endpoint-service-name` for `identifier`, answered whole so
/// a case can read the two members of ONE reply against each other.
async fn vpc_endpoint_reply(dsql: &Dsql, case: &str, identifier: &str) -> Answer {
    let answered = dsql
        .call(
            "GET",
            &format!("/clusters/{identifier}/vpc-endpoint-service-name"),
            None,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: GetVpcEndpointServiceName must answer 200, got {} {:?}",
        answered.status, answered.body
    );
    answered
}

/// The `clusterVpcEndpoint` of that reply.
async fn reported_vpc_endpoint(dsql: &Dsql, case: &str, identifier: &str) -> String {
    vpc_endpoint_reply(dsql, case, identifier)
        .await
        .str("clusterVpcEndpoint")
}

/// RULE: the reported VPC connection endpoint is the addressed CLUSTER's own name —
/// `{identifier}.dsql-{that cluster's endpoint-service suffix}.{that cluster's Region}` under
/// the zone this emulator announces its names in — whatever base this emulator is served at,
/// so two clusters of one process are never announced under one host.
#[tokio::test]
async fn the_vpc_endpoint_is_the_name_of_the_addressed_cluster() {
    for &(base_case, base, zone, announced) in SERVED_BASES {
        // Two Regions per base: the Region label follows the CLUSTER, while the zone follows
        // the endpoint this emulator is served at.
        for region in ["us-east-1", "eu-west-1"] {
            let case = format!("{base_case} ({base}) in {region}");
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let dsql = Dsql::sharing_at(&engine, region, base);

            // Two clusters per case: each one is named by its OWN identifier and suffix.
            let mut announced_hosts: Vec<(String, String)> = Vec::new();
            for which in ["the first cluster", "the second cluster"] {
                let case = format!("{case} / {which}");
                let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
                assert_eq!(
                    created.status, 200,
                    "case {case:?}: CreateCluster must answer 200, got {} {:?}",
                    created.status, created.body
                );
                let identifier = created.str("identifier");
                assert!(
                    is_cluster_id(&identifier),
                    "case {case:?}: CreateCluster must mint a ClusterId, got {identifier:?}"
                );

                let answered = vpc_endpoint_reply(&dsql, &case, &identifier).await;
                let reported = answered.str("clusterVpcEndpoint");
                // The two members of one reply name ONE endpoint service: the suffix the host
                // carries is the suffix the service name carries.
                let suffix = reported_endpoint_service_suffix(&answered.str("serviceName"));
                let expected = format!("{identifier}.dsql-{suffix}.{region}.{zone}");
                assert_eq!(
                    reported, expected,
                    "case {case:?}: clusterVpcEndpoint must name this cluster \
                     ({expected:?}), got {reported:?}"
                );
                assert_eq!(
                    reported.split('.').next(),
                    Some(identifier.as_str()),
                    "case {case:?}: the leading label of clusterVpcEndpoint must be the \
                     cluster {identifier:?}, got {reported:?}"
                );
                assert!(
                    is_cluster_vpc_endpoint(&reported),
                    "case {case:?}: clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got \
                     {reported:?}"
                );
                for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
                    assert!(
                        !reported.ends_with(suffix),
                        "case {case:?}: clusterVpcEndpoint must name no endpoint of Amazon \
                         Web Services' own ({suffix}), got {reported:?}"
                    );
                }
                // The name leads back here: the zone is this emulator's own, and the
                // loopback zone it falls back to is the interface the core bound this
                // cluster's listener on.
                assert!(
                    reported.ends_with(&format!(".{zone}")),
                    "case {case:?}: clusterVpcEndpoint must sit in the zone {zone:?} this \
                     emulator announces its names in, got {reported:?}"
                );
                let (bound_host, _) = listener_address(&engine, &identifier);
                if zone == LOOPBACK_ZONE {
                    assert!(
                        names_the_loopback_interface(&reported)
                            && names_the_loopback_interface(&bound_host),
                        "case {case:?}: the announced name {reported:?} must resolve to the \
                         interface the core bound this cluster's listener on ({bound_host:?})"
                    );
                }

                // The round trip: the cluster the reply is about is the one the control
                // plane holds, and its own data-plane endpoint is where this process answers.
                let read_back = dsql.get(&identifier).await;
                assert_eq!(
                    read_back.str("identifier"),
                    identifier,
                    "case {case:?}: GetCluster must report the cluster the reply is about, \
                     got {:?}",
                    read_back.str("identifier")
                );
                assert_eq!(
                    read_back.str("endpoint"),
                    announced,
                    "case {case:?}: the cluster's data-plane endpoint must be the host this \
                     emulator answers on, got {:?}",
                    read_back.str("endpoint")
                );
                announced_hosts.push((identifier, reported));
            }

            for (index, (identifier, host)) in announced_hosts.iter().enumerate() {
                for (other_identifier, other_host) in announced_hosts.iter().skip(index + 1) {
                    assert_ne!(
                        host, other_host,
                        "case {case:?}: the clusters {identifier:?} and {other_identifier:?} \
                         must not share a VPC connection endpoint, both got {host:?}"
                    );
                }
            }
        }
    }
}

/// RULE (invariant): the reported name is read off the cluster and not off the call, so two
/// reads of one cluster report one host — and a read signed for another Region reports the
/// same one, in the cluster's own Region.
#[tokio::test]
async fn two_reads_of_one_cluster_report_one_vpc_endpoint() {
    for region in REGIONS {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let at_home = Dsql::sharing(&engine, region);
        let elsewhere = Dsql::sharing(&engine, "us-west-2");
        for which in ["the first cluster", "the second cluster"] {
            let case = format!("{which} in {region}");
            let identifier = at_home.create_settled().await;
            let answered = vpc_endpoint_reply(&at_home, &case, &identifier).await;
            let suffix = reported_endpoint_service_suffix(&answered.str("serviceName"));
            let expected = format!("{identifier}.dsql-{suffix}.{region}.{LOOPBACK_ZONE}");
            let first = answered.str("clusterVpcEndpoint");
            let second = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let read_elsewhere = reported_vpc_endpoint(&elsewhere, &case, &identifier).await;
            for (reading, reported) in [
                ("the first read", &first),
                ("the second read", &second),
                ("a read signed for another Region", &read_elsewhere),
            ] {
                assert_eq!(
                    reported, &expected,
                    "case {case:?}: {reading} must report the cluster's own name \
                     ({expected:?}), got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the announced name leads to the plane this emulator serves that cluster at — a
/// client that takes `clusterVpcEndpoint`, resolves it and connects opens a PostgreSQL
/// session on that cluster and runs statements against that cluster's own storage.
///
/// The rows span how such a client opens the connection: in the clear, and with the wire's
/// own in-band TLS upgrade on the same port — the two a stock libpq client uses.
#[tokio::test]
async fn a_client_dialling_the_published_vpc_endpoint_reaches_the_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "the published VPC endpoint",
        &cluster.identifier,
    )
    .await;
    assert!(
        is_cluster_vpc_endpoint(&published),
        "clusterVpcEndpoint must satisfy ^[a-zA-Z0-9.-]+$, got {published:?}"
    );
    assert!(
        published.starts_with(&format!("{}.", cluster.identifier)),
        "clusterVpcEndpoint must name the cluster {:?}, got {published:?}",
        cluster.identifier
    );

    for (case, transport) in [
        ("a session in the clear", Transport::Plaintext),
        ("TLS negotiated in band", Transport::Tls),
    ] {
        // The credential is the one a client presigns for the cluster's own announced
        // endpoint, which is what the token names.
        let token = auth_token(
            "DbConnectAdmin",
            &endpoint,
            SystemTime::now(),
            TOKEN_LIFETIME,
        );
        let mut session = login_at(
            case,
            &published,
            port,
            transport,
            ADMIN_USER,
            &token,
            Some(CLUSTER_DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!(
                "case {case}: the published endpoint {published} must open a session, got \
                 {refusal:?}"
            )
        });

        for (statement, expected) in [
            ("SELECT current_user", ADMIN_USER),
            ("SELECT current_database()", CLUSTER_DATABASE),
            ("SELECT 1", "1"),
        ] {
            let answered = session.query(statement).await.unwrap_or_else(|refusal| {
                panic!("case {case}: {statement} must run, got {refusal:?}")
            });
            assert_eq!(
                answered.only(),
                Some(expected),
                "case {case}: {statement} must answer {expected:?}, got {:?}",
                answered.only()
            );
        }
    }
}

/// RULE: the published name and the cluster's own data-plane endpoint are two addresses
/// of ONE cluster, so a row written over a session opened on the published VPC endpoint is
/// read back by a session opened on the cluster's own endpoint.
#[tokio::test]
async fn the_published_vpc_endpoint_and_the_clusters_endpoint_reach_one_cluster() {
    let cluster = Cluster::created().await;
    let endpoint = cluster.waited_for("ACTIVE").await;
    let port = cluster.served_port();
    let published = reported_vpc_endpoint(
        &cluster.dsql,
        "one cluster at two addresses",
        &cluster.identifier,
    )
    .await;

    let token = auth_token(
        "DbConnectAdmin",
        &endpoint,
        SystemTime::now(),
        TOKEN_LIFETIME,
    );
    let mut over_vpc = login_at(
        "the published VPC endpoint",
        &published,
        port,
        Transport::Tls,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the published endpoint {published} must open a session, got {refusal:?}")
    });
    for statement in [
        "CREATE TABLE vpc_arrivals (id INTEGER PRIMARY KEY, note TEXT)",
        "INSERT INTO vpc_arrivals (id, note) VALUES (1, 'over the vpc endpoint')",
    ] {
        over_vpc
            .query(statement)
            .await
            .unwrap_or_else(|refusal| panic!("{statement} must run, got {refusal:?}"));
    }

    let mut over_endpoint = login(
        "the cluster's own endpoint",
        port,
        Transport::Plaintext,
        ADMIN_USER,
        &token,
        Some(CLUSTER_DATABASE),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("the cluster's own endpoint must open a session, got {refusal:?}")
    });
    let read_back = over_endpoint
        .query("SELECT note FROM vpc_arrivals WHERE id = 1")
        .await
        .unwrap_or_else(|refusal| panic!("the row must read back, got {refusal:?}"));
    assert_eq!(
        read_back.only(),
        Some("over the vpc endpoint"),
        "a row written over the published VPC endpoint must be the same cluster's row, got \
         {:?}",
        read_back.only()
    );
    over_endpoint
        .query("DROP TABLE vpc_arrivals")
        .await
        .unwrap_or_else(|refusal| panic!("DROP TABLE must run, got {refusal:?}"));
}

/// RULE: the name is the cluster's own, so it does not depend on the status the clock has the
/// cluster in — a caller that reads it while the cluster is still coming up is handed the
/// name it is handed once the cluster is up.
#[tokio::test]
async fn the_endpoint_is_the_same_name_while_the_cluster_comes_up() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, "us-east-1");
    let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must answer 200, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    let while_creating = reported_vpc_endpoint(&dsql, "CREATING", &identifier).await;

    // Wait for the CONDITION — the status the clock owes — rather than for a clock, on the
    // deadline and interval `cluster_data_plane_session` waits for a cluster's status on.
    let deadline = SystemTime::now() + SETTLE_DEADLINE;
    loop {
        let read = dsql.get(&identifier).await;
        if read.status == 200 && read.str("status") == "ACTIVE" {
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "the cluster {identifier:?} must reach ACTIVE, last read {} {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let answered = vpc_endpoint_reply(&dsql, "ACTIVE", &identifier).await;
    let when_active = answered.str("clusterVpcEndpoint");
    let suffix = reported_endpoint_service_suffix(&answered.str("serviceName"));
    let expected = format!("{identifier}.dsql-{suffix}.us-east-1.{LOOPBACK_ZONE}");
    for (case, reported) in [("CREATING", &while_creating), ("ACTIVE", &when_active)] {
        assert_eq!(
            reported, &expected,
            "case {case:?}: clusterVpcEndpoint must be the cluster's own name ({expected:?}), \
             got {reported:?}"
        );
    }
}
