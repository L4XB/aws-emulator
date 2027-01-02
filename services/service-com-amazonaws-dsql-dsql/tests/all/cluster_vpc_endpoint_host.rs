// SPDX-License-Identifier: CC0-1.0

//! The `clusterVpcEndpoint` of `GetVpcEndpointServiceName`, end to end over the wire.
//!
//! The RULE under test: the VPC connection endpoint a read reports is a host this deployment
//! is REACHED at — the host of the one endpoint this process answers its whole surface at,
//! which is the same host the cluster's own `endpoint` carries — whatever base the emulator is
//! served at. The member is an address a client resolves and then DIALS: it keys connection
//! configuration by it, presigns an auth token against it and opens a PostgreSQL session to
//! it. Amazon Web Services answers the per-cluster name it publishes in a zone of its own,
//! which this process has not got: a name composed here is asked of the network, which holds
//! no record of it, so a per-cluster label prepended to any zone — the one RFC 6761 reserves
//! for the loopback interface included — leads a client nowhere near this process.
//!
//! WHICH cluster a connection reaches is then the PORT's to answer: the core binds one
//! listener per cluster and assigns each its own port, and that cluster's plane answers under
//! the announced host on exactly that port
//! (`service_common::dialable_data_planes`), so a client that takes the published host and the
//! cluster's port reaches the cluster the control plane published them for and no other.
//!
//! The sibling suite `tests/all/vpc_endpoint_service_name.rs` asserts the operation's whole
//! contract at the one base the harness serves by default. What these cases add is twofold:
//! the reported host is one this emulator is reached at for every base it can be served at,
//! and a client takes the reported host, dials it and runs SQL on the cluster it asked about —
//! the end-to-end proof that the announced address leads to the plane this emulator serves
//! that cluster at.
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
use service_common::dialable_data_planes::DialablePlanes;

use crate::cluster_data_plane_session::{
    auth_token, login_at, login_over, Cluster, Transport, ADMIN_USER, CLUSTER_DATABASE,
    POLL_INTERVAL, SETTLE_DEADLINE,
};
use crate::harness::{is_cluster_id, is_cluster_vpc_endpoint, Answer, Dsql};

/// The bases this emulator can be served at and the host it announces a cluster's connection
/// endpoints at when it is served there ([`crate::harness::Dsql::served_at`]). Hand-written
/// from `service_common::data_plane_addressing`'s published rule: `announced_dns_host` answers
/// the host of the served authority without its port, with the zone RFC 6761 reserves for the
/// loopback interface (`LOOPBACK_ZONE`) standing in wherever that authority names no host a
/// client can dial a cluster at.
///
/// The rows span the forms that base takes: a loopback literal with a port (the form a bind
/// address is written in), the loopback NAME with another port, a dotted name with a port, a
/// single-label name with no port, a routable address, a bracketed IPv6 literal, the base of
/// an emulator served on no port at all, and a base in a zone Amazon Web Services serves.
const SERVED_BASES: &[(&str, &str, &str)] = &[
    ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
    ("the loopback name", "https://localhost:39355", "localhost"),
    ("a dotted name", "https://emulator.test:39355", "emulator.test"),
    ("a single-label name", "https://emulator-host", "emulator-host"),
    (
        "a routable address",
        "https://198.51.100.7:8443",
        "198.51.100.7",
    ),
    ("a bracketed IPv6 literal", "https://[::1]:8443", LOOPBACK_ZONE),
    (
        "an emulator served on no port",
        ::smithy_server_runtime::UNSERVED_URL_BASE,
        LOOPBACK_ZONE,
    ),
    (
        "a base in a zone Amazon Web Services serves",
        "https://dsql.us-west-2.on.aws",
        LOOPBACK_ZONE,
    ),
];

/// The Regions the rule is exercised in: the ids differ in length, in their number of
/// hyphens and in their prefix, so no case depends on one Region.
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

