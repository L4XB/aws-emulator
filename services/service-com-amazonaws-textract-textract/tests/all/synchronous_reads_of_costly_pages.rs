// SPDX-License-Identifier: CC0-1.0

//! A SYNCHRONOUS read answers the caller whatever the page's own ink costs to recognise, and
//! answers the same thing however that recognition was shared out. Driven end to end over the
//! wire (`awsJson1_1`, `POST /` with `X-Amz-Target: Textract.DetectDocumentText`).
//!
//! THE RULE UNDER TEST: `DetectDocumentText` is "a synchronous operation", so one call of it
//! resolves — a page in a format Amazon Textract reads answers 200 with that page's blocks —
//! and what the page is read as is a property of its PIXELS alone. The marks of a page are
//! therefore named side by side rather than one after another (`state::ocr`), which is what
//! keeps the answer inside the time a client waits for one: a page whose text is set SMALL
//! costs the most naming there is, because the halo around every stroke runs its letters
//! together so that each run of its ink has to be looked into for the characters it holds.
//! Naming them together may not change a single character of the answer, and this suite is
//! what holds that: the same pixels, submitted as three different documents, answer with the
//! same lines and the same words.
//!
//! The rows span what the rule generalises over: the size the page's text is set at — which is
//! what decides how much naming its reading costs — and how many lines it carries. Each row is
//! submitted on the two channels a synchronous read takes an inline page on, both carrying
//! pixel-for-pixel the same page: a raster format Textract names for a document, and the inline
//! bytes of a PDF whose one page DRAWS that page as a picture, which is the document a rendering
//! or scanning pipeline hands over.
//!
//! Every page here is RENDERED in the test from known text, so what is asserted is a round trip
//! through real pixels rather than a comparison against a recorded answer. Each call is held to
//! answering AT ALL ([`ANSWERED_WITHIN`]) — the reported defect was a synchronous read that left
//! its caller with no answer — and nothing here turns on how long one took.

use std::time::Duration;

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};

use crate::document_extraction::{blocks_of, call, harness, of_type};
use crate::pdf_drawn_pages::{drawn_document, Pixels};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// The sheet every row is drawn on: far larger than the text it carries, as a page rendered or
/// scanned at an ordinary resolution is.
const SHEET: (u32, u32) = (1400, 600);

/// Where the text block sits on that sheet.
const AT: (i64, i64) = (40, 40);

/// How long one synchronous read may take before this suite calls it UNANSWERED.
///
/// GENEROUS, and deliberately nothing like a measurement of how fast a page is read: the
/// costliest page here is read in a few seconds, and this is the deadline past which a request
/// is not slow but unanswered — which is what the reported defect was, a call left open until
/// the caller gave up. A loaded or a slower host stays well inside it, and no case here turns
/// on how long anything took.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// The answer to one synchronous read, or a failure saying the request was never answered.
async fn answered(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    document: Value,
) -> (u16, Value) {
    ::tokio::time::timeout(
        ANSWERED_WITHIN,
        call(router, "DetectDocumentText", &json!({ "Document": document })),
    )
    .await
    .unwrap_or_else(|_| {
        panic!(
            "case {case}: a synchronous read must answer its caller; nothing came back at all \
             within {ANSWERED_WITHIN:?}"
        )
    })
}

/// One row: the lines a page sets and the size they are set at.
struct Row<'a> {
    case: &'a str,
    lines: &'a [&'a str],
    /// Pixels per em the outline face is rasterised at. The small sizes are the costly ones:
    /// a stroke drawn a pixel wide leaves a halo as wide again, so the letters of a word run
    /// together into one run of ink and every one of those runs is looked into.
    size: f32,
}

/// A sheet of [`SHEET`] carrying `lines` set at `size`.
fn sheet(lines: &[&str], size: f32) -> GrayImage {
    let mut page = GrayImage::from_pixel(SHEET.0, SHEET.1, Luma([u8::MAX]));
    let drawn = outline_page(lines, ttf_noto_sans::REGULAR, size, dark_on_light());
    image::imageops::overlay(&mut page, &drawn, AT.0, AT.1);
    page
}

