// SPDX-License-Identifier: CC0-1.0

//! The ERROR half of `GetMedia`'s payload contract: what a session that stops reports, and
//! which requests stop a session rather than being refused.
//!
//! The rule under test, one level above any single call:
//!
//! > `GetMedia` is answered before its media is produced, so an error that STOPS the
//! > session it answered is reported in the payload rather than as an HTTP status: the
//! > `Tags` element the session ends with carries `AWS_KINESISVIDEO_ERROR_CODE`, the
//! > documented description of the condition, and `AWS_KINESISVIDEO_ERROR_ID`, the integer
//! > the payload's catalog assigns it — and because the payload is Matroska and `Tags` is a
//! > level-1 element, that element is served inside a level-0 `Segment`, which for a
//! > session carrying no chunk is a Segment the payload opens for it. A start selector that
//! > names a fragment of the
//! > addressed stream which its media no longer holds stops a session that way — the
//! > catalog's "4000 - Requested fragment is not found" — while a selector this service
//! > cannot place on the stream at all starts no session and is still refused with the
//! > modelled error (HTTP 400 `InvalidArgumentException`), and a session that serves media
//! > carries no error tag at all.
//!
//! The rows span what the rule generalises over: WHICH identifier names the fragment that
//! is gone (a fragment number and a continuation token), WHERE in the run of fragments that
//! are gone it sits (the stream's first, the last one dropped, one between them), the
//! boundary just inside what the log still holds, the ways an identifier names nothing on
//! the stream at all (below the numbers the stream minted, past them, another spelling of
//! one of them, a token of another log, arbitrary text), and both identifier forms the
//! request addresses the stream with.
//!
//! Every answer is read over the wire through the router the production emulator mounts;
//! the fragments are seeded through the ingest plane's own state writer
//! (`ingest_fragment`), which is what bounds a stream's media log and therefore the only
//! writer that drops a fragment off its oldest end.

use std::io::Cursor;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;
use webm_iterable::matroska_spec::{Master, MatroskaSpec};
use webm_iterable::WebmIterator;

use crate::control_plane_stream_reads::{error_code, status, Harness, REGION};
use crate::get_media::{
    assert_same_media_apart_from_credentials, read_ebml_element, read_kvs_tags, ID_SEGMENT,
};
use crate::refusal_message_fidelity::message;

/// The two tags a stopped session reports, and the description and integer id the catalog
/// assigns the one condition this emulator can reach.
///
/// Written out here rather than read off the handler's own constants: a test that
/// re-asserted those would follow any drift of them instead of pinning the contract. Source:
/// `GetMediaOutput$Payload` — "The following tags will be present if an error occurs:
/// AWS_KINESISVIDEO_ERROR_CODE - String description of an error that caused GetMedia to
/// stop. AWS_KINESISVIDEO_ERROR_ID: Integer code of the error." over the catalog whose
/// entry for a fragment that is not there reads "4000 - Requested fragment is not found"
/// (`smithy_query(query="doc", shape="GetMediaOutput", member="Payload",
/// model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`).
const ERROR_CODE_TAG: &str = "AWS_KINESISVIDEO_ERROR_CODE";
const ERROR_ID_TAG: &str = "AWS_KINESISVIDEO_ERROR_ID";
const FRAGMENT_NOT_FOUND_DESCRIPTION: &str = "Requested fragment is not found";
const FRAGMENT_NOT_FOUND_ID: &str = "4000";

/// The sentence a fragment number that names nothing on the stream is refused with, from
/// the suite that owns that wording ([`crate::fragment_number_refusal_wording`]): the other
/// channel, so a row of each table shows which channel a request lands in.
fn invalid_fragment_numbers_sentence(fragment_number: &str) -> String {
    format!("Fragment numbers are invalid : [{fragment_number}]")
}

/// The epoch instant the seeded capture instants are laid out from.
const BASE_MILLIS: u64 = 1_761_000_000_000;

/// Milliseconds between two consecutive seeded capture instants.
const SPACING_MILLIS: u64 = 10;

/// How many fragments past the per-stream log ceiling this suite produces, which is how
/// many the log drops off its oldest end. More than one, so a row can sit at either end of
/// the run that is gone and between them.
const OVERSHOOT: usize = 6;

fn at(millis: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_millis(millis)
}

