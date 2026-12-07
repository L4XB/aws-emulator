// SPDX-License-Identifier: CC0-1.0

//! One rule about a mission profile's dataflow graph, asserted end to end over HTTP
//! through [`crate::scheduling_loop`]'s front door:
//!
//! an entry of `dataflowEdges` is ONE dataflow of a contact, so the two configs it names
//! are type-checked and not merely resolved — the source's capability must be one that
//! originates a dataflow and the destination's one that receives data from that source.
//! An edge outside those pairings is refused with `InvalidParameterException` (HTTP 431)
//! naming the capability types the end at fault admits, and nothing is stored or changed.
//!
//! The tables below sweep EVERY ordered pair of the model's eight `ConfigCapabilityType`
//! values (64 rows), not only the pairs an issue cited, plus the forms an edge can take
//! that the pairing rule is indifferent to: the same config at both ends, an end naming
//! one output NODE of a config rather than the config whole, an illegal edge beside legal
//! ones in a longer list, and the same graph arriving through `UpdateMissionProfile`.
//!
//! Because an entry of that graph is one dataflow of a contact, the last suite here
//! asserts the OTHER side of the same rule: every dataflow a contact flown through such a
//! graph reports is addressed by a `dataflowId` of its own, which every read of that
//! contact answers the same.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::scheduling_loop::{
    antenna_uplink_config_data, config_data_table, create_config, create_tracking_config, harness,
    harness_with_engine, is_uuid, send, spectrum_config, stock_ground_stations, Reply,
    RECORDING_BUCKET, STATION,
};

/// Every value of the model's `ConfigCapabilityType`.
///
/// Source: `smithy_query(query="shape", shape="ConfigCapabilityType",
/// model_path="services/service-com-amazonaws-groundstation-groundstation/smithy-model/\
/// com-amazonaws-groundstation-groundstation.json")` — the eight capability tokens, which
/// are also the eight members of `ConfigTypeData`.
const CAPABILITY_TYPES: &[&str] = &[
    "antenna-downlink",
    "antenna-downlink-demod-decode",
    "antenna-uplink",
    "dataflow-endpoint",
    "s3-recording",
    "telemetry-sink",
    "tracking",
    "uplink-echo",
];

/// The ordered `(source, destination)` capability pairs that form a dataflow.
///
/// Written out here rather than read from the service so the suite states the rule
/// independently of the code under test. Downlinked data — raw (`antenna-downlink`) or
/// demodulated and decoded by the service first — is carried to a dataflow endpoint of
/// the customer's VPC or written to their bucket; data the customer hands to a dataflow
/// endpoint is radiated by the antenna; and the echo of an uplink is carried back to a
/// dataflow endpoint. The capability types that take part at all are the model's own:
/// `Source$configDetails` is "Additional details for a Config, if type is
/// dataflow-endpoint or antenna-downlink-demod-decode", `Destination$configDetails` says
/// the same for a destination, and `ConfigDetails` carries `s3RecordingDetails`, "Details
/// for an S3 recording Config in a contact" (`smithy_query(query="shape",
/// shape="Source,Destination,ConfigDetails")`). The two types in no pair — `tracking` and
/// `telemetry-sink` — are the two a profile wires up through a member of its own
/// (`trackingConfigArn`, `telemetrySinkConfigArn`), never through the graph.
const DATAFLOWS: &[(&str, &str)] = &[
    ("antenna-downlink", "dataflow-endpoint"),
    ("antenna-downlink", "s3-recording"),
    ("antenna-downlink-demod-decode", "dataflow-endpoint"),
    ("antenna-downlink-demod-decode", "s3-recording"),
    ("dataflow-endpoint", "antenna-uplink"),
    ("uplink-echo", "dataflow-endpoint"),
];

/// The trailing segment a `ConfigArn` may carry after a config's uuid — one output node of
/// that config (`^arn:aws:groundstation:…:config/…/<uuid>(/.{1,256})?$`, the pattern on
/// `DataflowEdge`'s member).
const OUTPUT_NODE: &str = "I-Egress";