/// RULE: the reported VPC connection endpoint is a host this deployment is reached at — the
/// host of the endpoint this process answers its surface at — whatever base it is served at
/// and whatever Region the cluster is in, so a client that resolves the value arrives here.
#[tokio::test]
async fn the_vpc_endpoint_is_a_host_this_emulator_is_reached_at() {
    for &(base_case, base, announced) in SERVED_BASES {
        // Two Regions per base: where this process answers is a property of the PROCESS, so
        // the published host follows the base and never the Region of the cluster or the call.
        for region in ["us-east-1", "eu-west-1"] {
            let case = format!("{base_case} ({base}) in {region}");
            let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
            let dsql = Dsql::sharing_at(&engine, region, base);

            // Two clusters per case: both are reached at the one address, and what tells
            // them apart is the port the core assigned each one's listener.
            let mut served: Vec<(String, String, u16)> = Vec::new();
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

                let reported = reported_vpc_endpoint(&dsql, &case, &identifier).await;
                assert_eq!(
                    reported, announced,
                    "case {case:?}: clusterVpcEndpoint must be the host this emulator is \
                     reached at ({announced:?}), got {reported:?}"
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
                // The published value carries no label of its own in front of the host: a
                // subdomain of it is a name this process answers no resolution for.
                assert!(
                    !reported.ends_with(&format!(".{announced}")),
                    "case {case:?}: clusterVpcEndpoint must be the announced host itself and \
                     not a name beneath it, got {reported:?}"
                );

                // The round trip: the cluster the reply is about is the one the control
                // plane holds, and the two addresses of its reply name one host.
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
                    reported,
                    "case {case:?}: the cluster's data-plane endpoint and its VPC connection \
                     endpoint must name one host, got {:?} and {reported:?}",
                    read_back.str("endpoint")
                );

                let (bound_host, bound_port) = listener_address(&engine, &identifier);
                assert!(
                    names_the_loopback_interface(&bound_host),
                    "case {case:?}: the core binds this cluster's listener on the loopback \
                     interface, got {bound_host:?}"
                );
                served.push((identifier, reported, bound_port));
            }

            // One deployment answers at ONE address, and two clusters of it are told apart by
            // the port the core assigned each listener.
            for (index, (identifier, host, port)) in served.iter().enumerate() {
                for (other_identifier, other_host, other_port) in served.iter().skip(index + 1) {
                    assert_eq!(
                        host, other_host,
                        "case {case:?}: {identifier:?} and {other_identifier:?} must be \
                         announced at the one host this process answers at, got {host:?} and \
                         {other_host:?}"
                    );
                    assert_ne!(
                        port, other_port,
                        "case {case:?}: {identifier:?} and {other_identifier:?} must answer on \
                         two ports, both got {port}"
                    );
                }
            }
        }
    }
}