/// The media bytes of the fragment seeded at `index`: distinct per fragment, so a payload
/// that served the wrong chunk cannot pass.
fn chunk_bytes(index: usize) -> Vec<u8> {
    format!("chunk-{index:05}").into_bytes()
}

/// Seed `count` fragments on `stream_name`, continuing where the last seed stopped, through
/// the ingest plane's one write — the writer that bounds what a stream's log holds, and so
/// the one that makes a fragment age off its oldest end. Answers the fragment numbers it
/// minted.
fn ingest(harness: &Harness, stream_name: &str, from: usize, count: usize) -> Vec<String> {
    let state = media::state::service_state(&*harness.engine).expect("the media store");
    let mut store = state.lock();
    (from..from + count)
        .map(|index| {
            let millis = BASE_MILLIS + (index as u64) * SPACING_MILLIS;
            store
                .ingest_fragment(
                    &*harness.engine,
                    REGION,
                    Some(stream_name),
                    None,
                    media::state::ProducedFragment {
                        chunk: chunk_bytes(index),
                        producer_timestamp: at(millis),
                        server_timestamp: at(millis + 1),
                        duration_millis: SPACING_MILLIS,
                    },
                )
                .unwrap_or_else(|| {
                    panic!("setup \"seed {stream_name}\": a registered stream must take media")
                })
        })
        .collect()
}

/// The `AWS_KINESISVIDEO_*` pairs of the one `Tags` element `payload` carries, when the
/// payload is exactly the Matroska document a session that stopped before any chunk answers:
/// one level-0 `Segment` and nothing else, holding that element and nothing else. `None`
/// when the payload carries anything else.
///
/// `Tags` is a level-1 Matroska element — a child of the `Segment` — so the document the
/// payload is reads the reported condition only inside one, which
/// [`a_stopped_sessions_payload_is_a_matroska_document_the_reader_walks`] walks with the
/// maintained Matroska reader the way a client's demuxer does.
fn only_tags_element(payload: &[u8]) -> Option<Vec<(String, String)>> {
    let (id, segment, used) = read_ebml_element(payload)?;
    if id != ID_SEGMENT || used != payload.len() {
        return None;
    }
    let (_, _, inside) = read_ebml_element(segment)?;
    let tags = read_kvs_tags(segment);
    (inside == segment.len() && !tags.is_empty()).then_some(tags)
}

