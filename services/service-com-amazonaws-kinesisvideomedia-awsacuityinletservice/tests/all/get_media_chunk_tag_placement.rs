// SPDX-License-Identifier: CC0-1.0

//! WHERE a `GetMedia` payload carries each chunk's `AWS_KINESISVIDEO_*` metadata, read
//! back through the maintained Matroska reader — what a client's demuxer sees.
//!
//! The rule under test, one level above any single call:
//!
//! > The chunks a `GetMedia` payload carries INCLUDE their `AWS_KINESISVIDEO_*` metadata:
//! > `Tags` is a level-1 Matroska element — a child of the Segment — so the element
//! > carrying a chunk's metadata is written inside THAT chunk's own Segment, in front of
//! > the media it describes, with everything the producer wrote still in it, unchanged.
//! > A client that reads the payload as Matroska therefore finds a chunk's documented
//! > metadata on the Segment that holds that chunk's media, whatever selector the session
//! > started at and however many chunks it carries.
//!
//! The rows span what the rule generalises over: how many chunks the session carries, how
//! many frames each of those chunks holds, which start selector the session began at, and
//! how the producer wrote the segment of the container those chunks were ingested from —
//! one of known size, and one of unknown size as a live producer writes it.
//! Media written into a stream's log that is no Matroska document at all has no element
//! tree to carry the metadata in; its own case pins what the payload does with it, because
//! the framing is the only channel the continuation token reaches a client through and is
//! therefore never dropped.
//!
//! Every answer is read over the wire through the router the production emulator mounts,
//! and every chunk is produced through the real ingest plane (`POST /putMedia`), which is
//! what stores a chunk as the complete Matroska document this rule is about.

use std::io::Cursor;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use webm_iterable::matroska_spec::{Master, MatroskaSpec};
use webm_iterable::WebmIterator;

use crate::control_plane_stream_reads::{error_code, status, Harness};
use crate::get_media::split_payload;
use crate::put_media_ingest::{cluster, ingest_headers, Cluster, Container};

/// The epoch instant every capture instant in this suite is laid out from, on a whole
/// second so an instant sent as epoch seconds is exact.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// The address the requests of this suite arrive on: this emulator's own data endpoint
/// host.
const HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The five tag names `GetMediaOutput$Payload` documents for a returned chunk
/// (`smithy_query(query="doc", shape="GetMediaOutput", member="Payload")`:
/// AWS_KINESISVIDEO_CONTINUATION_TOKEN, AWS_KINESISVIDEO_MILLIS_BEHIND_NOW,
/// AWS_KINESISVIDEO_FRAGMENT_NUMBER, AWS_KINESISVIDEO_SERVER_TIMESTAMP,
/// AWS_KINESISVIDEO_PRODUCER_TIMESTAMP), in the order this test compares them sorted.
const DOCUMENTED_TAG_NAMES: &[&str] = &[
    "AWS_KINESISVIDEO_CONTINUATION_TOKEN",
    "AWS_KINESISVIDEO_FRAGMENT_NUMBER",
    "AWS_KINESISVIDEO_MILLIS_BEHIND_NOW",
    "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP",
    "AWS_KINESISVIDEO_SERVER_TIMESTAMP",
];

const FRAGMENT_NUMBER_TAG: &str = "AWS_KINESISVIDEO_FRAGMENT_NUMBER";
const PRODUCER_TIMESTAMP_TAG: &str = "AWS_KINESISVIDEO_PRODUCER_TIMESTAMP";
const CONTINUATION_TOKEN_TAG: &str = "AWS_KINESISVIDEO_CONTINUATION_TOKEN";

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// `StartSelector` for a read of the whole log.
fn earliest() -> serde_json::Value {
    serde_json::json!({ "StartSelectorType": "EARLIEST" })
}

