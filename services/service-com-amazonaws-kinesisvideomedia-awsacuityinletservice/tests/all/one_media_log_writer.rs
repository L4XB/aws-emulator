// SPDX-License-Identifier: CC0-1.0

//! The ONE media-log write every producer entry point of this store goes through.
//!
//! The rule under test, which both of this store's entry points implement — the ingest
//! plane's `POST /putMedia`, and the store's own entry point, which a test seeding only the
//! media plane writes through:
//!
//! > One media-log write takes the addressed stream's log, mints the stream's next fragment
//! > number (from `1`, counting up over the stream's whole lifetime), and stores the chunk
//! > with the two timestamps it was written with under that number. So each write is one
//! > chunk of the stream, readable through `GetMedia` under its own number, and the chunks
//! > a read answers with are ordered by fragment number — "Kinesis Video Streams then
//! > returns a stream of chunks in order by fragment number"
//! > (`smithy_query(query="operation", operation="GetMedia")`).
//!
//! What the two writes state for themselves is the rest: a PRODUCED fragment is placed in
//! the log at the instant it was captured at and what the log keeps is bounded, while a
//! fragment written AS GIVEN goes at the end of the log and the log keeps every one of them
//! — which is what lets a suite seed a log a producer could not have written.
//!
//! The table's rows span what the write generalises over: the order the capture instants
//! arrive in (ascending, descending, interleaved, all on one instant), how many producer
//! connections submit them, and how many fragments one stream takes. Every row runs through
//! BOTH entry points and expects the same stream: the same fragments, under the same
//! numbers, read back the same way.

use std::time::{Duration, SystemTime};

use bytes::Bytes;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::split_payload;
use crate::put_media_ingest::{cluster, ingest_headers, Container};

/// The region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// The address every ingest session in this suite arrives on.
const HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The epoch instant every case is laid out from: a whole second, in the past, as a
/// producer's own capture instants are.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// How far behind its capture instant a fragment written as given is stamped as received.
const SERVER_LAG_MILLIS: u64 = 250;

/// The frames one Cluster of an ingest session carries.
const FRAMES_PER_CLUSTER: usize = 2;

/// The milliseconds between the frames of one Cluster.
const FRAME_SPACING_MILLIS: i16 = 20;

/// How many fragments past the count ceiling the ceiling case writes, so a bounded write
/// has fragments to drop and fragments to keep.
const OVERSHOOT: usize = 4;

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The SigV4 credential scope an ingest session carries: its service field is the routing
/// key the Kinesis Video services share.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261129/{REGION}/kinesisvideo/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The media bytes written as given for the fragment that will be minted number `number`:
/// distinct per fragment, so a read that answered with the wrong chunk cannot pass.
fn chunk_of(number: usize) -> Vec<u8> {
    format!("chunk-{number:04}").into_bytes()
}

