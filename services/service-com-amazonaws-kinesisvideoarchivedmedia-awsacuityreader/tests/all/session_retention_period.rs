// SPDX-License-Identifier: CC0-1.0

//! How far BACK a streaming session's timestamp range may reach: the stream's
//! own retention period bounds it on the axis the service stamps itself.
//!
//! The rule both streaming-session operations follow — the end of a range read
//! on SERVER timestamps must lie inside the stream's retention period, which
//! starts its `DataRetentionInHours` before the present instant and reaches back
//! over whatever media the archive still holds, so a window ending before it is
//! `InvalidArgumentException` (400)
//! naming that end, while every window the period admits is answered from the
//! archive: the absence of fragments (404 `ResourceNotFoundException` with one
//! fixed sentence) or a minted session. A range read on PRODUCER timestamps
//! carries instants the service never stamped, so the period bounds none of it.
//! The retention value also decides one thing on its own: a stream retaining
//! nothing at all has no archive to read, which is the modelled
//! `NoDataRetentionException` (400).
//!
//! Every case drives one router carrying the archived-media reader AND the
//! Kinesis Video Streams control plane over ONE shared engine, so each stream is
//! a record the control plane really created with the retention under test, and
//! every request walks routing, restJson1 deserialization, constraint validation
//! and the handler.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as control_plane;
use service_com_amazonaws_kinesisvideoarchivedmedia_awsacuityreader as archived_media;
use smithy_server_runtime::MultiServiceRouter;

use archived_media::state::{from_epoch_millis, service_state, ArchivedStream, StoredFragment};

use crate::archived_media_read_path::media;

/// The host every request in this suite addresses: this emulator's own control
/// front door, never a real AWS host.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// A fragment number shaped like a real one: a long, increasing decimal, as the
/// modelled `FragmentNumberString` (`^[0-9]+$`) admits.
const FRAGMENT_BASE: u64 = 9_134_385_233_318_143_200;

/// How many fragments each seeded archive holds.
const SEEDED_FRAGMENTS: i64 = 3;

/// How far apart, in seconds, the seeded fragments sit.
const FRAGMENT_SPACING_SECS: i64 = 10;