/// Whether `source` into `destination` is a dataflow, per [`DATAFLOWS`].
fn is_dataflow(source: &str, destination: &str) -> bool {
    DATAFLOWS
        .iter()
        .any(|(from, to)| *from == source && *to == destination)
}

/// The capability types a dataflow may be destined for from `source`, in [`DATAFLOWS`]
/// order.
fn destinations_from(source: &str) -> Vec<&'static str> {
    DATAFLOWS
        .iter()
        .filter(|(from, _)| *from == source)
        .map(|(_, to)| *to)
        .collect()
}

/// The capability types a dataflow can start at, in [`DATAFLOWS`] order.
fn dataflow_sources() -> Vec<&'static str> {
    let mut sources: Vec<&'static str> = Vec::new();
    for (from, _) in DATAFLOWS {
        if !sources.contains(from) {
            sources.push(from);
        }
    }
    sources
}

/// `types` quoted and joined the way a refusal lists them.
fn quoted(types: &[&str]) -> String {
    let quoted: Vec<String> = types.iter().map(|token| format!("\"{token}\"")).collect();
    match quoted.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, leading)) => format!("{} or {last}", leading.join(", ")),
    }
}

/// The refusal an edge out of `source` earns: the end at fault is the SOURCE when its
/// capability starts no dataflow, otherwise the destination, and the text names the types
/// that end admits.
fn expected_refusal(source: &str) -> String {
    let admissible = match destinations_from(source) {
        empty if empty.is_empty() => dataflow_sources(),
        destinations => destinations,
    };
    format!(
        "Invalid ARN provided. Config Type must be of type {}.",
        quoted(&admissible)
    )
}

/// One config of every capability type, keyed by that type, over a router whose account
/// is provisioned for uplink.
async fn configs_of_every_type(router: &MultiServiceRouter) -> BTreeMap<&'static str, String> {
    // `uplinkEchoConfig` references an antenna-uplink config by ARN, so one exists first.
    let (_, _, antenna_uplink_arn) = create_config(
        router,
        "edge-rules echo source",
        json!({"antennaUplinkConfig": antenna_uplink_config_data()}),
        None,
    )
    .await;

    let mut arns: BTreeMap<&'static str, String> = BTreeMap::new();
    for (config_type, config_data) in config_data_table(&antenna_uplink_arn) {
        let (_, created_type, arn) = create_config(
            router,
            &format!("edge-rules {config_type}"),
            config_data,
            None,
        )
        .await;
        assert_eq!(
            created_type, config_type,
            "setup {config_type}: CreateConfig reported another configType, got {created_type:?}"
        );
        arns.insert(config_type, arn);
    }
    assert_eq!(
        arns.len(),
        CAPABILITY_TYPES.len(),
        "setup: one config per capability type is needed, got {:?}",
        arns.keys()
    );
    arns
}

/// `CreateMissionProfile` carrying `edges`, against `tracking_arn`.
///
/// `pub(crate)` so a sibling suite asserting another rule about the same graph posts it
/// through one helper rather than a second copy of this body.
pub(crate) async fn create_profile(
    router: &MultiServiceRouter,
    name: &str,
    tracking_arn: &str,
    edges: Value,
) -> Reply {
    send(
        router,
        "POST",
        "/missionprofile",
        Some(json!({
            "name": name,
            "minimumViableContactDurationSeconds": 60,
            "dataflowEdges": edges,
            "trackingConfigArn": tracking_arn,
        })),
    )
    .await
}

