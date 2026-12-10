// SPDX-License-Identifier: CC0-1.0

//! What a MULTIPLEX-shaped and a multiplex-PROGRAM-shaped response of this
//! service carry, end to end over the restJson1 wire: the multiplex's output
//! destinations and its passthrough interfaces, the packet identifiers the
//! service allocates a program, the channel a program reports and the pipelines
//! it reports a detail for, and the alerts a multiplex with none answers with.
//!
//! Every test drives the service the way a client does — through
//! `MultiServiceRouter::dispatch` with real HTTP requests — so what is asserted
//! is the emulator's wire behaviour, not an internal function's return value.
//!
//! The suites are TABLES spanning what each rule generalises over: the OPERATION
//! that answers the body (every one that answers a multiplex, every one that
//! answers a program), the lifecycle state the multiplex is in, how many
//! programs it holds and which PID block a program was allocated. One recorded
//! call is ONE row of them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::multiplex_deletion::delete_multiplex;
use crate::multiplex_lifecycle::{
    assert_no_output_destinations, create_body, created, multiplex_once_in,
    settings, MULTIPLEXES,
};
use crate::multiplex_program_deletion::{delete_program, DELETE_ACCEPTED};
use crate::multiplex_program_update::update_program;
use crate::multiplex_programs::{create_program, describe_program, multiplex, program_settings};
use crate::multiplex_start::{start_multiplex, ZONES};
use crate::multiplex_stop::stop_multiplex;
use crate::wire::{call, error_code, medialive};

/// The two availability zones every multiplex here is created in — which is how
/// many PIPELINES it runs, one per zone, and so how many per-pipeline details a
/// program of it reports.
const PIPELINES: usize = ZONES as usize;

/// The `MultiplexSettings` every multiplex of this suite is created with: values
/// well inside their ranges, since nothing here is about the settings.
fn multiplex_settings() -> Value {
    settings(5_000_000, 1)
}

/// A multiplex created under `name`, as its minted id.
async fn a_multiplex(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let multiplex = created(
        router,
        case,
        create_body(name, &format!("token-{name}"), multiplex_settings()),
    )
    .await;
    multiplex["id"].as_str().unwrap_or_default().to_string()
}

/// Assert that `multiplex` reports NO passthrough interface: the member is on
/// the wire holding none, whatever the multiplex is doing — nothing in this
/// service creates a passthrough interface, so no multiplex has one.
fn assert_no_passthrough_interfaces(case: &str, multiplex: &Value) {
    assert_eq!(
        multiplex["passthroughInterfaces"],
        json!([]),
        "case {case:?}: expected the member on the wire holding no interface, got {:?}",
        multiplex["passthroughInterfaces"]
    );
}