/// One router over one engine, carrying both services.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(control_plane::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(archived_media::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// POST one restJson1 call and answer its status, its error code and its
    /// parsed body.
    async fn call(&self, path: &str, body: serde_json::Value) -> (u16, String, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{ENDPOINT_HOST}{path}"))
            .header("host", ENDPOINT_HOST)
            .header("content-type", "application/json")
            // The SigV4 credential scope routes the request and names its
            // region; the signature itself is not checked here.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kinesisvideo/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: serde_json::Value =
            serde_json::from_slice(&response.into_body()).unwrap_or(serde_json::Value::Null);
        let code = parsed
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        (status, code, parsed)
    }

    /// Ask the control plane for `name` with `retention` hours, without waiting
    /// for the stream to become readable.
    async fn request_stream(&self, name: &str, retention: i32) -> String {
        let (status, _, body) = self
            .call(
                "/createStream",
                serde_json::json!({ "StreamName": name, "DataRetentionInHours": retention }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case create {name:?} retention {retention}: expected HTTP 200, got {status} with \
             {body:?}"
        );
        body.get("StreamARN")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("case create {name:?}: no StreamARN in {body:?}"))
            .to_string()
    }

    /// Wait until the control plane reports `name` `ACTIVE`, the one status an
    /// archived-media read serves, as a client of the real service does after
    /// "CreateStream is an asynchronous operation".
    ///
    /// Waits for the CONDITION, not for a span: it looks again until it holds,
    /// under a deadline far longer than it needs.
    async fn await_active(&self, name: &str) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let mut last = String::new();
        while std::time::Instant::now() < deadline {
            let (status, _, body) = self
                .call("/describeStream", serde_json::json!({ "StreamName": name }))
                .await;
            assert_eq!(
                status, 200,
                "case describe {name:?}: expected HTTP 200, got {status} with {body:?}"
            );
            last = body["StreamInfo"]["Status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if last == "ACTIVE" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("case create {name:?}: expected Status ACTIVE before the deadline, got {last:?}");
    }

    /// Backdate the control-plane record of `stream` so the stream has EXISTED
    /// for `age_secs` seconds: a suite about how far the RETENTION span reaches
    /// gives each stream an age past every window its rows name, so that what a
    /// row is read against is a stream that was really there over it.
    fn existing_since(&self, stream: &str, age_secs: i64) {
        let registry =
            control_plane::state::service_state(&*self.engine).expect("the control-plane store");
        let mut registry = registry.lock();
        let created_millis = now_secs()
            .saturating_sub(age_secs)
            .saturating_mul(1_000);
        registry
            .region_mut(REGION)
            .resolve_mut(Some(stream), None)
            .expect("the stream the control plane just created")
            .creation_time_millis = created_millis;
    }

    /// Put [`SEEDED_FRAGMENTS`] fragments into `stream`'s archive, ending at
    /// `head_secs` and [`FRAGMENT_SPACING_SECS`] apart, with one archived
    /// Matroska fragment of coded H.264 each — or an EMPTY archive when
    /// `head_secs` is `None`.
    ///
    /// There is no ingest operation in this crate, so the archive is seeded
    /// through the reader's own state API, on the engine the router serves from,
    /// under the ARN the registry holds the stream with — the identity an archive
    /// belongs to. Each fragment carries ONE instant on both clocks, so the
    /// stream head is the same whichever timestamp a selector reads.
    fn seed_archive(&self, stream: &str, arn: &str, head_secs: Option<i64>) {
        let state = service_state(&*self.engine).expect("the archived-media store");
        let mut state = state.lock();
        let mut archived = ArchivedStream::new(stream, REGION, SystemTime::now(), 0);
        archived.arn = arn.to_string();
        state.put_stream(archived);
        let Some(head_secs) = head_secs else {
            return;
        };
        for index in 0..SEEDED_FRAGMENTS {
            let at_secs = head_secs - (SEEDED_FRAGMENTS - 1 - index) * FRAGMENT_SPACING_SECS;
            let at = from_epoch_millis(at_secs * 1_000);
            let number = (FRAGMENT_BASE + u64::try_from(index).expect("a small index")).to_string();
            assert!(
                state.append_fragment(
                    stream,
                    StoredFragment::new(
                        number,
                        at,
                        at,
                        2_000,
                        media(u64::try_from(index).expect("a small index")),
                    ),
                ),
                "case seed {stream:?} fragment {index}: the archive must accept it"
            );
        }
    }
}

/// Epoch seconds now, the instant every row places its bounds relative to.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock is after the Unix epoch")
            .as_secs(),
    )
    .expect("an epoch second this archive can hold")
}

/// One streaming-session operation: its route, the member it carries its
/// fragment selector in, and the member its session URL is reported in.
struct SessionOperation {
    path: &'static str,
    selector_member: &'static str,
    url_member: &'static str,
}

/// Both operations that mint a streaming session over a timestamp range. The
/// rule is the stream's, so neither protocol may differ on it.
const SESSION_OPERATIONS: &[SessionOperation] = &[
    SessionOperation {
        path: "/getHLSStreamingSessionURL",
        selector_member: "HLSFragmentSelector",
        url_member: "HLSStreamingSessionURL",
    },
    SessionOperation {
        path: "/getDASHStreamingSessionURL",
        selector_member: "DASHFragmentSelector",
        url_member: "DASHStreamingSessionURL",
    },
];

/// The playback modes whose session carries a timestamp range, which are the
/// modes this bound applies in
/// (`smithy_query(query="doc",shape="GetHLSStreamingSessionURLInput",member="HLSFragmentSelector")`:
/// the selector "is required if PlaybackMode is ON_DEMAND or LIVE_REPLAY").
const RANGED_PLAYBACK_MODES: [&str; 2] = ["ON_DEMAND", "LIVE_REPLAY"];

/// Which timestamp of a fragment a selector may read, both of which a range is
/// bounded on.
const SELECTOR_TYPES: [&str; 2] = ["PRODUCER_TIMESTAMP", "SERVER_TIMESTAMP"];

/// What a row expects one request to be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The archive holds no fragment in the window: HTTP 404
    /// `ResourceNotFoundException`.
    NoFragments,
    /// The archive answers over the window.
    Minted,
    /// The window ends before the stream's retention period, which only a range
    /// read on SERVER timestamps can do: HTTP 400 `InvalidArgumentException`
    /// naming that end.
    OutOfRetention,
}

