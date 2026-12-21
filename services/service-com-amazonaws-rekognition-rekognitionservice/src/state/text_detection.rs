// SPDX-License-Identifier: CC0-1.0

//! The TEXT a submitted image carries, and the areas of a frame a text analysis is narrowed
//! to.
//!
//! Both halves are shared, because both are the same rule for every text analysis of this
//! API — the synchronous one over a submitted image and the asynchronous one over a stored
//! video — so neither operation carries its own copy of it.
//!
//! ## What is established about the image, and what is read off it
//!
//! A text analysis of a submitted image READS the image: the bytes come from wherever the
//! request put them ([`image_source::image_bytes`] — inline, or an object of this emulator's
//! own Amazon S3) and go through the one decode every analysis of a submitted image goes
//! through ([`face_detection::decoded_image`]), so the calling operation's own content
//! ceiling, its dimensions and the formats this service reads ("the image must be either a
//! .png or .jpeg formatted file") are what decide whether there is an image to analyse at
//! all, and an image outside any of them is answered with the modelled error for the
//! condition it is outside rather than with an empty result.
//!
//! WHICH WORDS a frame shows, and which lines they belong to, is READ OFF ITS PIXELS: the
//! decoded frame goes through the one offline character recogniser of this workspace
//! ([`ocr::read_pixels`], which Amazon Textract's own document reader drives over the very
//! same pages), and every detection this module reports — the word or line it spells, the
//! `Confidence` it was named at, the box and the polygon around its ink — was measured off
//! that frame. Nothing is echoed from the request, keyed to a digest or invented: a frame
//! whose ink the recogniser matched to no character reports NO detection, which is the answer
//! AWS gives for an image carrying no text.
//!
//! ## What the recogniser's reading becomes on the wire
//!
//! A reading is a list of LINES, each spelled by its own words ([`ReadLine`]), and the
//! detections one answer reports are those lines and their words numbered as
//! `smithy_query(query="shape",shape="TextDetection")` states them: "every word and line has
//! an identifier (`Id`)" and "each word belongs to a line and has a parent identifier
//! (`ParentId`) that identifies the line of text in which the word appears", so the lines are
//! reported first and each word names the line it stands in. A line "ends when there is a
//! large gap between words, relative to the length of the words", so the gap the recogniser
//! measured as a COLUMN boundary — the one it separates with a tab rather than a space — ends
//! a line here too.
//!
//! ## The version reported beside the detections
//!
//! The version an answer reports ([`TEXT_MODEL_VERSION`]) is the identity of the detector
//! this service DEPLOYS, not a property of what it read: a frame this detector read and found
//! no word in was still read by it, so the answer names it. Which is why the version belongs
//! to every answer about a frame this detector went over, and to no answer about media whose
//! pictures were never decoded for it.

use ::service_com_amazonaws_textract_textract::state::ocr;

use super::face_detection;
use super::image_source::{self, ImageLimits, UnreadableImage};
use crate::ops::types::{
    BoundingBox, DetectionFilter, Geometry, Image, InvalidParameterException, Point,
    RegionOfInterest, TextDetection,
};

/// The version of the text-detection model that read a frame, which `DetectText` reports in
/// `TextModelVersion` — "the model version used to detect text"
/// (`smithy_query(query="operation",operation="DetectText")`). It is an opaque string on the
/// wire and an attribute of the detector this service deploys rather than of any one request,
/// so one value is pinned for it — the same one every answer of this detector carries, exactly
/// as the label detector pins its own ([`super::label_detection::LABEL_MODEL_VERSION`]).
pub const TEXT_MODEL_VERSION: &str = "3.0";

/// The most WORDS one answer about a frame reports: "DetectText can detect up to 100 words in
/// an image" (`smithy_query(query="operation",operation="DetectText")`). The words of a frame
/// are reported in reading order, so the hundred reported are the first hundred of them.
pub const MAX_WORDS: usize = 100;

/// The confidence a word has to be named at for a request whose word filter states no floor of
/// its own: "the default MinConfidence is 80"
/// (`smithy_query(query="doc",shape="DetectionFilter",member="MinConfidence")`). "Words with
/// detection confidence below this will be excluded from the result", and the filter that
/// carries the floor is optional, so this is the floor a request that states no filter leaves
/// the words of its answer at.
pub const DEFAULT_WORD_MIN_CONFIDENCE: f32 = 80.0;

/// How much of a detection has to lie inside a region of interest for the detection to be in
/// it: "a word, face, or label is included in the region if it is more than half in that
/// region" (`smithy_query(query="shape",shape="RegionOfInterest")`).
const INSIDE_A_REGION: f32 = 0.5;