/// POST one ingest session: the headers a producer sends and the container as its body.
async fn put_media(
    harness: &Harness,
    headers: &[(&'static str, String)],
    body: Vec<u8>,
) -> http::Response<Bytes> {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{HOST}/putMedia"))
        .header("host", HOST)
        .header("authorization", authorization());
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    harness
        .router
        .dispatch(
            request
                .body(Bytes::from(body))
                .expect("a well-formed request"),
        )
        .await
}

/// How many `PERSISTED` acknowledgements an ingest answer carries: one JSON object per
/// line, which is what a producer reads off this wire.
fn persisted(body: &[u8]) -> usize {
    String::from_utf8_lossy(body)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|value| {
            value.get("EventType").and_then(serde_json::Value::as_str) == Some("PERSISTED")
        })
        .count()
}

/// The fragments this service's media log holds for the stream `arn` names, in log order,
/// as `(fragment number, capture instant in epoch milliseconds, chunk)`.
fn held(harness: &Harness, arn: &str) -> Vec<(String, u64, Vec<u8>)> {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let store = state.lock();
    store
        .log_by_arn(arn)
        .map(|log| {
            log.fragments
                .iter()
                .map(|fragment| {
                    (
                        fragment.fragment_number.clone(),
                        fragment
                            .producer_timestamp
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis() as u64,
                        fragment.chunk.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The number the next fragment of the stream `arn` names will be minted under.
fn next_number(harness: &Harness, arn: &str) -> u64 {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let store = state.lock();
    store
        .log_by_arn(arn)
        .map(|log| log.next_fragment_number)
        .unwrap_or_default()
}

/// Which producer entry point a case's media is written through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// The store's own entry point, which a test seeding only the media plane calls: the
    /// write that stores a fragment as it is given.
    Store,
    /// The ingest plane's `POST /putMedia`, one request per producer connection: the write
    /// that stores a produced fragment.
    IngestPlane,
}

impl Entry {
    fn label(self) -> &'static str {
        match self {
            Self::Store => "the store's entry point",
            Self::IngestPlane => "the ingest plane",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::IngestPlane => "ingest",
        }
    }
}

/// Write `sessions` — one group of capture instants per producer connection, in receipt
/// order — to `stream` through `entry`, numbering the fragments from `first_number`.
async fn write_sessions(
    harness: &Harness,
    entry: Entry,
    stream: &str,
    sessions: &[Vec<u64>],
    first_number: usize,
) {
    let mut written = first_number;
    for (session, instants) in sessions.iter().enumerate() {
        match entry {
            Entry::Store => {
                let state =
                    media::state::service_state(&*harness.engine).expect("the media store");
                let mut store = state.lock();
                for instant in instants {
                    store
                        .put_fragment(
                            &*harness.engine,
                            REGION,
                            Some(stream),
                            None,
                            chunk_of(written),
                            at(*instant),
                            at(instant + SERVER_LAG_MILLIS),
                        )
                        .unwrap_or_else(|| {
                            panic!(
                                "case {stream:?}: a registered stream must accept the media \
                                 produced to it"
                            )
                        });
                    written += 1;
                }
            }
            Entry::IngestPlane => {
                // ABSOLUTE timecodes, so a Cluster's timecode IS the instant it was
                // captured at, and one request is one producer connection.
                let container = Container::of(
                    instants
                        .iter()
                        .enumerate()
                        .map(|(index, instant)| {
                            cluster(
                                *instant,
                                FRAMES_PER_CLUSTER,
                                FRAME_SPACING_MILLIS,
                                ((session as u8) << 4) | (index as u8 + 1),
                            )
                        })
                        .collect(),
                );
                let response = put_media(
                    harness,
                    &ingest_headers(
                        ("x-amzn-stream-name", stream.to_string()),
                        "ABSOLUTE",
                        at(BASE_MILLIS),
                    ),
                    container.bytes(),
                )
                .await;
                assert_eq!(
                    status(&response),
                    200,
                    "case {stream:?}: session {session} must be taken, got {} ({}) {}",
                    status(&response),
                    error_code(&response),
                    String::from_utf8_lossy(response.body())
                );
                assert_eq!(
                    persisted(response.body()),
                    instants.len(),
                    "case {stream:?}: expected one PERSISTED acknowledgement per Cluster of \
                     session {session}, got {}",
                    String::from_utf8_lossy(response.body())
                );
            }
        }
    }
}

/// `GetMedia` from the earliest chunk the stream holds: the read that answers with the
/// whole log.
async fn read_whole_log(harness: &Harness, stream: &str) -> http::Response<Bytes> {
    harness
        .get_media(
            &serde_json::json!({ "StreamName": stream }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await
}

/// One case: the capture instants its producer connections submit.
struct Row {
    case: &'static str,
    /// The capture instants, as offsets from [`BASE_MILLIS`], grouped into the producer
    /// connections that submit them. Non-decreasing WITHIN one group, as one connection's
    /// own run of timecodes is.
    sessions: &'static [&'static [u64]],
}

/// RULE: one media-log write is one chunk of the stream — stored under the stream's next
/// minted fragment number, with the bytes and the capture instant it was written with, and
/// read back through `GetMedia` in fragment-number order — whichever entry point took it;
/// what each write states for itself is where the fragment sits in the log.
#[tokio::test]
async fn one_write_is_one_numbered_chunk_whichever_entry_point_took_it() {
    let rows = [
        Row {
            // One connection, in order: the capture order and the receipt order agree.
            case: "one ascending session",
            sessions: &[&[0, 2_000, 4_000, 6_000]],
        },
        Row {
            // A reconnecting producer, whose second connection names instants the log
            // already covers.
            case: "a session behind the log",
            sessions: &[&[4_000, 6_000], &[0, 2_000]],
        },
        Row {
            // The two connections interleave, so neither receipt order nor one session's
            // own run is capture order.
            case: "two interleaved sessions",
            sessions: &[&[2_000, 6_000], &[0, 4_000]],
        },
        Row {
            // Strictly descending across four connections: capture order is the reverse of
            // receipt order.
            case: "four descending sessions",
            sessions: &[&[6_000], &[4_000], &[2_000], &[0]],
        },
        Row {
            // Every fragment captured at one instant: a produced fragment goes AFTER the
            // ones already held at it, so one instant's fragments stay in receipt order and
            // the two writes agree.
            case: "one instant for every fragment",
            sessions: &[&[0, 0], &[0]],
        },
        Row {
            // The degenerate stream: one connection, one fragment.
            case: "a single fragment",
            sessions: &[&[0]],
        },
    ];

    let harness = Harness::new();
    for (index, row) in rows.iter().enumerate() {
        for entry in [Entry::Store, Entry::IngestPlane] {
            let case = format!("{} through {}", row.case, entry.label());
            let stream = format!("one-write-{index}-{}", entry.suffix());
            let arn = harness.create_stream(&stream).await;
            harness.wait_until_active(&stream).await;

            // The capture instants in receipt order, and the number each write mints: a
            // stream's numbering starts at 1 and counts up with write order.
            let sessions: Vec<Vec<u64>> = row
                .sessions
                .iter()
                .map(|session| session.iter().map(|offset| BASE_MILLIS + offset).collect())
                .collect();
            let received: Vec<u64> = sessions.iter().flatten().copied().collect();
            let numbered: Vec<(String, u64)> = received
                .iter()
                .enumerate()
                .map(|(write, instant)| ((write + 1).to_string(), *instant))
                .collect();

            write_sessions(&harness, entry, &stream, &sessions, 1).await;

            // The write itself: one fragment per write, under the numbers the stream minted
            // in write order, each carrying the instant it was captured at — the same
            // stream through either entry point.
            let stored = held(&harness, &arn);
            let mut stored_by_number: Vec<(String, u64)> = stored
                .iter()
                .map(|(number, instant, _)| (number.clone(), *instant))
                .collect();
            stored_by_number.sort_by_key(|(number, _)| number.parse::<u128>().unwrap_or(u128::MAX));
            assert_eq!(
                stored_by_number, numbered,
                "case {case:?}: expected the stream to hold {numbered:?} (fragment number, \
                 capture instant), got {stored_by_number:?}"
            );
            assert_eq!(
                next_number(&harness, &arn),
                received.len() as u64 + 1,
                "case {case:?}: expected the stream's numbering to have reached {} after {} \
                 writes, got {}",
                received.len() + 1,
                received.len(),
                next_number(&harness, &arn)
            );

            // Where each write puts its fragment in the log is what the write states for
            // itself: as given, at the end of the log; produced, at its capture instant,
            // after every fragment already held at that instant.
            let log_order: Vec<(String, u64)> = stored
                .iter()
                .map(|(number, instant, _)| (number.clone(), *instant))
                .collect();
            let mut expected_order = numbered.clone();
            if entry == Entry::IngestPlane {
                expected_order.sort_by_key(|(number, instant)| {
                    (*instant, number.parse::<u128>().unwrap_or(u128::MAX))
                });
            }
            assert_eq!(
                log_order, expected_order,
                "case {case:?}: expected the log to hold {expected_order:?} in that order, got \
                 {log_order:?}"
            );

            // And the read: every fragment the stream holds, in fragment-number order,
            // carrying its own chunk and its own capture instant.
            let expected_media: Vec<&[u8]> = numbered
                .iter()
                .map(|(number, _)| {
                    stored
                        .iter()
                        .find(|(held_number, _, _)| held_number == number)
                        .map(|(_, _, chunk)| chunk.as_slice())
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: the log must hold fragment {number}")
                        })
                })
                .collect();
            if entry == Entry::Store {
                // The bytes this entry point was handed are the bytes the stream holds.
                for (write, media) in expected_media.iter().enumerate() {
                    assert_eq!(
                        *media,
                        chunk_of(write + 1).as_slice(),
                        "case {case:?}: expected fragment {} to hold the bytes it was written \
                         with, got {media:?}",
                        write + 1
                    );
                }
            }
            let response = read_whole_log(&harness, &stream).await;
            assert_eq!(
                status(&response),
                200,
                "case {case:?}: expected HTTP 200 from GetMedia, got {} ({})",
                status(&response),
                error_code(&response)
            );
            let delivered: Vec<(String, u64)> = split_payload(&case, response.body(), &expected_media)
                .iter()
                .map(|chunk| {
                    (
                        chunk.tag("AWS_KINESISVIDEO_FRAGMENT_NUMBER"),
                        chunk
                            .tag("AWS_KINESISVIDEO_PRODUCER_TIMESTAMP")
                            .parse::<u64>()
                            .unwrap_or_default(),
                    )
                })
                .collect();
            assert_eq!(
                delivered, numbered,
                "case {case:?}: expected a read of the whole log to answer with {numbered:?} \
                 (fragment number, capture instant), got {delivered:?}"
            );
        }
    }
}

/// RULE: what one stream's log keeps is bounded by the write that GROWS it as a producer
/// does — a produced write drops the log's oldest fragments to make room for the newest and
/// never drops the fragment it just stored — while a write that stores a fragment as it is
/// given leaves the log exactly as the caller wrote it; the stream's numbering counts over
/// its whole lifetime either way, so a dropped fragment's number is never minted again.
#[tokio::test]
async fn a_produced_write_bounds_the_log_the_as_given_write_leaves_as_written() {
    let harness = Harness::new();
    let ceiling = media::state::MAX_STORED_FRAGMENTS_PER_STREAM;
    let seeded = ceiling + OVERSHOOT;
    let stream = "one-write-ceiling";
    let arn = harness.create_stream(stream).await;
    harness.wait_until_active(stream).await;

    // Seeded past the count ceiling, as given: the log is what was written.
    let seeds: Vec<Vec<u64>> = vec![(0..seeded).map(|write| BASE_MILLIS + write as u64).collect()];
    write_sessions(&harness, Entry::Store, stream, &seeds, 1).await;
    let stored = held(&harness, &arn);
    let numbers: Vec<String> = stored.iter().map(|(number, _, _)| number.clone()).collect();
    let expected: Vec<String> = (1..=seeded).map(|number| number.to_string()).collect();
    assert_eq!(
        numbers, expected,
        "case \"seeded past the ceiling\": expected the log to hold every fragment written as \
         given ({seeded} of them), got {} fragments numbered {:?}..",
        numbers.len(),
        numbers.first()
    );

    // One produced write on the same stream: the ceiling binds, so the oldest fragments go
    // and the fragment just produced stays.
    let produced: Vec<Vec<u64>> = vec![vec![BASE_MILLIS + seeded as u64]];
    write_sessions(&harness, Entry::IngestPlane, stream, &produced, seeded + 1).await;
    let bounded = held(&harness, &arn);
    assert_eq!(
        bounded.len(),
        ceiling,
        "case \"a produced write at the ceiling\": expected the log bounded to {ceiling} \
         fragments, got {}",
        bounded.len()
    );
    let kept: Vec<String> = bounded.iter().map(|(number, _, _)| number.clone()).collect();
    let total = seeded + 1;
    let expected_kept: Vec<String> = (total - ceiling + 1..=total)
        .map(|number| number.to_string())
        .collect();
    assert_eq!(
        kept, expected_kept,
        "case \"a produced write at the ceiling\": expected the oldest fragments to be the ones \
         dropped and the produced one to be kept, got {} fragments from {:?}",
        kept.len(),
        kept.first()
    );
    assert_eq!(
        next_number(&harness, &arn),
        total as u64 + 1,
        "case \"a produced write at the ceiling\": a dropped fragment's number must never be \
         minted again, got {}",
        next_number(&harness, &arn)
    );

    // And the read serves exactly what the log kept.
    let expected_media: Vec<&[u8]> = bounded.iter().map(|(_, _, chunk)| chunk.as_slice()).collect();
    let response = read_whole_log(&harness, stream).await;
    assert_eq!(
        status(&response),
        200,
        "case \"a produced write at the ceiling\": expected HTTP 200 from GetMedia, got {} ({})",
        status(&response),
        error_code(&response)
    );
    let delivered: Vec<String> = split_payload(
        "a produced write at the ceiling",
        response.body(),
        &expected_media,
    )
    .iter()
    .map(|chunk| chunk.tag("AWS_KINESISVIDEO_FRAGMENT_NUMBER"))
    .collect();
    assert_eq!(
        delivered, expected_kept,
        "case \"a produced write at the ceiling\": expected a read to serve exactly the \
         fragments the log kept, got {delivered:?}"
    );
}
