// SPDX-License-Identifier: CC0-1.0

//! The Matroska container a producer submits to the ingest plane, read Cluster by
//! Cluster.
//!
//! Kinesis Video Streams ingests media as Matroska and stores it as fragments, where ONE
//! Cluster is ONE fragment: "When you put media data (fragments) on a stream, Kinesis
//! Video Streams stores each incoming fragment and related metadata in what is called a
//! chunk" (`GetMedia`'s own documentation). So reading a submitted container means
//! finding its Clusters, reading the timecode each one declares and the frames it
//! carries, and giving each Cluster back as a STANDALONE Matroska document — the chunk
//! the read planes serve, which carries the submitted header (the EBML header, the
//! segment information and the track declarations) in front of that one Cluster, so a
//! reader handed the chunk can decode it without the rest of the session.
//!
//! The container is parsed by `webm-iterable`, a Matroska/EBML reader: the element tree,
//! its variable-size integers, its unknown-size master elements and the block header one
//! frame carries are that crate's business, not this emulator's. What this module owns is
//! the Kinesis Video Streams reading of that tree.

use std::collections::BTreeSet;
use std::io::Cursor;

use ::webm_iterable::matroska_spec::{Master, MatroskaSpec};
use ::webm_iterable::{WebmIterator, WebmWriter};

/// How many nanoseconds one Matroska timecode tick is worth when the container does not
/// declare a `TimestampScale`: the Matroska default of one millisecond.
const DEFAULT_TIMECODE_SCALE_NANOS: u64 = 1_000_000;

/// Nanoseconds in one millisecond — the unit Kinesis Video Streams states fragment
/// timecodes and durations in.
const NANOS_PER_MILLI: u64 = 1_000_000;

/// The most Clusters one submitted container is read for.
///
/// A ceiling on the WORK one ingest request can ask for, not an AWS limit: every Cluster
/// becomes a persisted fragment with a document of its own, so a single request must not
/// be able to grow the store without bound. It is far above any producer's session — the
/// Kinesis Video Streams producers send a few fragments per second and reconnect — so no
/// honest ingest reaches it.
///
/// A container that carries more is not a FAULT and is not reported as one: the Clusters
/// past the ceiling are simply not read, so nothing is acknowledged for them and a
/// producer that reads no acknowledgement for a fragment sends it again on its next
/// session — which is what it already does when a session ends mid-stream.
pub const MAX_CLUSTERS_PER_REQUEST: usize = 1024;

/// The most media bytes one submitted container is read for.
///
/// The second half of the same work ceiling, and the one that bounds the PRODUCT rather
/// than the count: each Cluster's chunk carries the submitted header in front of it, so
/// the bytes a session persists are its Clusters times that header and not the size of
/// the request. A count ceiling alone would admit [`MAX_CLUSTERS_PER_REQUEST`] times
/// whatever one header a producer sends.
///
/// The figure is one second of the media rate `GetMedia`'s documentation states for a
/// Kinesis Video Streams session ("up to 25 megabytes per second"), which is the same
/// number that bounds one read session in [`crate::ops::get_media`]. Clusters past it are
/// left unread, exactly as the count ceiling leaves them.
pub const MAX_INGESTED_BYTES_PER_REQUEST: usize = 25_000_000;

/// The most EBML elements one submitted container is read for: the step budget of the read.
///
/// The Cluster and byte ceilings above are checked when a Cluster ENDS, so neither bounds
/// the work a container can ask for between two Clusters — or before the first one. This
/// one is checked on every element, so the whole read is bounded whatever shape the
/// submitted tree has. It is far above any producer's session (one Cluster carries its
/// timecode and its frames), so no honest ingest reaches it, and the elements past it are
/// left unread exactly as the ceilings above leave their Clusters.
///
/// The read plane re-reads one STORED chunk under the ceiling this one implies
/// ([`MAX_ELEMENTS_PER_CHUNK`]), which is why both are stated here rather than once per
/// plane: [`crate::ops::get_media`] carries each served chunk's framing into that
/// document's Segment, so a chunk this plane admitted is never too large to be read back.
pub const MAX_ELEMENTS_PER_REQUEST: usize = 1_000_000;

