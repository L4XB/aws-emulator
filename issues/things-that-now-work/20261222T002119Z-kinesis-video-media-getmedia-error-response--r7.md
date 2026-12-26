Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 7f660e72ecd6a021ac1de2e01364182c56e5aa98

# A stopped session's payload is a bare level-0 `Tags` element, the one placement this crate states a Matroska reader refuses

_Filed: 2026-12-22T00:21:19Z_
_Operation: GetMedia | Class: error-response_

> _Note: this issue was identified against the code base at commit `7f660e72ecd6a021ac1de2e01364182c56e5aa98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When a `GetMedia` read resolves to a fragment the stream's log no longer holds, the handler answers 200 with a payload that is EXACTLY one `Tags` master element and nothing else — no Segment around it. That is the channel the model gives this failure mode (`AWS_KINESISVIDEO_ERROR_CODE` / `AWS_KINESISVIDEO_ERROR_ID`), so the shape of that payload is the shape of the error response.

This crate states three times that a `Tags` element at level 0 is not something a reader can read:

* the handler's own framing section says `Tags` is a LEVEL-1 element, a child of the Segment;
* `src/service/matroska.rs` says in so many words that the maintained reader "places a level-1 element inside a Segment and refuses one written at the top level", which is why the ingest plane now wraps EVERY persisted chunk in a Segment "whatever the submitted header carried";
* the handler cannot even read its own framing back without adding a Segment: `tags_tree` wraps the element's bytes in a Segment "opened for this read alone", and the unit test for the stopped-session element reads it only through the helper `inside_a_segment`, documented as "the bytes of a level-1 `element` as a document the reader walks".

The crate also states the payload-level invariant directly: the chunk-placement suite's walker declares `tags_outside_a_segment` — "how many `Tags` masters sit at level 0 … `Tags` is a level-1 element, so this is zero" — and asserts it is zero for every served payload. The stopped-session payload is a payload for which it is one, and whose whole content is that element.

The justification the handler gives for writing this element outside a document answers a different question: "the error that stops a session belongs to no chunk at all". That explains why the element is not carried into some chunk's Segment; it does not make a bare level-1 element readable. The chunk path solved the same problem by opening a Segment of its own (`standalone_document` does exactly that for a container that opened none), and nothing stops the error payload from being framed the same way.

Consequence: a client that demuxes the `GetMedia` payload as Matroska — which is what the payload documentation describes it as, "Matroska (MKV) tags" — gets, by this crate's own statement about its reader, a document the reader refuses, so it never reads the `AWS_KINESISVIDEO_ERROR_CODE` / `AWS_KINESISVIDEO_ERROR_ID` pair the stopped session was supposed to report. The condition is reachable over the wire (a fragment number or a continuation token naming a fragment the per-stream log ceiling has dropped).

This is NOT the already-fixed chunk-side gap (`…-getmedia-wrong-behavior--r5`): that one was about a CHUNK's framing on an ingest path that stored no Segment, and its fix made every ingested chunk a Segment-carrying document. The stopped-session payload — the one answer of this operation that carries no chunk at all — still takes the level-0 form, and extending the rule to it reverses nothing that fix introduced.

## Evidence

The payload served for a stopped session — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:1485-1503:
```
        let start = match start {
            SessionStart::At(index) => index,
            SessionStart::Stopped(stop) => {
                drop(store);
                ...
                return Ok(GetMediaOutput {
                    content_type: Some(content_type),
                    payload: kvs_error_tags_element(stop),
                });
```
and what that builds — get_media.rs:838-843 and get_media.rs:864-868:
```
fn kvs_error_tags_element(stop: SessionStop) -> Vec<u8> {
    tags_element(&[
        ("AWS_KINESISVIDEO_ERROR_CODE", stop.code.to_string()),
        ("AWS_KINESISVIDEO_ERROR_ID", stop.id.to_string()),
    ])
}
```
```
    let mut element = Vec::new();
    push_ebml_element(&mut element, ID_TAGS, &tags_body);
    element
```
so the outermost (and only) element of the response body is `ID_TAGS` — get_media.rs:729-731: `/// Matroska `Tags` (level-1 master element).`

The rule this handler states about that element — get_media.rs:711-714:
```
// `Tags` is a LEVEL-1 Matroska element — a child of the Segment — and the values it
// carries describe the chunk they were written for, so the element belongs INSIDE that
// chunk's own Segment, in front of the media it describes
```

The reader behaviour this crate states, and the reason the ingest plane always opens a Segment — src/service/matroska.rs:305-312:
```
/// A chunk is a STANDALONE Matroska document, and in Matroska the elements media is made
/// of — `Info`, `Tracks`, `Cluster`, `Tags` — are level-1 elements, children of the
/// `Segment`. So the chunk is written with a Segment around them whatever the submitted
/// header carried: the container's own when it opened one — which is every container that
/// reads, since the reader places a level-1 element inside a Segment and refuses one
/// written at the top level — and otherwise one opened here
```

The handler cannot read its own framing without that Segment — get_media.rs:881-886:
```
fn tags_tree(pairs: &[(&str, String)]) -> Option<Vec<MatroskaSpec>> {
    // `Tags` is a level-1 element, which the reader reads as the child of a Segment it is:
    // the element's own bytes inside a Segment opened for this read alone, whose own two
    // elements are left out of the tree that comes back.
    let mut inside_a_segment = Vec::new();
    push_ebml_element(&mut inside_a_segment, ID_SEGMENT, &tags_element(pairs));
```
and neither can the unit test of the stopped-session element — get_media.rs:1892 with its helper at get_media.rs:1769-1776:
```
            let run = tags_run(&case, &inside_a_segment(&kvs_error_tags_element(stop)));
```
```
    /// The bytes of a level-1 `element` as a document the reader walks: inside the Segment
    /// the Matroska element hierarchy places it in, which is where a chunk's own framing is
    /// read from too.
    fn inside_a_segment(element: &[u8]) -> Vec<u8> {
```

The payload-level invariant this crate's own suite states — tests/all/get_media_chunk_tag_placement.rs:95-97 and 319-323:
```
    /// How many `Tags` masters sit at level 0 — outside every Segment, where the element
    /// describes no chunk at all. `Tags` is a level-1 element, so this is zero.
    tags_outside_a_segment: usize,
```
```
        read.tags_outside_a_segment,
        0,
        "case {case:?}: Tags is a level-1 element, so no chunk's metadata may sit outside \
         a Segment, got {} at level 0",
```

Test coverage of the current shape: tests/all/get_media_session_error_tags.rs:117-121 asserts only that the body is one EBML element, read with the suite's hand-rolled reader (`read_ebml_element` / `read_kvs_tags` from tests/all/get_media.rs), never with the maintained Matroska reader:
```
fn only_tags_element(payload: &[u8]) -> Option<Vec<(String, String)>> {
    let (_, _, used) = read_ebml_element(payload)?;
    let tags = read_kvs_tags(payload);
    (used == payload.len() && !tags.is_empty()).then_some(tags)
}
```
so no case walks a stopped session's payload the way tests/all/get_media_chunk_tag_placement.rs:101 (`walk`, "The payload read by the maintained Matroska reader: what a client's demuxer sees") walks a served one.

## Steps to Reproduce

1. Create a stream through the Kinesis Video control plane (`CreateStream` with `StreamName=probe`) and resolve the media endpoint with `GetDataEndpoint`.
2. Ingest more than `MAX_STORED_FRAGMENTS_PER_STREAM` (1024) fragments so the per-stream log drops its oldest ones, exactly as tests/all/get_media_session_error_tags.rs does (`ingest(&harness, name, 0, ceiling)` then an overshoot).
3. `POST /getMedia` with `StartSelector = {"StartSelectorType":"FRAGMENT_NUMBER","AfterFragmentNumber":"<a number that was dropped>"}`. The call is answered 200 and the whole body is `kvs_error_tags_element(REQUESTED_FRAGMENT_NOT_FOUND)`.
4. Walk that body with the maintained Matroska reader the way a client's demuxer does — tests/all/get_media_chunk_tag_placement.rs:101 `walk` (`WebmIterator::new(Cursor::new(payload), &[])`).
5. Actual: the payload's only element is a `Tags` master at level 0 — `tags_outside_a_segment` is 1, and by src/service/matroska.rs:309-311 the reader "refuses one written at the top level", so the walk does not yield the documented `AWS_KINESISVIDEO_ERROR_CODE` / `AWS_KINESISVIDEO_ERROR_ID` pair at all. Expected per tests/all/get_media_chunk_tag_placement.rs:95-97 ("`Tags` is a level-1 element, so this is zero") and get_media.rs:711-714: the element is served inside a Segment, as the ingest plane's `standalone_document` opens one for a container that carried none.
6. Contrast with the served-media path: the same element for a chunk is read back as `inside_a_segment: 1, outside_a_segment: 0` (get_media.rs:1931-1939), and the handler itself wraps the element in a Segment whenever IT has to read it (get_media.rs:881-886).
