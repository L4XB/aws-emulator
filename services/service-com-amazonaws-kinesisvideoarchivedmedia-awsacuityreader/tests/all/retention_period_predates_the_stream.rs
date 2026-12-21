// SPDX-License-Identifier: CC0-1.0

//! How far back a stream's retention period reaches when the stream itself is
//! YOUNGER than that period.
//!
//! The rule every read of this plane whose range end carries the documented "If
//! `FragmentSelectorType` for the request is `SERVER_TIMESTAMP`, this value must
//! be in the past" sentence follows — the two streaming-session operations and
//! the clip: the period a server-stamped end must fall inside is the stream's
//! `DataRetentionInHours` before the present instant (reaching back over the
//! media the archive still holds), and NOTHING else shortens it — the instant the
//! stream was created least of all. A window inside that period which reaches
//! behind the stream's own creation is therefore a window the archive answers:
//! nothing was stamped there, so it is the absence the reads model (HTTP 404
//! `ResourceNotFoundException`,
//! `smithy_query(query="doc",shape="ResourceNotFoundException")`: the session
//! operations throw it "for a stream that has no fragments within the requested
//! time range"), not a parameter fault. Only an end before everything the period
//! reaches is the argument refusal (HTTP 400 `InvalidArgumentException`) that
//! names that end.
//!
//! Each stream is registered in the Kinesis Video Streams registry with the
//! creation instant and the retention its rows need, and every request walks the
//! real router: routing, restJson1 deserialization, constraint validation and the
//! handler.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;

use archived_media::state::{from_epoch_millis, service_state, ArchivedStream};

use crate::archived_media_read_path::register_stream;

/// The region every request in this suite is signed for, which is the region the
/// streams below are registered in.
const REGION: &str = "us-east-1";

/// The endpoint every request addresses: this emulator, on loopback.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// An hour, in milliseconds.
const HOUR_MILLIS: i64 = 60 * 60 * 1_000;

/// A day, in milliseconds.
const DAY_MILLIS: i64 = 24 * HOUR_MILLIS;

/// How long before the present instant every stream of this suite was CREATED:
/// moments ago, so each row's window reaches back behind a stream that has barely
/// existed, while the retention each carries reaches back much further.
const CREATED_AGO_SECS: i64 = 60;

/// How wide every requested window is: a minute, well inside the documented
/// 24-hour maximum, so the only bound a row can meet is the period's start.
const WINDOW_WIDTH_MILLIS: i64 = 60 * 1_000;

/// The sentence a streaming-session request over a window the archive holds no
/// fragment in is answered with — entirely fixed text.
const NO_SESSION_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The same answer from the clip plane, which names the read it was asked for.
const NO_CLIP_FRAGMENTS: &str = "No fragments found in the stream for the clip request.";

/// The sentence a range whose server-stamped end lies before everything the
/// stream's retention period reaches is refused with: fixed text around that end
/// in epoch milliseconds, which is its one variable part, taken from the request.
fn out_of_retention(end_millis: i64) -> String {
    format!("End timestamp {end_millis} is outside of the stream retention period.")
}

/// Epoch milliseconds now, the instant every stream and window is placed relative
/// to.
fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_millis(),
    )
    .expect("an epoch millisecond this archive can hold")
}

/// One read whose range end carries the documented clause: its route, the member
/// it carries its fragment selector in, the `PlaybackMode` its request states
/// (none for the read that has no mode), and the sentence it answers an empty
/// window with.
struct BoundedRead {
    path: &'static str,
    selector_member: &'static str,
    playback_mode: Option<&'static str>,
    no_fragments: &'static str,
}

/// Every read of this service whose range end carries the clause, in each
/// playback mode that admits a bounded range: the rule is the STREAM's, so none
/// of them may differ on it.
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

/// Which of a fragment's two timestamps a selector reads: only the one this
/// service stamps itself is bounded by the retention period.
const SELECTOR_TYPES: [&str; 2] = ["SERVER_TIMESTAMP", "PRODUCER_TIMESTAMP"];