/// The value of `name` in `tags`, or the empty string when the element does not carry it.
fn tag(tags: &[(String, String)], name: &str) -> String {
    tags.iter()
        .find(|(tag, _)| tag == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// What a row expects of the answer.
#[derive(Clone, Debug)]
enum Expected {
    /// The session stopped: HTTP 200 whose whole payload is the error framing.
    StoppedSession,
    /// The request named nothing on the stream: HTTP 400 `InvalidArgumentException` with
    /// this sentence.
    Refused(String),
    /// The session served media, starting with this fragment number.
    Served(String),
}

/// RULE: a start selector naming a fragment of the stream whose media the log no longer
/// holds stops the session it answered and reports that in the payload's error tags, while
/// a selector naming nothing on the stream at all is still refused and one naming media the
/// log holds still serves it.
#[tokio::test]
async fn a_session_stopped_by_a_missing_fragment_reports_the_documented_error_tags() {
    let harness = Harness::new();
    let name = "error-tag-probe";
    let arn = harness.create_stream(name).await;

    // Fill the log exactly to its ceiling, read it once to be handed a cursor for every
    // chunk it holds, then produce past the ceiling so the oldest fragments — and the
    // cursors that named them — are dropped.
    let ceiling = media::state::MAX_STORED_FRAGMENTS_PER_STREAM;
    let filled = ingest(&harness, name, 0, ceiling);
    let seeded: Vec<Vec<u8>> = (0..ceiling).map(chunk_bytes).collect();
    let tokens = cursors_of_the_whole_log(&harness, name, &seeded).await;
    assert_eq!(
        tokens.len(),
        ceiling,
        "setup \"read the full log\": expected one cursor per held chunk, got {}",
        tokens.len()
    );
    let overflowed = ingest(&harness, name, ceiling, OVERSHOOT);

    // What the drop left: the first OVERSHOOT fragment numbers are gone, the rest are held.
    let dropped_numbers: Vec<String> = filled[..OVERSHOOT].to_vec();
    let oldest_held = filled[OVERSHOOT].clone();
    let newest_held = overflowed
        .last()
        .cloned()
        .expect("the overflowing seed minted fragment numbers");
    let past_the_newest = (newest_held.parse::<u64>().expect("a decimal number") + 1).to_string();

    // A cursor minted for a chunk that has since been dropped names a fragment of the
    // stream that is gone; the cursor minted for the chunk at the drop boundary still names
    // media the log holds.
    let dropped_cursors = &tokens[..OVERSHOOT - 1];
    let surviving_cursor = tokens[OVERSHOOT - 1].clone();

    // (case, the start selector, what the answer must be)
    let mut rows: Vec<(String, serde_json::Value, Expected)> = vec![
        (
            "the stream's first fragment number, since dropped".to_string(),
            fragment_number_selector(&dropped_numbers[0]),
            Expected::StoppedSession,
        ),
        (
            "a fragment number between the ends of the run that was dropped".to_string(),
            fragment_number_selector(&dropped_numbers[OVERSHOOT / 2]),
            Expected::StoppedSession,
        ),
        (
            "the newest fragment number that was dropped".to_string(),
            fragment_number_selector(&dropped_numbers[OVERSHOOT - 1]),
            Expected::StoppedSession,
        ),
        (
            "a cursor minted for the stream's first chunk, since dropped".to_string(),
            continuation_token_selector(&dropped_cursors[0]),
            Expected::StoppedSession,
        ),
        (
            "a cursor minted for the last chunk that was dropped".to_string(),
            continuation_token_selector(&dropped_cursors[OVERSHOOT - 2]),
            Expected::StoppedSession,
        ),
        (
            "a fragment number below every number the stream minted".to_string(),
            fragment_number_selector("0"),
            Expected::Refused(invalid_fragment_numbers_sentence("0")),
        ),
        (
            "a fragment number one past the stream's newest".to_string(),
            fragment_number_selector(&past_the_newest),
            Expected::Refused(invalid_fragment_numbers_sentence(&past_the_newest)),
        ),
        (
            "another spelling of a fragment number that was dropped".to_string(),
            fragment_number_selector(&format!("0{}", dropped_numbers[0])),
            Expected::Refused(invalid_fragment_numbers_sentence(&format!(
                "0{}",
                dropped_numbers[0]
            ))),
        ),
        (
            "a cursor shaped like one of another log's".to_string(),
            continuation_token_selector("kvm-999-1"),
            // The token channel's own sentence, owned by `refusal_message_fidelity`.
            Expected::Refused("Illegal embedded sign character".to_string()),
        ),
        (
            "a cursor of arbitrary text".to_string(),
            continuation_token_selector("bogus-token-000"),
            Expected::Refused("Illegal embedded sign character".to_string()),
        ),
        (
            "the earliest chunk the log still holds".to_string(),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
            Expected::Served(oldest_held.clone()),
        ),
        (
            "a cursor at the boundary of what was dropped".to_string(),
            continuation_token_selector(&surviving_cursor),
            Expected::Served(oldest_held.clone()),
        ),
    ];
    // The fragment number the log still holds at its oldest end: the session starts with
    // the chunk AFTER it.
    rows.push((
        "the oldest fragment number the log still holds".to_string(),
        fragment_number_selector(&oldest_held),
        Expected::Served(filled[OVERSHOOT + 1].clone()),
    ));

    let addressings: Vec<(&str, serde_json::Value)> = vec![
        ("by name", serde_json::json!({ "StreamName": name })),
        ("by ARN", serde_json::json!({ "StreamARN": arn.clone() })),
    ];

    for (row_case, selector, expected) in &rows {
        for (addressing_case, addressing) in &addressings {
            let case = format!("{row_case}, addressed {addressing_case}");
            let response = harness.get_media(addressing, selector.clone()).await;
            match expected {
                Expected::StoppedSession => {
                    assert_eq!(
                        status(&response),
                        200,
                        "case {case:?}: a session that stopped is still answered 200, got {} \
                         ({})",
                        status(&response),
                        error_code(&response)
                    );
                    let tags = only_tags_element(response.body()).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected the payload to be exactly the error \
                             framing, got {} byte(s): {:?}",
                            response.body().len(),
                            response.body()
                        )
                    });
                    assert_eq!(
                        tag(&tags, ERROR_CODE_TAG),
                        FRAGMENT_NOT_FOUND_DESCRIPTION,
                        "case {case:?}: expected {ERROR_CODE_TAG} \
                         {FRAGMENT_NOT_FOUND_DESCRIPTION:?}, got {tags:?}"
                    );
                    assert_eq!(
                        tag(&tags, ERROR_ID_TAG),
                        FRAGMENT_NOT_FOUND_ID,
                        "case {case:?}: expected {ERROR_ID_TAG} {FRAGMENT_NOT_FOUND_ID:?}, \
                         got {tags:?}"
                    );
                    // No chunk was delivered, so the element carries the error pair and
                    // nothing a chunk's framing would report.
                    assert_eq!(
                        tags.len(),
                        2,
                        "case {case:?}: expected exactly the two documented error tags, \
                         got {tags:?}"
                    );
                }
                Expected::Refused(sentence) => {
                    assert_eq!(
                        status(&response),
                        400,
                        "case {case:?}: expected HTTP 400, got {} ({})",
                        status(&response),
                        error_code(&response)
                    );
                    assert_eq!(
                        error_code(&response),
                        "InvalidArgumentException",
                        "case {case:?}: expected InvalidArgumentException, got {:?}",
                        error_code(&response)
                    );
                    let answered = message(&response);
                    assert_eq!(
                        answered, *sentence,
                        "case {case:?}: expected {sentence:?}, got {answered:?}"
                    );
                }
                Expected::Served(first_number) => {
                    assert_eq!(
                        status(&response),
                        200,
                        "case {case:?}: expected HTTP 200, got {} ({})",
                        status(&response),
                        error_code(&response)
                    );
                    let delivered = first_delivered_fragment_number(&case, response.body());
                    assert_eq!(
                        delivered, *first_number,
                        "case {case:?}: expected the session to start with fragment \
                         {first_number:?}, got {delivered:?}"
                    );
                    assert!(
                        !carries(response.body(), ERROR_CODE_TAG)
                            && !carries(response.body(), ERROR_ID_TAG),
                        "case {case:?}: a session that served media reports no error tag"
                    );
                }
            }
        }
    }
}

