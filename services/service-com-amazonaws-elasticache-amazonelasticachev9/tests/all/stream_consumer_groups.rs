// SPDX-License-Identifier: CC0-1.0

//! The STREAM CONSUMER GROUPS a cache serves on the endpoint the control plane publishes: the
//! work-queue half of the stream family, driven over a real RESP socket.
//!
//! The rule under test: a cache node this service publishes an endpoint for serves the stream
//! CONSUMER-GROUP commands of the engine it runs — `XGROUP` makes and unmakes a group over a
//! stream, `XREADGROUP` hands each entry to exactly one consumer of it and records what that
//! consumer owes, `XACK` forgets those records, `XPENDING` reports them with the idle time of
//! each, and `XCLAIM` / `XAUTOCLAIM` transfer exactly the records idle at least the
//! `min-idle-time` the request names — with the engine's own reply types and its own
//! `BUSYGROUP` / `NOGROUP` refusals, neither of which changes any group state.
//!
//! The rows span the ENGINE the cache runs, because the family belongs to the engine and not
//! to one of them, and the arms within a row span what the rule generalises over: how the
//! delivery is split between consumers, a group drained of new entries, a consumer that has
//! read and one that never has, an acknowledged entry against an unacknowledged one, and an
//! idle threshold no entry reaches against one every entry does. The per-entry semantics over
//! a controlled clock are pinned beside the engine itself (the unit tests of the cache data
//! plane's consumer-group commands); what this suite adds is that a CLIENT of the published
//! endpoint reaches all of it.
//!
//! Every assertion goes over the socket the core opened for the cache, dialled at the address
//! the control plane published. Nothing here sleeps and nothing reaches into the service's
//! state.

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cache_data_plane::{command, endpoint_of, open_in_vpc, Resp, Session};
use crate::harness::{cluster_create_params, params, poll_until, Emulator, REGION};

/// The stream the flow is driven over, the group read over it, and the two consumers that
/// share the work.
const STREAM: &str = "sim-stream:orders";
/// See [`STREAM`].
const GROUP: &str = "sim-workers";

/// The entries the flow writes, with their ids written in full so what every arm asserts is
/// the group's own doing rather than the clock's.
const ENTRIES: [(&str, &str); 4] = [
    ("1-1", "first"),
    ("1-2", "second"),
    ("2-1", "third"),
    ("3-1", "fourth"),
];

/// An idle threshold no entry of a flow that has just delivered can have reached: a whole day
/// in milliseconds, so what the arm asserts cannot depend on how fast the host runs.
const A_DAY: &str = "86400000";

/// Create one cache cluster, wait until the clock has made it `available`, and answer the
/// endpoint it publishes for its one node.
async fn available_cache(emulator: &Emulator, id: &str, engine: &str) -> (String, String) {
    let created = emulator
        .call(
            "CreateCacheCluster",
            &cluster_create_params(id, &[("Engine", engine)]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {engine:?}: the cluster {id} must be created, got {} {}",
        created.status, created.body
    );
    let described = poll_until(
        emulator,
        REGION,
        id,
        "the cluster reaching available with its node provisioned",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", id), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await;
    endpoint_of(
        &described,
        "CacheNodes/CacheNode/Endpoint/Address",
        "CacheNodes/CacheNode/Endpoint/Port",
        id,
    )
}

/// Send one command and read the FIRST LINE of the reply it is answered with, bytes and all.
///
/// What tells RESP's two null forms and the empty array apart — `*-1`, `$-1` and `*0` are
/// three different answers to a client's parser, and a reply that is one line carries no more
/// than that line.
async fn first_line(case: &str, session: &mut Session, arguments: &[&str]) -> String {
    let mut request = format!("*{}\r\n", arguments.len());
    for argument in arguments {
        request.push_str(&format!("${}\r\n{argument}\r\n", argument.len()));
    }
    session
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case}: {arguments:?} must be sent, got {error}"));
    let mut line = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        let read = session
            .read(&mut byte)
            .await
            .unwrap_or_else(|error| panic!("case {case}: {arguments:?} must answer, got {error}"));
        assert_eq!(
            read, 1,
            "case {case}: {arguments:?} must answer, the session ended after {line:?}"
        );
        line.push(byte[0]);
        if byte[0] == b'\n' {
            return String::from_utf8_lossy(&line).to_string();
        }
    }
}