/// One word the recogniser read off a frame: what it spells, the score its own characters were
/// named at, and where its ink was measured.
#[derive(Debug, Clone)]
pub struct ReadWord {
    /// "The word or line of text recognized by Amazon Rekognition": the characters this word's
    /// own ink was named as.
    pub text: String,
    /// "The confidence that Amazon Rekognition has in the accuracy of the detected text": the
    /// score this word's characters were named at, as the percentage `Percent` reports.
    pub confidence: f32,
    /// "The location of the detected text on the image": the box around this word's ink and the
    /// finer-grained polygon of the extreme marks inside it, each a fraction of the frame.
    pub geometry: Geometry,
}

/// One line the recogniser read off a frame: what it spells, the score its characters were
/// named at, where its ink was measured, and the words it is spelled by in reading order.
#[derive(Debug, Clone)]
pub struct ReadLine {
    /// The line's own text, which is its words separated by single spaces — "a line is a string
    /// of equally spaced words".
    pub text: String,
    /// The score the characters of this line were named at, as the percentage `Percent`
    /// reports.
    pub confidence: f32,
    /// The box around this line's ink and the polygon of its own corners, each a fraction of
    /// the frame.
    pub geometry: Geometry,
    /// The words this line is spelled by, in reading order.
    pub words: Vec<ReadWord>,
}

/// The text in the image a request submitted — its own inline `Bytes`, or the object this
/// emulator's Amazon S3 holds at the location it named — read OFF the async worker.
///
/// `limits` are the largest image the calling operation analyses, as AWS publishes them for
/// that operation: see [`image_source::ImageLimits`].
pub async fn text_in_submitted_image(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    image: &Image,
    limits: ImageLimits,
) -> Result<Vec<ReadLine>, UnreadableImage> {
    let bytes = image_source::image_bytes(ctx, image, limits).await?;
    match ::tokio::task::spawn_blocking(move || text_in_image(&bytes, limits)).await {
        Ok(read) => read,
        Err(error) => {
            ::tracing::error!(error = %error, "detecting the text in an image did not complete");
            Err(UnreadableImage::NotAnalysed(
                "Detecting the text in the image did not complete".to_string(),
            ))
        }
    }
}

/// The text in one image's bytes: the image is decoded first, so an image this service does
/// not read is refused as what it is, and the words read off the decoded frame are reported.
///
/// CPU-bound: a request path reaches it through [`text_in_submitted_image`], which runs it on
/// the blocking pool.
pub fn text_in_image(bytes: &[u8], limits: ImageLimits) -> Result<Vec<ReadLine>, UnreadableImage> {
    text_in_decoded_frame(&face_detection::decoded_image(bytes, limits)?)
}

/// The words and lines of text an already decoded frame shows, read off its own pixels by the
/// one character recogniser of this workspace ([`ocr::read_pixels`]).
///
/// The frame is handed over as the grey plane the recogniser measures ink on, and what comes
/// back is its reading: the lines it found, in reading order down the page, each spelled by the
/// words whose ink it measured. A frame it matched to no character at all reads as no line,
/// which is what an image carrying no text shows.
///
/// `Err` is a frame carrying more marks than this process names — the recogniser's own per-page
/// ceilings — which is answered as the image being past what this service analyses, in the same
/// wording and with the same modelled class as a frame past its pixel ceiling.
pub fn text_in_decoded_frame(
    decoded: &::image::DynamicImage,
) -> Result<Vec<ReadLine>, UnreadableImage> {
    match ocr::read_pixels(&decoded.to_luma8()) {
        Ok(read) => Ok(read_lines(&read)),
        Err(reason) => {
            ::tracing::debug!(
                reason = ?reason,
                "the text of a frame was not read to the end"
            );
            Err(UnreadableImage::TooLarge(
                image_source::IMAGE_TOO_LARGE_MESSAGE.to_string(),
            ))
        }
    }
}

