// SPDX-License-Identifier: CC0-1.0

//! Where a requested timestamp range may END: inside the addressed stream's
//! retention period.
//!
//! The rule every read of this plane whose range end carries the documented "If
//! FragmentSelectorType for the request is SERVER_TIMESTAMP, this value must be
//! in the past" sentence follows — the two streaming-session operations and the
//! clip: a server timestamp is an instant THIS service stamped as it ingested,
//! so the end of a server-stamped range must fall inside the stream's retention
//! period, which starts its `DataRetentionInHours` before the present instant
//! and reaches back over whatever media the archive still holds. A window ending
//! before the
//! period is refused as the argument error it is (`InvalidArgumentException`,
//! 400) with the end it asked for named in the sentence; a window the period
//! admits is answered from the archive, as the absence of fragments or as the
//! media it holds, however far ahead of the clock it reaches. A range read on
//! PRODUCER timestamps
//! carries instants a producer stamped, which the service never stamped and this
//! period does not bound.
//!
//! Each stream is registered in the Kinesis Video Streams registry with the
//! creation instant and the retention the case needs, and every request walks
//! the real router: routing, restJson1 deserialization, constraint validation
//! and the handler.

use bytes::Bytes;
use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as control_plane;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use archived_media::state::{from_epoch_millis, service_state, ArchivedStream, StoredFragment};

use crate::archived_media_read_path::media;

/// The region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The endpoint every request addresses: this emulator, on loopback.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// One hour in seconds.
const HOUR_SECS: i64 = 60 * 60;

/// One day in seconds.
const DAY_SECS: i64 = 24 * HOUR_SECS;

/// A fragment number shaped like a real one: a long, increasing decimal, as the
/// modelled `FragmentNumberString` (`^[0-9]+$`) admits.
const FRAGMENT_BASE: u64 = 9_134_385_233_318_143_200;

/// The sentence a session request over a window the archive holds no fragment in
/// is answered with.
const NO_SESSION_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The same answer from the clip plane, which names the read it was asked for.
const NO_CLIP_FRAGMENTS: &str = "No fragments found in the stream for the clip request.";

/// The sentence a range whose server-stamped end lies before the stream's
/// retention period is refused with: fixed text around that end in epoch
/// milliseconds, which is its one variable part.
fn out_of_retention(end_secs: i64) -> String {
    format!(
        "End timestamp {} is outside of the stream retention period.",
        end_secs * 1_000
    )
}

/// Epoch seconds now, the instant every stream and window is placed relative to.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_secs(),
    )
    .expect("an epoch second this archive can hold")
}

/// One read whose range end carries the clause: its route, the member it carries
/// its fragment selector in, and the `PlaybackMode` its request states (none for
/// the read that has no mode).
struct BoundedRead {
    path: &'static str,
    selector_member: &'static str,
    playback_mode: Option<&'static str>,
    /// The sentence this read answers an empty window with.
    no_fragments: &'static str,
}