/// The router under test, over one engine carrying both this service's store and
/// the Kinesis Video Streams registry its reads resolve a stream in.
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
    /// message.
    async fn call(&self, path: &str, body: &serde_json::Value) -> (u16, String, String) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{EMULATOR_ENDPOINT}{path}"))
            .header("host", EMULATOR_ENDPOINT)
            .header("content-type", "application/json")
            // The SigV4 credential scope names the region the read is scoped to;
            // the signature itself is not checked here.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=0"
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

    /// Register a stream created `created_millis` with `retention_hours` of
    /// retention and an EMPTY archive, the way `CreateStream` leaves the two
    /// stores for a stream nothing has been ingested into yet.
    fn stream(&self, name: &str, created_millis: i64, retention_hours: u32) {
        let archived = ArchivedStream::new(
            name,
            REGION,
            from_epoch_millis(created_millis),
            retention_hours,
        );
        register_stream(&self.engine, &archived);
        let state = service_state(&*self.engine).expect("the archived-media store");
        state.lock().put_stream(archived);
    }

    /// How many streaming sessions this service holds.
    fn recorded_sessions(&self) -> usize {
        let state = service_state(&*self.engine).expect("the archived-media store");
        let held = state.lock().sessions.len();
        held
    }
}

/// Where a row puts the `EndTimestamp` it asks for.
#[derive(Debug, Clone, Copy)]
enum EndAt {
    /// This many milliseconds BEFORE the instant the stream was created — inside
    /// the retention span all the same, since every stream here was created
    /// moments ago.
    BeforeTheStreamExisted(i64),
    /// This many milliseconds before the first instant the retention span
    /// reaches, which is before everything the period reaches.
    BeforeTheSpan(i64),
}

/// What a row expects the read to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The period admits the end and the archive holds no fragment in the
    /// window: HTTP 404 `ResourceNotFoundException`.
    NoFragments,
    /// The end lies before the period: HTTP 400 `InvalidArgumentException` with
    /// that end in the sentence.
    OutOfRetention,
}

/// One window asked of one stream.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The retention the addressed stream carries, which is also the stream the
    /// row reads: one stream per retention.
    retention_hours: u32,
    end_at: EndAt,
    /// What a SERVER-stamped range gets; a PRODUCER-stamped one over the same
    /// window is never refused for the period, so it always gets
    /// [`Answer::NoFragments`].
    server_answer: Answer,
}

/// Every retention a row below reads, in hours: one hour, two, a day, and a year
/// (`8_760`), each far longer than the minute these streams have existed for.
const RETENTIONS: [u32; 4] = [1, 2, 24, 8_760];