/// Assert `reply` is this service's refusal of an edge out of a config of `source_type`.
fn assert_edge_refused(case: &str, reply: &Reply, source_type: &str) {
    assert_eq!(
        reply.status, 431,
        "case {case}: an edge that is no dataflow must answer 431, got {} {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "InvalidParameterException",
        "case {case}: wrong error shape, got {}",
        reply.body
    );
    assert_eq!(
        reply.string("message"),
        expected_refusal(source_type),
        "case {case}: the refusal must name the capability types the end at fault admits, \
         got {}",
        reply.field("message")
    );
    assert_eq!(
        reply.field("parameterName"),
        &json!("dataflowEdges"),
        "case {case}: the refusal must name the member at fault, got {}",
        reply.field("parameterName")
    );
    assert!(
        reply.field("missionProfileId").is_null(),
        "case {case}: a refused create must mint no profile, got {}",
        reply.body
    );
}

/// The ids `ListMissionProfiles` holds, sorted.
///
/// `pub(crate)` so a sibling suite asserting that a refused write stored nothing reads the
/// store the same way.
pub(crate) async fn listed_profile_ids(router: &MultiServiceRouter) -> Vec<String> {
    let list = send(router, "GET", "/missionprofile", None).await;
    assert_eq!(
        list.status, 200,
        "ListMissionProfiles: expected 200, got {} {}",
        list.status, list.body
    );
    let mut ids: Vec<String> = list
        .field("missionProfileList")
        .as_array()
        .expect("missionProfileList is a list")
        .iter()
        .map(|item| {
            item.get("missionProfileId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn every_capability_pair_is_admitted_as_a_dataflow_edge_only_if_it_is_a_dataflow() {
    let router = harness();
    let arns = configs_of_every_type(&router).await;
    let tracking_arn = arns["tracking"].clone();

    let mut created: Vec<String> = Vec::new();
    for source_type in CAPABILITY_TYPES {
        for destination_type in CAPABILITY_TYPES {
            let case = format!("{source_type} -> {destination_type}");
            let edges = json!([[arns[*source_type], arns[*destination_type]]]);
            let reply = create_profile(
                &router,
                &format!("edge {source_type} to {destination_type}"),
                &tracking_arn,
                edges.clone(),
            )
            .await;

            if !is_dataflow(source_type, destination_type) {
                assert_edge_refused(&case, &reply, source_type);
                continue;
            }

            assert_eq!(
                reply.status, 200,
                "case {case}: a dataflow must be accepted, got {} {}",
                reply.status, reply.body
            );
            let id = reply.string("missionProfileId");
            created.push(id.clone());

            // Round trip: the graph a read reports is the one that was created.
            let read = send(&router, "GET", &format!("/missionprofile/{id}"), None).await;
            assert_eq!(
                read.status, 200,
                "case {case}: expected GetMissionProfile 200, got {} {}",
                read.status, read.body
            );
            assert_eq!(
                read.field("dataflowEdges"),
                &edges,
                "case {case}: the stored graph must be the one created, got {}",
                read.field("dataflowEdges")
            );
        }
    }

    assert_eq!(
        created.len(),
        DATAFLOWS.len(),
        "case sweep: exactly the dataflow pairings may be stored, got {created:?}"
    );
    created.sort();
    assert_eq!(
        listed_profile_ids(&router).await,
        created,
        "case sweep: a refused create must leave no profile behind"
    );
}

#[tokio::test]
async fn an_edge_naming_one_config_at_both_ends_is_never_a_dataflow() {
    let router = harness();
    let arns = configs_of_every_type(&router).await;
    let tracking_arn = arns["tracking"].clone();

    for config_type in CAPABILITY_TYPES {
        let case = format!("self edge {config_type}");
        let arn = arns[*config_type].clone();
        let reply = create_profile(
            &router,
            &format!("self edge {config_type}"),
            &tracking_arn,
            json!([[arn, arn]]),
        )
        .await;
        assert_edge_refused(&case, &reply, config_type);
    }

    // The two instances the issue cited, with their text spelled out rather than derived:
    // the config a profile wires through `trackingConfigArn` is no dataflow node at all,
    // and two downlink configs are a source with no destination.
    let tracking_self = create_profile(
        &router,
        "tracking at both ends",
        &tracking_arn,
        json!([[tracking_arn, tracking_arn]]),
    )
    .await;
    assert_eq!(
        tracking_self.string("message"),
        "Invalid ARN provided. Config Type must be of type \"antenna-downlink\", \
         \"antenna-downlink-demod-decode\", \"dataflow-endpoint\" or \"uplink-echo\".",
        "case tracking-at-both-ends: unexpected refusal text, got {}",
        tracking_self.body
    );
    let downlink_arn = arns["antenna-downlink"].clone();
    let downlink_self = create_profile(
        &router,
        "downlink at both ends",
        &tracking_arn,
        json!([[downlink_arn, downlink_arn]]),
    )
    .await;
    assert_eq!(
        downlink_self.string("message"),
        "Invalid ARN provided. Config Type must be of type \"dataflow-endpoint\" or \
         \"s3-recording\".",
        "case downlink-at-both-ends: unexpected refusal text, got {}",
        downlink_self.body
    );

    assert!(
        listed_profile_ids(&router).await.is_empty(),
        "case self-edges: no profile may have been stored"
    );
}

#[tokio::test]
async fn the_pairing_rule_holds_whatever_form_the_edge_list_takes() {
    let router = harness();
    let arns = configs_of_every_type(&router).await;
    let tracking_arn = arns["tracking"].clone();
    let demod_arn = arns["antenna-downlink-demod-decode"].clone();
    let downlink_arn = arns["antenna-downlink"].clone();
    let endpoint_arn = arns["dataflow-endpoint"].clone();
    let recording_arn = arns["s3-recording"].clone();
    let uplink_arn = arns["antenna-uplink"].clone();

    /// One row: the case, the `dataflowEdges` it sends, and the capability type of the
    /// source of the edge at fault (`None` when every edge is a dataflow).
    struct Row {
        case: &'static str,
        edges: Value,
        refused_source: Option<&'static str>,
    }

    // Rows differ along the number of edges, which edge in the list is at fault, and
    // whether an end names a config whole or one output NODE of it.
    let rows = vec![
        Row {
            case: "an empty graph",
            edges: json!([]),
            refused_source: None,
        },
        Row {
            case: "one dataflow in each direction, plus a recording",
            edges: json!([
                [downlink_arn, endpoint_arn],
                [endpoint_arn, uplink_arn],
                [demod_arn, recording_arn],
            ]),
            refused_source: None,
        },
        Row {
            case: "an output node of a demod-decode config into a dataflow endpoint",
            edges: json!([[format!("{demod_arn}/{OUTPUT_NODE}"), endpoint_arn]]),
            refused_source: None,
        },
        Row {
            case: "an output node of a config that is no dataflow node",
            edges: json!([[format!("{tracking_arn}/{OUTPUT_NODE}"), endpoint_arn]]),
            refused_source: Some("tracking"),
        },
        Row {
            case: "an output node of a downlink config into another downlink config",
            edges: json!([[format!("{demod_arn}/{OUTPUT_NODE}"), downlink_arn]]),
            refused_source: Some("antenna-downlink-demod-decode"),
        },
        Row {
            case: "an illegal edge after two legal ones",
            edges: json!([
                [downlink_arn, endpoint_arn],
                [endpoint_arn, uplink_arn],
                [recording_arn, endpoint_arn],
            ]),
            refused_source: Some("s3-recording"),
        },
        Row {
            case: "an illegal edge before a legal one",
            edges: json!([
                [endpoint_arn, recording_arn],
                [downlink_arn, endpoint_arn],
            ]),
            refused_source: Some("dataflow-endpoint"),
        },
    ];

    let mut created: Vec<String> = Vec::new();
    for row in &rows {
        let reply = create_profile(
            &router,
            &format!("form {}", created.len()),
            &tracking_arn,
            row.edges.clone(),
        )
        .await;
        match row.refused_source {
            Some(source_type) => assert_edge_refused(row.case, &reply, source_type),
            None => {
                assert_eq!(
                    reply.status, 200,
                    "case {}: a graph of dataflows must be accepted, got {} {}",
                    row.case, reply.status, reply.body
                );
                let id = reply.string("missionProfileId");
                let read = send(&router, "GET", &format!("/missionprofile/{id}"), None).await;
                assert_eq!(
                    read.field("dataflowEdges"),
                    &row.edges,
                    "case {}: the stored graph must be the one created, got {}",
                    row.case,
                    read.field("dataflowEdges")
                );
                created.push(id);
            }
        }
    }

    created.sort();
    assert_eq!(
        listed_profile_ids(&router).await,
        created,
        "case forms: only the graphs made of dataflows may be stored"
    );
}

#[tokio::test]
async fn an_update_cannot_leave_a_profile_holding_a_graph_a_create_would_refuse() {
    let router = harness();
    let arns = configs_of_every_type(&router).await;
    let tracking_arn = arns["tracking"].clone();
    let downlink_arn = arns["antenna-downlink"].clone();
    let endpoint_arn = arns["dataflow-endpoint"].clone();
    let recording_arn = arns["s3-recording"].clone();
    let uplink_arn = arns["antenna-uplink"].clone();

    let legal_graph = json!([[downlink_arn, endpoint_arn]]);
    let created = create_profile(
        &router,
        "update subject",
        &tracking_arn,
        legal_graph.clone(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected CreateMissionProfile 200, got {} {}",
        created.status, created.body
    );
    let id = created.string("missionProfileId");

    // Rows differ along which end of the edge is at fault and how many edges the update
    // carries; each must leave the stored graph exactly as it was.
    let refusals: Vec<(&str, &str, Value)> = vec![
        (
            "a config that is no dataflow node",
            "tracking",
            json!([[tracking_arn, tracking_arn]]),
        ),
        (
            "two downlinks",
            "antenna-downlink",
            json!([[downlink_arn, downlink_arn]]),
        ),
        (
            "a recording as the source",
            "s3-recording",
            json!([[recording_arn, endpoint_arn]]),
        ),
        (
            "an illegal edge beside a legal one",
            "antenna-uplink",
            json!([[downlink_arn, endpoint_arn], [uplink_arn, endpoint_arn]]),
        ),
    ];

    for (case, source_type, edges) in &refusals {
        let reply = send(
            &router,
            "PUT",
            &format!("/missionprofile/{id}"),
            Some(json!({"dataflowEdges": edges})),
        )
        .await;
        assert_edge_refused(case, &reply, source_type);

        let read = send(&router, "GET", &format!("/missionprofile/{id}"), None).await;
        assert_eq!(
            read.field("dataflowEdges"),
            &legal_graph,
            "case {case}: a refused update must leave the stored graph alone, got {}",
            read.field("dataflowEdges")
        );
    }

    // An update whose graph IS made of dataflows goes through, so the refusals above are
    // about the pairing and not about updating the member at all.
    let accepted_graph = json!([[endpoint_arn, uplink_arn], [downlink_arn, recording_arn]]);
    let accepted = send(
        &router,
        "PUT",
        &format!("/missionprofile/{id}"),
        Some(json!({"dataflowEdges": accepted_graph})),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case accepted-update: expected 200, got {} {}",
        accepted.status, accepted.body
    );
    let read = send(&router, "GET", &format!("/missionprofile/{id}"), None).await;
    assert_eq!(
        read.field("dataflowEdges"),
        &accepted_graph,
        "case accepted-update: the stored graph must be the one the update carried, got {}",
        read.field("dataflowEdges")
    );
}

/// One dataflow edge of the graph the `dataflowId` suite builds: what makes the row
/// different from the others, and the `dataflowEdges` entry it sends.
struct IdRow {
    case: &'static str,
    edge: Value,
}

/// The key prefix the `s3RecordingConfig` of that graph records under.
const ID_RECORDING_PREFIX: &str = "data/{satellite_id}/{year}";

/// Every `dataflowId` of `body`'s `dataflowList`, in the order the read reported them.
///
/// A dataflow that carried no id at all fails the read here rather than later, so an
/// absent member is never mistaken for an id that differs.
fn dataflow_ids(body: &Value, case: &str) -> Vec<String> {
    body.get("dataflowList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: dataflowList must be a list, got {body}"))
        .iter()
        .map(|detail| {
            detail
                .get("dataflowId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case}: every dataflow carries a dataflowId, got {detail}")
                })
                .to_string()
        })
        .collect()
}

/// `DescribeContact`, asserting it answered.
async fn describe_contact(router: &MultiServiceRouter, contact_id: &str, case: &str) -> Value {
    let reply = send(router, "GET", &format!("/contact/{contact_id}"), None).await;
    assert_eq!(
        reply.status, 200,
        "case {case}: DescribeContact expected 200, got {} {}",
        reply.status, reply.body
    );
    reply.body
}

#[tokio::test]
async fn every_dataflow_of_a_contacts_pass_is_addressed_by_a_uuid_of_its_own() {
    let (router, engine) = harness_with_engine();
    stock_ground_stations(&engine, STATION);

    let (_, _, downlink_arn) = create_config(
        &router,
        "dataflow ids downlink",
        json!({"antennaDownlinkConfig": {"spectrumConfig": spectrum_config(7812.5, 30.5)}}),
        None,
    )
    .await;
    let (_, _, demod_arn) = create_config(
        &router,
        "dataflow ids demod-decode",
        json!({"antennaDownlinkDemodDecodeConfig": {
            "spectrumConfig": spectrum_config(7820.5, 40.5),
            "demodulationConfig": {"unvalidatedJSON": "{}"},
            "decodeConfig": {"unvalidatedJSON": "{}"},
        }}),
        None,
    )
    .await;
    // This router mounts no S3, so nothing is known about the bucket and the create
    // proceeds — exactly as `crate::scheduling_loop` documents for `RECORDING_BUCKET`.
    let (_, _, recording_arn) = create_config(
        &router,
        "dataflow ids recording",
        json!({"s3RecordingConfig": {
            "bucketArn": format!("arn:aws:s3:::{RECORDING_BUCKET}"),
            "roleArn": format!(
                "arn:aws:iam::{}:role/GroundStationS3Role",
                engine::emulator_account_id()
            ),
            "prefix": ID_RECORDING_PREFIX,
        }}),
        None,
    )
    .await;
    let tracking_arn = create_tracking_config(&router, "dataflow ids tracking").await;

    // Rows differ along the capability the dataflow starts at, whether an end names the
    // config whole or one output NODE of it, and whether an earlier edge of the same graph
    // already wires the very same pair of ARNs.
    let rows = [
        IdRow {
            case: "a raw downlink into a recording",
            edge: json!([downlink_arn, recording_arn]),
        },
        IdRow {
            case: "one output node of a demod-decode config into the same recording",
            edge: json!([format!("{demod_arn}/{OUTPUT_NODE}"), recording_arn]),
        },
        IdRow {
            case: "the first pair wired a second time",
            edge: json!([downlink_arn, recording_arn]),
        },
    ];

    let created = create_profile(
        &router,
        "dataflow ids",
        &tracking_arn,
        Value::Array(rows.iter().map(|row| row.edge.clone()).collect()),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: a graph of dataflows must be accepted, got {} {}",
        created.status, created.body
    );
    let profile_id = created.string("missionProfileId");
    let profile = send(&router, "GET", &format!("/missionprofile/{profile_id}"), None).await;
    assert_eq!(
        profile.status, 200,
        "setup: expected GetMissionProfile 200, got {} {}",
        profile.status, profile.body
    );
    let profile_arn = profile.string("missionProfileArn");

    // Two contacts flown through that ONE wiring, each at a window of its own, so the ids
    // of a pass can be told apart from the ids of another pass through the same graph.
    let first_start = 1_900_000_000_i64;
    let mut per_contact: Vec<(String, Vec<String>)> = Vec::new();
    for pass in 0..2_i64 {
        let case = format!("pass {pass}");
        let start = first_start + pass * 86_400;
        let reserved = send(
            &router,
            "POST",
            "/contact",
            Some(json!({
                "missionProfileArn": profile_arn,
                "groundStation": STATION,
                "startTime": start,
                "endTime": start + 600,
            })),
        )
        .await;
        assert_eq!(
            reserved.status, 200,
            "case {case}: ReserveContact expected 200, got {} {}",
            reserved.status, reserved.body
        );
        let contact_id = reserved.string("contactId");

        let described = describe_contact(&router, &contact_id, &case).await;
        let ids = dataflow_ids(&described, &case);
        assert_eq!(
            ids.len(),
            rows.len(),
            "case {case}: expected one dataflow per edge of the wiring ({}), got {ids:?}",
            rows.len()
        );

        // Each dataflow is addressed by a `Uuid` of its own: spelled as the model requires,
        // and distinct from every other dataflow of the same pass — including the edge that
        // wires the same pair of configs a second time.
        for (row, id) in rows.iter().zip(&ids) {
            assert!(
                is_uuid(id),
                "case {case} / {}: a dataflowId must be a lowercase hyphenated uuid, got \
                 {id:?}",
                row.case
            );
        }
        let distinct: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case}: each dataflow of a pass takes an id of its own, got {ids:?}"
        );

        // A read reports those ids; it does not mint them. Reading again, and reading the
        // contact's version, answers the very same ids.
        let again = describe_contact(&router, &contact_id, &case).await;
        assert_eq!(
            dataflow_ids(&again, &case),
            ids,
            "case {case}: a second read must report the same dataflow ids, got {again}"
        );
        let version = send(
            &router,
            "GET",
            &format!("/contact/{contact_id}/versions/1"),
            None,
        )
        .await;
        assert_eq!(
            version.status, 200,
            "case {case}: DescribeContactVersion expected 200, got {} {}",
            version.status, version.body
        );
        assert_eq!(
            dataflow_ids(&version.body, &case),
            ids,
            "case {case}: the version of a contact reports the dataflow ids of its pass, got {}",
            version.body
        );

        per_contact.push((contact_id, ids));
    }

    // Two passes through one wiring fly dataflows of their own, so no id names a dataflow
    // of both.
    let (first_contact, first_ids) = &per_contact[0];
    let (second_contact, second_ids) = &per_contact[1];
    let shared: Vec<&String> = first_ids
        .iter()
        .filter(|id| second_ids.contains(id))
        .collect();
    assert!(
        shared.is_empty(),
        "case two passes: contacts {first_contact} and {second_contact} are flown through one \
         wiring but fly dataflows of their own, got shared ids {shared:?}"
    );

    // A wiring with no dataflow in it gives a contact no dataflow to address.
    let bare_profile = create_profile(&router, "no dataflow ids", &tracking_arn, json!([])).await;
    assert_eq!(
        bare_profile.status, 200,
        "case no edges: expected CreateMissionProfile 200, got {} {}",
        bare_profile.status, bare_profile.body
    );
    let bare_id = bare_profile.string("missionProfileId");
    let bare_read = send(&router, "GET", &format!("/missionprofile/{bare_id}"), None).await;
    let bare_arn = bare_read.string("missionProfileArn");
    let bare_start = first_start + 3 * 86_400;
    let bare_contact = send(
        &router,
        "POST",
        "/contact",
        Some(json!({
            "missionProfileArn": bare_arn,
            "groundStation": STATION,
            "startTime": bare_start,
            "endTime": bare_start + 600,
        })),
    )
    .await;
    assert_eq!(
        bare_contact.status, 200,
        "case no edges: ReserveContact expected 200, got {} {}",
        bare_contact.status, bare_contact.body
    );
    let bare_described =
        describe_contact(&router, &bare_contact.string("contactId"), "no edges").await;
    assert_eq!(
        bare_described.get("dataflowList"),
        Some(&json!([])),
        "case no edges: a wiring with no dataflow leaves the contact nothing to address, got \
         {bare_described}"
    );
}
