// SPDX-License-Identifier: CC0-1.0

//! The WORDS a submitted image carries, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.DetectText`), dispatched through the same
//! [`MultiServiceRouter`] the production emulator mounts.
//!
//! THE RULE UNDER TEST: `DetectText` READS the pixels of the image it was given — "detects text
//! in the input image and converts it into machine-readable text" — and reports what it read as
//! one `TextDetection` per LINE of text and one per WORD of a line: "each `TextDetection`
//! element provides information about a single word or line of text that was detected in the
//! image", each carrying the text it spells, its `Type`, its `Id`, the `ParentId` of the line a
//! word stands in, the `Confidence` it was named at and the `Geometry` its ink was measured on
//! (`smithy_query(query="shape",shape="TextDetection")`). The empty array is the answer for an
//! image carrying no text and for no other.
//!
//! The tables span what the rule generalises over: how many LINES a page draws (one, two,
//! three), how many WORDS each of them carries, the RASTER the face is cut at (two of the pixel
//! faces an ordinary document is set in), the ENLARGEMENT the page reaches this service at, the
//! WORDS themselves (plain English, and tokens no dictionary holds, so a character is named off
//! its own ink), the FORMAT the page is submitted in (PNG and JPEG), and a page carrying no text
//! at all.
//!
//! Nothing here depends on the clock: this operation answers what it read at the instant it was
//! asked.

use std::collections::{BTreeMap, BTreeSet};

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point as DrawPoint, Size};
use embedded_graphics::mono_font::{ascii, MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::Text;
use embedded_graphics::{Drawable, Pixel};
use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The router harness, the dispatch helper, the reduced reply and the encoder come from the
// suites that already own them rather than being built a second time here.
use crate::face_collections::{bytes_image, call, harness, Reply};
use crate::face_detection::encode;

/// The operation under test.
const OPERATION: &str = "DetectText";

/// How many times larger a drawn page is made before it is submitted: a page set in a pixel
/// face stands a dozen pixels to the line, and a caller enlarges one so that it is legible.
const LARGER: u32 = 6;

/// The share of a page's own words a reading has to recover for the page to have been read.
/// Not every character of every face is told apart at every raster, so the rule is that the page
/// reads back and not that a particular glyph does.
const LEAST_RECALL: f64 = 0.8;

/// The most words one answer reports: "DetectText can detect up to 100 words in an image"
/// (`smithy_query(query="operation",operation="DetectText")`).
const MAX_WORDS: usize = 100;

/// The smallest draw target there is: it records which of its pixels a face turned on. A face of
/// `embedded_graphics` draws its glyphs rather than handing out their bits, so a page set in one
/// is drawn into this and read back off it.
struct Canvas {
    width: usize,
    height: usize,
    lit: Vec<bool>,
}

impl Dimensions for Canvas {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            DrawPoint::zero(),
            Size::new(self.width as u32, self.height as u32),
        )
    }
}

impl DrawTarget for Canvas {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, colour) in pixels {
            let inside = point.x >= 0
                && point.y >= 0
                && (point.x as usize) < self.width
                && (point.y as usize) < self.height;
            if inside && colour == BinaryColor::On {
                self.lit[point.y as usize * self.width + point.x as usize] = true;
            }
        }
        Ok(())
    }
}

/// `lines` drawn with `font` at that face's own raster and enlarged `larger` times, as the grey
/// page a caller renders. The enlargement is the `image` crate's Lanczos resampling, which is
/// what a viewer or a browser enlarges a page with.
pub(crate) fn drawn_page(lines: &[&str], font: &MonoFont<'static>, larger: u32) -> GrayImage {
    let cell = font.character_size;
    let margin = 12usize;
    let pitch = cell.height as usize + 6;
    let width = margin * 2
        + lines.iter().map(|line| line.chars().count()).max().unwrap_or(0)
            * cell.width.max(1) as usize;
    let height = margin * 2 + lines.len().max(1) * pitch;
    let mut canvas = Canvas {
        width,
        height,
        lit: vec![false; width * height],
    };
    let style = MonoTextStyle::new(font, BinaryColor::On);
    for (row, line) in lines.iter().enumerate() {
        let at = DrawPoint::new(
            margin as i32,
            (margin + row * pitch + cell.height as usize) as i32,
        );
        // `Infallible`: the target above cannot fail, so this cannot.
        let _ = Text::new(line, at, style).draw(&mut canvas);
    }
    let mut drawn = GrayImage::from_pixel(width as u32, height as u32, Luma([255]));
    for y in 0..height {
        for x in 0..width {
            if canvas.lit[y * width + x] {
                drawn.put_pixel(x as u32, y as u32, Luma([0]));
            }
        }
    }
    image::imageops::resize(
        &drawn,
        width as u32 * larger,
        height as u32 * larger,
        image::imageops::FilterType::Lanczos3,
    )
}