/// The ids a delivery reply carries, in the order it carries them: a `XREADGROUP` answers one
/// element per stream, each the stream's name and its entries, each entry its id and fields.
fn delivered_ids(case: &str, reply: &Resp) -> Vec<String> {
    let Resp::Array(streams) = reply else {
        panic!("case {case}: a delivery must answer one element per stream, got {reply:?}");
    };
    let mut ids = Vec::new();
    for named in streams {
        let Resp::Array(parts) = named else {
            panic!("case {case}: every element names its stream, got {named:?}");
        };
        assert_eq!(
            parts.first(),
            Some(&Resp::Bulk(STREAM.to_string())),
            "case {case}: the element must name the stream it read, got {named:?}"
        );
        let Some(Resp::Array(entries)) = parts.get(1) else {
            panic!("case {case}: every element carries its entries, got {named:?}");
        };
        for entry in entries {
            let Resp::Array(parts) = entry else {
                panic!("case {case}: every entry is its id and its fields, got {entry:?}");
            };
            let Some(Resp::Bulk(id)) = parts.first() else {
                panic!("case {case}: every entry names its id, got {entry:?}");
            };
            let value = ENTRIES
                .iter()
                .find(|(written, _)| written == id)
                .map(|(_, value)| (*value).to_string());
            assert_eq!(
                parts.get(1),
                Some(&Resp::Array(vec![
                    Resp::Bulk("order".to_string()),
                    Resp::Bulk(value.unwrap_or_default()),
                ])),
                "case {case}: the entry {id} must carry the fields it was written with, got \
                 {entry:?}"
            );
            ids.push(id.clone());
        }
    }
    ids
}

/// The pending report's extended form as `(id, consumer, delivery count)` rows, with the idle
/// time of each checked to be a span rather than asserted at a value: how long an entry has
/// been idle is the clock's, while the rest of the row is the group's.
fn pending_rows(case: &str, reply: &Resp) -> Vec<(String, String, i64)> {
    let Resp::Array(rows) = reply else {
        panic!("case {case}: the extended pending form answers an array, got {reply:?}");
    };
    rows.iter()
        .map(|row| {
            let Resp::Array(parts) = row else {
                panic!("case {case}: every pending row is an array, got {row:?}");
            };
            let (
                Some(Resp::Bulk(id)),
                Some(Resp::Bulk(consumer)),
                Some(Resp::Integer(idle)),
                Some(Resp::Integer(delivered)),
            ) = (parts.first(), parts.get(1), parts.get(2), parts.get(3))
            else {
                panic!(
                    "case {case}: a pending row is its id, its consumer, its idle milliseconds \
                     and its delivery count, got {row:?}"
                );
            };
            assert!(
                *idle >= 0,
                "case {case}: the idle time of {id} must be a span of milliseconds, got {idle}"
            );
            (id.clone(), consumer.clone(), *delivered)
        })
        .collect()
}