/// Every read of this service whose range end carries the clause, in each
/// playback mode that admits a bounded range.
const BOUNDED_READS: &[BoundedRead] = &[
    BoundedRead {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        playback_mode: Some("ON_DEMAND"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        playback_mode: Some("LIVE_REPLAY"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        playback_mode: Some("ON_DEMAND"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        playback_mode: Some("LIVE_REPLAY"),
        no_fragments: NO_SESSION_FRAGMENTS,
    },
    BoundedRead {
        path: "/getClip",
        selector_member: "ClipFragmentSelector",
        playback_mode: None,
        no_fragments: NO_CLIP_FRAGMENTS,
    },
];

/// Which timestamp a selector reads. Only the one the SERVICE stamps is bounded
/// by the period.
const SELECTOR_TYPES: [&str; 2] = ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"];

/// The router under test, over one engine carrying both stores.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(archived_media::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST one restJson1 call and answer its status, its error code and its
    /// parsed body.
    async fn call(&self, path: &str, body: &serde_json::Value) -> (u16, String, String) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{EMULATOR_ENDPOINT}{path}"))
            .header("host", EMULATOR_ENDPOINT)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: serde_json::Value =
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null);
        let code = parsed
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let message = parsed
            .get("Message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        (status, code, message)
    }

    /// Register `name` as an `ACTIVE` stream created at `created_secs` with
    /// `retention_hours` of retention, holding one archived fragment at each
    /// instant of `fragment_secs` (on both clocks at once, so the archive's
    /// oldest instant is the same whichever timestamp a selector reads).
    fn stream(&self, name: &str, created_secs: i64, retention_hours: u32, fragment_secs: &[i64]) {
        let archived = ArchivedStream::new(
            name,
            REGION,
            from_epoch_millis(created_secs * 1_000),
            retention_hours,
        );
        let registry =
            control_plane::state::service_state(&*self.engine).expect("the control-plane store");
        {
            let mut registry = registry.lock();
            let version = registry.mint_version();
            registry
                .region_mut(REGION)
                .insert_stream(control_plane::state::Stream {
                    stream_name: archived.name.clone(),
                    stream_arn: archived.arn.clone(),
                    device_name: None,
                    media_type: Some(archived.media_type.clone()),
                    kms_key_id: control_plane::state::default_kms_key_id(REGION),
                    version,
                    status: control_plane::state::STATUS_ACTIVE.to_string(),
                    creation_time_millis: created_secs * 1_000,
                    data_retention_in_hours: i32::try_from(retention_hours).unwrap_or(i32::MAX),
                    tags: BTreeMap::new(),
                    default_storage_tier: None,
                    activates_at: None,
                    deletes_at: None,
                    notification_configuration: None,
                    image_generation_configuration: None,
                    edge: None,
                });
        }
        let state = service_state(&*self.engine).expect("the archived-media store");
        let mut state = state.lock();
        state.put_stream(archived);
        for (index, at_secs) in fragment_secs.iter().enumerate() {
            let index = u64::try_from(index).expect("a small index");
            let at = from_epoch_millis(at_secs * 1_000);
            assert!(
                state.append_fragment(
                    name,
                    StoredFragment::new(
                        (FRAGMENT_BASE + index).to_string(),
                        at,
                        at,
                        2_000,
                        media(index),
                    ),
                ),
                "case seed {name:?} fragment {index}: the archive must accept it"
            );
        }
    }
}

/// What a row expects the read to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The end lies before the stream's retention period: HTTP 400
    /// `InvalidArgumentException` with that end in the sentence.
    OutOfRetention,
    /// The period admits the end and the archive holds no fragment in the
    /// window: HTTP 404 `ResourceNotFoundException`.
    NoFragments,
    /// The period admits the end and the archive answers over the window.
    Served,
}

/// One window asked of one stream.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The stream the row addresses, by the geometry its name states.
    stream: &'static str,
    /// The requested `StartTimestamp`, in epoch seconds.
    start_secs: i64,
    /// The requested `EndTimestamp`, in epoch seconds.
    end_secs: i64,
    /// What a SERVER-stamped range gets; a PRODUCER-stamped one is never
    /// refused for the period, so it gets [`Row::producer_answer`].
    server_answer: Answer,
    /// What a PRODUCER-stamped range over the same window gets.
    producer_answer: Answer,
}

/// A stream created two days ago retaining one hour, so its retention period
/// starts one hour before the clock, far after its creation.
const RETENTION_BOUNDED: &str = "retention-bounded-stream";

/// A stream created ten minutes ago retaining a year, so its retention period
/// starts a YEAR before the clock: a retention longer than the stream's own age
/// reaches back behind the stream all the same.
const YOUNGER_THAN_ITS_RETENTION: &str = "young-long-retention-stream";

/// A stream created ten minutes ago retaining one hour whose archive still holds
/// media from three days ago, so its period reaches back over that media.
const ARCHIVE_BOUNDED: &str = "archive-bounded-stream";