/// The `Document` members the two channels carry the page `page` in: the raster format a page
/// is submitted in on its own, and the inline bytes of a PDF whose one page DRAWS it, which is
/// the channel the report was filed about. Both carry pixel-for-pixel the same page.
fn channels(page: &GrayImage) -> Vec<(&'static str, Value)> {
    vec![
        ("a PNG of the page", raster_document(page, ImageFormat::Png)),
        (
            "the inline bytes of a PDF whose page draws it",
            json!({
                "Bytes": aws_smithy_types::base64::encode(drawn_document(
                    &[page],
                    // The samples themselves, behind the filter a PDF states a compressed
                    // stream with, so the document carries the very pixels the raster does.
                    Pixels::DeflatedSamples,
                    &[],
                ))
            }),
        ),
    ]
}

/// RULE: a synchronous read of a page answers 200 with that page's blocks whatever its ink
/// costs to recognise, and reports the same lines and words for the same pixels on every
/// channel they were submitted on.
#[tokio::test]
async fn a_page_answers_the_same_lines_whatever_its_reading_cost() {
    let router = harness();

    let rows: &[Row<'_>] = &[
        Row {
            case: "one line of the smallest text",
            lines: &["The quick brown fox jumps over the lazy dog."],
            size: 10.0,
        },
        Row {
            case: "two lines of small text",
            lines: &["Invoice 7781 total 1250.00", "Due on the sixth of August"],
            size: 13.0,
        },
        Row {
            case: "two lines at an ordinary size",
            lines: &["SIMPARITY LEDGER", "Account Number: 48213"],
            size: 30.0,
        },
    ];

    for row in rows {
        let page = sheet(row.lines, row.size);
        let mut answers: Vec<(&str, Vec<String>, Vec<String>)> = Vec::new();
        for (channel, document) in channels(&page) {
            let case = format!("{} / {channel}", row.case);
            let (status, body) = answered(&router, &case, document).await;
            assert_eq!(
                status, 200,
                "case {case}: a synchronous read of a page in a format Textract reads must \
                 answer with that page's blocks, got {status} with {body}"
            );
            let blocks = blocks_of(&body);
            assert_eq!(
                of_type(&blocks, "PAGE").len(),
                1,
                "case {case}: one page of pixels is one PAGE block, got {body}"
            );
            let lines = texts_of(&blocks, "LINE");
            assert_eq!(
                lines.len(),
                row.lines.len(),
                "case {case}: the page sets {} lines of ink, so it must be read as that many \
                 LINE blocks, got {lines:?}",
                row.lines.len()
            );
            answers.push((channel, lines, texts_of(&blocks, "WORD")));
        }

        // The same pixels either way, so the same characters: this is what naming the page's
        // marks in a different order — or on a different number of threads — would break.
        let [(first, first_lines, first_words), rest @ ..] = answers.as_slice() else {
            panic!("case {}: every channel must have answered", row.case);
        };
        for (channel, lines, words) in rest {
            assert_eq!(
                lines, first_lines,
                "case {}: {channel} and {first} carry the same pixels, so they must report the \
                 same LINE texts",
                row.case
            );
            assert_eq!(
                words, first_words,
                "case {}: {channel} and {first} carry the same pixels, so they must report the \
                 same WORD texts",
                row.case
            );
        }
    }
}

/// RULE, at the size a template of the recogniser's bank is a copy of the page's own ink: the
/// words a page sets are the words it is read as, so naming its marks together leaves the
/// characters where they were drawn.
#[tokio::test]
async fn a_page_set_at_an_ordinary_size_is_read_as_the_words_it_sets() {
    let router = harness();
    let lines = &["SIMPARITY LEDGER", "Account Number: 48213"];
    let page = sheet(lines, 30.0);
    let (status, body) = answered(
        &router,
        "a page of ordinary text",
        raster_document(&page, ImageFormat::Png),
    )
    .await;
    assert_eq!(
        status, 200,
        "a page of ordinary text must be read, got {status} with {body}"
    );
    let blocks = blocks_of(&body);
    let read = texts_of(&blocks, "LINE");
    assert_eq!(
        read,
        lines.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "the LINE blocks must report the lines the page was drawn from, got {read:?}"
    );
    let words = texts_of(&blocks, "WORD");
    assert_eq!(
        words,
        lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        "the WORD blocks must report the words the page sets, got {words:?}"
    );
}