/// What one walk of a payload with the maintained Matroska reader sees — what a client's
/// demuxer gets when it reads the payload as the "Matroska (MKV) tags" the payload
/// documentation describes.
#[derive(Debug, Default)]
struct WalkedPayload {
    /// How many level-0 `Segment` masters the payload opens.
    segments: usize,
    /// How many `Tags` masters sit INSIDE a Segment — where the Matroska element hierarchy
    /// places a level-1 element.
    tags_inside_a_segment: usize,
    /// How many `Tags` masters sit at level 0, outside every Segment. `Tags` is a level-1
    /// element, so this is zero.
    tags_outside_a_segment: usize,
    /// How many `Cluster` masters the payload carries: a session that stopped before any
    /// chunk delivers no media.
    clusters: usize,
    /// The `TagName`/`TagString` pairs the payload states, in document order.
    pairs: Vec<(String, String)>,
}

/// Walk `payload` with the maintained Matroska reader, the way a client's demuxer does.
/// Panics when the bytes do not read as Matroska at all.
fn walk(case: &str, payload: &[u8]) -> WalkedPayload {
    let mut seen = WalkedPayload::default();
    // How many Segments are open: the LEVEL the element being read sits at.
    let mut depth = 0usize;
    let mut name: Option<String> = None;
    for read in WebmIterator::new(Cursor::new(payload), &[]) {
        let element = read.unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the payload must read as Matroska, got {error:?} after \
                 {} segment(s)",
                seen.segments
            )
        });
        match &element {
            MatroskaSpec::Segment(Master::Start) => {
                depth += 1;
                seen.segments += 1;
            }
            MatroskaSpec::Segment(Master::End) => depth = depth.saturating_sub(1),
            MatroskaSpec::Cluster(Master::Start) => seen.clusters += 1,
            MatroskaSpec::Tags(Master::Start) => {
                if depth == 0 {
                    seen.tags_outside_a_segment += 1;
                } else {
                    seen.tags_inside_a_segment += 1;
                }
            }
            MatroskaSpec::TagName(value) => name = Some(value.clone()),
            MatroskaSpec::TagString(value) => {
                let held = name.take().unwrap_or_else(|| {
                    panic!("case {case:?}: a TagString with no TagName in front of it")
                });
                seen.pairs.push((held, value.clone()));
            }
            _ => {}
        }
    }
    assert_eq!(
        depth, 0,
        "case {case:?}: every Segment the payload opens must be closed, {depth} left open"
    );
    seen
}

