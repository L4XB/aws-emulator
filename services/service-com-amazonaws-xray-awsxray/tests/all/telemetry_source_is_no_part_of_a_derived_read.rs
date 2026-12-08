// SPDX-License-Identifier: CC0-1.0

//! Whether anything a `PutTelemetryRecords` upload stored can be read back out
//! of a read DERIVED FROM STORED SEGMENTS — end to end over the wire.
//!
//! Telemetry upload and segment ingest are two pipelines. `PutTelemetryRecords`
//! takes the counters an X-Ray daemon reports and the members that identify the
//! reporting source it reports them from — `EC2InstanceId`, `Hostname`,
//! `ResourceARN` — and answers a result shape with NO members, and X-Ray
//! publishes no operation that reads those counters back
//! (`smithy_query(query="operation",operation="PutTelemetryRecords",
//! model_path="services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json")`).
//! So no read this service derives from the segment documents
//! `PutTraceSegments` stored may report a value that only ever identified a
//! reporting source, while the service a stored segment NAMED is reported by
//! each of those reads for the window — or the trace — holding it. A read that
//! conflated the two would draw topology, statistics, instance ids and resource
//! ARNs for a host that never submitted a span.
//!
//! The rows differ along what the rule generalises over: WHICH derived read is
//! asked (the service map of a window, the graph of a trace, the trace
//! summaries of a window, the stored documents of a trace, the time series of a
//! named entity), which member — or combination of members — identified the
//! reporting source (each of the three alone, and all three at once), and
//! whether the read is the first one after the uploads or one of a watch's
//! later ones with further uploads in between.
//!
//! Every derived read is walked WHOLE, through the one page walk of the shared
//! wire harness ([`super::xray_wire::Xray::paged`]), because a value absent from
//! the first page of an answer and present on its second is still reported.

use serde_json::{json, Value};

use crate::xray_wire::{array, root_document, trace_id, Answer, Xray};

/// The service the stored segment names: the one service every derived read
/// must report, which is what makes the absence of the telemetry values below a
/// fact about the telemetry pipeline rather than about a read that reports
/// nothing.
const TRACED: &str = "probe-separation-traced";

/// What the stored SEGMENT reports about where it ran: the `aws.ec2` block and
/// the `resource_arn` of the X-Ray segment schema, which are what
/// `TraceSummary$InstanceIds`, `$AvailabilityZones` and `$ResourceARNs` are
/// derived from. A telemetry upload names an instance and a resource too, so
/// these are the values those members must carry — the segment's, never the
/// daemon's.
const SEGMENT_INSTANCE_ID: &str = "i-0segmentreported1";
const SEGMENT_AVAILABILITY_ZONE: &str = "us-east-1a";
const SEGMENT_RESOURCE_ARN: &str =
    "arn:aws:ec2:us-east-1:123456789012:instance/i-0segmentreported1";

/// One reporting source a daemon uploads counters from, as the row of a table:
/// the members that identify it, in the spelling the request carries them.
type Source = (&'static str, &'static [(&'static str, &'static str)]);

/// The sources the uploads report from: each reporter member alone, and all
/// three at once. None of their values is a value any stored segment carries,
/// so each is a value that ONLY ever identified a reporting source.
const SOURCES: &[Source] = &[
    (
        "a host that named itself by its hostname",
        &[("Hostname", "probe-separation-telonly-host")],
    ),
    (
        "a host that named itself by its instance id",
        &[("EC2InstanceId", "i-0telonlydaemon001")],
    ),
    (
        "a host that named itself by the resource running it",
        &[(
            "ResourceARN",
            "arn:aws:ecs:us-east-1:123456789012:task/probe-separation-telonly-task",
        )],
    ),
    (
        "a host that named itself by every reporter member",
        &[
            ("EC2InstanceId", "i-0telonlydaemon002"),
            ("Hostname", "probe-separation-telonly-every-member"),
            (
                "ResourceARN",
                "arn:aws:ec2:us-east-1:123456789012:instance/i-0telonlydaemon002",
            ),
        ],
    ),
];

/// Every value the uploads above identified a source by: what no derived read
/// may report.
fn telemetry_only_values() -> Vec<&'static str> {
    SOURCES
        .iter()
        .flat_map(|(_, members)| members.iter().map(|(_, value)| *value))
        .collect()
}

