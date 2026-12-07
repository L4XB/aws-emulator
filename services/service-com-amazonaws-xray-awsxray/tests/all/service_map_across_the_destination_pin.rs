// SPDX-License-Identifier: CC0-1.0

//! Whether WHERE the account sends its trace segments changes WHAT the service
//! map reports — end to end over the wire.
//!
//! `GetServiceGraph` is selected by its window and, optionally, by a group
//! (`smithy_query(query="operation",operation="GetServiceGraph")` models
//! `StartTime`, `EndTime`, `GroupName`/`GroupARN` and `NextToken`, and nothing
//! else), and `TraceSegmentDestination` configures where the account's spans are
//! DELIVERED. So the destination is not a selector of the map: a service whose
//! segment `PutTraceSegments` accepted is a node of every window holding that
//! segment's recorded instant whatever destination the account is pinned to and
//! whether or not the switch to it has taken effect yet, and nothing
//! `PutTelemetryRecords` stored — the counters a daemon uploads under
//! `EC2InstanceId`, `Hostname` or `ResourceARN` — is ever a node, because the
//! telemetry and trace pipelines are separate.
//!
//! That pairing is what a client reading the map does: it pins the account's
//! destination first (`GetTraceSegmentDestination`, and
//! `UpdateTraceSegmentDestination` when the account is somewhere else), then
//! reports traffic, then watches one window by reading it again and again. The
//! rows below differ along the state that pin leaves the account in — nothing
//! configured, the delivering destination settled, a switch whose activation is
//! still owed, the default pinned BACK after a settled switch away from it, and
//! that same pin before its activation — and each is read as many times over as a
//! client's watch reads it. Whether a switch has taken effect by the time of a
//! read is not something a case asserts on: the rule holds either way, which is
//! why no case here is bounded by the clock. The map walk and the wait for a
//! switch to take effect are the shared harness's ([`super::xray_wire`]).

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::state::{
    CLOUD_WATCH_LOGS_DESTINATION, DEFAULT_TRACE_SEGMENT_DESTINATION, DESTINATION_STATUS_ACTIVE,
    DESTINATION_STATUS_PENDING,
};

use crate::xray_wire::{array, graph_node_names, root_document, trace_id, Answer, Xray};

/// How many reads of one window each row makes after its first: a client's watch
/// has no end but the client's own, so the rule is about EVERY read of the window
/// rather than about the first one.
const WATCH_READS: usize = 30;

/// Now, in seconds of epoch time: every case records traffic just before it, so
/// the windows asked about name intervals of recorded traffic.
fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// `(Destination, Status)`, the pair both destination operations answer with.
fn destination_and_status(answer: &Answer) -> (Option<&str>, Option<&str>) {
    (
        answer.get("Destination").as_str(),
        answer.get("Status").as_str(),
    )
}

/// Configure `destination`, granting the delivery it needs first when it is the
/// one this service delivers to, and answer what the switch reported.
async fn configure(xray: &Xray, case: &str, destination: &str) -> Answer {
    if destination == CLOUD_WATCH_LOGS_DESTINATION {
        xray.grant_spans_delivery(case).await;
    }
    let updated = xray
        .call(
            "/UpdateTraceSegmentDestination",
            &json!({ "Destination": destination }),
        )
        .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: configuring destination {destination:?} must succeed, got {updated:?}"
    );
    updated
}

/// Submit one root segment carrying the recorded request, and require that the
/// ingest accepted it — which is what every case here reads the map after.
async fn accept_segment(case: &str, xray: &Xray, name: &str, at: f64) {
    let mut document = root_document("f00000000000000a", &trace_id(960), name, at, Some(at + 0.9));
    document["http"] = json!({
        "request": {"method": "GET", "url": "https://example.invalid/traced"},
        "response": {"status": 200},
    });
    let put = xray.put_segments(&[document.to_string()]).await;
    assert_eq!(
        put.status, 200,
        "case {case:?}: PutTraceSegments must answer 200, got {put:?}"
    );
    assert!(
        array(&put.body, "UnprocessedTraceSegments").is_empty(),
        "case {case:?}: the document must be accepted, got {put:?}"
    );
}

