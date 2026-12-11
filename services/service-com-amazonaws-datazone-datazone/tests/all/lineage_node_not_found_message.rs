// SPDX-License-Identifier: CC0-1.0

//! The `ResourceNotFoundException` a call that resolves a data lineage NODE by its
//! identifier is refused with, when the domain's graph names no such node.
//!
//! The rule under test: a node the domain's lineage graph does not name is a miss worded
//! with the service's own fixed sentence for the node's API type — the same 404 answer
//! whatever well-formed identifier the request carried, whether or not the domain holds a
//! graph at all, and for every operation that addresses a node by identifier. The sentence
//! carries no variable part, so nothing from the request or the store appears in it.
//!
//! The rows differ along what the rule generalises over: the FORM of the well-formed
//! identifier (a dataset's slash-joined alternate id, a job's dotted one, a job run's, a
//! token shaped like a minted `LineageNodeId`, and the shortest and the longest
//! `LineageNodeIdentifier` the model admits), whether the domain holds a materialised graph,
//! which operation resolves the node, and — for the read that takes one — the instant the
//! request names. An identifier one character past the modelled maximum is refused as INPUT
//! instead, which is what bounds the rule on that side.
//!
//! Every assertion is made on the HTTP answer alone, through the harness every suite in this
//! crate drives the service with.

use crate::domain_project_lifecycle::urlencode;
use crate::harness::Emulator;
use crate::lineage_events::{dataset, post_event, run_event, with_datasets};
use serde_json::Value;
use std::time::{Duration, Instant};

/// The sentence the service answers a data lineage node it cannot find with, recorded from
/// AWS. Fixed text with no variable part, so it is written out here rather than built from
/// the case.
const RECORDED_NOT_FOUND_MESSAGE: &str =
    "The given LineageNode doesn't exist. Try creating LineageNode before accessing it.";

/// A GENEROUS deadline for the graph the clock owes a posted event: far longer than the
/// spans the service gives the steps of processing one, so a loaded host still reaches it.
/// The wait is for the CONDITION; this only bounds how long it is looked for.
const GRAPH_DEADLINE: Duration = Duration::from_secs(90);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The instant the fixture's event states.
const EVENT_TIME: &str = "2026-05-06T07:08:09Z";

/// An instant one second BEFORE the fixture's event: no version of its nodes was known as
/// of then.
const BEFORE_EVENT_TIME: &str = "2026-05-06T07:08:08Z";

/// The OpenLineage namespace the fixture's event names its things in.
const NAMESPACE: &str = "warehouse";

/// The job, the run and the datasets the fixture's event names.
const JOB_NAME: &str = "nightly-rollup";
const RUN_ID: &str = "7c1d0f8a-2b3c-4d5e-8f90-a1b2c3d4e5f6";
const INPUT_NAME: &str = "orders_raw";
const OUTPUT_NAME: &str = "orders_curated";

/// The path one node is read at (smithy_query operation="GetLineageNode"), with
/// `identifier` percent-encoded as a client puts a `@httpLabel` on the wire — a node
/// identifier carries separators of its own.
fn node_path(domain: &str, identifier: &str) -> String {
    format!(
        "/v2/domains/{domain}/lineage/nodes/{}",
        urlencode(identifier)
    )
}

/// The path one node's history is listed at (smithy_query
/// operation="ListLineageNodeHistory").
fn history_path(domain: &str, identifier: &str) -> String {
    format!("{}/history", node_path(domain, identifier))
}

/// The read of one node AS OF an instant: `eventTimestamp` is bound to the `timestamp`
/// query parameter (smithy_query operation="GetLineageNode").
fn node_path_as_of(domain: &str, identifier: &str, instant: &str) -> String {
    format!(
        "{}?timestamp={}",
        node_path(domain, identifier),
        urlencode(instant)
    )
}

/// Identifiers that satisfy `LineageNodeIdentifier` — a string of length 1..2086
/// (smithy_query shape="LineageNodeIdentifier") — and that the fixture's graph does not
/// name: one of each FORM the service publishes as a node's alternate id, one shaped like
/// the id it mints, and each bound of the modelled length.
fn well_formed_unknown_identifiers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a dataset's slash-joined alternate id",
            format!("{NAMESPACE}/absent_table"),
        ),
        (
            "a job's dotted alternate id",
            format!("{NAMESPACE}.absent-job"),
        ),
        (
            "a job run's alternate id",
            format!("{NAMESPACE}.absent-job/{RUN_ID}"),
        ),
        (
            // Shaped like the ids this service mints for a node, `^[a-zA-Z0-9_-]{1,36}$`
            // (smithy_query shape="LineageNodeId"), and carried by none of them.
            "a token shaped like a minted node id",
            "0absentlineagenode1".to_string(),
        ),
        (
            "the shortest identifier the model admits",
            "a".to_string(),
        ),
        (
            "the longest identifier the model admits",
            "z".repeat(2086),
        ),
    ]
}

/// The fixture's event: one COMPLETE OpenLineage run event naming a job, a run of it and
/// the datasets that run read and wrote.
fn fixture_event() -> Vec<u8> {
    let event = with_datasets(
        run_event(
            Some("COMPLETE"),
            RUN_ID,
            serde_json::json!({ "namespace": NAMESPACE, "name": JOB_NAME }),
            EVENT_TIME,
        ),
        vec![dataset(NAMESPACE, INPUT_NAME)],
        vec![dataset(NAMESPACE, OUTPUT_NAME)],
    );
    serde_json::to_vec(&event).expect("a JSON payload serializes")
}