/// The detections one answer reports for a reading, narrowed the way the request asked for and
/// numbered the way the shape states.
///
/// `word_filter` is `Filters.WordFilter` — "a set of parameters that allow you to filter out
/// certain results", which "looks at a word's height, width, and minimum confidence", so it
/// narrows the WORDS of the reading; a request that states no filter leaves its members at
/// their own defaults, the confidence floor of [`DEFAULT_WORD_MIN_CONFIDENCE`] among them.
/// `regions` is `Filters.RegionsOfInterest`, which narrows every detection by where its ink
/// sits, since "a word, face, or label is included in the region if it is more than half in
/// that region" and, with more than one region, "any object of interest that is more than half
/// in a region is kept in the results".
///
/// A LINE is reported where a word of it is: "every word belongs to a line", so a line none of
/// whose words met the criteria is no line of the answer either.
///
/// The surviving lines are numbered first and the words after them, each word naming the line
/// it stands in: "every word and line has an identifier (`Id`)", and "if the type of detected
/// text is `LINE`, the value of `ParentId` is `Null`"
/// (`smithy_query(query="shape",shape="TextDetection")`).
pub fn detections(
    read: &[ReadLine],
    word_filter: Option<&DetectionFilter>,
    regions: Option<&[RegionOfInterest]>,
) -> Vec<TextDetection> {
    let regions = regions.unwrap_or_default();
    let stated = word_filter.cloned().unwrap_or_default();
    let kept: Vec<(&ReadLine, Vec<&ReadWord>)> = read
        .iter()
        .filter(|line| inside_the_regions(&line.geometry, regions))
        .map(|line| {
            let words: Vec<&ReadWord> = line
                .words
                .iter()
                .filter(|word| {
                    meets(word, &stated) && inside_the_regions(&word.geometry, regions)
                })
                .collect();
            (line, words)
        })
        .filter(|(_, words)| !words.is_empty())
        .collect();

    let mut detections: Vec<TextDetection> = kept
        .iter()
        .enumerate()
        .map(|(index, (line, _))| TextDetection {
            detected_text: Some(line.text.clone()),
            r#type: Some(LINE.to_string()),
            id: identifier(index),
            // "If the type of detected text is LINE, the value of ParentId is Null."
            parent_id: None,
            confidence: Some(line.confidence),
            geometry: Some(line.geometry.clone()),
        })
        .collect();
    let lines = detections.len();
    let words = kept
        .iter()
        .enumerate()
        .flat_map(|(line, (_, words))| words.iter().map(move |word| (line, *word)))
        // "DetectText can detect up to 100 words in an image", and a frame's words are reported
        // in reading order, so the words past that count are not reported.
        .take(MAX_WORDS)
        .enumerate()
        .map(|(index, (line, word))| TextDetection {
            detected_text: Some(word.text.clone()),
            r#type: Some(WORD.to_string()),
            id: identifier(lines + index),
            parent_id: identifier(line),
            confidence: Some(word.confidence),
            geometry: Some(word.geometry.clone()),
        });
    detections.extend(words);
    detections
}

/// `TextTypes`, the two values a detection's `Type` is one of
/// (`smithy_query(query="shape",shape="TextTypes")`): the line of text, and the word of one.
const LINE: &str = "LINE";
const WORD: &str = "WORD";

/// A detection's `Id`, which is "only unique for a single call" and targets `UInteger`, whose
/// own `range` is `min 0`: the position of the detection in this answer, left absent for a
/// position no unsigned integer of the wire can carry.
fn identifier(position: usize) -> Option<i32> {
    i32::try_from(position).ok()
}

/// Whether a word meets the criteria a stated word filter sets: the confidence it was named at
/// — "words with detection confidence below this will be excluded from the result", at the
/// filter's own default where the request stated none — and the size of its box, since "words
/// with bounding box heights lesser than this value will be excluded from the result" and the
/// same for their widths.
fn meets(word: &ReadWord, filter: &DetectionFilter) -> bool {
    let area = word.geometry.bounding_box.as_ref();
    let side = |side: Option<f32>| side.unwrap_or(0.0);
    word.confidence >= filter.min_confidence.unwrap_or(DEFAULT_WORD_MIN_CONFIDENCE)
        && filter.min_bounding_box_height.is_none_or(|least| {
            area.is_some_and(|area| side(area.height) >= least)
        })
        && filter
            .min_bounding_box_width
            .is_none_or(|least| area.is_some_and(|area| side(area.width) >= least))
}

/// Whether a detection is in the regions a request narrowed the analysis to: it is when the
/// request named none, and otherwise when it is "more than half in" one of them, each region
/// being the rectangle its `BoundingBox` states (a region stating anything else is refused
/// before a frame is read at all — [`refused_region`]).
fn inside_the_regions(geometry: &Geometry, regions: &[RegionOfInterest]) -> bool {
    if regions.is_empty() {
        return true;
    }
    let Some(area) = geometry.bounding_box.as_ref() else {
        return false;
    };
    regions
        .iter()
        .filter_map(|region| region.bounding_box.as_ref())
        .any(|region| shared_fraction(area, region) > INSIDE_A_REGION)
}