/// RULE (invariant): the announced host is where this PROCESS answers, so nothing of the call
/// moves it — two reads of one cluster report one host, and a read signed for another Region
/// reports that same host.
#[tokio::test]
async fn two_reads_of_one_cluster_report_one_vpc_endpoint() {
    for region in REGIONS {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let at_home = Dsql::sharing(&engine, region);
        let elsewhere = Dsql::sharing(&engine, "us-west-2");
        for which in ["the first cluster", "the second cluster"] {
            let case = format!("{which} in {region}");
            let identifier = at_home.create_settled().await;
            // The harness serves this emulator on no endpoint of its own, so the host it
            // announces is the one RFC 6761 reserves for the loopback interface its listeners
            // are bound on.
            let first = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let second = reported_vpc_endpoint(&at_home, &case, &identifier).await;
            let read_elsewhere = reported_vpc_endpoint(&elsewhere, &case, &identifier).await;
            for (reading, reported) in [
                ("the first read", &first),
                ("the second read", &second),
                ("a read signed for another Region", &read_elsewhere),
            ] {
                assert_eq!(
                    reported, &LOOPBACK_ZONE.to_string(),
                    "case {case:?}: {reading} must report the host this emulator is reached \
                     at ({LOOPBACK_ZONE:?}), got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the announced host leads to the plane this emulator serves that cluster at — a
/// client that takes `clusterVpcEndpoint`, resolves it and connects opens a PostgreSQL
/// session on that cluster and runs statements against that cluster's own storage.
///
/// The rows span how such a client opens the connection — in the clear, and with the wire's
/// own in-band TLS upgrade on the same port, the two a stock libpq client uses — and which of
/// the cluster's announced members it presigned its auth token against, because a client
/// presigns against the host it is about to dial.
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
    assert_eq!(
        published, endpoint,
        "clusterVpcEndpoint must be the host the cluster's own endpoint names ({endpoint:?}), \
         got {published:?}"
    );

    for (case, transport, signed_for) in [
        (
            "a session in the clear",
            Transport::Plaintext,
            endpoint.as_str(),
        ),
        ("TLS negotiated in band", Transport::Tls, endpoint.as_str()),
        (
            "a token presigned for the published name",
            Transport::Tls,
            published.as_str(),
        ),
    ] {
        // The credential is the one a client presigns for the host it dials, which is the
        // address this cluster is announced at.
        let token = auth_token(
            "DbConnectAdmin",
            signed_for,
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

/// RULE: the announced host is where this process answers, so it does not depend on the status
/// the clock has the cluster in — a caller that reads it while the cluster is still coming up
/// is handed the host it is handed once the cluster is up.
#[tokio::test]
async fn the_endpoint_is_the_same_host_while_the_cluster_comes_up() {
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

    let when_active = reported_vpc_endpoint(&dsql, "ACTIVE", &identifier).await;
    for (case, reported) in [("CREATING", &while_creating), ("ACTIVE", &when_active)] {
        assert_eq!(
            reported, &LOOPBACK_ZONE.to_string(),
            "case {case:?}: clusterVpcEndpoint must be the host this emulator is reached at \
             ({LOOPBACK_ZONE:?}), got {reported:?}"
        );
    }
}

/// RULE: the host the control plane published for a cluster is an address this emulator
/// ANSWERS that cluster's plane at, on the port the core assigned THAT cluster's listener — a
/// client of this emulator that takes `clusterVpcEndpoint` and the cluster's port is served by
/// that cluster's own wire, and by no other cluster's.
///
/// `Endpoint` and `ClusterVpcEndpoint` carry no port (`^[a-zA-Z0-9.-]+$` admits no `:`), so
/// the port comes from the plane the store holds beside the cluster record, which is where
/// this emulator keeps it. The rows span two clusters of one deployment, each asked for under
/// the one published host, so an address one cluster answers at is never another's.
#[tokio::test]
async fn the_published_host_answers_each_cluster_on_its_own_port() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, "us-east-1");
    let planes = DialablePlanes::of(&*engine).expect("the shared engine vends the register");

    let mut clusters: Vec<(String, String, u16)> = Vec::new();
    for which in ["the first cluster", "the second cluster"] {
        let identifier = dsql.create_settled().await;
        let published = reported_vpc_endpoint(&dsql, which, &identifier).await;
        let (_bound_host, port) = listener_address(&engine, &identifier);
        clusters.push((identifier, published, port));
    }

    for (index, (case, (identifier, published, port))) in ["the first cluster", "the second cluster"]
        .into_iter()
        .zip(clusters.iter())
        .enumerate()
    {
        let dialed = planes.dialable(published, *port).unwrap_or_else(|| {
            panic!("case {case}: {published}:{port} must be an address this emulator answers at")
        });
        let conn = dialed.plane.dial(None).await.unwrap_or_else(|error| {
            panic!("case {case}: the plane must accept a connection, got {error}")
        });
        // The credential is the one a client presigns for the host the control plane
        // announced this cluster at, which is what the token names.
        let token = auth_token(
            "DbConnectAdmin",
            published,
            SystemTime::now(),
            TOKEN_LIFETIME,
        );
        let mut session = login_over(
            case,
            Box::new(conn),
            Transport::Plaintext,
            ADMIN_USER,
            &token,
            Some(CLUSTER_DATABASE),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case}: {published}:{port} must open a session, got {refusal:?}")
        });
        // WHICH cluster answered: a table of this case's own exists on the storage behind this
        // cluster's address and on no other's. The name is the case's index rather than a cut of
        // the identifier, whose leading symbols are a timestamp two clusters minted together
        // share.
        let table = format!("own_cluster_{index}");
        for statement in [
            format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY)"),
            format!("INSERT INTO {table} (id) VALUES (1)"),
        ] {
            session
                .query(&statement)
                .await
                .unwrap_or_else(|refusal| panic!("case {case}: {statement} must run, got {refusal:?}"));
        }
        for (other_identifier, other_published, other_port) in clusters.iter() {
            if other_identifier == identifier {
                continue;
            }
            let other = planes
                .dialable(other_published, *other_port)
                .unwrap_or_else(|| {
                    panic!("case {case}: {other_published}:{other_port} must answer too")
                });
            assert_ne!(
                other.authority, dialed.authority,
                "case {case}: two clusters must answer at two addresses, both got {:?}",
                dialed.authority
            );
            let conn = other.plane.dial(None).await.unwrap_or_else(|error| {
                panic!("case {case}: the other plane must accept a connection, got {error}")
            });
            let token = auth_token(
                "DbConnectAdmin",
                other_published,
                SystemTime::now(),
                TOKEN_LIFETIME,
            );
            let mut elsewhere = login_over(
                case,
                Box::new(conn),
                Transport::Plaintext,
                ADMIN_USER,
                &token,
                Some(CLUSTER_DATABASE),
            )
            .await
            .unwrap_or_else(|refusal| {
                panic!("case {case}: {other_published}:{other_port} must open a session, got {refusal:?}")
            });
            let answered = elsewhere.query(&format!("SELECT id FROM {table}")).await;
            assert!(
                answered.is_err(),
                "case {case}: {other_published}:{other_port} must reach another cluster, whose \
                 storage holds no {table}, got {answered:?}"
            );
        }
    }
}