/// RULE: the payload a stopped session answers with is a Matroska DOCUMENT — the error
/// framing is a level-1 `Tags` element, so it sits inside a level-0 `Segment` the payload
/// opens for it, and a client demuxing the payload reads the documented
/// `AWS_KINESISVIDEO_ERROR_CODE` / `AWS_KINESISVIDEO_ERROR_ID` pair out of it.
///
/// The rows span what the rule generalises over: WHICH identifier names the fragment that
/// is gone (a fragment number and a continuation token), WHERE in the run of fragments that
/// are gone it sits (the stream's first, the last one dropped, one between them), and both
/// identifier forms the request addresses the stream with.
#[tokio::test]
async fn a_stopped_sessions_payload_is_a_matroska_document_the_reader_walks() {
    let harness = Harness::new();
    let name = "error-tag-document-probe";
    let arn = harness.create_stream(name).await;

    // Fill the log exactly to its ceiling, read it once to be handed a cursor for every
    // chunk it holds, then produce past the ceiling so the oldest fragments — and the
    // cursors that named them — are dropped.
    let ceiling = media::state::MAX_STORED_FRAGMENTS_PER_STREAM;
    let filled = ingest(&harness, name, 0, ceiling);
    let seeded: Vec<Vec<u8>> = (0..ceiling).map(chunk_bytes).collect();
    let tokens = cursors_of_the_whole_log(&harness, name, &seeded).await;
    ingest(&harness, name, ceiling, OVERSHOOT);

    let dropped_numbers = &filled[..OVERSHOOT];
    let dropped_cursors = &tokens[..OVERSHOOT - 1];

    // (case, the start selector naming a fragment the log no longer holds)
    let rows: Vec<(&str, serde_json::Value)> = vec![
        (
            "the stream's first fragment number, since dropped",
            fragment_number_selector(&dropped_numbers[0]),
        ),
        (
            "a fragment number between the ends of the run that was dropped",
            fragment_number_selector(&dropped_numbers[OVERSHOOT / 2]),
        ),
        (
            "the newest fragment number that was dropped",
            fragment_number_selector(&dropped_numbers[OVERSHOOT - 1]),
        ),
        (
            "a cursor minted for the stream's first chunk, since dropped",
            continuation_token_selector(&dropped_cursors[0]),
        ),
        (
            "a cursor minted for the last chunk that was dropped",
            continuation_token_selector(&dropped_cursors[OVERSHOOT - 2]),
        ),
    ];

    let addressings: Vec<(&str, serde_json::Value)> = vec![
        ("by name", serde_json::json!({ "StreamName": name })),
        ("by ARN", serde_json::json!({ "StreamARN": arn.clone() })),
    ];

    for (row_case, selector) in &rows {
        for (addressing_case, addressing) in &addressings {
            let case = format!("{row_case}, addressed {addressing_case}");
            let response = harness.get_media(addressing, selector.clone()).await;
            assert_eq!(
                status(&response),
                200,
                "case {case:?}: a session that stopped is still answered 200, got {} ({})",
                status(&response),
                error_code(&response)
            );
            let read = walk(&case, response.body());
            assert_eq!(
                read.tags_outside_a_segment, 0,
                "case {case:?}: Tags is a level-1 element, so none of the payload's framing \
                 may sit outside a Segment, got {} at level 0",
                read.tags_outside_a_segment
            );
            assert_eq!(
                read.segments, 1,
                "case {case:?}: expected the one Segment the error framing is carried in, \
                 got {}",
                read.segments
            );
            assert_eq!(
                read.tags_inside_a_segment, 1,
                "case {case:?}: expected exactly one Tags element inside that Segment, got {}",
                read.tags_inside_a_segment
            );
            assert_eq!(
                read.clusters, 0,
                "case {case:?}: a session that stopped before any chunk carries no media, \
                 got {} Cluster(s)",
                read.clusters
            );
            assert_eq!(
                read.pairs,
                vec![
                    (
                        ERROR_CODE_TAG.to_string(),
                        FRAGMENT_NOT_FOUND_DESCRIPTION.to_string()
                    ),
                    (ERROR_ID_TAG.to_string(), FRAGMENT_NOT_FOUND_ID.to_string()),
                ],
                "case {case:?}: expected the documented error pair, got {:?}",
                read.pairs
            );
        }
    }
}