/// How much of `area` lies inside `region`, as a fraction of `area`'s own extent. Zero for an
/// area of no extent at all, which lies inside nothing.
fn shared_fraction(area: &BoundingBox, region: &BoundingBox) -> f32 {
    let edges = |area: &BoundingBox| {
        let (left, top) = (area.left.unwrap_or(0.0), area.top.unwrap_or(0.0));
        (
            left,
            top,
            left + area.width.unwrap_or(0.0),
            top + area.height.unwrap_or(0.0),
        )
    };
    let (left, top, right, bottom) = edges(area);
    let (region_left, region_top, region_right, region_bottom) = edges(region);
    let extent = (right - left) * (bottom - top);
    if extent <= 0.0 {
        return 0.0;
    }
    let shared = (right.min(region_right) - left.max(region_left)).max(0.0)
        * (bottom.min(region_bottom) - top.max(region_top)).max(0.0);
    shared / extent
}

/// The recogniser's reading of a frame as the lines this service reports: one line per line of
/// text it read, spelled by the words whose ink it measured, in reading order down the page.
///
/// A line the recogniser separated into COLUMNS — the gap it marks with a tab rather than a
/// space — is reported as one line per column: "a line ends when there is a large gap between
/// words, relative to the length of the words", and that gap is the one the recogniser measured
/// as a column boundary. The words of a line come from the characters the recogniser named
/// paired with the ink it measured them on, so a reading whose text and measurements somehow do
/// not pair up word for word reports the line it read and no word of it, rather than a word
/// placed on another word's ink.
fn read_lines(read: &ocr::Recognised) -> Vec<ReadLine> {
    let mut lines = Vec::new();
    for (text, measured) in read.text.lines().zip(read.lines.iter()) {
        let columns: Vec<Vec<&str>> = text
            .split('\t')
            .map(|column| column.split_whitespace().collect::<Vec<&str>>())
            .filter(|column| !column.is_empty())
            .collect();
        let spelled: usize = columns.iter().map(Vec::len).sum();
        if spelled == 0 {
            continue;
        }
        if spelled != measured.words.len() {
            // The reading and its measurements did not pair up: the line was still read, so it
            // is reported over the ink of every word it was read from, with its words placed
            // along that extent rather than on another word's ink.
            if let Some(line) = line_of(
                &columns.concat().join(" "),
                &measured.words,
                &columns.concat(),
                measured.confidence,
            ) {
                lines.push(line);
            }
            continue;
        }
        let mut taken = 0;
        for column in columns {
            let Some(ink) = measured.words.get(taken..taken + column.len()) else {
                continue;
            };
            taken += column.len();
            if let Some(line) = line_of(&column.join(" "), ink, &column, measured.confidence) {
                lines.push(line);
            }
        }
    }
    lines
}

/// One reported line: `text` over the ink of `measured`, spelling `spelled`, at the confidence
/// its own words were named at.
///
/// Where the words and the ink pair up word for word, each word is reported on the ink it was
/// read from. Where they do not — a line the recogniser did not separate into the words its own
/// text spells — each word is placed ALONG the extent measured for the line, by how many
/// characters of the line it holds and where in it they stand, and carries the score measured
/// over that line: a word of a line that was read is reported inside the ink it was read from,
/// never on the ink of another word.
///
/// `None` when the words it would be measured over have no extent at all, since a line is
/// reported where its ink was found and there is then nowhere to report it.
fn line_of(
    text: &str,
    measured: &[ocr::MeasuredWord],
    spelled: &[&str],
    read_at: f32,
) -> Option<ReadLine> {
    let extent = ocr::Rect::enclosing(
        &measured
            .iter()
            .map(|word| word.marks.rect.clone())
            .collect::<Vec<ocr::Rect>>(),
    )?;
    let words: Vec<ReadWord> = if spelled.len() == measured.len() {
        spelled
            .iter()
            .zip(measured.iter())
            .map(|(text, word)| ReadWord {
                text: (*text).to_string(),
                confidence: word.confidence,
                geometry: geometry_of(&word.marks),
            })
            .collect()
    } else {
        let characters: usize = spelled.iter().map(|word| word.chars().count()).sum::<usize>()
            + spelled.len().saturating_sub(1);
        let mut at = 0usize;
        spelled
            .iter()
            .map(|word| {
                let chars = word.chars().count();
                let along = along(&extent, at, chars, characters);
                at += chars + 1;
                ReadWord {
                    text: (*word).to_string(),
                    confidence: read_at,
                    geometry: geometry_of(&ocr::Marks::of_rect(along)),
                }
            })
            .collect()
    };
    Some(ReadLine {
        // The score the characters of THIS line were named at: the mean over its own words,
        // weighted by how many characters each was read from, which is the finest measurement
        // there is of the ink this line was read from.
        confidence: words_confidence(&words).unwrap_or(read_at),
        text: text.to_string(),
        geometry: geometry_of(&ocr::Marks::of_rect(extent)),
        words,
    })
}