/// How many elements this plane writes around one chunk's media that the submitted
/// container did not itself carry: the `Segment` master every chunk is written inside
/// ([`standalone_document`]), which is one element to open it and one to close it.
const CHUNK_FRAMING_ELEMENTS: usize = 2;

/// The most EBML elements one STORED chunk is re-read for: the step budget of a read of
/// the media this plane persisted.
///
/// A chunk is the submitted container's header elements and ONE of its Clusters, both of
/// which this plane already counted against [`MAX_ELEMENTS_PER_REQUEST`] as it read them,
/// plus the Segment master the chunk is written inside — so a chunk of a container this
/// plane admitted carries at most that many elements and those framing ones, and is never
/// too large for the read plane to walk.
pub const MAX_ELEMENTS_PER_CHUNK: usize = MAX_ELEMENTS_PER_REQUEST + CHUNK_FRAMING_ELEMENTS;

/// The most elements the submitted container's HEADER may carry — the elements before the
/// first Cluster, which every chunk is written with.
///
/// A producer's header is its EBML header, its segment information and its track
/// declarations: tens of elements. It is held for the whole session and copied in front of
/// every chunk, so a container that carries thousands of them is not a session this plane
/// can take, and is reported as the unreadable container it is rather than read.
const MAX_HEADER_ELEMENTS: usize = 4_096;

/// One submitted Cluster: one fragment.
#[derive(Debug, Clone)]
pub struct SubmittedCluster {
    /// The Cluster's timecode, exactly as the producer wrote it. This is the value an
    /// acknowledgement reports as `FragmentTimecode`, so it is reported as sent and
    /// never rescaled.
    pub timecode: u64,
    /// The Cluster's timecode in milliseconds, through the container's own
    /// `TimestampScale`. What the fragment's producer timestamp is computed from.
    pub timecode_millis: i64,
    /// The span the Cluster's frames cover, in milliseconds: from its first frame to its
    /// last, as their block timecodes space them.
    pub span_millis: u64,
    /// How many frames the Cluster carries, counting both forms Matroska writes a frame
    /// in: a `SimpleBlock`, and a `Block` inside a `BlockGroup`.
    pub frames: usize,
    /// The track number of the first frame in this Cluster written on a track the
    /// container's `Tracks` never declared, if any.
    ///
    /// A frame's block header names the track it belongs to, and a reader decodes that
    /// frame with the `TrackEntry` of that number: a block naming a track the container
    /// never declared carries a frame nothing can decode, which is a fault in the
    /// submitted media rather than in the EBML tree — the tree reads perfectly well. The
    /// header is the frame's own whichever form carried it, so a `Block` in a
    /// `BlockGroup` names its track exactly as a `SimpleBlock` does and is read the same
    /// way.
    pub undeclared_track: Option<u64>,
    /// This Cluster as a standalone Matroska document: the submitted header elements
    /// followed by this one Cluster.
    pub document: Vec<u8>,
}

/// A submitted container this module could not read as Matroska.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerFault {
    /// The bytes are not a readable Matroska document: the EBML tree does not parse, a
    /// Cluster is truncated or carries no timecode, or a frame's block header does not
    /// read.
    Unreadable,
}

