// SPDX-License-Identifier: CC0-1.0

//! WHERE a DB instance's `Endpoint` is published, against the address the CREATE REACHED this
//! emulator at.
//!
//! The rule under test: **`Endpoint$Address` is "the DNS address of the DB instance" and
//! `Endpoint$Port` "the port that the database engine is listening on" — the ONE address a
//! client puts in its connection string — so what an instance whose engine wire this emulator
//! serves publishes is the `host:port` of the socket opened for that instance in the spelling
//! the CALLER THAT WAS HANDED IT can address: the address the core says that socket is dialable
//! at where its bind names one, and the address the caller reached this emulator at where the
//! bind took every address of the machine and names none — always on that socket's own port,
//! and never on the port the control plane was reached at.**
//!
//! Why the reached address is read at all: a published pair is dialled as it stands. A socket
//! bound on every address of the machine accepts a connection at each of them and names none,
//! and the loopback address the core reads such a bind as is the CALLER'S OWN loopback for a
//! caller that reached this emulator anywhere else — which reaches nothing of it. The
//! composition is the workspace's one reading of that question
//! (`service_common::data_plane_addressing::published_listener_authority`, whose own table spans
//! the bind forms, read here through
//! `crate::state::data_plane::published_listener_address`); what this suite holds is that the
//! SERVICE publishes through it, over the wire, for every address a create can arrive at.
//!
//! The rows span what the rule generalises over: the address a create reached this emulator at
//! (a host naming the service, which is how every other suite's calls arrive; the loopback
//! literal with a port; the loopback by NAME; an authority naming no port at all; the IPv6
//! loopback; and a host of somebody else's altogether) crossed with the two engine wires this
//! service serves. The core binds the socket it opens here on ONE address, which is the bind
//! form that names an address: under it the published pair is that socket's own whatever a
//! request states, so no host a caller wrote reaches a client as an instance's address. Which
//! address the OTHER bind form publishes is the shared reading's own table, because the bind is
//! the core's to choose and not a request's.
//!
//! Every row DIALS what it was published and runs a statement on it, which is the whole purpose
//! of the two members, and reads the pair back through `DescribeDBInstances`: the published
//! value is stored, so a client that reads it later is handed what the create handed out. No row
//! asserts a literal port — the core assigns it — so what is under test is that the pair is an
//! address of this machine that the engine answers on, that its port is the socket's and not the
//! control plane's, and that the create's answer and the read agree.
//!
//! The wire clients (`wire_login`, `Wire`) and the endpoint reading (`endpoint_of`) are
//! `db_instance_engine_endpoint`'s and the awsQuery harness is `db_instances`'; nothing here
//! restates either.

use std::collections::BTreeSet;

use crate::db_instance_engine_endpoint::{
    endpoint_of, wire_login, Wire, DATABASE, DEFAULT_INSTANCE_CLASS, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call_addressed_to, emulator, expect_ok, text, AWS_ENDPOINT, REGION};
use smithy_server_runtime::MultiServiceRouter;

/// One row: the case, the endpoint the create was ADDRESSED to, the instance it creates, the
/// wire that instance speaks, and a host the published address must never carry.
struct Row {
    case: &'static str,
    /// The endpoint the client is talking to, which is the address its request reached this
    /// emulator at.
    addressed_to: &'static str,
    identifier: &'static str,
    engine: &'static str,
    wire: Wire,
    /// A host this row's request STATES that the socket this emulator bound answers at no
    /// address of — so under a bind that names one address (the core's here) the published
    /// value carries the socket's own host and never this one.
    never: Option<&'static str>,
}

/// The addresses a create can arrive at, over both wires this service serves.
const ROWS: &[Row] = &[
    Row {
        case: "a create addressed to this service's own AWS host",
        addressed_to: AWS_ENDPOINT,
        identifier: "emu-reached-aws-host",
        engine: "postgres",
        wire: Wire::Postgres,
        never: Some("rds.amazonaws.com"),
    },
    Row {
        case: "a create that reached a loopback address of this emulator",
        addressed_to: "https://127.0.0.1:9297/",
        identifier: "emu-reached-loopback",
        engine: "mysql",
        wire: Wire::MySql,
        never: None,
    },
    Row {
        case: "a create that reached this emulator by the loopback name",
        addressed_to: "https://localhost:9297/",
        identifier: "emu-reached-by-name",
        engine: "postgres",
        wire: Wire::Postgres,
        never: None,
    },
    Row {
        case: "a create reached at an authority naming no port",
        addressed_to: "https://127.0.0.1/",
        identifier: "emu-reached-no-port",
        engine: "mysql",
        wire: Wire::MySql,
        never: None,
    },
    Row {
        case: "a create that reached the IPv6 loopback",
        addressed_to: "https://[::1]:9297/",
        identifier: "emu-reached-ipv6",
        engine: "postgres",
        wire: Wire::Postgres,
        never: None,
    },
    Row {
        case: "a create carrying a host of somebody else's",
        addressed_to: "https://db.example.invalid:443/",
        identifier: "emu-reached-elsewhere",
        engine: "mysql",
        wire: Wire::MySql,
        never: Some("db.example.invalid"),
    },
];