/// The part of `extent` a run of `chars` characters standing `from` characters into a line of
/// `characters` covers: the line sets its characters across its own extent, so a word of it
/// covers the share of that extent its own characters stand on.
fn along(extent: &ocr::Rect, from: usize, chars: usize, characters: usize) -> ocr::Rect {
    let characters = characters.max(1) as f32;
    let start = from as f32 / characters;
    let width = (chars as f32 / characters).min(1.0 - start);
    ocr::Rect {
        left: extent.left + extent.width * start,
        top: extent.top,
        width: extent.width * width.max(f32::EPSILON),
        height: extent.height,
    }
}

/// The score a run of words was named at: the mean over them, weighted by how many characters
/// each was read from. `None` for no word at all, which measures nothing.
fn words_confidence(words: &[ReadWord]) -> Option<f32> {
    let characters: f32 = words
        .iter()
        .map(|word| word.text.chars().count() as f32)
        .sum();
    if characters <= 0.0 {
        return None;
    }
    Some(
        words
            .iter()
            .map(|word| word.confidence * word.text.chars().count() as f32)
            .sum::<f32>()
            / characters,
    )
}

/// Where a set of marks was measured, as `Geometry` reports it: "an axis aligned coarse
/// bounding box surrounding the text and a finer grain polygon for more accurate spatial
/// information", both measured over the same marks and each a fraction of the frame.
fn geometry_of(marks: &ocr::Marks) -> Geometry {
    Geometry {
        bounding_box: Some(BoundingBox {
            width: Some(marks.rect.width),
            height: Some(marks.rect.height),
            left: Some(marks.rect.left),
            top: Some(marks.rect.top),
        }),
        polygon: Some(
            marks
                .outline
                .iter()
                .map(|vertex| Point {
                    x: Some(vertex.x),
                    y: Some(vertex.y),
                })
                .collect(),
        ),
    }
}

/// The modelled refusal of a region of interest a text analysis cannot be narrowed to, or
/// `None` when every region the request named is one it can.
///
/// A text analysis is narrowed to RECTANGLES, one per region: `RegionsOfInterest` "uses a
/// `BoundingBox` object to set the region of the image"
/// (`smithy_query(query="shape",shape="DetectTextFilters")`, and the same sentence on
/// `StartTextDetectionFilters`), while the `RegionOfInterest` shape the list is of models both
/// a `BoundingBox` and a `Polygon` member, because it is the one shape every region of this
/// API is stated by — the areas a stream processor watches are stated by polygons. Both
/// members are optional in the shape, so neither a region stated by a polygon nor a region
/// that states no box at all violates a modelled constraint, and the operation's own
/// validation is what refuses them:
///
/// * a region that STATES a polygon asks for an area that is not a rectangle, which no text
///   analysis of this API supports — whether it states a box beside it or not, and whatever
///   points the polygon carries;
/// * a region that states NO box has nothing to narrow the analysis to, since the box is what
///   states the area: its `BoundingBox` is left out, or stated as the null that carries not
///   one coordinate of a rectangle.
///
/// Each is answered with `InvalidParameterException` — "input parameter violated a
/// constraint" — worded for the condition by
/// [`super::modeled_error::polygon_region_of_interest_unsupported`] and
/// [`super::modeled_error::region_of_interest_without_bounding_box`]; `api` is the calling
/// operation, which is the one variable part of the first of those sentences. The unsupported
/// region is reported first: that a region is not a rectangle at all is the more basic of the
/// two, and a polygon region naming no box is refused for the polygon it states rather than
/// for the box it does not.
pub fn refused_region(
    api: &str,
    regions: Option<&[RegionOfInterest]>,
) -> Option<InvalidParameterException> {
    let regions = regions.unwrap_or_default();
    if regions.iter().any(|region| region.polygon.is_some()) {
        return Some(super::modeled_error::polygon_region_of_interest_unsupported(
            api,
        ));
    }
    if regions.iter().any(|region| {
        region.bounding_box.as_ref().is_none_or(|area| {
            [area.width, area.height, area.left, area.top]
                .iter()
                .all(Option::is_none)
        })
    }) {
        return Some(super::modeled_error::region_of_interest_without_bounding_box());
    }
    None
}