/// Every Cluster of the submitted container, in the order the producer wrote them.
///
/// `Err` when the bytes are not a readable Matroska document: the whole container is
/// then refused, because a reader that cannot find the Clusters cannot say which
/// fragments were submitted.
pub fn read_clusters(body: &[u8]) -> Result<Vec<SubmittedCluster>, ContainerFault> {
    // No bytes at all carry no Matroska document, so there is nothing to read them as.
    // A container that DOES carry a document but no Cluster yet — a producer that has
    // sent only its header — is not a fault: it submitted no fragment, and answers an
    // acknowledgement stream with nothing in it.
    if body.is_empty() {
        return Err(ContainerFault::Unreadable);
    }
    // Elements seen before the first Cluster: the EBML header, the segment information
    // and the track declarations. Each chunk carries them in front of its own Cluster,
    // which is what makes the chunk a document of its own.
    let mut header: Vec<MatroskaSpec> = Vec::new();
    // The track numbers the container has DECLARED, as a set: built once as the
    // declarations are read, so the membership test one frame's block header earns is a
    // lookup rather than a walk of the declarations, however many of either a container
    // carries.
    let mut declared: BTreeSet<u64> = BTreeSet::new();
    // The Cluster being read, with its own elements, or `None` between Clusters.
    let mut open: Option<Vec<MatroskaSpec>> = None;
    let mut clusters: Vec<SubmittedCluster> = Vec::new();
    let mut scale_nanos = DEFAULT_TIMECODE_SCALE_NANOS;
    // What the Clusters read so far will persist, against the byte half of the work
    // ceiling.
    let mut document_bytes = 0usize;
    // What the read has cost so far, against the step budget.
    let mut elements = 0usize;

    for read in WebmIterator::new(Cursor::new(body), &[]) {
        // The step budget, checked before anything is done with the element: the elements
        // past it are not read, so nothing is acknowledged for them.
        elements = elements.saturating_add(1);
        if elements > MAX_ELEMENTS_PER_REQUEST {
            return Ok(clusters);
        }
        let tag = read.map_err(|_| ContainerFault::Unreadable)?;
        match tag {
            MatroskaSpec::Cluster(Master::Start) => {
                // A Cluster inside a Cluster is not a Matroska document.
                if open.is_some() {
                    return Err(ContainerFault::Unreadable);
                }
                open = Some(vec![MatroskaSpec::Cluster(Master::Start)]);
            }
            MatroskaSpec::Cluster(Master::End) => {
                let mut elements = open.take().ok_or(ContainerFault::Unreadable)?;
                elements.push(MatroskaSpec::Cluster(Master::End));
                let cluster = cluster_of(&header, &elements, &declared, scale_nanos)
                    .ok_or(ContainerFault::Unreadable)?;
                document_bytes = document_bytes.saturating_add(cluster.document.len());
                clusters.push(cluster);
                if clusters.len() >= MAX_CLUSTERS_PER_REQUEST
                    || document_bytes >= MAX_INGESTED_BYTES_PER_REQUEST
                {
                    return Ok(clusters);
                }
            }
            other => {
                if let MatroskaSpec::TimestampScale(nanos) = &other {
                    // A zero scale would make every fragment land at the same instant.
                    scale_nanos = (*nanos).max(1);
                }
                match &mut open {
                    Some(elements) => elements.push(other),
                    None => {
                        // A track declaration is read into the set as it is seen, so one
                        // walk of the container answers every block's track.
                        if let MatroskaSpec::TrackNumber(number) = &other {
                            declared.insert(*number);
                        }
                        if header.len() >= MAX_HEADER_ELEMENTS {
                            return Err(ContainerFault::Unreadable);
                        }
                        header.push(other);
                    }
                }
            }
        }
    }
    // A Cluster whose end never arrived: the session was cut mid-fragment.
    if open.is_some() {
        return Err(ContainerFault::Unreadable);
    }
    Ok(clusters)
}

/// One finished Cluster: what it declares, and the standalone document that carries it.
///
/// `None` when the Cluster declares no timecode (it then names no instant, so nothing
/// can say when its fragment was produced), when a frame's block header does not read,
/// or when the document cannot be written back.
fn cluster_of(
    header: &[MatroskaSpec],
    elements: &[MatroskaSpec],
    declared: &BTreeSet<u64>,
    scale_nanos: u64,
) -> Option<SubmittedCluster> {
    let mut timecode: Option<u64> = None;
    let mut earliest: Option<i64> = None;
    let mut latest: Option<i64> = None;
    let mut frames = 0usize;
    let mut undeclared_track: Option<u64> = None;
    for element in elements {
        // What one frame says about itself: the track its block header names, and its own
        // offset from the Cluster timecode. Matroska writes a frame in either of two
        // forms — a `SimpleBlock`, or a `Block` inside a `BlockGroup` — and the header is
        // the frame's own in both, so both are read here and a frame is a frame whichever
        // form carried it.
        let (track, at) = match element {
            MatroskaSpec::Timestamp(ticks) => {
                timecode = Some(*ticks);
                continue;
            }
            MatroskaSpec::SimpleBlock(_) => {
                let block = ::webm_iterable::matroska_spec::SimpleBlock::try_from(element).ok()?;
                (block.track, i64::from(block.timestamp))
            }
            MatroskaSpec::Block(_) => {
                let block = ::webm_iterable::matroska_spec::Block::try_from(element).ok()?;
                (block.track, i64::from(block.timestamp))
            }
            _ => continue,
        };
        frames += 1;
        // The first block on an undeclared track is what the fault names; a later one
        // does not change it, because the session ends at this Cluster.
        if undeclared_track.is_none() && !declared.contains(&track) {
            undeclared_track = Some(track);
        }
        earliest = Some(earliest.map_or(at, |held: i64| held.min(at)));
        latest = Some(latest.map_or(at, |held: i64| held.max(at)));
    }
    let timecode = timecode?;
    let span_ticks = latest.unwrap_or(0).saturating_sub(earliest.unwrap_or(0)).max(0);
    Some(SubmittedCluster {
        timecode,
        timecode_millis: ticks_as_millis(timecode, scale_nanos),
        span_millis: u64::try_from(ticks_as_millis(span_ticks.unsigned_abs(), scale_nanos))
            .unwrap_or_default(),
        frames,
        undeclared_track,
        document: standalone_document(header, elements)?,
    })
}