/// One row of the reading table: the page it draws, the face and enlargement it draws it with,
/// and the format it is submitted in.
struct PageCase {
    case: &'static str,
    lines: Vec<&'static str>,
    font: &'static MonoFont<'static>,
    larger: u32,
    format: ImageFormat,
}

/// The cases spanning the class: the number of lines and of words on them, the raster the face
/// is cut at, how far the page was enlarged, plain words beside tokens no dictionary holds, and
/// both formats this service reads.
fn page_cases() -> Vec<PageCase> {
    vec![
        PageCase {
            case: "one line of three plain words, 7x13, as PNG",
            lines: vec!["THE RIVER RUNS"],
            font: &ascii::FONT_7X13,
            larger: LARGER,
            format: ImageFormat::Png,
        },
        PageCase {
            case: "two lines of plain words, 7x13, as PNG",
            lines: vec!["THE RIVER RUNS", "UNDER THE BRIDGE"],
            font: &ascii::FONT_7X13,
            larger: LARGER,
            format: ImageFormat::Png,
        },
        PageCase {
            case: "three lines of plain words, 9x15, as PNG",
            lines: vec!["THE RIVER RUNS", "UNDER THE BRIDGE", "AND OUT TO SEA"],
            font: &ascii::FONT_9X15,
            larger: LARGER,
            format: ImageFormat::Png,
        },
        PageCase {
            case: "tokens no dictionary holds, 9x15, as PNG",
            lines: vec!["BK74NMPX", "TRACK 238 LANE 59"],
            font: &ascii::FONT_9X15,
            larger: LARGER,
            format: ImageFormat::Png,
        },
        PageCase {
            case: "two lines enlarged further, 7x13, as PNG",
            lines: vec!["THE RIVER RUNS", "UNDER THE BRIDGE"],
            font: &ascii::FONT_7X13,
            larger: LARGER + 2,
            format: ImageFormat::Png,
        },
        PageCase {
            case: "the same page submitted as JPEG",
            lines: vec!["THE RIVER RUNS", "UNDER THE BRIDGE"],
            font: &ascii::FONT_7X13,
            larger: LARGER,
            format: ImageFormat::Jpeg,
        },
    ]
}

/// The reply to `DetectText` over the image `body` submits.
async fn detect_text(router: &MultiServiceRouter, body: Value) -> Reply {
    call(router, OPERATION, body).await
}

/// One detection of an answer, reduced to the members a client branches on.
#[derive(Debug, Clone)]
struct Detected {
    text: String,
    kind: String,
    id: i64,
    parent_id: Option<i64>,
    confidence: f64,
    area: [f64; 4],
    polygon: Vec<(f64, f64)>,
}