/// RULE: every response that answers a MULTIPLEX reports that multiplex's output
/// destinations and its passthrough interfaces as LISTS a client reads rather
/// than as missing keys — and both hold nothing, for every multiplex and in every
/// state: a destination entry is a MediaConnect entitlement, which is a resource
/// of the MediaConnect service and which nothing here grants, and no multiplex of
/// this emulator passes an interface through.
///
/// The rows are EVERY operation of this service that answers a multiplex body,
/// each exercised in a state that operation accepts, and a multiplex with and
/// without a program — which is what the rule generalises over.
#[tokio::test]
async fn every_multiplex_response_reports_its_destinations_and_passthrough_interfaces() {
    let router = medialive();

    // The create's own answer, the one a caller reads before the multiplex has
    // come up at all.
    let creating = created(
        &router,
        "CreateMultiplex",
        create_body("creating", "token-creating", multiplex_settings()),
    )
    .await;
    assert_eq!(
        creating["state"],
        json!("CREATING"),
        "case \"CreateMultiplex\": expected a new multiplex to be CREATING, got {creating}"
    );
    assert_no_output_destinations("CreateMultiplex", &creating);
    assert_no_passthrough_interfaces("CreateMultiplex", &creating);

    // And every operation that answers a multiplex which HAS come up. Each row
    // gets a multiplex of its own, driven into the state its operation accepts.
    for (case, holds_a_program) in [
        ("a multiplex with no program", false),
        ("a multiplex holding a program", true),
    ] {
        let describe_id = a_multiplex(&router, case, &format!("described-{holds_a_program}")).await;
        if holds_a_program {
            let (status, program) = create_program(
                &router,
                &describe_id,
                "news",
                "token-news",
                program_settings(1),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: CreateMultiplexProgram: expected 201, got {status}: {program}"
            );
        }
        let described = multiplex_once_in(&router, case, &describe_id, "IDLE").await;
        assert_no_output_destinations(case, &described);
        assert_no_passthrough_interfaces(case, &described);

        // The update answers that same multiplex object under its `multiplex`
        // member.
        let (status, updated) = call(
            &router,
            "PUT",
            &format!("{MULTIPLEXES}/{describe_id}"),
            Some(json!({ "name": "renamed" })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateMultiplex: expected 200, got {status}: {updated}"
        );
        let updated = updated["multiplex"].clone();
        assert_no_output_destinations(case, &updated);
        assert_no_passthrough_interfaces(case, &updated);

        // The three lifecycle answers: the start accepts an IDLE multiplex, the
        // stop one that is RUNNING, and the delete one that has stopped again.
        let (status, started) = start_multiplex(&router, &describe_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: StartMultiplex: expected 202, got {status}: {started}"
        );
        assert_no_output_destinations(case, &started);
        assert_no_passthrough_interfaces(case, &started);

        multiplex_once_in(&router, case, &describe_id, "RUNNING").await;
        let (status, stopped) = stop_multiplex(&router, &describe_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: StopMultiplex: expected 202, got {status}: {stopped}"
        );
        assert_no_output_destinations(case, &stopped);
        assert_no_passthrough_interfaces(case, &stopped);

        multiplex_once_in(&router, case, &describe_id, "IDLE").await;
        let (status, deleted) = delete_multiplex(&router, &describe_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: DeleteMultiplex: expected 202, got {status}: {deleted}"
        );
        assert_no_output_destinations(case, &deleted);
        assert_no_passthrough_interfaces(case, &deleted);
    }

    // The LISTING is the one reader that answers neither: its entries are the
    // `MultiplexSummary` shape, which declares no such member.
    let (status, listing) = call(&router, "GET", MULTIPLEXES, None).await;
    assert_eq!(
        status, 200,
        "case \"ListMultiplexes\": expected 200, got {status}: {listing}"
    );
    let summaries = listing["multiplexes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !summaries.is_empty(),
        "case \"ListMultiplexes\": expected the account's multiplexes, got {listing}"
    );
    for summary in summaries {
        for member in ["destinations", "passthroughInterfaces"] {
            assert_eq!(
                summary[member],
                Value::Null,
                "case \"ListMultiplexes\": expected no {member} on a summary, got {summary}"
            );
        }
    }
}

/// The inclusive range a transport-stream packet identifier of this service is
/// published within: "Valid values are 32 (or 0x20)..8182 (or 0x1ff6)"
/// (`smithy_query(query="doc", shape="M2tsSettings", member="VideoPid")`, the
/// same sentence on every other PID member the model documents a range for).
const PACKET_IDENTIFIER_RANGE: (i64, i64) = (32, 8_182);

/// How many consecutive identifiers one program of a multiplex is allocated:
/// one per identifier its map reports, which is what makes the block of the
/// program after it start this far along.
const BLOCK: i64 = 73;

/// The packet identifiers the program holding the `block`th PID block of its
/// multiplex is allocated, as the recorded allocation makes them: the program's
/// table and its video first, then one identifier per single-valued member and
/// one RUN per multi-valued member, packed into consecutive identifiers from the
/// lowest the published range allows.
///
/// Written out member by member rather than derived, because the allocation is
/// recorded behaviour: the model declares the members of
/// `MultiplexProgramPacketIdentifiersMap` and publishes no allocation for them.
fn allocated(block: i64) -> Value {
    let base = PACKET_IDENTIFIER_RANGE.0 + BLOCK * block;
    let pid = |offset: i64| base + offset;
    let run = |offset: i64, count: i64| -> Vec<i64> { (0..count).map(|n| pid(offset + n)).collect() };
    json!({
        "pmtPid": pid(0),
        "videoPid": pid(1),
        // "When no value is given, the encoder will assign the same value as the
        // Video PID" (`smithy_query(query="doc", shape="M2tsSettings",
        // member="PcrPid")`).
        "pcrPid": pid(1),
        "scte35Pid": pid(2),
        "etvPlatformPid": pid(3),
        "etvSignalPid": pid(4),
        "timedMetadataPid": pid(5),
        "privateMetadataPid": pid(6),
        "ecmPid": pid(7),
        "smpte2038Pid": pid(8),
        "aribCaptionsPid": pid(9),
        "audioPids": run(10, 16),
        "dvbSubPids": run(26, 20),
        "scte27Pids": run(46, 10),
        "klvDataPids": run(56, 16),
        // Both members name the one DVB teletext stream of the program, so both
        // report the same identifier.
        "dvbTeletextPid": pid(72),
        "dvbTeletextPids": run(72, 1),
    })
}

/// RULE: the service allocates a program the packet identifiers its streams and
/// its tables occupy in its multiplex's transport stream when the program is
/// created — a PACKED BLOCK of consecutive identifiers from the lowest the
/// published PID range allows, holding one identifier per single-valued member of
/// the map and a RUN per multi-valued one, so a client with several audio tracks
/// or subtitle streams has one PID per stream to address — and every read of that
/// program reports those same identifiers.
///
/// The rows differ along WHICH block a program holds: the first program of a
/// multiplex, the programs after it, and the first program of a second,
/// independent multiplex, which is allocated the first block again.
#[tokio::test]
async fn a_program_is_allocated_a_packed_block_of_packet_identifiers() {
    let router = medialive();

    for (case, multiplex_name, programs) in [
        ("the first program of a multiplex", "one", 1usize),
        ("three programs of one multiplex", "three", 3),
        ("the first program of another multiplex", "another", 1),
    ] {
        let multiplex_id = multiplex(&router, case, multiplex_name).await;
        for index in 0..programs {
            let program_name = format!("program-{index}");
            let (status, created) = create_program(
                &router,
                &multiplex_id,
                &program_name,
                &format!("token-{multiplex_name}-{index}"),
                program_settings(index as i64 + 1),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}/{program_name}: CreateMultiplexProgram: expected 201, \
                 got {status}: {created}"
            );
            // The program created `index`th holds the `index`th block of its own
            // multiplex's transport stream.
            let expected = allocated(index as i64);
            assert_eq!(
                created["packetIdentifiersMap"], expected,
                "case {case:?}/{program_name}: expected the identifiers of block {index} \
                 ({expected}), got {:?}",
                created["packetIdentifiersMap"]
            );
            // Every identifier of it is inside the published range, and a read of
            // the program reports the allocation rather than making one.
            for identifier in flattened(&created["packetIdentifiersMap"]) {
                assert!(
                    (PACKET_IDENTIFIER_RANGE.0..=PACKET_IDENTIFIER_RANGE.1).contains(&identifier),
                    "case {case:?}/{program_name}: expected every identifier inside \
                     {PACKET_IDENTIFIER_RANGE:?}, got {identifier}"
                );
            }
            let (status, described) = describe_program(&router, &multiplex_id, &program_name).await;
            assert_eq!(
                status, 200,
                "case {case:?}/{program_name}: DescribeMultiplexProgram: expected 200, \
                 got {status}: {described}"
            );
            assert_eq!(
                described["packetIdentifiersMap"], expected,
                "case {case:?}/{program_name}: expected a read to report the allocation, \
                 got {described}"
            );
        }
    }
}

