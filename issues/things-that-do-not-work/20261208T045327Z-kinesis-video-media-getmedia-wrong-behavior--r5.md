Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# A chunk the ingest plane persisted without a Segment master is served with its AWS_KINESISVIDEO_* Tags element at level 0, which GetMedia's own doc says cannot happen for an ingested chunk

_Filed: 2026-12-08T04:53:27Z_
_Operation: GetMedia | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMedia` frames every emitted chunk by carrying its `AWS_KINESISVIDEO_*` `Tags` element INTO that chunk's Matroska Segment. The reader that decides whether a stored chunk has such a tree (`chunk_elements`) demands that the bytes BOTH open and close a `Segment` master, and its own documentation justifies that by asserting every chunk the ingest plane persists is such a document. That assertion is false in this same crate: the ingest plane's `standalone_document` writes a chunk's Segment end ONLY when the submitted header opened a Segment, and its comment says in so many words that a container whose Clusters sit at the top level is written back the same way (i.e. with no Segment at all). Nothing on the `POST /putMedia` path requires a Segment — `read_clusters` only looks for Clusters — so such a container is read, acknowledged `PERSISTED`, and stored as a chunk of `EBML header + Cluster`.

When `GetMedia` then serves that chunk, `chunk_elements` returns `None` (no `Segment(Master::Start)`), `carried_into_segment` is never reached, and `push_framed_chunk` falls back to appending the raw `tags_element(..)` bytes AFTER the chunk's media — a `Tags` master at level 0, outside any document. That is exactly the placement this crate's own framing test forbids ("Tags is a level-1 element, so no chunk's metadata may sit outside a Segment"), and the fallback's own doc attributes that branch to "media written straight into the log rather than ingested as a container" — a case the request path is supposed never to produce. A client walking the payload as Matroska therefore cannot associate the fragment number / continuation token with the chunk it describes, because the pair is not inside the chunk.

The same stated claim is relied on for the element budget: `MAX_ELEMENTS_PER_REQUEST` is counted over the WHOLE submitted container on ingest (header plus every Cluster) but over ONE stored chunk on the read side, and the stored chunk additionally carries the `Segment(Master::End)` the ingest appended, which the ingest's count never saw — so a single-Cluster container read right up to the budget is stored as a document with one element more than the re-read is allowed to walk, taking the same level-0 fallback.

## Evidence

The read side's claim and the check it justifies — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:911-936:
```
/// What this requires of the tree is that it OPENS and CLOSES the Segment the media sits in —
/// a document the framing has a place in and that can be written back whole. Every chunk
/// this service's ingest plane persists is such a document
/// ([`crate::service::matroska`]); anything else is served as it was stored.
...
    let opens = elements
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::Start)));
    let closes = elements
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::End)));
    (opens && closes).then_some(elements)
```

The ingest side that contradicts it — src/service/matroska.rs:291-304:
```
/// The segment end is written only when the header OPENED one, so a container whose
/// Clusters sit at the top level is written back the same way. ...
fn standalone_document(header: &[MatroskaSpec], elements: &[MatroskaSpec]) -> Option<Vec<u8>> {
    let open_segment = header
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::Start)));
    ...
    if open_segment {
        writer.write(&MatroskaSpec::Segment(Master::End)).ok()?;
    }
```
and that document becomes the stored chunk verbatim — src/service/put_media.rs:471: `chunk: cluster.document,` (nothing on that path requires a `Segment`; `read_clusters` at src/service/matroska.rs:160-215 only branches on `Cluster(Master::Start/End)`).

The fallback that is then taken, and the case its doc says it is for — src/ops/get_media.rs:850-862:
```
/// Stored bytes that do not read as a Matroska document with a Segment of their own carry
/// no tree to put the element in — media written straight into the log rather than
/// ingested as a container, or a document larger than one read is allowed to walk — and
/// are served exactly as they were stored, with the element written after them
...
        None => {
            payload.extend_from_slice(media);
            payload.extend_from_slice(&tags_element(pairs));
        }
```

The crate's own rule this breaks — tests/all/get_media_chunk_tag_placement.rs:316-322:
```
    assert_eq!(
        read.tags_outside_a_segment,
        0,
        "case {case:?}: Tags is a level-1 element, so no chunk's metadata may sit outside \
         a Segment, got {} at level 0",
```
(Every row of that suite, and `framed_document` in tests/all/get_media.rs:363-402, ingests containers that DO carry a Segment, so the top-level-Cluster ingest is untested.)

The budget half of the same claim — src/service/matroska.rs:72-75:
```
/// The read plane re-reads one STORED chunk under this same ceiling, which is why it is
/// stated here rather than twice: [`crate::ops::get_media`] carries each served chunk's
/// framing into that document's Segment, so a chunk this plane admitted is never too
/// large to be read back.
```
against the per-chunk check at src/ops/get_media.rs:925-927 (`if elements.len() >= crate::service::matroska::MAX_ELEMENTS_PER_REQUEST { return None; }`) and the per-request count at src/service/matroska.rs:163-166, which never counted the `Segment(Master::End)` appended by `standalone_document`.

## Steps to Reproduce

1. Create a stream through the Kinesis Video control plane (`CreateStream` with `StreamName=probe`), and resolve the media endpoint with `GetDataEndpoint`.
2. `POST /putMedia` to that endpoint with a Matroska body whose EBML header and `Tracks` declarations are followed by a `Cluster` at the TOP LEVEL — no `Segment` master anywhere. `matroska::read_clusters` admits it (it only looks for `Cluster` start/end), and `standalone_document` stores the chunk as `header + Cluster` with no `Segment`, acknowledged `PERSISTED`.
3. `POST /getMedia` for the same stream with `StartSelector = { "StartSelectorType": "EARLIEST" }`; the call answers 200.
4. Walk the payload with the Matroska reader in tests/all/get_media_chunk_tag_placement.rs (`walk`): `tags_outside_a_segment` is 1 per delivered chunk instead of 0 — the chunk's `AWS_KINESISVIDEO_FRAGMENT_NUMBER` / `AWS_KINESISVIDEO_CONTINUATION_TOKEN` pair sits at level 0 after the chunk's bytes, not inside the chunk it describes.