/// One chunk of a payload, as the Matroska reader sees it: one Segment.
#[derive(Debug, Default)]
struct ReadChunk {
    /// Every `TagName`/`TagString` pair the Segment carries, in document order.
    tags: Vec<(String, String)>,
    /// How many `Tags` master elements the Segment carries. One: the chunk's own
    /// metadata.
    tags_masters: usize,
    /// How many of those masters were opened after a Cluster of this Segment had
    /// started — metadata written BEHIND the media it describes, which a client reading
    /// forwards would meet only after the frames.
    tags_behind_the_media: usize,
    /// The frames the Segment's Clusters carry, in document order.
    frames: Vec<Vec<u8>>,
}

/// What one walk of a payload sees.
#[derive(Debug, Default)]
struct ReadPayload {
    /// One entry per Segment the payload holds, in the order it holds them.
    chunks: Vec<ReadChunk>,
    /// How many `Tags` masters sit at level 0 — outside every Segment, where the element
    /// describes no chunk at all. `Tags` is a level-1 element, so this is zero.
    tags_outside_a_segment: usize,
}

/// The payload read by the maintained Matroska reader: what a client's demuxer sees.
fn walk(case: &str, payload: &[u8]) -> ReadPayload {
    let mut seen = ReadPayload::default();
    // How many Segments are open: the LEVEL the element being read sits at.
    let mut depth = 0usize;
    let mut inside_cluster = false;
    let mut name: Option<String> = None;
    for read in WebmIterator::new(Cursor::new(payload), &[]) {
        let Ok(element) = read else {
            panic!(
                "case {case:?}: the payload must read as Matroska, got {:?} after {} chunk(s)",
                read.err(),
                seen.chunks.len()
            );
        };
        match &element {
            MatroskaSpec::Segment(Master::Start) => {
                depth += 1;
                inside_cluster = false;
                seen.chunks.push(ReadChunk::default());
            }
            MatroskaSpec::Segment(Master::End) => depth = depth.saturating_sub(1),
            MatroskaSpec::Cluster(Master::Start) => inside_cluster = true,
            MatroskaSpec::Tags(Master::Start) => {
                if depth == 0 {
                    seen.tags_outside_a_segment += 1;
                }
                if let Some(chunk) = seen.chunks.last_mut() {
                    chunk.tags_masters += 1;
                    if inside_cluster {
                        chunk.tags_behind_the_media += 1;
                    }
                }
            }
            MatroskaSpec::TagName(value) => name = Some(value.clone()),
            MatroskaSpec::TagString(value) => {
                let Some(held) = name.take() else {
                    panic!("case {case:?}: a TagString with no TagName in front of it");
                };
                if let Some(chunk) = seen.chunks.last_mut() {
                    chunk.tags.push((held, value.clone()));
                }
            }
            MatroskaSpec::SimpleBlock(_) => {
                let Ok(block) = webm_iterable::matroska_spec::SimpleBlock::try_from(&element)
                else {
                    panic!("case {case:?}: a SimpleBlock the reader cannot read");
                };
                if let Some(chunk) = seen.chunks.last_mut() {
                    chunk.frames.push(block.raw_frame_data().to_vec());
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        depth, 0,
        "case {case:?}: every chunk's Segment must be closed, {depth} left open"
    );
    seen
}

impl ReadChunk {
    /// The value this chunk's metadata states for `name`, or the empty string when it
    /// states none.
    fn tag(&self, name: &str) -> String {
        self.tags
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    }

    /// The tag names this chunk carries, sorted, for comparison against the documented
    /// catalog.
    fn tag_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.tags.iter().map(|(name, _)| name.clone()).collect();
        names.sort();
        names
    }
}

/// POST one ingest session at this emulator's data endpoint: the headers a producer sends
/// and the container as the body.
async fn put_media(
    harness: &Harness,
    headers: &[(&'static str, String)],
    body: Vec<u8>,
) -> http::Response<Bytes> {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{HOST}/putMedia"))
        .header("host", HOST)
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261205/us-east-1/kinesisvideo/\
             aws4_request, SignedHeaders=host, Signature=0000",
        );
    for (name, value) in headers {
        request = request.header(*name, value.clone());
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

/// One row: a producer session's Clusters, as `(capture offset in milliseconds, frames)`.
struct Row {
    case: &'static str,
    clusters: &'static [(u64, usize)],
}

/// The rows: the chunk count and the frames per chunk the rule has to hold over.
const ROWS: &[Row] = &[
    Row {
        case: "one chunk of one frame",
        clusters: &[(0, 1)],
    },
    Row {
        case: "one chunk of several frames",
        clusters: &[(0, 3)],
    },
    Row {
        case: "two chunks",
        clusters: &[(0, 2), (10_000, 1)],
    },
    Row {
        case: "four chunks of differing frame counts",
        clusters: &[(0, 1), (10_000, 2), (20_000, 3), (30_000, 1)],
    },
];

/// Produce one session of `clusters` to `name` through the ingest plane and answer the
/// frames each Cluster submitted, in order.
async fn ingest(
    harness: &Harness,
    case: &str,
    name: &str,
    clusters: &[(u64, usize)],
) -> Vec<Vec<Vec<u8>>> {
    let submitted: Vec<_> = clusters
        .iter()
        .enumerate()
        .map(|(index, (offset, frames))| {
            // A marker per Cluster, so one chunk's frames cannot be mistaken for
            // another's.
            cluster(BASE_MILLIS + offset, *frames, 33, 0xA0 ^ (index as u8))
        })
        .collect();
    let frames: Vec<Vec<Vec<u8>>> = submitted.iter().map(|cluster| cluster.frames()).collect();
    let response = put_media(
        harness,
        &ingest_headers(
            ("x-amzn-stream-name", name.to_string()),
            "ABSOLUTE",
            at(BASE_MILLIS),
        ),
        Container::of(submitted).bytes(),
    )
    .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: the ingest expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    frames
}

/// How many of the log's chunks a case expects the payload to deliver.
#[derive(Clone, Copy, Debug)]
enum Delivered {
    /// This many, the last of the log: the run the case's selector names.
    Exactly(usize),
    /// A suffix of the log of whatever length the selector's own cursor rule makes it —
    /// what a selector resolved from the RECEIVE instant delivers, since the fragments of
    /// one ingest session are received together. WHICH chunks a selector delivers is the
    /// subject of the cursor suites; this one is about how each delivered chunk is framed.
    ASuffix,
}

/// Check one payload against the rule, where the session delivered `delivered` of `log`'s
/// chunks: one Segment per delivered chunk, each carrying exactly one `Tags` element of
/// its own INSIDE it and in front of its media, with the producer's frames untouched.
fn assert_framing(
    case: &str,
    payload: &[u8],
    log: &[Vec<Vec<u8>>],
    delivered: Delivered,
) -> Vec<ReadChunk> {
    let count = match delivered {
        Delivered::Exactly(count) => count,
        Delivered::ASuffix => walk(case, payload).chunks.len(),
    };
    assert!(
        count >= 1 && count <= log.len(),
        "case {case:?}: a session of this log delivers between one and {} chunk(s), \
         got {count}",
        log.len()
    );
    assert_framing_inside_each_segment(case, payload, &log[log.len() - count..])
}

/// Check one payload against the rule: one Segment per delivered chunk, each carrying
/// exactly one `Tags` element of its own INSIDE it and in front of its media, with the
/// producer's frames untouched.
fn assert_framing_inside_each_segment(
    case: &str,
    payload: &[u8],
    expected_frames: &[Vec<Vec<u8>>],
) -> Vec<ReadChunk> {
    let read = walk(case, payload);
    assert_eq!(
        read.tags_outside_a_segment,
        0,
        "case {case:?}: Tags is a level-1 element, so no chunk's metadata may sit outside \
         a Segment, got {} at level 0",
        read.tags_outside_a_segment
    );
    assert_eq!(
        read.chunks.len(),
        expected_frames.len(),
        "case {case:?}: expected one Segment per delivered chunk ({}), got {}",
        expected_frames.len(),
        read.chunks.len()
    );
    for (index, (chunk, frames)) in read.chunks.iter().zip(expected_frames).enumerate() {
        assert_eq!(
            chunk.tags_masters, 1,
            "case {case:?}: chunk {index} must carry exactly one Tags element of its own, \
             got {}",
            chunk.tags_masters
        );
        assert_eq!(
            chunk.tags_behind_the_media, 0,
            "case {case:?}: chunk {index}'s metadata must be written in front of the media \
             it describes, got {} element(s) after a Cluster",
            chunk.tags_behind_the_media
        );
        assert_eq!(
            chunk.tag_names(),
            DOCUMENTED_TAG_NAMES
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: chunk {index} must carry the documented tag catalog, got {:?}",
            chunk.tags
        );
        assert_eq!(
            &chunk.frames, frames,
            "case {case:?}: chunk {index} must carry the frames the producer submitted, \
             got {:?}",
            chunk.frames
        );
    }
    read.chunks
}

/// RULE: every chunk a `GetMedia` payload carries holds its own `AWS_KINESISVIDEO_*`
/// `Tags` element INSIDE its Segment, in front of the media that element describes — over
/// the chunk counts and frame counts a session can answer.
#[tokio::test]
async fn each_chunks_metadata_is_carried_inside_that_chunks_segment() {
    let harness = Harness::new();

    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("tag-placement-{index}");
        harness.create_stream(&name).await;
        let frames = ingest(&harness, row.case, &name, row.clusters).await;

        let read = harness
            .get_media(&serde_json::json!({ "StreamName": name }), earliest())
            .await;
        assert_eq!(
            status(&read),
            200,
            "case {:?}: the read expected HTTP 200, got {} ({})",
            row.case,
            status(&read),
            error_code(&read)
        );

        let chunks = assert_framing(
            row.case,
            read.body(),
            &frames,
            Delivered::Exactly(row.clusters.len()),
        );

        // And the metadata each Segment carries is that chunk's own: the fragment numbers
        // the stream minted, in the documented order, each with the capture instant its
        // Cluster named and a cursor of its own.
        let numbers: Vec<String> = chunks
            .iter()
            .map(|chunk| chunk.tag(FRAGMENT_NUMBER_TAG))
            .collect();
        let expected: Vec<String> = (1..=row.clusters.len()).map(|at| at.to_string()).collect();
        assert_eq!(
            numbers, expected,
            "case {:?}: expected the minted fragment numbers in order, got {numbers:?}",
            row.case
        );
        for (index, (chunk, (offset, _))) in chunks.iter().zip(row.clusters).enumerate() {
            assert_eq!(
                chunk.tag(PRODUCER_TIMESTAMP_TAG),
                (BASE_MILLIS + offset).to_string(),
                "case {:?}: chunk {index} must state the capture instant its Cluster named",
                row.case
            );
        }
        let mut tokens: Vec<String> = chunks
            .iter()
            .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
            .collect();
        assert!(
            tokens.iter().all(|token| !token.is_empty()),
            "case {:?}: every chunk carries the cursor that resumes after it, got {tokens:?}",
            row.case
        );
        tokens.sort();
        tokens.dedup();
        assert_eq!(
            tokens.len(),
            row.clusters.len(),
            "case {:?}: each chunk's cursor is its own, got {tokens:?}",
            row.case
        );
    }
}

/// RULE, from the other side: the placement is the CHUNK's, not one selector's — every
/// start selector that answers media answers it framed the same way.
#[tokio::test]
async fn every_selector_answers_its_chunks_framed_inside_their_segments() {
    let harness = Harness::new();
    let name = "tag-placement-selectors";
    harness.create_stream(name).await;
    let frames = ingest(
        &harness,
        "selectors",
        name,
        &[(0, 2), (10_000, 1), (20_000, 3)],
    )
    .await;

    // A cursor minted by a read of the whole log, so the resumption selector is driven by
    // a token this service issued rather than by a value a test made up.
    let first = harness
        .get_media(&serde_json::json!({ "StreamName": name }), earliest())
        .await;
    let token = assert_framing(
        "the whole log",
        first.body(),
        &frames,
        Delivered::Exactly(frames.len()),
    )
    .first()
    .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
    .unwrap_or_default();
    assert!(
        !token.is_empty(),
        "setup \"selectors\": the first chunk must carry a continuation token"
    );

    // (case, selector, how many of the log's chunks the session delivers)
    let rows: Vec<(&str, serde_json::Value, Delivered)> = vec![
        ("EARLIEST", earliest(), Delivered::Exactly(3)),
        (
            "NOW",
            serde_json::json!({ "StartSelectorType": "NOW" }),
            Delivered::ASuffix,
        ),
        (
            "FRAGMENT_NUMBER",
            serde_json::json!({
                "StartSelectorType": "FRAGMENT_NUMBER",
                "AfterFragmentNumber": "1",
            }),
            Delivered::Exactly(2),
        ),
        (
            "PRODUCER_TIMESTAMP",
            serde_json::json!({
                "StartSelectorType": "PRODUCER_TIMESTAMP",
                "StartTimestamp": (BASE_MILLIS + 10_000) as f64 / 1000.0,
            }),
            Delivered::Exactly(2),
        ),
        (
            "SERVER_TIMESTAMP",
            serde_json::json!({
                "StartSelectorType": "SERVER_TIMESTAMP",
                "StartTimestamp": 0.0,
            }),
            Delivered::Exactly(3),
        ),
        (
            "CONTINUATION_TOKEN",
            serde_json::json!({
                "StartSelectorType": "CONTINUATION_TOKEN",
                "ContinuationToken": token,
            }),
            Delivered::Exactly(2),
        ),
    ];

    for (case, selector, delivered) in rows {
        let response = harness
            .get_media(&serde_json::json!({ "StreamName": name }), selector)
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            status(&response),
            error_code(&response)
        );
        // The chunks a selector delivers are a run to the END of the log, which is what
        // every selector of this suite's rows names.
        assert_framing(case, response.body(), &frames, delivered);
    }
}

/// RULE: media a stream's log holds that is NOT a Matroska document has no element tree to
/// carry the metadata in, so it is served exactly as it was stored with the framing after
/// it — the framing itself is never dropped, because it is the only channel the
/// continuation token reaches a client through.
#[tokio::test]
async fn media_that_is_no_matroska_document_still_carries_its_framing() {
    let harness = Harness::new();

    // Rows: how many such chunks the log holds, over media of differing lengths — one of
    // them empty, so a payload that padded or concatenated them wrongly cannot pass.
    let media: &[&[u8]] = &[b"not-a-matroska-document", b"", b"\x00\x01\xff-opaque"];
    for held in [1usize, media.len()] {
        let case = format!("{held} opaque chunk(s)");
        let name = format!("opaque-media-{held}");
        harness.create_stream(&name).await;
        harness.produce(Some(&name), None, &media[..held]);

        let response = harness
            .get_media(&serde_json::json!({ "StreamName": name }), earliest())
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            status(&response),
            error_code(&response)
        );
        let chunks = split_payload(&case, response.body(), &media[..held]);
        assert_eq!(
            chunks.len(),
            held,
            "case {case:?}: expected {held} chunk(s), got {}",
            chunks.len()
        );
        for (index, chunk) in chunks.iter().enumerate() {
            assert_eq!(
                chunk.tag(FRAGMENT_NUMBER_TAG),
                (index + 1).to_string(),
                "case {case:?}: chunk {index} must state the fragment number it was stored \
                 under, got {:?}",
                chunk.tags
            );
            assert!(
                !chunk.tag(CONTINUATION_TOKEN_TAG).is_empty(),
                "case {case:?}: chunk {index} must carry the cursor that resumes after it"
            );
        }
    }
}

/// How a producer wrote the `Segment` of the container it submitted: the level-0 shape of
/// the media the ingest plane is handed, which the chunk it persists is a Matroska
/// document of its own whichever of them the producer sent.
#[derive(Clone, Copy, Debug)]
enum Submitted {
    /// A `Segment` of known size.
    SizedSegment,
    /// A `Segment` written at an unknown size, as a live producer writes the segment of a
    /// session whose end has not happened yet.
    UnknownSizeSegment,
}

impl Submitted {
    /// The bytes of a container carrying `clusters`, framed this way.
    fn container(self, clusters: Vec<Cluster>) -> Vec<u8> {
        match self {
            Self::SizedSegment => Container::of(clusters).bytes(),
            Self::UnknownSizeSegment => Container::of_unknown_size(clusters).bytes(),
        }
    }
}

/// One row of the segment-framing table.
struct FramingRow {
    case: &'static str,
    /// How the producer wrote the `Segment` of the container it submitted.
    submitted: Submitted,
    /// The Clusters that container carries, as `(capture offset in milliseconds, frames)`.
    clusters: &'static [(u64, usize)],
}

/// The rows: the segment forms a producer writes, over the chunk counts and frame counts
/// the rule has to hold over.
const FRAMING_ROWS: &[FramingRow] = &[
    FramingRow {
        case: "a sized segment, one chunk",
        submitted: Submitted::SizedSegment,
        clusters: &[(0, 2)],
    },
    FramingRow {
        case: "a sized segment, three chunks of differing frame counts",
        submitted: Submitted::SizedSegment,
        clusters: &[(0, 1), (10_000, 3), (20_000, 2)],
    },
    FramingRow {
        case: "an unknown-size segment, one chunk",
        submitted: Submitted::UnknownSizeSegment,
        clusters: &[(0, 2)],
    },
    FramingRow {
        case: "an unknown-size segment, two chunks",
        submitted: Submitted::UnknownSizeSegment,
        clusters: &[(0, 1), (10_000, 3)],
    },
];

/// How many fragments one acknowledgement stream reports `PERSISTED`: the body a
/// `POST /putMedia` session answers with is one JSON acknowledgement per line.
fn persisted(response: &http::Response<Bytes>) -> usize {
    String::from_utf8_lossy(response.body())
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|event| {
            event.get("EventType").and_then(serde_json::Value::as_str) == Some("PERSISTED")
        })
        .count()
}

/// RULE: a chunk the ingest plane persists is a standalone Matroska document whose media
/// sits inside a `Segment` the chunk opens and closes — `Cluster`, `Tracks` and `Tags` are
/// level-1 elements, children of the Segment — so every chunk a `GetMedia` payload carries
/// holds its own `AWS_KINESISVIDEO_*` element INSIDE its Segment however the producer
/// wrote the segment of the container it was ingested from.
#[tokio::test]
async fn every_chunk_is_served_inside_a_segment_however_its_container_was_framed() {
    let harness = Harness::new();

    for (index, row) in FRAMING_ROWS.iter().enumerate() {
        let FramingRow {
            case,
            submitted,
            clusters,
        } = row;
        let name = format!("segment-framing-{index}");
        harness.create_stream(&name).await;
        let built: Vec<Cluster> = clusters
            .iter()
            .enumerate()
            .map(|(at, (offset, frames))| {
                // A marker per Cluster, so one chunk's frames cannot be mistaken for
                // another's.
                cluster(BASE_MILLIS + offset, *frames, 33, 0xC0 ^ (at as u8))
            })
            .collect();
        let frames: Vec<Vec<Vec<u8>>> = built.iter().map(|cluster| cluster.frames()).collect();

        let ack = put_media(
            &harness,
            &ingest_headers(
                ("x-amzn-stream-name", name.clone()),
                "ABSOLUTE",
                at(BASE_MILLIS),
            ),
            submitted.container(built),
        )
        .await;
        assert_eq!(
            status(&ack),
            200,
            "case {case:?}: the ingest expected HTTP 200, got {} ({})",
            status(&ack),
            error_code(&ack)
        );
        // The chunks this rule is about are the ones the ingest plane really took in, so
        // the session has to have persisted one fragment per submitted Cluster.
        assert_eq!(
            persisted(&ack),
            clusters.len(),
            "case {case:?}: expected one PERSISTED acknowledgement per submitted Cluster \
             ({}), got {} ({:?})",
            clusters.len(),
            persisted(&ack),
            String::from_utf8_lossy(ack.body())
        );

        let read = harness
            .get_media(&serde_json::json!({ "StreamName": name }), earliest())
            .await;
        assert_eq!(
            status(&read),
            200,
            "case {case:?}: the read expected HTTP 200, got {} ({})",
            status(&read),
            error_code(&read)
        );
        assert_framing_inside_each_segment(case, read.body(), &frames);
    }
}