/// The port a row's create reached the control plane at, where its authority names one — the
/// port an instance's engine never answers on, because it answers on a socket of its own.
fn control_plane_port(addressed_to: &str) -> Option<i32> {
    let authority = ::service_common::data_plane_addressing::url_authority(addressed_to)
        .trim_end_matches('/');
    ::service_common::data_plane_addressing::addressed_port(Some(authority))
}

/// Create the DB instance `row` describes, addressed where the row says, and answer the
/// envelope the create replied with.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let request: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
        ("DBInstanceClass", DEFAULT_INSTANCE_CLASS.to_string()),
        ("AllocatedStorage", "20".to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ("DBName", DATABASE.to_string()),
    ];
    expect_ok(
        row.case,
        call_addressed_to(
            router,
            row.addressed_to,
            REGION,
            "CreateDBInstance",
            &request,
        )
        .await,
    )
}

/// Read the instance back, addressed where the row says, until it reports `available` — the
/// condition a client waits for before it connects — and answer that envelope.
///
/// The transition is the service's own to make; this looks again until it holds or a deadline
/// far longer than the span it is owed in has passed, so nothing here depends on how fast the
/// host runs.
async fn awaited(router: &MultiServiceRouter, row: &Row) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let described = expect_ok(
            row.case,
            call_addressed_to(
                router,
                row.addressed_to,
                REGION,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", row.identifier.to_string())],
            )
            .await,
        );
        if text(&described, "DBInstanceStatus") == "available" {
            return described;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {:?}: the instance must settle to available before a client connects, last \
             read {described}",
            row.case
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// RULE: see the module docs — whatever address a create reached this emulator at, the pair the
/// instance publishes is the `host:port` of its own engine socket, on a host this machine
/// answers at and on that socket's own port, the engine answers a statement there, and a later
/// read reports the very same pair.
#[tokio::test]
async fn the_published_endpoint_is_the_socket_the_caller_can_address() {
    let router = emulator();
    // Every pair published, so no two instances are handed the same address however their
    // creates arrived.
    let mut published: BTreeSet<(String, u16)> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        let created = create(&router, row).await;
        let (address, port) = endpoint_of(&created);

        // An address of this machine: the interface the core binds under test is the loopback
        // it binds by default, which is the only address such a socket accepts a connection
        // at — so the only one that may be published.
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(&address),
            "case {case:?}: expected an address this emulator's socket answers at, got \
             {address:?}:{port}"
        );
        // On the SOCKET's port, never the one the control plane was reached at.
        assert!(
            port > 0,
            "case {case:?}: the published pair carries the port the engine answers on, got \
             {address:?}:{port}"
        );
        if let Some(reached_at) = control_plane_port(row.addressed_to) {
            assert_ne!(
                i32::from(port),
                reached_at,
                "case {case:?}: an instance's engine answers on a socket of its own, not on the \
                 port the control plane was reached at, got {address:?}:{port}"
            );
        }
        // And never a host the request merely STATED: the socket this emulator bound names one
        // address, so that address is what is published whatever a caller wrote.
        if let Some(never) = row.never {
            assert_ne!(
                address, never,
                "case {case:?}: expected no host the request stated, got {address:?}:{port}"
            );
        }

        // The read reports what the create answered: the pair is stored, not recomposed.
        let described = awaited(&router, row).await;
        assert_eq!(
            endpoint_of(&described),
            (address.clone(), port),
            "case {case:?}: a read must report the pair the create published, got body \
             {described}"
        );

        // And the pair is DIALLED as published, which is the whole purpose of the two members.
        let mut session = wire_login(case, row.wire, &address, port, DATABASE).await;
        assert_eq!(
            session.value(case, "SELECT 1").await,
            "1",
            "case {case:?}: the published address {address}:{port} must serve the engine's own \
             wire"
        );

        assert!(
            published.insert((address.clone(), port)),
            "case {case:?}: every instance answers on a socket of its own, but {address}:{port} \
             was published twice"
        );
    }
}