/// Look again until `identifier` names a node of `domain`, or a generous deadline passes:
/// the graph is built by the CLOCK, so the wait is for that condition and never for a fixed
/// time.
async fn await_node(dz: &Emulator, domain: &str, identifier: &str) {
    let started = Instant::now();
    loop {
        let answer = dz
            .call("GET", &history_path(domain, identifier), None)
            .await;
        if answer.status == 200
            && answer
                .body
                .get("nodes")
                .and_then(Value::as_array)
                .is_some_and(|nodes| !nodes.is_empty())
        {
            return;
        }
        assert!(
            started.elapsed() < GRAPH_DEADLINE,
            "node {identifier:?} never came into being: last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A domain whose graph the fixture's event has already been materialised into, and the
/// identifier of the node it wrote.
async fn domain_with_a_graph(dz: &Emulator, name: &str) -> (String, String) {
    let domain = dz.available_domain(name).await;
    let posted = post_event(dz, &domain, &fixture_event(), None).await;
    assert_eq!(
        posted.status, 200,
        "posting the fixture's run event: expected 200, got {} {:?}",
        posted.status, posted.body
    );
    let output = format!("{NAMESPACE}/{OUTPUT_NAME}");
    await_node(dz, &domain, &output).await;
    (domain, output)
}

#[tokio::test]
async fn a_node_no_graph_names_is_refused_with_the_recorded_sentence() {
    let dz = Emulator::new();

    // One domain whose graph holds nodes and one that has never been posted an event: the
    // miss is the same in both, so the answer cannot depend on what the domain holds.
    let (built, output) = domain_with_a_graph(&dz, "lineage-node-miss-built").await;
    let fresh = dz.available_domain("lineage-node-miss-fresh").await;

    for (domain_label, domain) in [
        ("a domain with no lineage events", &fresh),
        ("a domain whose graph is built", &built),
    ] {
        for (id_label, identifier) in well_formed_unknown_identifiers() {
            assert_ne!(
                identifier, output,
                "case {id_label:?}: the fixture must not materialise the identifier under test"
            );
            // Every operation that resolves a node BY IDENTIFIER answers the same miss: the
            // read and the history listing beside it.
            for (operation, uri) in [
                ("GetLineageNode", node_path(domain, &identifier)),
                ("ListLineageNodeHistory", history_path(domain, &identifier)),
            ] {
                let answer = dz.call("GET", &uri, None).await;
                assert_eq!(
                    (
                        answer.status,
                        answer.error_code.clone(),
                        answer.s("message")
                    ),
                    (
                        404,
                        "ResourceNotFoundException".to_string(),
                        RECORDED_NOT_FOUND_MESSAGE.to_string()
                    ),
                    "case {domain_label:?}/{id_label:?}: {operation} on an identifier naming \
                     no node must answer the recorded miss, got {} {:?}",
                    answer.status,
                    answer.body
                );
            }
        }
    }

    // And the node the graph DOES name is still served, so the misses above are about the
    // identifier and not about the operations refusing everything.
    for (operation, uri) in [
        ("GetLineageNode", node_path(&built, &output)),
        ("ListLineageNodeHistory", history_path(&built, &output)),
    ] {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "{operation} on the materialised node {output:?} must be served, got {} {:?}",
            answer.status, answer.body
        );
    }
}

#[tokio::test]
async fn an_instant_no_version_of_a_node_reaches_is_the_same_miss() {
    let dz = Emulator::new();
    let (domain, output) = domain_with_a_graph(&dz, "lineage-node-miss-as-of").await;

    // Nothing was known about the node as of an instant every version of it is later than,
    // so the read of it AS OF then is the same miss, worded the same way.
    let before = dz
        .call(
            "GET",
            &node_path_as_of(&domain, &output, BEFORE_EVENT_TIME),
            None,
        )
        .await;
    assert_eq!(
        (before.status, before.error_code.clone(), before.s("message")),
        (
            404,
            "ResourceNotFoundException".to_string(),
            RECORDED_NOT_FOUND_MESSAGE.to_string()
        ),
        "case {BEFORE_EVENT_TIME:?}: a read before any version of {output:?} existed must \
         answer the recorded miss, got {} {:?}",
        before.status,
        before.body
    );

    // As of the instant the event stated, the node is there — so the miss above is about the
    // instant and not about the query parameter being refused.
    let at = dz
        .call("GET", &node_path_as_of(&domain, &output, EVENT_TIME), None)
        .await;
    assert_eq!(
        at.status, 200,
        "case {EVENT_TIME:?}: the node as of the event's own instant must be served, got {} {:?}",
        at.status, at.body
    );
}

#[tokio::test]
async fn an_identifier_past_the_modelled_length_is_refused_as_input() {
    let dz = Emulator::new();
    let domain = dz.available_domain("lineage-node-miss-too-long").await;

    // One character past `LineageNodeIdentifier`'s modelled maximum of 2086 (smithy_query
    // shape="LineageNodeIdentifier"): refused as INPUT, so the not-found sentence — which
    // answers only a well-formed identifier naming no node — is not what the caller sees.
    let too_long = "z".repeat(2087);
    for (operation, uri) in [
        ("GetLineageNode", node_path(&domain, &too_long)),
        ("ListLineageNodeHistory", history_path(&domain, &too_long)),
    ] {
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            (answer.status, answer.error_code.clone()),
            (400, "ValidationException".to_string()),
            "{operation} on an identifier past the modelled length must be refused as input, \
             got {} {:?}",
            answer.status,
            answer.body
        );
        assert_ne!(
            answer.s("message"),
            RECORDED_NOT_FOUND_MESSAGE,
            "{operation} on an identifier past the modelled length must not answer the \
             not-found sentence, got {:?}",
            answer.body
        );
    }
}