/// Now, in seconds of epoch time: the fixture records traffic just before it,
/// so the windows asked about name intervals of recorded traffic.
fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// What a row requires of its read as evidence that it does see the stored
/// segment, so no row can be satisfied by a read that reports nothing at all.
#[derive(Debug, Clone, Copy)]
enum Reports {
    /// The traced service's name, somewhere in the answer: the reads that name
    /// the services they describe (`Service$Name` and `Service$Names`,
    /// `TraceSummary$ServiceIds`, the stored document itself).
    TheTracedService,
    /// A non-empty aggregate under this member: the read that reports the
    /// statistics of the entity a selector names without naming it back.
    ANonEmptyListUnder(&'static str),
    /// An empty aggregate under this member: that same read, selecting an
    /// entity only a telemetry upload ever named.
    NothingUnder(&'static str),
}

/// One read derived from the stored segments, as the row of a table.
struct DerivedRead {
    case: String,
    path: &'static str,
    request: Value,
    reports: Reports,
}

/// Submit the one root segment every case reads after: the traced service, the
/// recorded request on it, and what the document reports about where it ran.
async fn accept_segment(xray: &Xray, trace: &str, start: f64) {
    let mut document = root_document("c0ffee0000000001", trace, TRACED, start, Some(start + 0.9));
    document["http"] = json!({
        "request": {"method": "GET", "url": "https://example.invalid/traced"},
        "response": {"status": 200},
    });
    document["resource_arn"] = json!(SEGMENT_RESOURCE_ARN);
    document["aws"] = json!({
        "ec2": {
            "instance_id": SEGMENT_INSTANCE_ID,
            "availability_zone": SEGMENT_AVAILABILITY_ZONE,
        },
    });
    let put = xray.put_segments(&[document.to_string()]).await;
    assert_eq!(
        put.status, 200,
        "PutTraceSegments must answer 200, got {put:?}"
    );
    assert!(
        array(&put.body, "UnprocessedTraceSegments").is_empty(),
        "the segment document must be accepted, got {put:?}"
    );
}

/// Upload one batch of daemon counters from `source`.
async fn put_telemetry(case: &str, xray: &Xray, source: &Source, at: f64) {
    let (label, members) = source;
    let mut body = json!({
        "TelemetryRecords": [{
            "Timestamp": at,
            "SegmentsReceivedCount": 5,
            "SegmentsSentCount": 5,
            "SegmentsSpilloverCount": 0,
            "SegmentsRejectedCount": 0,
        }],
    });
    for (member, value) in *members {
        body[*member] = json!(value);
    }
    let answer = xray.call("/TelemetryRecords", &body).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the upload from {label:?} must be accepted, got {answer:?}"
    );
    assert_eq!(
        answer.body,
        json!({}),
        "case {case:?}: PutTelemetryRecordsResult models no members, got {answer:?}"
    );
}

/// The reads derived from the stored segments, each asked the way a client asks
/// it: the service map of the window, the graph of the trace, the summaries of
/// the window, the stored documents of the trace, and the time series of a
/// named entity — once for the traced service, and once per value that only
/// ever identified a reporting source.
fn derived_reads(trace: &str, start: f64, end: f64) -> Vec<DerivedRead> {
    /// The aggregation step the time series is asked for, in seconds: the
    /// smallest `Period` a client asks about, so the rows that read it span
    /// several buckets of the window.
    const PERIOD_SECONDS: i64 = 60;
    /// The member the time series reports its buckets under.
    const SERIES: &str = "TimeSeriesServiceStatistics";

    let window = json!({ "StartTime": start, "EndTime": end });
    let series_of = |selector: String| {
        json!({
            "StartTime": start,
            "EndTime": end,
            "Period": PERIOD_SECONDS,
            "EntitySelectorExpression": selector,
        })
    };
    let mut rows = vec![
        DerivedRead {
            case: "the service map of a window holding the segment".to_string(),
            path: "/ServiceGraph",
            request: window.clone(),
            reports: Reports::TheTracedService,
        },
        DerivedRead {
            case: "the graph of the trace the segment belongs to".to_string(),
            path: "/TraceGraph",
            request: json!({ "TraceIds": [trace] }),
            reports: Reports::TheTracedService,
        },
        DerivedRead {
            case: "the trace summaries of that window".to_string(),
            path: "/TraceSummaries",
            request: window.clone(),
            reports: Reports::TheTracedService,
        },
        DerivedRead {
            case: "the stored documents of the trace".to_string(),
            path: "/Traces",
            request: json!({ "TraceIds": [trace] }),
            reports: Reports::TheTracedService,
        },
        DerivedRead {
            case: "the time series of the traced service".to_string(),
            path: "/TimeSeriesServiceStatistics",
            request: series_of(format!("service(\"{TRACED}\")")),
            reports: Reports::ANonEmptyListUnder(SERIES),
        },
    ];
    // The same aggregate asked about each reporting source by name: a value no
    // segment ever named is an entity the service recorded nothing for, so the
    // aggregation is empty rather than carrying the daemon's counters.
    for value in telemetry_only_values() {
        rows.push(DerivedRead {
            case: format!("the time series of the reporting source {value:?}"),
            path: "/TimeSeriesServiceStatistics",
            request: series_of(format!("service(\"{value}\")")),
            reports: Reports::NothingUnder(SERIES),
        });
    }
    rows
}

/// Walk one row's read whole and hold the rule over its answer: it reports what
/// the row requires of it, and nothing in any of its pages is a value a
/// telemetry upload identified its source by.
async fn holds_over(xray: &Xray, round: &str, row: &DerivedRead) {
    let case = format!("{round}: {}", row.case);
    let pages = xray.paged(&case, row.path, &row.request).await;
    let text = answered_text(&pages);
    match row.reports {
        Reports::TheTracedService => assert!(
            text.contains(TRACED),
            "case {case:?}: a read derived from the stored segments must report the service it \
             named, expected {TRACED:?} in the {} page(s) answered, got {text}",
            pages.len()
        ),
        Reports::ANonEmptyListUnder(member) => assert!(
            counted(&pages, member) > 0,
            "case {case:?}: the entity the stored segment named must be aggregated, expected a \
             non-empty {member}, got {text}"
        ),
        Reports::NothingUnder(member) => assert_eq!(
            counted(&pages, member),
            0,
            "case {case:?}: an entity only a telemetry upload ever named is one this service \
             recorded nothing for, expected an empty {member}, got {text}"
        ),
    }
    for value in telemetry_only_values() {
        assert!(
            !text.contains(value),
            "case {case:?}: no read derived from the stored segments reports a value that only \
             identified a reporting source, expected {value:?} absent, got {text}"
        );
    }
}

/// Every page's body as one text: what the read answered, in which a value is
/// looked for wherever a member or a stored document could carry it.
fn answered_text(pages: &[Answer]) -> String {
    pages
        .iter()
        .map(|page| page.body.to_string())
        .collect::<Vec<String>>()
        .join("\n")
}

/// How many entries the pages of one read carry under `member`.
fn counted(pages: &[Answer], member: &str) -> usize {
    pages
        .iter()
        .map(|page| array(&page.body, member).len())
        .sum()
}

#[tokio::test]
async fn no_read_derived_from_stored_segments_reports_a_telemetry_reporting_source() {
    let xray = Xray::new();
    let base = now() - 1.5;
    let trace = trace_id(970);
    accept_segment(&xray, &trace, base).await;
    for source in SOURCES {
        put_telemetry("the first upload", &xray, source, base).await;
    }

    for row in derived_reads(&trace, base - 600.0, base + 300.0) {
        holds_over(&xray, "the first read after the uploads", &row).await;
    }
}

#[tokio::test]
async fn the_separation_holds_while_the_daemons_keep_uploading() {
    // The contrast a client watches: it reports traffic once and then reads the
    // same derived surfaces again and again while the daemons on its hosts keep
    // uploading counters. Neither reading a derived surface nor uploading more
    // telemetry may put a reporting source into one or take the traced service
    // out of it — so the rule is checked per read rather than on a clock.
    const ROUNDS: usize = 3;

    let xray = Xray::new();
    let base = now() - 1.5;
    let trace = trace_id(971);
    accept_segment(&xray, &trace, base).await;

    let rows = derived_reads(&trace, base - 600.0, base + 300.0);
    for round in 1..=ROUNDS {
        let label = format!("round {round} of the watch");
        for source in SOURCES {
            put_telemetry(&label, &xray, source, base).await;
        }
        for row in &rows {
            holds_over(&xray, &label, row).await;
        }
    }
}

#[tokio::test]
async fn a_trace_summary_reports_the_instance_and_resource_its_segment_named() {
    // The other half of the same rule: the summaries read DOES report an
    // instance id, an Availability Zone and a resource ARN — the ones the
    // stored segment document reported itself as running on, which is what
    // `TraceSummary$InstanceIds`, `$AvailabilityZones` and `$ResourceARNs` are
    // derived from. A reporting source names an instance and a resource too, so
    // without this the absence above could be a read that reports no ids at
    // all.
    let xray = Xray::new();
    let base = now() - 1.5;
    let trace = trace_id(972);
    accept_segment(&xray, &trace, base).await;
    for source in SOURCES {
        put_telemetry("the summarised trace", &xray, source, base).await;
    }

    let summary = xray
        .summary_of("the summarised trace", base - 600.0, base + 300.0, &trace)
        .await;
    // (the member, the member each entry names its value under, the value the
    // stored document reported)
    let reported: Vec<(&str, &str, &str)> = vec![
        ("InstanceIds", "Id", SEGMENT_INSTANCE_ID),
        ("AvailabilityZones", "Name", SEGMENT_AVAILABILITY_ZONE),
        ("ResourceARNs", "ARN", SEGMENT_RESOURCE_ARN),
    ];
    for (member, names_it, expected) in reported {
        let values: Vec<&str> = array(&summary, member)
            .iter()
            .filter_map(|entry| entry.get(names_it).and_then(Value::as_str))
            .collect();
        assert_eq!(
            values,
            vec![expected],
            "case {member:?}: the summary reports what the stored segment document named, \
             expected [{expected:?}], got {summary}"
        );
    }
}