/// Upload one telemetry batch identifying its reporting source by every member a
/// daemon names itself with, under the hostname `hostname`.
async fn put_telemetry(case: &str, xray: &Xray, hostname: &str, at: f64) {
    let answer = xray
        .call(
            "/TelemetryRecords",
            &json!({
                "EC2InstanceId": TELEMETRY_INSTANCE_ID,
                "Hostname": hostname,
                "ResourceARN": TELEMETRY_RESOURCE_ARN,
                "TelemetryRecords": [{
                    "Timestamp": at,
                    "SegmentsReceivedCount": 5,
                    "SegmentsSentCount": 5,
                    "SegmentsSpilloverCount": 0,
                    "SegmentsRejectedCount": 0,
                }],
            }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the telemetry upload from {hostname:?} must be accepted, got {answer:?}"
    );
}

/// The instance the telemetry uploads report from, and the resource they name:
/// values that only ever identified a REPORTING SOURCE, so neither is traced
/// traffic and neither is ever a node. The resource is named by an ARN a daemon
/// on an instance reports (`ResourceARN` is "the Amazon Resource Name (ARN) of
/// the Amazon Web Services resource running the instance"), rather than by the
/// wildcard, so the member carries a value a node name could collide with.
const TELEMETRY_INSTANCE_ID: &str = "i-0123456789abcdef0";
const TELEMETRY_RESOURCE_ARN: &str =
    "arn:aws:ec2:us-east-1:123456789012:instance/i-0123456789abcdef0";

/// Assert the rule over one walk of the window: the traced service is a node of
/// it, and no value the telemetry upload identified its source by is.
fn carries_the_traced_service_only(case: &str, services: &[Value], traced: &str, telonly: &str) {
    let names = graph_node_names(services);
    assert!(
        names.contains(traced),
        "case {case:?}: the service of the accepted segment must be a node of a window holding \
         its instant, expected {traced:?} among {names:?}"
    );
    for source in [telonly, TELEMETRY_INSTANCE_ID, TELEMETRY_RESOURCE_ARN] {
        assert!(
            !names.contains(source),
            "case {case:?}: a telemetry-only reporting source is no node, expected {source:?} \
             absent, got {names:?}"
        );
    }
}

/// One row of the table: the state the account's destination pin leaves it in
/// before the traffic is reported and the map is read.
struct Pin {
    case: &'static str,
    /// A destination configured and waited for BEFORE the pin below, for a case
    /// that needs the account to start somewhere other than its default.
    from: Option<&'static str>,
    /// The destination the case pins last, or `None` for a case that configures
    /// nothing at all and reads the account's default.
    to: Option<&'static str>,
    /// Whether that last switch is waited for before the map is read; a case
    /// that does not wait reads the map with the activation still owed.
    settle: bool,
}

#[tokio::test]
async fn the_destination_the_account_is_pinned_to_is_no_selector_of_the_service_map() {
    let rows: Vec<Pin> = vec![
        Pin {
            case: "the account default destination, nothing configured",
            from: None,
            to: None,
            settle: true,
        },
        Pin {
            case: "a settled switch to the destination this service delivers to",
            from: None,
            to: Some(CLOUD_WATCH_LOGS_DESTINATION),
            settle: true,
        },
        Pin {
            case: "a switch to that destination whose activation is still owed",
            from: None,
            to: Some(CLOUD_WATCH_LOGS_DESTINATION),
            settle: false,
        },
        Pin {
            case: "the default destination pinned BACK after a settled switch away from it",
            from: Some(CLOUD_WATCH_LOGS_DESTINATION),
            to: Some(DEFAULT_TRACE_SEGMENT_DESTINATION),
            settle: true,
        },
        Pin {
            case: "that same pin back, read with its activation still owed",
            from: Some(CLOUD_WATCH_LOGS_DESTINATION),
            to: Some(DEFAULT_TRACE_SEGMENT_DESTINATION),
            settle: false,
        },
    ];

    for Pin {
        case,
        from,
        to,
        settle,
    } in rows
    {
        // CloudWatch Logs is mounted beside X-Ray on ONE engine in every row, so
        // the grants a switch to its destination reads are the ones that
        // service's own API wrote — the shape the production router assembles.
        let xray = Xray::with_cloud_watch_logs();

        if let Some(from) = from {
            configure(&xray, case, from).await;
            xray.settled_destination(case, from).await;
        }
        match to {
            Some(to) => {
                let switched = configure(&xray, case, to).await;
                // The switch the row pins is the one the account was NOT on, so
                // it is reported as still pending by the call that asked for it
                // — which is what makes the unsettled rows below unsettled.
                assert_eq!(
                    destination_and_status(&switched),
                    (Some(to), Some(DESTINATION_STATUS_PENDING)),
                    "case {case:?}: configuring {to:?} must report the switch it started, got \
                     {switched:?}"
                );
                if settle {
                    xray.settled_destination(case, to).await;
                }
            }
            None => {
                // A client that pins the account's destination starts by
                // reading it, and the account default needs no switch.
                let read = xray.trace_segment_destination().await;
                assert_eq!(
                    destination_and_status(&read),
                    (
                        Some(DEFAULT_TRACE_SEGMENT_DESTINATION),
                        Some(DESTINATION_STATUS_ACTIVE)
                    ),
                    "case {case:?}: an account that configured nothing reports its default \
                     destination, got {read:?}"
                );
            }
        }

        let base = now() - 1.5;
        let traced = "probe-pinned-traced";
        let telonly = "probe-pinned-telonly";
        accept_segment(case, &xray, traced, base).await;
        put_telemetry(case, &xray, telonly, base).await;

        // The window a client polls with, walked whole — then watched, which is a
        // sequence of READS and so is checked per read and never on a clock. The
        // daemon keeps reporting while the watch runs, which is what makes the
        // absence a fact about the telemetry pipeline rather than about one
        // upload.
        let first = xray
            .walked_services(case, base - 600.0, base + 300.0)
            .await;
        carries_the_traced_service_only(case, &first, traced, telonly);
        for read in 1..=WATCH_READS {
            put_telemetry(case, &xray, telonly, base).await;
            let again = xray
                .walked_services(case, base - 600.0, base + 300.0)
                .await;
            assert_eq!(
                again,
                first,
                "case {case:?}: read {read} of the same window must answer the map its first read \
                 did, got {} services instead of {}",
                again.len(),
                first.len()
            );
            carries_the_traced_service_only(case, &again, traced, telonly);
        }
    }
}