/// Drive the whole consumer-group flow against the cache `id` runs on `engine`.
async fn work_queue_on(emulator: &Emulator, id: &str, engine: &str) {
    let (address, port) = available_cache(emulator, id, engine).await;
    let case = engine;
    // Opened through the register of the data planes this emulator serves, as a client inside
    // the cache's VPC reaches it: a node of a placed cache is published at an address of its
    // own, which is the address that has to answer.
    let mut session = open_in_vpc(emulator, case, &address, &port).await;

    // The stream the group is read over, written as a client of a work queue writes it.
    for (written, value) in ENTRIES {
        let added = command(case, &mut session, &["XADD", STREAM, written, "order", value]).await;
        assert_eq!(
            added,
            Resp::Bulk(written.to_string()),
            "case {case}: XADD must answer the id it took, got {added:?}"
        );
    }

    // The group itself: the engine's simple string, byte for byte.
    let created = first_line(case, &mut session, &["XGROUP", "CREATE", STREAM, GROUP, "0"]).await;
    assert_eq!(
        created, "+OK\r\n",
        "case {case}: XGROUP CREATE must answer the simple string OK, got {created:?}"
    );

    // Each entry to exactly one consumer: two reads of two entries each, and the union of
    // what they were given is the whole log with nothing delivered twice.
    let mut delivered = Vec::new();
    for consumer in ["c1", "c2"] {
        let read = command(
            case,
            &mut session,
            &[
                "XREADGROUP", "GROUP", GROUP, consumer, "COUNT", "2", "STREAMS", STREAM, ">",
            ],
        )
        .await;
        delivered.extend(delivered_ids(case, &read));
    }
    assert_eq!(
        delivered,
        ENTRIES
            .iter()
            .map(|(written, _)| (*written).to_string())
            .collect::<Vec<_>>(),
        "case {case}: every entry must be delivered to exactly one consumer"
    );

    // A group with nothing left to deliver answers the NULL ARRAY — not the empty array, and
    // not the null bulk string — both to a consumer that has read and to one it has never
    // seen.
    for consumer in ["c1", "never-seen"] {
        let drained = first_line(
            case,
            &mut session,
            &["XREADGROUP", "GROUP", GROUP, consumer, "STREAMS", STREAM, ">"],
        )
        .await;
        assert_eq!(
            drained, "*-1\r\n",
            "case {case}: a drained group must answer {consumer} the null array, got {drained:?}"
        );
    }

    // What each consumer owes, and what an acknowledgement forgets.
    let summary = command(case, &mut session, &["XPENDING", STREAM, GROUP]).await;
    assert_eq!(
        summary,
        Resp::Array(vec![
            Resp::Integer(4),
            Resp::Bulk("1-1".to_string()),
            Resp::Bulk("3-1".to_string()),
            Resp::Array(vec![
                Resp::Array(vec![Resp::Bulk("c1".to_string()), Resp::Bulk("2".to_string())]),
                Resp::Array(vec![Resp::Bulk("c2".to_string()), Resp::Bulk("2".to_string())]),
            ]),
        ]),
        "case {case}: the summary must report what each consumer owes, got {summary:?}"
    );
    let acknowledged = command(case, &mut session, &["XACK", STREAM, GROUP, "1-1", "2-1"]).await;
    assert_eq!(
        acknowledged,
        Resp::Integer(2),
        "case {case}: XACK must count the records it forgot, got {acknowledged:?}"
    );
    let rows = pending_rows(
        case,
        &command(
            case,
            &mut session,
            &["XPENDING", STREAM, GROUP, "IDLE", "0", "-", "+", "10"],
        )
        .await,
    );
    assert_eq!(
        rows,
        vec![
            ("1-2".to_string(), "c1".to_string(), 1),
            ("3-1".to_string(), "c2".to_string(), 1),
        ],
        "case {case}: only the unacknowledged entries may still be owed"
    );

    // The two refusals a client of a work queue branches on, and the state they leave.
    let busy = command(case, &mut session, &["XGROUP", "CREATE", STREAM, GROUP, "0"]).await;
    assert_eq!(
        busy.error_code(),
        Some("BUSYGROUP"),
        "case {case}: re-creating a group that is there must be refused BUSYGROUP, got {busy:?}"
    );
    let unknown = command(
        case,
        &mut session,
        &[
            "XREADGROUP", "GROUP", "nosuchgroup", "c1", "STREAMS", STREAM, ">",
        ],
    )
    .await;
    assert_eq!(
        unknown.error_code(),
        Some("NOGROUP"),
        "case {case}: reading a group that was never created must be refused NOGROUP, got \
         {unknown:?}"
    );
    let after_refusals = pending_rows(
        case,
        &command(
            case,
            &mut session,
            &["XPENDING", STREAM, GROUP, "-", "+", "10"],
        )
        .await,
    );
    assert_eq!(
        after_refusals, rows,
        "case {case}: neither refusal may change what the group owes"
    );

    // An idle threshold nothing has reached claims nothing, and the scan reports that it
    // walked the whole pending list.
    let nothing = command(
        case,
        &mut session,
        &["XAUTOCLAIM", STREAM, GROUP, "c3", A_DAY, "0", "COUNT", "10"],
    )
    .await;
    assert_eq!(
        nothing,
        Resp::Array(vec![
            Resp::Bulk("0-0".to_string()),
            Resp::Array(Vec::new()),
            Resp::Array(Vec::new()),
        ]),
        "case {case}: a threshold no entry has reached must claim nothing, got {nothing:?}"
    );

    // And with no threshold at all: exactly the entries still unacknowledged, never one that
    // was acknowledged, all of them now owed by the claiming consumer.
    let claimed = command(
        case,
        &mut session,
        &["XAUTOCLAIM", STREAM, GROUP, "c3", "0", "0", "COUNT", "10"],
    )
    .await;
    let Resp::Array(parts) = &claimed else {
        panic!("case {case}: XAUTOCLAIM answers three elements, got {claimed:?}");
    };
    assert_eq!(
        parts.first(),
        Some(&Resp::Bulk("0-0".to_string())),
        "case {case}: a completed scan must answer the cursor 0-0, got {claimed:?}"
    );
    let Some(Resp::Array(entries)) = parts.get(1) else {
        panic!("case {case}: the claimed entries must be the second element, got {claimed:?}");
    };
    let claimed_ids: Vec<String> = entries
        .iter()
        .filter_map(|entry| match entry {
            Resp::Array(parts) => match parts.first() {
                Some(Resp::Bulk(id)) => Some(id.clone()),
                _other => None,
            },
            _other => None,
        })
        .collect();
    assert_eq!(
        claimed_ids,
        vec!["1-2".to_string(), "3-1".to_string()],
        "case {case}: exactly the unacknowledged entries may be claimed, got {claimed:?}"
    );
    assert_eq!(
        parts.get(2),
        Some(&Resp::Array(Vec::new())),
        "case {case}: no entry of the stream is gone, so none may be reported deleted, got \
         {claimed:?}"
    );
    let owned = pending_rows(
        case,
        &command(
            case,
            &mut session,
            &["XPENDING", STREAM, GROUP, "-", "+", "10"],
        )
        .await,
    );
    assert_eq!(
        owned,
        vec![
            // A claim is a delivery, so each transferred record carries one more.
            ("1-2".to_string(), "c3".to_string(), 2),
            ("3-1".to_string(), "c3".to_string(), 2),
        ],
        "case {case}: every claimed entry must now be owed by the claiming consumer"
    );

    // The log itself is untouched by all of it: a group reads the stream, it is not the
    // stream.
    let held = command(case, &mut session, &["XLEN", STREAM]).await;
    assert_eq!(
        held,
        Resp::Integer(i64::try_from(ENTRIES.len()).unwrap_or_default()),
        "case {case}: the log must outlive every group read over it, got {held:?}"
    );
}

#[tokio::test]
async fn a_published_cache_endpoint_serves_the_stream_consumer_group_family() {
    let emulator = Emulator::new();
    // The rows: the engine the cache runs. The consumer-group family belongs to the engine
    // the node serves, so a cache of either engine this service offers serves it.
    for (id, engine) in [("groups-redis", "redis"), ("groups-valkey", "valkey")] {
        work_queue_on(&emulator, id, engine).await;
    }
}