/// `ticks` of the container's timecode scale, in milliseconds.
///
/// `TimestampScale` is "the number of nanoseconds per tick" (Matroska), so a tick is
/// worth `scale_nanos` nanoseconds and the conversion is exact at the millisecond
/// precision Kinesis Video Streams reports.
fn ticks_as_millis(ticks: u64, scale_nanos: u64) -> i64 {
    let nanos = u128::from(ticks).saturating_mul(u128::from(scale_nanos));
    i64::try_from(nanos / u128::from(NANOS_PER_MILLI)).unwrap_or(i64::MAX)
}

/// `elements` as a Matroska document of its own: the submitted `header` elements, then
/// this Cluster, inside the Segment the media sits in.
///
/// A chunk is a STANDALONE Matroska document, and in Matroska the elements media is made
/// of — `Info`, `Tracks`, `Cluster`, `Tags` — are level-1 elements, children of the
/// `Segment`. So the chunk is written with a Segment around them whatever the submitted
/// header carried: the container's own when it opened one — which is every container that
/// reads, since the reader places a level-1 element inside a Segment and refuses one
/// written at the top level — and otherwise one opened here, past the submitted document's
/// EBML header ([`segment_insertion_point`]). A producer's segment is usually of unknown
/// size, the session having no end while it is being written, and a chunk does have one,
/// so the element is closed here either way. That is what lets any reader of a chunk, this
/// service's read planes included, place a level-1 element of its own in the tree the
/// chunk carries.
fn standalone_document(header: &[MatroskaSpec], elements: &[MatroskaSpec]) -> Option<Vec<u8>> {
    // Where this writes the Segment the chunk's media sits in, or `None` when the
    // submitted header already opened one.
    let open_at = if header
        .iter()
        .any(|element| matches!(element, MatroskaSpec::Segment(Master::Start)))
    {
        None
    } else {
        Some(segment_insertion_point(header))
    };
    let mut writer = WebmWriter::new(Vec::new());
    for (at, element) in header.iter().enumerate() {
        if open_at == Some(at) {
            writer.write(&MatroskaSpec::Segment(Master::Start)).ok()?;
        }
        writer.write(element).ok()?;
    }
    // A header that is an EBML header alone — or none at all — has its Segment opened
    // after the last of its elements rather than in front of one.
    if open_at.is_some_and(|at| at >= header.len()) {
        writer.write(&MatroskaSpec::Segment(Master::Start)).ok()?;
    }
    for element in elements {
        writer.write(element).ok()?;
    }
    writer.write(&MatroskaSpec::Segment(Master::End)).ok()?;
    writer.into_inner().ok()
}