/// RULE: a stream's retention period reaches its whole `DataRetentionInHours`
/// back from the present instant whatever the stream's own age, so a
/// server-stamped range END inside that period is admitted even when it lies
/// before the stream was created — the archive answers it, and an archive with
/// nothing stamped there answers the absence (HTTP 404 with the read's own fixed
/// no-fragments sentence) — while only an end before everything the period
/// reaches is the argument refusal (HTTP 400 `InvalidArgumentException`) naming
/// that end in epoch milliseconds.
///
/// The rows differ along what the rule generalises over: the retention the
/// addressed stream carries (an hour, two, a day, a year), how far behind the
/// stream's creation the end lies (a millisecond, a second, a minute, half an
/// hour, twelve hours, a day, a hundred days) and whether that still leaves it
/// inside the retention span, and how far before that span an out-of-period end
/// lies (minutes, a day). Each is driven through every read whose range end
/// carries the documented clause, in every playback mode that admits a bounded
/// range, on both timestamps a selector reads.
#[tokio::test]
async fn a_window_behind_the_streams_creation_but_inside_its_retention_is_answered_from_the_archive()
{
    let harness = Harness::new();
    // Each stream was created moments ago, on a whole second, so its creation is
    // the fixed instant the rows below are placed behind.
    let created_millis = (now_millis() / 1_000 - CREATED_AGO_SECS) * 1_000;
    for retention_hours in RETENTIONS {
        harness.stream(&stream_name(retention_hours), created_millis, retention_hours);
    }

    let rows: &[Row] = &[
        Row {
            // The recorded shape of the defect: a session over a window ending a
            // breath before the stream the control plane just created.
            case: "one millisecond before the stream was created, one hour of retention",
            retention_hours: 1,
            end_at: EndAt::BeforeTheStreamExisted(1),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "a second before the stream was created, one hour of retention",
            retention_hours: 1,
            end_at: EndAt::BeforeTheStreamExisted(1_000),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "half an hour before the stream was created, one hour of retention",
            retention_hours: 1,
            end_at: EndAt::BeforeTheStreamExisted(HOUR_MILLIS / 2),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "a minute before the stream was created, two hours of retention",
            retention_hours: 2,
            end_at: EndAt::BeforeTheStreamExisted(60_000),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "twelve hours before the stream was created, a day of retention",
            retention_hours: 24,
            end_at: EndAt::BeforeTheStreamExisted(12 * HOUR_MILLIS),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "a day before the stream was created, a year of retention",
            retention_hours: 8_760,
            end_at: EndAt::BeforeTheStreamExisted(DAY_MILLIS),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "a hundred days before the stream was created, a year of retention",
            retention_hours: 8_760,
            end_at: EndAt::BeforeTheStreamExisted(100 * DAY_MILLIS),
            server_answer: Answer::NoFragments,
        },
        Row {
            case: "five minutes before an hour of retention reaches",
            retention_hours: 1,
            end_at: EndAt::BeforeTheSpan(5 * 60 * 1_000),
            server_answer: Answer::OutOfRetention,
        },
        Row {
            case: "a day before two hours of retention reach",
            retention_hours: 2,
            end_at: EndAt::BeforeTheSpan(DAY_MILLIS),
            server_answer: Answer::OutOfRetention,
        },
        Row {
            case: "five minutes before a day of retention reaches",
            retention_hours: 24,
            end_at: EndAt::BeforeTheSpan(5 * 60 * 1_000),
            server_answer: Answer::OutOfRetention,
        },
        Row {
            case: "five minutes before a year of retention reaches",
            retention_hours: 8_760,
            end_at: EndAt::BeforeTheSpan(5 * 60 * 1_000),
            server_answer: Answer::OutOfRetention,
        },
    ];

    for row in rows {
        let span_millis = i64::from(row.retention_hours) * HOUR_MILLIS;
        let end_millis = match row.end_at {
            EndAt::BeforeTheStreamExisted(behind) => created_millis - behind,
            // Measured from the clock as the row runs: the span's own start moves
            // forward with it, so an end placed before it stays before it.
            EndAt::BeforeTheSpan(before) => now_millis() - span_millis - before,
        };
        let stream = stream_name(row.retention_hours);

        for read in BOUNDED_READS {
            for selector_type in SELECTOR_TYPES {
                let mode = read.playback_mode.unwrap_or("no playback mode");
                let case = format!(
                    "{} over {} in {mode} on {selector_type}",
                    row.case, read.path
                );
                let mut body = serde_json::json!({ "StreamName": stream });
                if let Some(playback_mode) = read.playback_mode {
                    body["PlaybackMode"] = serde_json::json!(playback_mode);
                }
                body[read.selector_member] = serde_json::json!({
                    "FragmentSelectorType": selector_type,
                    "TimestampRange": {
                        "StartTimestamp": (end_millis - WINDOW_WIDTH_MILLIS) as f64 / 1_000.0,
                        "EndTimestamp": end_millis as f64 / 1_000.0,
                    },
                });
                let (status, code, message) = harness.call(read.path, &body).await;
                let expected = match (row.server_answer, selector_type) {
                    (Answer::OutOfRetention, "SERVER_TIMESTAMP") => (
                        400,
                        "InvalidArgumentException",
                        out_of_retention(end_millis),
                    ),
                    _ => (
                        404,
                        "ResourceNotFoundException",
                        read.no_fragments.to_string(),
                    ),
                };
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (expected.0, expected.1, expected.2.as_str()),
                    "case {case}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
                );
            }
        }
    }

    // Nothing was minted: every window above was answered with a refusal.
    let sessions = harness.recorded_sessions();
    assert_eq!(
        sessions, 0,
        "expected no recorded streaming session over a window holding no fragment, held {sessions}"
    );
}

/// The stream this suite reads for `retention_hours` of retention: one record per
/// retention, so a row addresses the retention it is about.
fn stream_name(retention_hours: u32) -> String {
    format!("young-stream-retaining-{retention_hours}-hours")
}