/// Every identifier a packet-identifier map reports, scalars and runs alike.
fn flattened(map: &Value) -> Vec<i64> {
    let mut identifiers = Vec::new();
    for (_, value) in map.as_object().cloned().unwrap_or_default() {
        match value {
            Value::Array(entries) => {
                identifiers.extend(entries.iter().filter_map(Value::as_i64));
            }
            other => identifiers.extend(other.as_i64()),
        }
    }
    identifiers
}

/// RULE: every response that answers a multiplex PROGRAM reports the channel
/// that program is bound to — the empty string while no channel sends its output
/// to it, which is the member on the wire holding no channel rather than a
/// missing key — and one `PipelineDetails` entry per PIPELINE of the multiplex
/// that holds it, each naming that pipeline and no active channel pipeline, since
/// this emulator ingests nothing.
///
/// The rows are EVERY operation of this service that answers a program, which is
/// what the rule generalises over: the create, the describe, the listing's
/// summary (which carries the channel and not the details), the update and the
/// delete.
#[tokio::test]
async fn every_program_response_reports_its_channel_and_its_pipeline_details() {
    let router = medialive();
    let multiplex_id = multiplex(&router, "unbound", "programmed").await;

    let expected_details = json!([
        { "pipelineId": "0", "activeChannelPipeline": "" },
        { "pipelineId": "1", "activeChannelPipeline": "" },
    ]);
    assert_eq!(
        expected_details.as_array().map(Vec::len),
        Some(PIPELINES),
        "the expectation covers one detail per pipeline of the multiplex"
    );

    let (status, program) = create_program(
        &router,
        &multiplex_id,
        "news",
        "token-news",
        program_settings(1),
    )
    .await;
    assert_eq!(
        status, 201,
        "case \"CreateMultiplexProgram\": expected 201, got {status}: {program}"
    );

    let (status, described) = describe_program(&router, &multiplex_id, "news").await;
    assert_eq!(
        status, 200,
        "case \"DescribeMultiplexProgram\": expected 200, got {status}: {described}"
    );

    let (status, updated) = update_program(
        &router,
        &multiplex_id,
        "news",
        Some(program_settings(2)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"UpdateMultiplexProgram\": expected 200, got {status}: {updated}"
    );

    let (status, listing) = call(
        &router,
        "GET",
        &format!("{MULTIPLEXES}/{multiplex_id}/programs"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"ListMultiplexPrograms\": expected 200, got {status}: {listing}"
    );
    let summary = listing["multiplexPrograms"][0].clone();

    let (status, deleted) = delete_program(&router, &multiplex_id, "news").await;
    assert_eq!(
        status, DELETE_ACCEPTED,
        "case \"DeleteMultiplexProgram\": expected {DELETE_ACCEPTED}, got {status}: {deleted}"
    );

    // (the operation, its answer, whether that answer carries the per-pipeline
    //  details — the listing's entries are the summary shape, which declares
    //  only the program's name and its channel)
    for (case, body, carries_details) in [
        ("CreateMultiplexProgram", &program, true),
        ("DescribeMultiplexProgram", &described, true),
        ("UpdateMultiplexProgram", &updated, true),
        ("ListMultiplexPrograms", &summary, false),
        ("DeleteMultiplexProgram", &deleted, true),
    ] {
        assert_eq!(
            body["channelId"],
            json!(""),
            "case {case:?}: expected the member on the wire holding no channel, got {:?}",
            body["channelId"]
        );
        if carries_details {
            assert_eq!(
                body["pipelineDetails"], expected_details,
                "case {case:?}: expected one detail per pipeline of the multiplex, got {:?}",
                body["pipelineDetails"]
            );
        } else {
            assert_eq!(
                body["pipelineDetails"],
                Value::Null,
                "case {case:?}: expected no pipeline details on a summary, got {body}"
            );
        }
    }
}

/// RULE: a multiplex's alert listing answers 200 with an EMPTY list for a
/// multiplex the account holds that has raised no alert — whatever lifecycle
/// state that multiplex is in, including after a delete has been accepted for it,
/// since its record stays readable — and the modelled 404 `NotFoundException`
/// only for a `MultiplexId` the account holds no multiplex for. A 404 means "no
/// such multiplex", never "no alerts".
///
/// The rows are the lifecycle states a multiplex with no program — which is a
/// multiplex nothing can be wrong about — can be read in, which is what the rule
/// generalises over.
#[tokio::test]
async fn a_multiplex_with_no_alert_answers_an_empty_list_in_every_state() {
    let router = medialive();
    let multiplex_id = a_multiplex(&router, "alerted", "quiet").await;

    // The states one multiplex passes through, in the order it passes through
    // them: the read is taken in each.
    let mut states: Vec<&str> = vec!["CREATING"];
    assert_empty_alerts(&router, "CREATING", &multiplex_id).await;

    for (state, driven) in [
        ("IDLE", None),
        ("RUNNING", Some("start")),
        ("DELETING", Some("delete")),
    ] {
        match driven {
            Some("start") => {
                let (status, started) = start_multiplex(&router, &multiplex_id).await;
                assert_eq!(
                    status, 202,
                    "case {state:?}: StartMultiplex: expected 202, got {status}: {started}"
                );
                multiplex_once_in(&router, state, &multiplex_id, "RUNNING").await;
            }
            Some(_) => {
                // A delete is accepted only once the multiplex has stopped.
                let (status, stopped) = stop_multiplex(&router, &multiplex_id).await;
                assert_eq!(
                    status, 202,
                    "case {state:?}: StopMultiplex: expected 202, got {status}: {stopped}"
                );
                multiplex_once_in(&router, state, &multiplex_id, "IDLE").await;
                let (status, deleting) = delete_multiplex(&router, &multiplex_id).await;
                assert_eq!(
                    status, 202,
                    "case {state:?}: DeleteMultiplex: expected 202, got {status}: {deleting}"
                );
            }
            None => {
                multiplex_once_in(&router, state, &multiplex_id, "IDLE").await;
            }
        }
        states.push(state);
        assert_empty_alerts(&router, state, &multiplex_id).await;
    }

    // And the terminal state the clock owes that delete.
    multiplex_once_in(&router, "DELETED", &multiplex_id, "DELETED").await;
    states.push("DELETED");
    assert_empty_alerts(&router, "DELETED", &multiplex_id).await;
    assert_eq!(
        states.len(),
        5,
        "every state a multiplex with no program can be read in is a row: {states:?}"
    );

    // The ONE thing a 404 means here: an id the account holds no multiplex for.
    for unknown in ["9999999", "0", "not-an-id"] {
        let (status, body) = list_alerts(&router, &multiplex_id).await;
        assert_eq!(
            status, 200,
            "case {unknown:?}: the multiplex that exists must still answer, got {status}: {body}"
        );
        let (status, body) = list_alerts(&router, unknown).await;
        assert_eq!(
            status, 404,
            "case {unknown:?}: expected an unknown multiplex id to be refused 404, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "NotFoundException",
            "case {unknown:?}: expected NotFoundException, got {body}"
        );
    }
}

/// `ListMultiplexAlerts` on one multiplex (`smithy_query(query="operation",
/// operation="ListMultiplexAlerts")`: GET `/prod/multiplexes/{MultiplexId}/alerts`).
async fn list_alerts(router: &MultiServiceRouter, multiplex_id: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{MULTIPLEXES}/{multiplex_id}/alerts"),
        None,
    )
    .await
}

/// Assert that the alert listing answers 200 with an empty list for this
/// multiplex.
async fn assert_empty_alerts(router: &MultiServiceRouter, case: &str, multiplex_id: &str) {
    let (status, body) = list_alerts(router, multiplex_id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListMultiplexAlerts: expected 200, got {status}: {body}"
    );
    assert_eq!(
        body["alerts"],
        json!([]),
        "case {case:?}: expected an empty alerts list, got {body}"
    );
}

/// RULE: a multiplex a delete has been accepted for goes on reporting what it
/// reported before — the record stays readable — so a describe of it answers the
/// same projection the delete answered, in the `DELETING` state the delete
/// reports and in the terminal `DELETED` one the clock owes it, which is what a
/// client polling the teardown reads.
#[tokio::test]
async fn a_deleted_multiplex_goes_on_reporting_the_members_it_reported() {
    let router = medialive();
    let case = "a multiplex whose delete has been accepted";
    let multiplex_id = a_multiplex(&router, case, "torn-down").await;
    multiplex_once_in(&router, case, &multiplex_id, "IDLE").await;

    let (status, deleted) = delete_multiplex(&router, &multiplex_id).await;
    assert_eq!(
        status, 202,
        "case {case:?}: DeleteMultiplex: expected 202, got {status}: {deleted}"
    );

    // The delete's own answer reports the multiplex `DELETING`, and the record
    // stays readable through the terminal state the clock owes it.
    assert_eq!(
        deleted["state"],
        json!("DELETING"),
        "case {case:?}: expected the delete to answer the multiplex DELETING, got {deleted}"
    );
    assert_no_output_destinations("DELETING", &deleted);
    assert_no_passthrough_interfaces("DELETING", &deleted);
    let described = multiplex_once_in(&router, "DELETED", &multiplex_id, "DELETED").await;
    assert_no_output_destinations("DELETED", &described);
    assert_no_passthrough_interfaces("DELETED", &described);
    assert_eq!(
        described["destinations"], deleted["destinations"],
        "case \"DELETED\": expected the destinations the delete answered, got {described}"
    );
}