/// Where the Segment of a chunk whose submitted container opened none begins: past that
/// document's EBML header, the only element of a Matroska document that sits at level 0
/// beside the Segment itself, so everything the producer wrote after it belongs inside
/// the Segment.
///
/// Past the LAST element of that header — its end, or its start for a header the producer
/// never closed — so a Segment is never opened in FRONT of the document's own EBML header,
/// which would nest a level-0 master inside it. A header carrying no EBML header at all
/// holds only level-1 elements, so the Segment opens in front of its first element.
fn segment_insertion_point(header: &[MatroskaSpec]) -> usize {
    header
        .iter()
        .rposition(|element| matches!(element, MatroskaSpec::Ebml(_)))
        .map_or(0, |at| at.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::get_media::push_ebml_element;

    /// Matroska `EBML` — the document's header, the one master a Matroska document
    /// carries at level 0 beside the `Segment`.
    const ID_EBML: &[u8] = &[0x1A, 0x45, 0xDF, 0xA3];
    /// Matroska `DocType`.
    const ID_DOC_TYPE: &[u8] = &[0x42, 0x82];
    /// Matroska `Segment` (level 0).
    const ID_SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
    /// Matroska `Info` (level 1).
    const ID_INFO: &[u8] = &[0x15, 0x49, 0xA9, 0x66];
    /// Matroska `TimestampScale`.
    const ID_TIMESTAMP_SCALE: &[u8] = &[0x2A, 0xD7, 0xB1];
    /// Matroska `Tracks` (level 1).
    const ID_TRACKS: &[u8] = &[0x16, 0x54, 0xAE, 0x6B];
    /// Matroska `TrackEntry`.
    const ID_TRACK_ENTRY: &[u8] = &[0xAE];
    /// Matroska `TrackNumber`.
    const ID_TRACK_NUMBER: &[u8] = &[0xD7];
    /// Matroska `Cluster` (level 1).
    const ID_CLUSTER: &[u8] = &[0x1F, 0x43, 0xB6, 0x75];
    /// Matroska `Timestamp` (a Cluster's own timecode).
    const ID_TIMESTAMP: &[u8] = &[0xE7];

    /// The track number the containers of these cases declare.
    const TRACK: u64 = 1;

    /// `value` as a Matroska unsigned-integer element body: big-endian, shortest form.
    fn uint_body(value: u64) -> Vec<u8> {
        let bytes = value.to_be_bytes();
        let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(7);
        bytes[first..].to_vec()
    }

    /// The bytes of one submitted container carrying a Cluster per entry of `timecodes`,
    /// with its level-1 elements inside a `Segment` master or — when `open_segment` is
    /// false — written at the TOP level, as a producer that writes no Segment submits
    /// them. Written by hand, element id and size, so the bytes a case reads are not
    /// produced by the writer under test.
    fn container(open_segment: bool, timecodes: &[u64]) -> Vec<u8> {
        let mut document = Vec::new();
        let mut header = Vec::new();
        push_ebml_element(&mut header, ID_DOC_TYPE, b"matroska");
        push_ebml_element(&mut document, ID_EBML, &header);

        let mut level_one = Vec::new();
        let mut info = Vec::new();
        push_ebml_element(
            &mut info,
            ID_TIMESTAMP_SCALE,
            &uint_body(DEFAULT_TIMECODE_SCALE_NANOS),
        );
        push_ebml_element(&mut level_one, ID_INFO, &info);

        let mut entry = Vec::new();
        push_ebml_element(&mut entry, ID_TRACK_NUMBER, &uint_body(TRACK));
        let mut tracks = Vec::new();
        push_ebml_element(&mut tracks, ID_TRACK_ENTRY, &entry);
        push_ebml_element(&mut level_one, ID_TRACKS, &tracks);

        for timecode in timecodes {
            let mut cluster = Vec::new();
            push_ebml_element(&mut cluster, ID_TIMESTAMP, &uint_body(*timecode));
            push_ebml_element(&mut level_one, ID_CLUSTER, &cluster);
        }

        if open_segment {
            push_ebml_element(&mut document, ID_SEGMENT, &level_one);
        } else {
            document.extend_from_slice(&level_one);
        }
        document
    }

    /// The elements of a document, as the Matroska reader walks them, or `None` when the
    /// reader refuses the bytes — which is what it answers for an element written at a
    /// level the Matroska element hierarchy does not place it at.
    fn elements_of(document: &[u8]) -> Option<Vec<MatroskaSpec>> {
        let mut elements: Vec<MatroskaSpec> = Vec::new();
        for read in WebmIterator::new(Cursor::new(document), &[]) {
            elements.push(read.ok()?);
        }
        Some(elements)
    }

    /// The elements of one stored chunk, which reads as Matroska by the rule under test.
    fn chunk_elements(chunk: &[u8]) -> Vec<MatroskaSpec> {
        elements_of(chunk).expect("a persisted chunk reads as Matroska")
    }

    /// How many times `chunk` opens and closes a `Segment`.
    fn segments(chunk: &[u8]) -> (usize, usize) {
        let elements = chunk_elements(chunk);
        let opens = elements
            .iter()
            .filter(|element| matches!(element, MatroskaSpec::Segment(Master::Start)))
            .count();
        let closes = elements
            .iter()
            .filter(|element| matches!(element, MatroskaSpec::Segment(Master::End)))
            .count();
        (opens, closes)
    }

    /// RULE: every chunk this plane persists is a standalone Matroska document whose media
    /// sits inside ONE `Segment` it opens and closes, carrying the submitted header in
    /// front of its one Cluster — so a reader of a chunk, this service's own read planes
    /// included, always has the level-1 tree a `Tags` element of its own goes in.
    #[test]
    fn every_persisted_chunk_opens_and_closes_one_segment() {
        // (case, the Cluster timecodes the container submits)
        let rows: &[(&str, &[u64])] = &[
            ("one cluster", &[7]),
            ("two clusters", &[0, 1_000]),
            ("three clusters", &[0, 1_000, 2_000]),
        ];
        for (case, timecodes) in rows {
            let clusters = read_clusters(&container(true, timecodes))
                .unwrap_or_else(|fault| panic!("case {case:?}: the container reads, got {fault:?}"));
            assert_eq!(
                clusters.len(),
                timecodes.len(),
                "case {case:?}: expected one fragment per submitted Cluster, got {}",
                clusters.len()
            );
            for (index, cluster) in clusters.iter().enumerate() {
                assert_eq!(
                    segments(&cluster.document),
                    (1, 1),
                    "case {case:?}: chunk {index}'s media must sit in one Segment it opens \
                     and closes, got {:?}",
                    chunk_elements(&cluster.document)
                );
                // The chunk is that one Cluster, behind the header the producer submitted.
                let timecodes_held: Vec<u64> = chunk_elements(&cluster.document)
                    .iter()
                    .filter_map(|element| match element {
                        MatroskaSpec::Timestamp(ticks) => Some(*ticks),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    timecodes_held,
                    vec![cluster.timecode],
                    "case {case:?}: chunk {index} carries its own Cluster alone, got \
                     {timecodes_held:?}"
                );
                assert!(
                    chunk_elements(&cluster.document)
                        .iter()
                        .any(|element| matches!(element, MatroskaSpec::TrackNumber(TRACK))),
                    "case {case:?}: chunk {index} must carry the track declarations the \
                     producer submitted, got {:?}",
                    chunk_elements(&cluster.document)
                );
            }
        }
    }

    /// RULE: one chunk is the submitted container's header elements and ONE of its
    /// Clusters — all of which this plane had already counted against
    /// [`MAX_ELEMENTS_PER_REQUEST`] by the time that Cluster ended — plus the Segment it is
    /// written inside, so [`MAX_ELEMENTS_PER_CHUNK`] is enough for the read plane to walk
    /// every chunk this plane admits.
    #[test]
    fn a_persisted_chunk_stays_within_the_read_planes_step_budget() {
        // (case, the Cluster timecodes the container submits)
        let rows: &[(&str, &[u64])] = &[
            ("one cluster", &[7]),
            ("two clusters", &[0, 1_000]),
            ("four clusters", &[0, 1_000, 2_000, 3_000]),
        ];
        for (case, timecodes) in rows {
            let document = container(true, timecodes);
            let submitted = elements_of(&document).expect("the container reads");
            // What this plane had counted when each Cluster ended: the elements up to and
            // including that Cluster's end, which is where the chunk is written.
            let counted: Vec<usize> = submitted
                .iter()
                .enumerate()
                .filter(|(_, element)| matches!(element, MatroskaSpec::Cluster(Master::End)))
                .map(|(at, _)| at.saturating_add(1))
                .collect();
            let clusters = read_clusters(&document).expect("the container reads");
            for (index, cluster) in clusters.iter().enumerate() {
                let held = chunk_elements(&cluster.document).len();
                let counted = counted[index];
                assert!(
                    held <= counted + CHUNK_FRAMING_ELEMENTS,
                    "case {case:?}: chunk {index} may hold at most the {counted} element(s) \
                     this plane counted plus the {CHUNK_FRAMING_ELEMENTS} it frames them \
                     with, got {held}"
                );
                assert!(
                    counted + CHUNK_FRAMING_ELEMENTS <= MAX_ELEMENTS_PER_CHUNK,
                    "case {case:?}: chunk {index} of a container of {counted} counted \
                     element(s) must fit the read plane's budget of \
                     {MAX_ELEMENTS_PER_CHUNK}"
                );
            }
        }
    }

    /// A container whose level-1 elements — its segment information, its track
    /// declarations and its Clusters — sit at the TOP level is no Matroska document: the
    /// hierarchy places those elements inside a `Segment`, so the maintained reader
    /// refuses the container and NO chunk of it is persisted. What the producer is
    /// acknowledged for it is pinned end to end in `tests/all/put_media_ingest.rs`.
    #[test]
    fn a_container_whose_clusters_sit_at_the_top_level_is_no_document() {
        // (case, the Cluster timecodes the container submits)
        let rows: &[(&str, &[u64])] = &[("one cluster", &[7]), ("two clusters", &[0, 1_000])];
        for (case, timecodes) in rows {
            let document = container(false, timecodes);
            assert!(
                elements_of(&document).is_none(),
                "case {case:?}: the Matroska reader places a level-1 element inside a \
                 Segment, so these bytes read as no document"
            );
            let read = read_clusters(&document);
            assert!(
                matches!(read, Err(ContainerFault::Unreadable)),
                "case {case:?}: expected the container to be refused as unreadable, got \
                 {read:?}"
            );
        }
    }

    /// RULE, at the writer itself: the chunk this plane writes sits inside one `Segment`
    /// it opens and closes whatever the submitted HEADER carried — a header that opened a
    /// Segment of its own, and one that did not, whose level-1 elements are written into
    /// the Segment this plane opens past the EBML header.
    #[test]
    fn a_chunk_is_written_inside_one_segment_whatever_the_header_carried() {
        let cluster = [
            MatroskaSpec::Cluster(Master::Start),
            MatroskaSpec::Timestamp(11),
            MatroskaSpec::Cluster(Master::End),
        ];
        // The EBML header, which sits at level 0 beside the Segment, then the level-1
        // elements a producer's header carries.
        let ebml_header = [
            MatroskaSpec::Ebml(Master::Start),
            MatroskaSpec::DocType("matroska".to_string()),
            MatroskaSpec::Ebml(Master::End),
        ];
        let level_one = [
            MatroskaSpec::Info(Master::Start),
            MatroskaSpec::TimestampScale(DEFAULT_TIMECODE_SCALE_NANOS),
            MatroskaSpec::Info(Master::End),
            MatroskaSpec::Tracks(Master::Start),
            MatroskaSpec::TrackEntry(Master::Start),
            MatroskaSpec::TrackNumber(TRACK),
            MatroskaSpec::TrackEntry(Master::End),
            MatroskaSpec::Tracks(Master::End),
        ];

        // (case, the submitted header elements)
        let mut with_a_segment: Vec<MatroskaSpec> = ebml_header.to_vec();
        with_a_segment.push(MatroskaSpec::Segment(Master::Start));
        with_a_segment.extend(level_one.iter().cloned());
        let mut without_a_segment: Vec<MatroskaSpec> = ebml_header.to_vec();
        without_a_segment.extend(level_one.iter().cloned());
        let rows: &[(&str, &[MatroskaSpec])] = &[
            ("a header that opened a Segment", &with_a_segment),
            ("a header that opened none", &without_a_segment),
            // A header that is the EBML header alone: the Segment is opened after the last
            // of its elements rather than in front of one.
            ("an EBML header alone", &ebml_header),
            ("no header at all", &[]),
        ];
        for (case, header) in rows {
            let document = standalone_document(header, &cluster)
                .unwrap_or_else(|| panic!("case {case:?}: the chunk must be written"));
            assert_eq!(
                segments(&document),
                (1, 1),
                "case {case:?}: a chunk's media sits in one Segment it opens and closes, \
                 got {:?}",
                chunk_elements(&document)
            );
            let timecodes: Vec<u64> = chunk_elements(&document)
                .iter()
                .filter_map(|element| match element {
                    MatroskaSpec::Timestamp(ticks) => Some(*ticks),
                    _ => None,
                })
                .collect();
            assert_eq!(
                timecodes,
                vec![11],
                "case {case:?}: the chunk carries the Cluster it was written for, got \
                 {timecodes:?}"
            );
        }
    }
}
