// SPDX-License-Identifier: CC0-1.0

//! The FIGURES of a page read as drawn, through both synchronous read paths: the characters
//! `DetectDocumentText` reports and the value a `QUERIES` query is answered with.
//!
//! The rule under test, over a table of pages rather than one recorded page: every `WORD`
//! block's `Text`, and every value derived from one, carries exactly the characters the page
//! draws — none substituted, none inserted, none dropped. The figures are where that is hardest
//! and where a substitution costs most: a face cuts its `0` and its `8` from the letterforms of
//! its `O` and its `B`, and a page's own rendering closes the ground between two strokes that
//! run close — the tail of a `9` under its own bowl — so a figure drawn small and resampled to
//! be legible carries ink shaped like the figure drawn around one counter more. A client reading
//! an invoice number, an amount or an account number out of the answer cannot recover the drawn
//! value from anything else in the response, so a figure read as another figure is silently
//! wrong.
//!
//! The rows differ along what the rule generalises over: the face the page is set in, how far it
//! was enlarged to be legible, the figures drawn (ones whose strokes stand close, a number of
//! narrow figures, a labelled identifier), and which read path the page is submitted to.

use image::{imageops::FilterType, GrayImage, ImageFormat};
use serde_json::{json, Value};

use crate::document_extraction::{
    block_id, block_text, blocks_of, call, harness, of_type, related_ids,
};
use crate::raster_documents::raster_document;
use crate::typefaces::{dark_on_light, pixel_page};

/// The numbers the rule is asserted over: figures whose strokes stand close enough for a
/// resampling to run them together.
const NUMBERS: [&str; 3] = ["99887", "6859", "1250"];

/// `lines` set in one of the X11 fixed bitmap faces and enlarged `larger` times with the
/// Lanczos filter, which is what an image editor, a viewer or a browser enlarges a page with: a
/// page drawn a dozen pixels to the line reaches this service legible that way, with every
/// stroke of it spread into a ramp pixels wide.
fn enlarged(
    lines: &[&str],
    font: &embedded_graphics::mono_font::MonoFont<'static>,
    larger: u32,
) -> GrayImage {
    let page = pixel_page(lines, font, dark_on_light());
    image::imageops::resize(
        &page,
        page.width() * larger,
        page.height() * larger,
        FilterType::Lanczos3,
    )
}

/// The text of every `LINE` block of a response, in the order the response reports them.
fn lines_of(body: &Value) -> Vec<String> {
    of_type(&blocks_of(body), "LINE")
        .iter()
        .map(|line| block_text(line).to_string())
        .collect()
}

/// The `QUERY_RESULT` texts the answered queries of a response resolve to.
fn answers_of(body: &Value) -> Vec<String> {
    let blocks = blocks_of(body);
    let answered: Vec<String> = of_type(&blocks, "QUERY")
        .iter()
        .flat_map(|query| related_ids(query, "ANSWER"))
        .collect();
    of_type(&blocks, "QUERY_RESULT")
        .iter()
        .filter(|result| answered.iter().any(|id| id == block_id(result)))
        .map(|result| block_text(result).to_string())
        .collect()
}

/// Every figure of an enlarged page comes back from `DetectDocumentText` as the figure drawn.
#[tokio::test]
async fn detect_document_text_reports_the_figures_the_page_draws() {
    let router = harness();
    let faces: [(&str, &embedded_graphics::mono_font::MonoFont<'static>); 2] = [
        ("6x10", &embedded_graphics::mono_font::ascii::FONT_6X10),
        ("7x13", &embedded_graphics::mono_font::ascii::FONT_7X13),
    ];
    for (name, face) in faces {
        for larger in [5u32, 7] {
            for number in NUMBERS {
                let case = format!("{number:?} set in {name}, enlarged {larger} times");
                let page = enlarged(&[number], face, larger);
                let (status, body) = call(
                    &router,
                    "DetectDocumentText",
                    &json!({ "Document": raster_document(&page, ImageFormat::Png) }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case}: a legible page must be read, got {status} with {body}"
                );
                let read = lines_of(&body);
                assert_eq!(
                    read,
                    vec![number.to_string()],
                    "case {case}: the figures reported are the figures drawn, got {read:?}"
                );
                // The LINE's own text is the text of its WORD children, so a figure the page
                // never drew cannot hide in either.
                let blocks = blocks_of(&body);
                let words: Vec<&str> = of_type(&blocks, "WORD")
                    .iter()
                    .map(|word| block_text(word))
                    .collect();
                assert_eq!(
                    words,
                    vec![number],
                    "case {case}: the words reported are the words drawn, got {words:?}"
                );
            }
        }
    }
}

/// And the value a `QUERIES` query is answered with is the value the page draws, figure for
/// figure.
#[tokio::test]
async fn a_queries_answer_carries_the_figures_the_page_draws() {
    let router = harness();
    let face = &embedded_graphics::mono_font::ascii::FONT_7X13;
    for number in NUMBERS {
        let case = format!("a page labelling {number:?}");
        let drawn = format!("Invoice Number: INV-{number}");
        let page = enlarged(&[&drawn], face, 6);
        let (status, body) = call(
            &router,
            "AnalyzeDocument",
            &json!({
                "Document": raster_document(&page, ImageFormat::Png),
                "FeatureTypes": ["QUERIES"],
                "QueriesConfig": {
                    "Queries": [{
                        "Text": "What is the invoice number?",
                        "Alias": "INVOICE_NUMBER",
                    }]
                },
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a legible page must be analysed, got {status} with {body}"
        );
        let answered = answers_of(&body);
        assert_eq!(
            answered,
            vec![format!("INV-{number}")],
            "case {case}: the answer is the value the page draws, got {answered:?}"
        );
    }
}