/// The sentence a session request whose server-stamped `EndTimestamp` lies
/// before the stream's retention period is refused with: fixed text around that
/// end in epoch milliseconds, its one variable part.
fn out_of_retention(end_secs: i64) -> String {
    format!(
        "End timestamp {} is outside of the stream retention period.",
        end_secs * 1_000
    )
}

/// One row: a retention, where the requested bounds sit relative to the stream
/// head, and the answer the rule gives.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    retention_hours: i32,
    /// The requested `StartTimestamp`, in seconds from the stream head.
    start_from_head_secs: i64,
    /// The requested `EndTimestamp`, in seconds from the stream head.
    end_from_head_secs: i64,
    expect: Answer,
    /// Whether that end lies before the stream's retention period, which is what
    /// a range read on SERVER timestamps is refused for.
    outside_the_period: bool,
}

/// An hour, in seconds.
const HOUR_SECS: i64 = 60 * 60;

/// How long every stream of this suite has EXISTED for: longer than the furthest
/// window any row reaches back to (a year of retention plus a hundred days), so
/// the bound a row meets is the retention span or the media held rather than the
/// stream's own creation, which no row is about.
const STREAM_AGE_SECS: i64 = 600 * 24 * HOUR_SECS;

/// RULE: how far a streaming-session range may reach is bounded by the
/// stream's retention period on the axis the service stamps itself: a window
/// whose end lies outside that period — read on SERVER timestamps — is
/// [`out_of_retention`] (400 `InvalidArgumentException`), while the same window
/// read on PRODUCER timestamps, and every window the period admits, is answered
/// from the archive (404 `ResourceNotFoundException` with [`NO_FRAGMENTS`] when
/// it holds no fragment, a session when it does), however far back it reaches
/// and whatever the stream's `DataRetentionInHours` is.
///
/// The period of a stream reaches its whole retention back from the clock and,
/// where the archive holds older media, back over that media too; the rows are
/// placed relative to the stream
/// head, on streams this suite gives an age past every window it names.
///
/// The rows differ along what the rule generalises over: the retention the
/// stream carries (an hour, two, a day, a year), how far before or after the
/// newest media the archive holds the window sits (a hundred days before, a day
/// before, a second either side of the span of that retention, well inside it,
/// at the head, past the head, past the clock), and how wide the window is; and
/// each row is driven through both streaming-session operations, in both playback
/// modes that carry a range, on both timestamps a selector reads.
#[tokio::test]
async fn how_far_back_a_session_range_reaches_is_bounded_by_the_streams_retention_period() {
    // One hour behind the clock, so a row may place its end after the head and
    // still behind the clock, or past the clock altogether.
    let head_secs = now_secs() - HOUR_SECS;
    let rows: &[Row] = &[
        Row {
            case: "a day before two hours of retention reaches",
            retention_hours: 2,
            start_from_head_secs: -2 * HOUR_SECS - 24 * HOUR_SECS - 60,
            end_from_head_secs: -2 * HOUR_SECS - 24 * HOUR_SECS,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            case: "one second before two hours of retention reaches",
            retention_hours: 2,
            start_from_head_secs: -2 * HOUR_SECS - 61,
            end_from_head_secs: -2 * HOUR_SECS - 1,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            case: "exactly at the first instant two hours of retention reaches",
            retention_hours: 2,
            start_from_head_secs: -2 * HOUR_SECS - 60,
            end_from_head_secs: -2 * HOUR_SECS,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            case: "half an hour before the head, inside two hours of retention",
            retention_hours: 2,
            start_from_head_secs: -HOUR_SECS / 2 - 60,
            end_from_head_secs: -HOUR_SECS / 2,
            expect: Answer::NoFragments,
            outside_the_period: false,
        },
        Row {
            // Ends ON the oldest media the archive holds, which the period
            // reaches whichever timestamp the selector reads.
            case: "ending at the oldest fragment the archive holds",
            retention_hours: 2,
            start_from_head_secs: -(SEEDED_FRAGMENTS * FRAGMENT_SPACING_SECS),
            end_from_head_secs: -((SEEDED_FRAGMENTS - 1) * FRAGMENT_SPACING_SECS),
            expect: Answer::Minted,
            outside_the_period: false,
        },
        Row {
            case: "over the archive, two hours of retention",
            retention_hours: 2,
            start_from_head_secs: -(SEEDED_FRAGMENTS * FRAGMENT_SPACING_SECS),
            end_from_head_secs: 0,
            expect: Answer::Minted,
            outside_the_period: false,
        },
        Row {
            case: "ending after the head but behind the clock, two hours of retention",
            retention_hours: 2,
            start_from_head_secs: -(SEEDED_FRAGMENTS * FRAGMENT_SPACING_SECS),
            end_from_head_secs: 60,
            expect: Answer::Minted,
            outside_the_period: false,
        },
        Row {
            // Past the head AND past the clock: the period is bounded at its
            // start alone, so nothing is ingested there and the archive answers
            // this one as the empty window it is.
            case: "wholly past the clock, two hours of retention",
            retention_hours: 2,
            start_from_head_secs: 2 * HOUR_SECS,
            end_from_head_secs: 2 * HOUR_SECS + 60,
            expect: Answer::NoFragments,
            outside_the_period: false,
        },
        Row {
            // The SHORTEST retention a stream may retain data with.
            case: "one second before one hour of retention reaches",
            retention_hours: 1,
            start_from_head_secs: -HOUR_SECS - 61,
            end_from_head_secs: -HOUR_SECS - 1,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            case: "a minute inside one hour of retention",
            retention_hours: 1,
            start_from_head_secs: -HOUR_SECS,
            end_from_head_secs: -HOUR_SECS + 60,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            case: "a day before the head, outside a day of retention",
            retention_hours: 24,
            start_from_head_secs: -24 * HOUR_SECS - 120,
            end_from_head_secs: -24 * HOUR_SECS - 60,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
        Row {
            // A year of retention reaches a year back from the clock, whatever
            // the stream's own age: a day behind the head is well inside it.
            case: "a day before the head, inside a year of retention",
            retention_hours: 8_760,
            start_from_head_secs: -24 * HOUR_SECS - 120,
            end_from_head_secs: -24 * HOUR_SECS - 60,
            expect: Answer::NoFragments,
            outside_the_period: false,
        },
        Row {
            case: "a hundred days before the head, outside a year of retention",
            retention_hours: 8_760,
            start_from_head_secs: -8_760 * HOUR_SECS - 100 * 24 * HOUR_SECS - 60,
            end_from_head_secs: -8_760 * HOUR_SECS - 100 * 24 * HOUR_SECS,
            expect: Answer::NoFragments,
            outside_the_period: true,
        },
    ];

    let harness = Harness::new();
    // One stream per retention the rows name, created once and seeded with the
    // same archive, so a row's answer turns on its own bounds alone. Every
    // creation is asked for before any is waited on, so the transitions the
    // control plane owes run together.
    let mut retentions: Vec<i32> = rows.iter().map(|row| row.retention_hours).collect();
    retentions.sort_unstable();
    retentions.dedup();
    let mut streams: Vec<(i32, String)> = Vec::new();
    for retention in &retentions {
        let name = format!("retention-{retention}-stream");
        let arn = harness.request_stream(&name, *retention).await;
        streams.push((*retention, name.clone()));
        harness.seed_archive(&name, &arn, Some(head_secs));
        // Every stream has EXISTED longer than any window the rows reach back
        // to, so each row reads a stream that was really there over the window
        // it names, bounded by the retention span and the media held.
        harness.existing_since(&name, STREAM_AGE_SECS);
    }
    for (_, name) in &streams {
        harness.await_active(name).await;
    }

    for row in rows {
        let (_, stream) = streams
            .iter()
            .find(|(retention, _)| *retention == row.retention_hours)
            .expect("a stream for every retention the rows name");
        for operation in SESSION_OPERATIONS {
            for mode in RANGED_PLAYBACK_MODES {
                for selector_type in SELECTOR_TYPES {
                    let case = format!(
                        "{} over {} in {mode} on {selector_type}",
                        row.case, operation.path
                    );
                    let start_secs = head_secs + row.start_from_head_secs;
                    let end_secs = head_secs + row.end_from_head_secs;
                    let body = serde_json::json!({
                        "StreamName": stream,
                        "PlaybackMode": mode,
                        operation.selector_member: {
                            "FragmentSelectorType": selector_type,
                            "TimestampRange": {
                                "StartTimestamp": start_secs,
                                "EndTimestamp": end_secs,
                            },
                        },
                    });
                    let (status, code, reported) = harness.call(operation.path, body).await;
                    let message = reported["Message"].as_str().unwrap_or_default().to_string();
                    // The period bounds the SERVER axis alone: on producer
                    // timestamps the row's own answer stands.
                    let expect = match row.outside_the_period
                        && selector_type == "SERVER_TIMESTAMP"
                    {
                        true => Answer::OutOfRetention,
                        false => row.expect,
                    };
                    match expect {
                        Answer::OutOfRetention => {
                            let expected = out_of_retention(end_secs);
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
                                (404, "ResourceNotFoundException", NO_FRAGMENTS),
                                "case {case}: expected (404, \"ResourceNotFoundException\", \
                                 {NO_FRAGMENTS:?}), got ({status}, {code:?}, {message:?})"
                            );
                        }
                        Answer::Minted => {
                            assert_eq!(
                                status, 200,
                                "case {case}: expected HTTP 200, got {status} with {reported:?}"
                            );
                            let url = reported[operation.url_member].as_str().unwrap_or_default();
                            assert!(
                                url.contains("://"),
                                "case {case}: expected a session URL, got {url:?} in {reported:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// The sentence a session request over a window the archive holds no fragment in
/// is answered with — entirely fixed text, naming neither the stream nor the
/// window
/// (`smithy_query(query="doc",shape="ResourceNotFoundException")`: the streaming
/// -session operations "throw this error if a session with a PlaybackMode of
/// ON_DEMAND or LIVE_REPLAY is requested for a stream that has no fragments
/// within the requested time range").
const NO_FRAGMENTS: &str = "No fragments found in the stream for the streaming request.";

/// The sentence a range wider than the documented 24 hours is refused with
/// (`smithy_query(query="doc",shape="HLSTimestampRange",member="EndTimestamp")`:
/// the end "must be within 24 hours of the specified StartTimestamp").
const RANGE_TOO_WIDE: &str = "EndTimestamp must be within 24 hours of StartTimestamp.";

/// RULE (over an empty archive): a stream that took no media holds no fragment
/// in any window at all, so every range the documented bounds on its own two
/// timestamps admit AND the stream's retention period reaches is answered from
/// that empty archive, as the absence of fragments (404
/// `ResourceNotFoundException` with [`NO_FRAGMENTS`]), whatever the stream's
/// `DataRetentionInHours` is — while a window ending before that period, which
/// is every window further back than the retention the stream carries, is
/// [`out_of_retention`] on the SERVER axis the service stamps itself.
///
/// The rows differ along what the rule generalises over: the retention the stream
/// carries (the smallest retaining value, a day, a year), where the window sits
/// relative to the clock (a year behind it, two days, a day, an hour, ending at
/// the very instant the client read, and ahead of it) and how wide it is (a
/// minute, an hour, exactly the published 24-hour maximum); and each row is
/// driven through both streaming-session operations, in both playback modes that
/// carry a range, on both timestamps a selector reads.
#[tokio::test]
async fn an_empty_archive_answers_every_window_its_retention_period_reaches_as_no_fragments() {
    // (case, retention hours, the end in seconds from the clock, the width in
    // seconds, whether that end lies outside the stream's retention period)
    let rows: &[(&str, i32, i64, i64, bool)] = &[
        (
            "a minute ending at the clock, an hour of retention",
            1,
            0,
            60,
            false,
        ),
        (
            "an hour ending at the clock, an hour of retention",
            1,
            0,
            HOUR_SECS,
            false,
        ),
        ("a minute an hour behind the clock", 2, -HOUR_SECS, 60, false),
        (
            "an hour a day behind the clock",
            2,
            -24 * HOUR_SECS,
            HOUR_SECS,
            true,
        ),
        (
            "exactly the published width, two days behind the clock",
            1,
            -24 * HOUR_SECS,
            24 * HOUR_SECS,
            true,
        ),
        (
            "exactly the published width, ending past a day of retention",
            24,
            -25 * HOUR_SECS,
            24 * HOUR_SECS,
            true,
        ),
        (
            "a minute past a year of retention",
            8_760,
            -8_761 * HOUR_SECS,
            60,
            true,
        ),
        (
            "an hour ahead of the clock",
            2,
            HOUR_SECS,
            HOUR_SECS,
            false,
        ),
        (
            "an hour wide, lying wholly ahead of the clock",
            2,
            2 * HOUR_SECS,
            HOUR_SECS,
            false,
        ),
    ];

    let harness = Harness::new();
    let mut retentions: Vec<i32> = rows.iter().map(|(_, retention, _, _, _)| *retention).collect();
    retentions.sort_unstable();
    retentions.dedup();
    let mut streams: Vec<(i32, String)> = Vec::new();
    for retention in &retentions {
        let name = format!("empty-archive-{retention}-stream");
        let arn = harness.request_stream(&name, *retention).await;
        streams.push((*retention, name.clone()));
        // Registered, retaining, and holding nothing at all.
        harness.seed_archive(&name, &arn, None);
        // ... and old enough that every window the rows name sits after its
        // creation, so the retention span alone decides them.
        harness.existing_since(&name, STREAM_AGE_SECS);
    }
    for (_, name) in &streams {
        harness.await_active(name).await;
    }

    for (case, retention_hours, end_from_now_secs, width_secs, outside_the_period) in rows {
        let (_, stream) = streams
            .iter()
            .find(|(retention, _)| retention == retention_hours)
            .expect("a stream for every retention the rows name");
        for operation in SESSION_OPERATIONS {
            for mode in RANGED_PLAYBACK_MODES {
                for selector_type in SELECTOR_TYPES {
                    let case =
                        format!("{case} over {} in {mode} on {selector_type}", operation.path);
                    // The clock is read per request, so the bounds are placed
                    // against it per request too.
                    let end_secs = now_secs() + end_from_now_secs;
                    let body = serde_json::json!({
                        "StreamName": stream,
                        "PlaybackMode": mode,
                        operation.selector_member: {
                            "FragmentSelectorType": selector_type,
                            "TimestampRange": {
                                "StartTimestamp": end_secs - width_secs,
                                "EndTimestamp": end_secs,
                            },
                        },
                    });
                    let (status, code, reported) = harness.call(operation.path, body).await;
                    let message = reported["Message"].as_str().unwrap_or_default().to_string();
                    // The period bounds the SERVER axis alone: a producer-stamped
                    // range is answered from the empty archive wherever it sits.
                    let expected = match *outside_the_period && selector_type == "SERVER_TIMESTAMP"
                    {
                        true => (
                            400,
                            "InvalidArgumentException",
                            out_of_retention(end_secs),
                        ),
                        false => (404, "ResourceNotFoundException", NO_FRAGMENTS.to_string()),
                    };
                    assert_eq!(
                        (status, code.as_str(), message.as_str()),
                        (expected.0, expected.1, expected.2.as_str()),
                        "case {case}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
                    );
                }
            }
        }
    }
}

/// RULE: the documented bounds a session range carries are the ones on its own
/// two timestamps — the end later than the start and within 24 hours of it — so
/// over an archive holding no media those are the ONLY refusals a window can
/// draw: a window of exactly the published width is answered from the archive
/// (404 with [`NO_FRAGMENTS`]) and only a wider one is the argument refusal
/// [`RANGE_TOO_WIDE`], wherever on the time line the window sits.
///
/// The rows differ along what the rule generalises over: the width (one second
/// inside the bound, exactly at it, a second past it, and an hour past it) and
/// where the window sits relative to the clock (behind it and ending at it).
#[tokio::test]
async fn the_published_span_is_the_only_bound_a_window_over_an_empty_archive_can_break() {
    // (case, the end in seconds from the clock, the width in seconds, whether
    // the width is one the published bound admits)
    let rows: &[(&str, i64, i64, bool)] = &[
        ("one second inside the bound, ending at the clock", 0, 24 * HOUR_SECS - 1, true),
        ("exactly the bound, ending at the clock", 0, 24 * HOUR_SECS, true),
        ("one second past the bound, ending at the clock", 0, 24 * HOUR_SECS + 1, false),
        ("an hour past the bound, ending at the clock", 0, 25 * HOUR_SECS, false),
        (
            "exactly the bound, two days behind the clock",
            -24 * HOUR_SECS,
            24 * HOUR_SECS,
            true,
        ),
        (
            "one second past the bound, two days behind the clock",
            -24 * HOUR_SECS,
            24 * HOUR_SECS + 1,
            false,
        ),
    ];

    let harness = Harness::new();
    let stream = "span-over-empty-archive-stream";
    let arn = harness.request_stream(stream, 1).await;
    harness.seed_archive(stream, &arn, None);
    harness.await_active(stream).await;

    for (case, end_from_now_secs, width_secs, within_bound) in rows {
        for operation in SESSION_OPERATIONS {
            let case = format!("{case} over {}", operation.path);
            let end_secs = now_secs() + end_from_now_secs;
            let body = serde_json::json!({
                "StreamName": stream,
                "PlaybackMode": "ON_DEMAND",
                operation.selector_member: {
                    "FragmentSelectorType": "PRODUCER_TIMESTAMP",
                    "TimestampRange": {
                        "StartTimestamp": end_secs - width_secs,
                        "EndTimestamp": end_secs,
                    },
                },
            });
            let (status, code, reported) = harness.call(operation.path, body).await;
            let message = reported["Message"].as_str().unwrap_or_default().to_string();
            let expected = if *within_bound {
                (404, "ResourceNotFoundException", NO_FRAGMENTS)
            } else {
                (400, "InvalidArgumentException", RANGE_TOO_WIDE)
            };
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                expected,
                "case {case}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
            );
        }
    }
}

/// RULE: an `EndTimestamp` the request leaves unstated bounds nothing — "The
/// `EndTimestamp` value is required for `ON_DEMAND` mode, but optional for
/// `LIVE_REPLAY` mode. If the `EndTimestamp` is not set for `LIVE_REPLAY` mode
/// then the session will continue to include newly ingested fragments until the
/// session expires"
/// (`smithy_query(query="doc",shape="HLSTimestampRange",member="EndTimestamp")`)
/// — so a `LIVE_REPLAY` range with no end is minted over the archive however far
/// back its start reaches.
#[tokio::test]
async fn an_unstated_end_bounds_nothing_however_far_back_the_start_reaches() {
    let harness = Harness::new();
    let head_secs = now_secs() - HOUR_SECS;
    let stream = "open-ended-replay-stream";
    let arn = harness.request_stream(stream, 2).await;
    harness.seed_archive(stream, &arn, Some(head_secs));
    harness.await_active(stream).await;

    // (case, the start in seconds from the head)
    for (case, start_from_head_secs) in [
        ("a start a minute before the head", -120i64),
        ("a start as far back as this stream's retention reaches", -2 * HOUR_SECS),
        ("a start a hundred days before the head", -100 * 24 * HOUR_SECS),
    ] {
        for operation in SESSION_OPERATIONS {
            let case = format!("{case} over {}", operation.path);
            let body = serde_json::json!({
                "StreamName": stream,
                "PlaybackMode": "LIVE_REPLAY",
                operation.selector_member: {
                    "FragmentSelectorType": "PRODUCER_TIMESTAMP",
                    "TimestampRange": { "StartTimestamp": head_secs + start_from_head_secs },
                },
            });
            let (status, code, reported) = harness.call(operation.path, body).await;
            assert_eq!(
                status, 200,
                "case {case}: expected HTTP 200, got {status} / {code:?} with {reported:?}"
            );
            let url = reported[operation.url_member].as_str().unwrap_or_default();
            assert!(
                url.contains("://"),
                "case {case}: expected a session URL, got {url:?} in {reported:?}"
            );
        }
    }
}

/// The sentence a stream that retains no data at all is refused with
/// (`smithy_query(query="doc",shape="NoDataRetentionException")`: thrown "if a
/// session is requested for a stream that does not retain data (that is, has a
/// `DataRetentionInHours` of 0)").
const NO_DATA_RETENTION: &str = "The stream data retention is set to 0 hours.";

/// RULE: the stream's retention is read from the control plane on every call, and
/// it decides ONE thing — whether the stream retains data at all: at 0 a session
/// request is `NoDataRetentionException` (400), and at every retaining value the
/// archive answers, so a window holding no fragment is the no-fragments 404
/// whatever that value is and however it was moved.
///
/// This is the transition a client polls for after raising a stream's retention:
/// the refusal CHANGES from the retention one to the no-fragments one, rather
/// than staying an argument error forever.
#[tokio::test]
async fn raising_a_streams_retention_moves_the_refusal_to_the_no_fragments_answer() {
    let harness = Harness::new();
    let head_secs = now_secs() - HOUR_SECS;
    let stream = "moved-retention-stream";
    // Created retaining NOTHING, so the first request is refused on retention
    // alone; the archive is seeded all the same, and becomes readable the moment
    // the stream retains data.
    let arn = harness.request_stream(stream, 0).await;
    harness.seed_archive(stream, &arn, Some(head_secs));
    harness.await_active(stream).await;

    // A window ending at the instant the client reads, which this stream's
    // retention period reaches at every retaining value and which the archive
    // (an hour behind it) holds no fragment in.

    /// One step: the retention change applied before the request, the retention
    /// it leaves, and whether the stream then retains data at all.
    struct Step {
        case: &'static str,
        change: Option<(&'static str, i32)>,
        retention: i64,
        retains: bool,
    }
    let steps: &[Step] = &[
        Step {
            case: "as created, retaining nothing",
            change: None,
            retention: 0,
            retains: false,
        },
        Step {
            case: "after an increase to the smallest retaining value",
            change: Some(("INCREASE_DATA_RETENTION", 1)),
            retention: 1,
            retains: true,
        },
        Step {
            case: "after a further increase to four hours",
            change: Some(("INCREASE_DATA_RETENTION", 3)),
            retention: 4,
            retains: true,
        },
        Step {
            case: "after a decrease back to two hours",
            change: Some(("DECREASE_DATA_RETENTION", 2)),
            retention: 2,
            retains: true,
        },
    ];

    for Step {
        case,
        change,
        retention,
        retains,
    } in steps
    {
        if let Some((operation, hours)) = change {
            let (status, _, body) = harness
                .call("/describeStream", serde_json::json!({ "StreamName": stream }))
                .await;
            assert_eq!(
                status, 200,
                "case {case}: DescribeStream expected HTTP 200, got {status} with {body:?}"
            );
            let version = body["StreamInfo"]["Version"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: no Version in {body:?}"))
                .to_string();
            let (status, _, body) = harness
                .call(
                    "/updateDataRetention",
                    serde_json::json!({
                        "StreamName": stream,
                        "CurrentVersion": version,
                        "Operation": operation,
                        "DataRetentionChangeInHours": hours,
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}: UpdateDataRetention expected HTTP 200, got {status} with {body:?}"
            );
            harness.await_active(stream).await;
        }
        let (status, _, body) = harness
            .call("/describeStream", serde_json::json!({ "StreamName": stream }))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: DescribeStream expected HTTP 200, got {status} with {body:?}"
        );
        let reported = body["StreamInfo"]["DataRetentionInHours"]
            .as_i64()
            .unwrap_or_default();
        assert_eq!(
            reported, *retention,
            "case {case}: expected DataRetentionInHours {retention}, got {reported}"
        );

        for operation in SESSION_OPERATIONS {
            let case = format!("{case} over {}", operation.path);
            let end_secs = now_secs();
            let body = serde_json::json!({
                "StreamName": stream,
                "PlaybackMode": "ON_DEMAND",
                operation.selector_member: {
                    "FragmentSelectorType": "SERVER_TIMESTAMP",
                    "TimestampRange": {
                        "StartTimestamp": end_secs - 60,
                        "EndTimestamp": end_secs,
                    },
                },
            });
            let (status, code, reported) = harness.call(operation.path, body).await;
            let message = reported["Message"].as_str().unwrap_or_default().to_string();
            let expected = if *retains {
                (404, "ResourceNotFoundException", NO_FRAGMENTS)
            } else {
                (400, "NoDataRetentionException", NO_DATA_RETENTION)
            };
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                expected,
                "case {case}: expected {expected:?}, got ({status}, {code:?}, {message:?})"
            );
        }
    }
}