/// The detections of an answer, every member of each read off the wire.
fn detections(case: &str, reply: &Reply) -> Vec<Detected> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: an image this operation reads is answered, got {} with {:?}",
        reply.status, reply.body
    );
    reply
        .list("TextDetections")
        .iter()
        .map(|detection| {
            let member = |name: &str| {
                detection.get(name).cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: a detection reports {name}, got {detection:?}")
                })
            };
            let coordinate = |area: &Value, name: &str| {
                area.get(name)
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| panic!("case {case:?}: a box reports {name}, got {area:?}"))
            };
            let geometry = member("Geometry");
            let area = geometry.get("BoundingBox").cloned().unwrap_or_else(|| {
                panic!("case {case:?}: a detection's geometry reports its box, got {geometry:?}")
            });
            Detected {
                text: member("DetectedText")
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                kind: member("Type").as_str().unwrap_or_default().to_string(),
                id: member("Id").as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: a detection's Id is an integer, got {detection:?}")
                }),
                parent_id: detection.get("ParentId").and_then(Value::as_i64),
                confidence: member("Confidence").as_f64().unwrap_or_else(|| {
                    panic!("case {case:?}: a detection reports its Confidence, got {detection:?}")
                }),
                area: [
                    coordinate(&area, "Left"),
                    coordinate(&area, "Top"),
                    coordinate(&area, "Width"),
                    coordinate(&area, "Height"),
                ],
                polygon: geometry
                    .get("Polygon")
                    .and_then(Value::as_array)
                    .map(|points| {
                        points
                            .iter()
                            .map(|point| {
                                (coordinate(point, "X"), coordinate(point, "Y"))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect()
}

/// The words `lines` draw, upper-cased and stripped of punctuation, as the tokens a reading is
/// measured against.
fn tokens_of(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .map(|token| token.to_uppercase())
        .collect()
}

/// How much of `tokens` the reading `read` recovers, as a share of them.
fn recall(tokens: &[String], read: &[String]) -> f64 {
    if tokens.is_empty() {
        return 1.0;
    }
    let read: Vec<String> = read.iter().map(|text| text.to_uppercase()).collect();
    let found = tokens
        .iter()
        .filter(|token| read.iter().any(|line| line.contains(token.as_str())))
        .count();
    found as f64 / tokens.len() as f64
}

/// RULE: every page of words this operation reads is answered with the lines drawn on it and the
/// words of those lines, each spelling what its own ink was named as.
#[tokio::test]
async fn a_page_of_words_reads_back_as_the_lines_and_words_drawn_on_it() {
    let router = harness();
    for case in page_cases() {
        let page = encode(
            &drawn_page(&case.lines, case.font, case.larger),
            case.format,
        );
        let reply = detect_text(&router, json!({ "Image": bytes_image(&page) })).await;
        let detected = detections(case.case, &reply);
        let lines: Vec<&Detected> = detected
            .iter()
            .filter(|detection| detection.kind == "LINE")
            .collect();
        let words: Vec<&Detected> = detected
            .iter()
            .filter(|detection| detection.kind == "WORD")
            .collect();
        assert_eq!(
            lines.len() + words.len(),
            detected.len(),
            "case {:?}: every detection is a LINE or a WORD, got {:?}",
            case.case,
            detected
                .iter()
                .map(|detection| detection.kind.clone())
                .collect::<Vec<String>>()
        );

        // The page's own words are recovered from the LINE detections, which is what a client
        // reading a page off this operation feeds onward.
        let tokens = tokens_of(&case.lines);
        let spelled: Vec<String> = lines.iter().map(|line| line.text.clone()).collect();
        let recovered = recall(&tokens, &spelled);
        assert!(
            recovered >= LEAST_RECALL,
            "case {:?}: expected at least {LEAST_RECALL} of {tokens:?} among the lines read, \
             got {recovered} from {spelled:?}",
            case.case
        );
        // And from the WORD detections, each of which spells one word of a line.
        let word_texts: Vec<String> = words.iter().map(|word| word.text.clone()).collect();
        let recovered = recall(&tokens, &word_texts);
        assert!(
            recovered >= LEAST_RECALL,
            "case {:?}: expected at least {LEAST_RECALL} of {tokens:?} among the words read, \
             got {recovered} from {word_texts:?}",
            case.case
        );
        assert!(
            words.len() <= MAX_WORDS,
            "case {:?}: at most {MAX_WORDS} words are reported, got {}",
            case.case,
            words.len()
        );
        assert!(
            !lines.is_empty() && !words.is_empty(),
            "case {:?}: a page of words reports both its lines and its words, got {detected:?}",
            case.case
        );

        // "Every word and line has an identifier (Id)", unique within the one answer.
        let identifiers: BTreeSet<i64> = detected.iter().map(|detection| detection.id).collect();
        assert_eq!(
            identifiers.len(),
            detected.len(),
            "case {:?}: every detection carries its own Id, got {:?}",
            case.case,
            detected
                .iter()
                .map(|detection| detection.id)
                .collect::<Vec<i64>>()
        );
        let by_id: BTreeMap<i64, &Detected> = detected
            .iter()
            .map(|detection| (detection.id, detection))
            .collect();
        for line in &lines {
            assert!(
                line.parent_id.is_none(),
                "case {:?}: a LINE has no parent, got {line:?}",
                case.case
            );
        }
        for word in &words {
            let parent = word.parent_id.unwrap_or_else(|| {
                panic!(
                    "case {:?}: a WORD names the line it stands in, got {word:?}",
                    case.case
                )
            });
            let line = by_id.get(&parent).unwrap_or_else(|| {
                panic!(
                    "case {:?}: a WORD's ParentId names a detection of this answer, got {parent}",
                    case.case
                )
            });
            assert_eq!(
                line.kind, "LINE",
                "case {:?}: a WORD's parent is a LINE, got {line:?}",
                case.case
            );
            // The line is spelled by its words, and each word's ink sits inside the line's.
            assert!(
                line.text
                    .split_whitespace()
                    .any(|spelled| spelled == word.text),
                "case {:?}: the line {:?} must spell its word {:?}",
                case.case,
                line.text,
                word.text
            );
            let inside = word.area[0] >= line.area[0] - 0.01
                && word.area[1] >= line.area[1] - 0.01
                && word.area[0] + word.area[2] <= line.area[0] + line.area[2] + 0.01
                && word.area[1] + word.area[3] <= line.area[1] + line.area[3] + 0.01;
            assert!(
                inside,
                "case {:?}: the word {:?} at {:?} must sit inside its line at {:?}",
                case.case, word.text, word.area, line.area
            );
        }

        // Every detection was MEASURED: a confidence inside `Percent`'s range and above
        // nothing, a box inside the frame with an extent, and a polygon of its own corners.
        for detection in &detected {
            assert!(
                detection.confidence > 0.0 && detection.confidence <= 100.0,
                "case {:?}: {:?} reports the score it was named at, got {}",
                case.case,
                detection.text,
                detection.confidence
            );
            let [left, top, width, height] = detection.area;
            assert!(
                left >= 0.0
                    && top >= 0.0
                    && width > 0.0
                    && height > 0.0
                    && left + width <= 1.0001
                    && top + height <= 1.0001,
                "case {:?}: {:?} reports a box inside the frame, got {:?}",
                case.case,
                detection.text,
                detection.area
            );
            assert_eq!(
                detection.polygon.len(),
                4,
                "case {:?}: {:?} reports the polygon around its ink, got {:?}",
                case.case,
                detection.text,
                detection.polygon
            );
            for (x, y) in &detection.polygon {
                assert!(
                    (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y),
                    "case {:?}: {:?} reports a polygon inside the frame, got {:?}",
                    case.case,
                    detection.text,
                    detection.polygon
                );
            }
        }

        // The lines are reported down the page, which is the order they are read in.
        for pair in lines.windows(2) {
            let (above, below) = (pair[0], pair[1]);
            assert!(
                below.area[1] + below.area[3] >= above.area[1],
                "case {:?}: the lines are reported down the page, got {:?} then {:?}",
                case.case,
                above.area,
                below.area
            );
        }
    }
}

/// RULE, the other half: an image carrying no text reports no detection, since the empty array
/// is AWS's answer for an image that carries no text.
#[tokio::test]
async fn an_image_carrying_no_text_reports_no_detection() {
    let router = harness();
    let rows: Vec<(&str, GrayImage)> = vec![
        (
            "an even field of one tone",
            GrayImage::from_pixel(320, 240, Luma([210])),
        ),
        (
            "a page drawing no character at all",
            drawn_page(&[], &ascii::FONT_7X13, LARGER),
        ),
    ];
    for (case, page) in rows {
        let reply = detect_text(
            &router,
            json!({ "Image": bytes_image(&encode(&page, ImageFormat::Png)) }),
        )
        .await;
        let detected = detections(case, &reply);
        assert!(
            detected.is_empty(),
            "case {case:?}: an image carrying no text reports no detection, got {detected:?}"
        );
    }
}

/// RULE: the request's own `Filters` narrow the reading — a word is excluded by a confidence or
/// a box below what `WordFilter` asks for, and a detection by sitting less than half inside the
/// `RegionsOfInterest` the request named — while the same page with no filter reports the whole
/// reading.
#[tokio::test]
async fn the_requests_filters_narrow_the_reading() {
    let router = harness();
    let lines = ["THE RIVER RUNS", "UNDER THE BRIDGE"];
    let page = encode(
        &drawn_page(&lines, &ascii::FONT_7X13, LARGER),
        ImageFormat::Png,
    );
    let image = bytes_image(&page);
    let whole = detections(
        "no filter at all",
        &detect_text(&router, json!({ "Image": image })).await,
    );
    let words_of = |detected: &[Detected]| -> Vec<String> {
        detected
            .iter()
            .filter(|detection| detection.kind == "WORD")
            .map(|detection| detection.text.clone())
            .collect()
    };
    assert!(
        !words_of(&whole).is_empty(),
        "the unfiltered reading of a page of words reports its words, got {whole:?}"
    );

    // A confidence no reading of ink reaches excludes every word; the floor the filter's own
    // default sets leaves the words it named at or above it.
    for (case, filter, keeps_words) in [
        (
            "a confidence above every score",
            json!({ "MinConfidence": 100.0 }),
            false,
        ),
        (
            "a confidence below every score",
            json!({ "MinConfidence": 0.0 }),
            true,
        ),
        (
            "a bounding-box height no word of a page fills",
            json!({ "MinBoundingBoxHeight": 0.9 }),
            false,
        ),
        (
            "a bounding-box width no word of a page fills",
            json!({ "MinBoundingBoxWidth": 0.99 }),
            false,
        ),
        (
            "a bounding box every word of a page clears",
            json!({ "MinBoundingBoxHeight": 0.0, "MinBoundingBoxWidth": 0.0 }),
            true,
        ),
    ] {
        let reply = detect_text(
            &router,
            json!({ "Image": image, "Filters": { "WordFilter": filter } }),
        )
        .await;
        let detected = detections(case, &reply);
        let words = words_of(&detected);
        assert_eq!(
            !words.is_empty(),
            keeps_words,
            "case {case:?}: expected the words {}, got {words:?}",
            if keeps_words { "kept" } else { "excluded" }
        );
        if keeps_words {
            assert_eq!(
                words,
                words_of(&whole),
                "case {case:?}: a filter every word meets reports the whole reading"
            );
        }
    }

    // A region of interest keeps what is more than half inside it. The top half of the page
    // holds the first line and not the second, so the reading narrows to it.
    let top = whole
        .iter()
        .filter(|detection| detection.kind == "LINE")
        .map(|line| line.area[1] + line.area[3] / 2.0)
        .fold(f64::MAX, f64::min);
    let under = top + 0.02;
    let reply = detect_text(
        &router,
        json!({
            "Image": image,
            "Filters": {
                "RegionsOfInterest": [
                    { "BoundingBox": { "Left": 0.0, "Top": 0.0, "Width": 1.0, "Height": under } }
                ],
            },
        }),
    )
    .await;
    let narrowed = detections("a region covering the first line alone", &reply);
    assert!(
        !narrowed.is_empty() && narrowed.len() < whole.len(),
        "a region narrows the reading to what sits inside it, got {} of {}",
        narrowed.len(),
        whole.len()
    );
    for detection in &narrowed {
        assert!(
            detection.area[1] + detection.area[3] / 2.0 <= under,
            "a detection outside the region is excluded, got {:?}",
            detection.area
        );
    }

    // Two regions keep what is in either of them, so naming the whole frame beside that region
    // reports the whole reading again.
    let reply = detect_text(
        &router,
        json!({
            "Image": image,
            "Filters": {
                "RegionsOfInterest": [
                    { "BoundingBox": { "Left": 0.0, "Top": 0.0, "Width": 1.0, "Height": under } },
                    { "BoundingBox": { "Left": 0.0, "Top": 0.0, "Width": 1.0, "Height": 1.0 } },
                ],
            },
        }),
    )
    .await;
    let both = detections("the region beside one covering the frame", &reply);
    assert_eq!(
        both.len(),
        whole.len(),
        "a detection in either region is kept, got {both:?}"
    );
}