/// RULE: reporting a stopped session changes nothing — the next caller reads the very media
/// the stream held before it, and the identifier that stopped one session stops the next
/// one the same way.
#[tokio::test]
async fn a_stopped_session_leaves_the_stream_as_it_was() {
    let harness = Harness::new();
    let name = "error-tag-idempotence-probe";
    harness.create_stream(name).await;
    let ceiling = media::state::MAX_STORED_FRAGMENTS_PER_STREAM;
    let filled = ingest(&harness, name, 0, ceiling);
    ingest(&harness, name, ceiling, OVERSHOOT);
    let gone = filled[0].clone();

    let before = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&before),
        200,
        "case \"read before\": expected HTTP 200, got {} ({})",
        status(&before),
        error_code(&before)
    );

    for attempt in 1..=2 {
        let case = format!("stop {attempt}");
        let stopped = harness
            .get_media(
                &serde_json::json!({ "StreamName": name }),
                fragment_number_selector(&gone),
            )
            .await;
        assert_eq!(
            status(&stopped),
            200,
            "case {case:?}: a session that stopped is still answered 200, got {} ({})",
            status(&stopped),
            error_code(&stopped)
        );
        let tags = only_tags_element(stopped.body())
            .unwrap_or_else(|| panic!("case {case:?}: expected the error framing"));
        assert_eq!(
            tag(&tags, ERROR_ID_TAG),
            FRAGMENT_NOT_FOUND_ID,
            "case {case:?}: expected {ERROR_ID_TAG} {FRAGMENT_NOT_FOUND_ID:?}, got {tags:?}"
        );
    }

    let after = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    // The media the log still holds: the fragments the overshoot pushed off its oldest end
    // are gone, so these are the chunks either read delivers — chunk for chunk, each read's
    // own resumption credential aside ([`assert_same_media_apart_from_credentials`]).
    let held: Vec<Vec<u8>> = (OVERSHOOT..ceiling + OVERSHOOT).map(chunk_bytes).collect();
    let held_media: Vec<&[u8]> = held.iter().map(Vec::as_slice).collect();
    assert_same_media_apart_from_credentials(
        "read after",
        before.body(),
        after.body(),
        &held_media,
    );
}

/// A `FRAGMENT_NUMBER` selector over `fragment_number`.
fn fragment_number_selector(fragment_number: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "FRAGMENT_NUMBER",
        "AfterFragmentNumber": fragment_number,
    })
}

/// A `CONTINUATION_TOKEN` selector over `token`.
fn continuation_token_selector(token: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "CONTINUATION_TOKEN",
        "ContinuationToken": token,
    })
}

/// Read the whole log of `stream_name` and answer the continuation token each delivered
/// chunk's framing carried, in delivery order.
async fn cursors_of_the_whole_log(
    harness: &Harness,
    stream_name: &str,
    seeded: &[Vec<u8>],
) -> Vec<String> {
    let response = harness
        .get_media(
            &serde_json::json!({ "StreamName": stream_name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&response),
        200,
        "setup \"read the full log\": expected HTTP 200, got {} ({})",
        status(&response),
        error_code(&response)
    );
    let expected: Vec<&[u8]> = seeded.iter().map(Vec::as_slice).collect();
    crate::get_media::split_payload("read the full log", response.body(), &expected)
        .iter()
        .map(|chunk| chunk.tag("AWS_KINESISVIDEO_CONTINUATION_TOKEN"))
        .collect()
}

/// The fragment number the first chunk of `payload` reports, read out of the framing that
/// follows that chunk's media bytes.
fn first_delivered_fragment_number(case: &str, payload: &[u8]) -> String {
    // Every seeded chunk carries the same number of bytes, so the first framing element
    // starts where that chunk's media ends.
    let media_len = chunk_bytes(0).len();
    assert!(
        payload.len() > media_len,
        "case {case:?}: expected a chunk and its framing, got {} byte(s)",
        payload.len()
    );
    let tags = read_kvs_tags(&payload[media_len..]);
    assert!(
        !tags.is_empty(),
        "case {case:?}: expected a framing element after the first chunk, got {:?}",
        &payload[media_len..]
    );
    tag(&tags, "AWS_KINESISVIDEO_FRAGMENT_NUMBER")
}

/// Whether `payload` carries `name` anywhere in its bytes.
fn carries(payload: &[u8], name: &str) -> bool {
    payload
        .windows(name.len())
        .any(|window| window == name.as_bytes())
}