/// RULE: a range whose `EndTimestamp` lies before the addressed stream's
/// retention period — its `DataRetentionInHours` before the present instant,
/// reaching back over the media the archive still holds — is
/// refused with HTTP
/// 400 `InvalidArgumentException` and [`out_of_retention`] naming that end, in
/// every read whose range end carries the documented clause, while every window
/// the period admits is answered from the archive instead — a window ahead of the
/// clock included, since nothing is stamped there and the archive answers it as
/// the empty window it is; and a
/// range read on producer timestamps is never refused for that period, because
/// the service stamps none of them.
///
/// The rows differ along what the rule generalises over: which of the two bounds
/// decides the period (the retention span, the media still held), how far the end
/// lies from that bound (a second before it, exactly at it, a second after it,
/// days before it, at the clock, ahead of the clock, behind the stream's own
/// creation, which bounds nothing), and the value the refusal must interpolate;
/// each is driven through
/// every read that carries the clause, in every playback mode that admits a
/// bounded range, on both timestamps a selector reads.
#[tokio::test]
async fn a_range_ending_before_the_streams_retention_period_is_an_argument_refusal() {
    let harness = Harness::new();
    let now = now_secs();
    // The retention-bounded stream's period starts an hour before the clock.
    let retention_start = now - HOUR_SECS;
    // The stream younger than its retention was created ten minutes ago.
    let creation_start = now - 10 * 60;
    // The archive-bounded stream's period starts at the oldest media it holds.
    let archive_start = now - 3 * DAY_SECS;

    harness.stream(RETENTION_BOUNDED, retention_start - DAY_SECS, 1, &[]);
    harness.stream(YOUNGER_THAN_ITS_RETENTION, creation_start, 8_760, &[]);
    harness.stream(
        ARCHIVE_BOUNDED,
        creation_start,
        1,
        &[archive_start, archive_start + 10, archive_start + 20],
    );

    let rows: &[Row] = &[
        Row {
            case: "ending a minute before the retention span reaches",
            stream: RETENTION_BOUNDED,
            start_secs: retention_start - 120,
            end_secs: retention_start - 60,
            server_answer: Answer::OutOfRetention,
            producer_answer: Answer::NoFragments,
        },
        Row {
            // Inside the span by minutes, so the span's own start — which moves
            // with the clock — is behind this end however long the suite takes.
            case: "ending five minutes inside the retention span",
            stream: RETENTION_BOUNDED,
            start_secs: retention_start + 240,
            end_secs: retention_start + 300,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "a day before the retention span reaches",
            stream: RETENTION_BOUNDED,
            start_secs: retention_start - DAY_SECS - 60,
            end_secs: retention_start - DAY_SECS,
            server_answer: Answer::OutOfRetention,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "ending at the clock, inside the retention span",
            stream: RETENTION_BOUNDED,
            start_secs: now - 60,
            end_secs: now,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "ending an hour ahead of the clock",
            stream: RETENTION_BOUNDED,
            start_secs: now,
            end_secs: now + HOUR_SECS,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "lying wholly ahead of the clock",
            stream: RETENTION_BOUNDED,
            start_secs: now + HOUR_SECS,
            end_secs: now + 2 * HOUR_SECS,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            // Behind the stream's own creation but well inside the span its
            // retention states: the period is that span, not the stream's
            // lifetime, so the window is admitted and answered from the archive —
            // which stamped nothing there, hence the absence.
            case: "ending one second before the stream was created",
            stream: YOUNGER_THAN_ITS_RETENTION,
            start_secs: creation_start - 61,
            end_secs: creation_start - 1,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "ending at the very instant the stream was created",
            stream: YOUNGER_THAN_ITS_RETENTION,
            start_secs: creation_start - 60,
            end_secs: creation_start,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            // The retention is a year and the stream is ten minutes old: half a
            // day behind its creation is still a stretch the year of retention
            // reaches, so the archive answers it as the empty window it is.
            case: "half a day before the stream was created, inside a year of retention",
            stream: YOUNGER_THAN_ITS_RETENTION,
            start_secs: creation_start - DAY_SECS / 2 - 60,
            end_secs: creation_start - DAY_SECS / 2,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
        Row {
            // Past the far end of a year of retention: the span is what bounds
            // this one.
            case: "a day before a year of retention reaches",
            stream: YOUNGER_THAN_ITS_RETENTION,
            start_secs: now - 366 * DAY_SECS - 60,
            end_secs: now - 366 * DAY_SECS,
            server_answer: Answer::OutOfRetention,
            producer_answer: Answer::NoFragments,
        },
        Row {
            case: "ending one second before the oldest media the archive holds",
            stream: ARCHIVE_BOUNDED,
            start_secs: archive_start - 61,
            end_secs: archive_start - 1,
            server_answer: Answer::OutOfRetention,
            producer_answer: Answer::NoFragments,
        },
        Row {
            // Ends ON the oldest instant the archive holds, which the period
            // reaches: the fragment stamped there is the one it serves.
            case: "ending at the oldest media the archive holds",
            stream: ARCHIVE_BOUNDED,
            start_secs: archive_start - 60,
            end_secs: archive_start,
            server_answer: Answer::Served,
            producer_answer: Answer::Served,
        },
        Row {
            // Days before both the stream's creation and the retention span, and
            // the period reaches it all the same: the media is still there to be
            // read.
            case: "over the media the archive still holds",
            stream: ARCHIVE_BOUNDED,
            start_secs: archive_start,
            end_secs: archive_start + 20,
            server_answer: Answer::Served,
            producer_answer: Answer::Served,
        },
        Row {
            case: "between the media the archive holds and the clock",
            stream: ARCHIVE_BOUNDED,
            start_secs: archive_start + 100,
            end_secs: archive_start + 160,
            server_answer: Answer::NoFragments,
            producer_answer: Answer::NoFragments,
        },
    ];

    for row in rows {
        for read in BOUNDED_READS {
            for selector_type in SELECTOR_TYPES {
                let mode = read.playback_mode.unwrap_or("no playback mode");
                let case = format!(
                    "{} over {} in {mode} on {selector_type}",
                    row.case, read.path
                );
                let mut body = serde_json::json!({ "StreamName": row.stream });
                if let Some(playback_mode) = read.playback_mode {
                    body["PlaybackMode"] = serde_json::json!(playback_mode);
                }
                body[read.selector_member] = serde_json::json!({
                    "FragmentSelectorType": selector_type,
                    "TimestampRange": {
                        "StartTimestamp": row.start_secs,
                        "EndTimestamp": row.end_secs,
                    },
                });
                let (status, code, message) = harness.call(read.path, &body).await;
                let expect = match selector_type {
                    "SERVER_TIMESTAMP" => row.server_answer,
                    _ => row.producer_answer,
                };
                match expect {
                    Answer::OutOfRetention => {
                        let expected = out_of_retention(row.end_secs);
                        assert_eq!(
                            (status, code.as_str(), message.as_str()),
                            (400, "InvalidArgumentException", expected.as_str()),
                            "case {case}: expected (400, \"InvalidArgumentException\", \
                             {expected:?}), got ({status}, {code:?}, {message:?})"
                        );
                    }
                    Answer::NoFragments => {
                        assert_eq!(
                            (status, code.as_str(), message.as_str()),
                            (404, "ResourceNotFoundException", read.no_fragments),
                            "case {case}: expected (404, \"ResourceNotFoundException\", {:?}), \
                             got ({status}, {code:?}, {message:?})",
                            read.no_fragments
                        );
                    }
                    Answer::Served => {
                        assert_eq!(
                            status, 200,
                            "case {case}: expected HTTP 200, got {status} / {code:?} with \
                             {message:?}"
                        );
                    }
                }
            }
        }
    }
}

/// RULE (the refusal's wording): the sentence is fixed text around ONE variable
/// part, the `EndTimestamp` the request asked for rendered as epoch
/// milliseconds — it names neither the stream, nor the retention the stream
/// carries, nor the period's own bound, and a sub-second end keeps its
/// milliseconds.
///
/// The rows differ along what the sentence generalises over: the magnitude of
/// the end (seconds before the period, days before it, decades before it), its
/// sub-second part, and the retention the addressed stream carries, which the
/// sentence must not mention.
#[tokio::test]
async fn the_retention_refusal_names_the_requested_end_and_nothing_else() {
    let harness = Harness::new();
    let now = now_secs();
    const RETENTION_HOURS: i64 = 2;
    harness.stream(
        YOUNGER_THAN_ITS_RETENTION,
        now - 10 * 60,
        u32::try_from(RETENTION_HOURS).expect("a small retention"),
        &[],
    );
    // The first instant two hours of retention reaches; every row ends before it.
    let period_start = now - RETENTION_HOURS * HOUR_SECS;

    // (case, the end in epoch MILLISECONDS)
    let rows: &[(&str, i64)] = &[
        (
            "a minute before the retention period reaches",
            (period_start - 60) * 1_000,
        ),
        (
            "a day before the retention period reaches",
            (period_start - DAY_SECS) * 1_000,
        ),
        (
            "a decade before the retention period reaches",
            (period_start - 10 * 365 * DAY_SECS) * 1_000,
        ),
        (
            "a sub-second instant before the retention period reaches",
            (period_start - 61) * 1_000 + 457,
        ),
    ];

    for (case, end_millis) in rows {
        let body = serde_json::json!({
            "StreamName": YOUNGER_THAN_ITS_RETENTION,
            "PlaybackMode": "ON_DEMAND",
            "HLSFragmentSelector": {
                "FragmentSelectorType": "SERVER_TIMESTAMP",
                "TimestampRange": {
                    "StartTimestamp": (end_millis - 60_000) as f64 / 1_000.0,
                    "EndTimestamp": *end_millis as f64 / 1_000.0,
                },
            },
        });
        let (status, code, message) = harness
            .call("/getHLSStreamingSessionURL", &body)
            .await;
        let expected = format!("End timestamp {end_millis} is outside of the stream retention period.");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "InvalidArgumentException", expected.as_str()),
            "case {case}: expected (400, \"InvalidArgumentException\", {expected:?}), got \
             ({status}, {code:?}, {message:?})"
        );
        for leaked in [
            YOUNGER_THAN_ITS_RETENTION.to_string(),
            RETENTION_HOURS.to_string(),
        ] {
            assert!(
                !message.contains(&format!(" {leaked} ")),
                "case {case}: the refusal names only the requested end, but {message:?} carries \
                 {leaked:?}"
            );
        }
    }
}
