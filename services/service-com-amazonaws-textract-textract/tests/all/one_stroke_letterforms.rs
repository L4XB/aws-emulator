// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose words are set in ONE-STROKE LETTERFORMS, end to end.
//!
//! THE RULE UNDER TEST, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so for a legible raster page
//! that draws ASCII words every `WORD` block's `Text` — and the `LINE` text assembled from those
//! words — carries exactly the characters the page draws: none substituted for a lookalike, none
//! inserted and none dropped. It holds identically for the `Document$S3Object` source and the
//! inline `Document$Bytes` source, since both are the same documented document source read by
//! the same service.
//!
//! What makes that hard is the pairs a face cuts from ONE letterform and one stroke more: the
//! leg of an `R` against the bowl of a `P`, the foot of an `E` against the arm of an `F`, the
//! bar of a `G` against the opening of a `C`. Most of either character is the same ink in the
//! same places, so a reading that weighs the whole of two such letterforms against each other is
//! settled by how exactly some cut of that COMMON part happens to meet the page's own rendering
//! of it — and comes back as the character with the stroke the page drew missing, or with one the
//! page never drew, on a page whose every other character is exact. A client cannot recover the
//! drawn string from the `LINE` text either, because the line is assembled from the same marks.
//!
//! The rows differ along what the rule generalises over: which pairs the words are set with, the
//! typeface they are set in (the sans-serif the recogniser holds cuts of, and another sans-serif
//! it holds none of), the size they are drawn at before the page is enlarged to be legible, and
//! which source the document arrives on.

use image::imageops::FilterType;
use image::{GrayImage, ImageFormat};
use serde_json::{json, Value};

use crate::document_extraction::{blocks_of, of_type};
use crate::raster_documents::{encode, raster_document, texts_of};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, s3_document};
use crate::typefaces::{dark_on_light, outline_page};

/// How much larger a page is made before it is submitted: enough that a page drawn a dozen
/// pixels to the line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 6;

/// The lines the pages below are drawn from. Every letter of them stands in a one-stroke pair —
/// `C`/`G`, `D`/`O`, `E`/`F`, `P`/`R`, `B`/`D` — so each mark of each page is one of the readings
/// this suite is about, and each line sets more than one word so the word blocks are asserted
/// too.
const LINES: &[&str] = &["CEDAR PROPER", "FEEDER CARGO"];

/// A page drawing `line` in `face` at `size` pixels, enlarged [`LARGER`] times with the Lanczos
/// filter — what an image editor, a viewer or a browser enlarges a page with.
fn page(line: &str, face: &'static [u8], size: f32) -> GrayImage {
    let drawn = outline_page(&[line], face, size, dark_on_light());
    image::imageops::resize(
        &drawn,
        drawn.width() * LARGER,
        drawn.height() * LARGER,
        FilterType::Lanczos3,
    )
}

/// The words `line` draws.
fn words_of(line: &str) -> Vec<String> {
    line.split_whitespace().map(ToString::to_string).collect()
}

/// Assert the blocks of a reading of a page drawn from `line` report exactly the characters and
/// the words it draws.
fn reads_as_drawn(case: &str, body: &Value, line: &str) {
    let blocks = blocks_of(body);
    let drawn = words_of(line);
    assert_eq!(
        texts_of(&blocks, "WORD"),
        drawn,
        "case {case}: every WORD block must report the characters the page draws, got {:?}",
        texts_of(&blocks, "WORD")
    );
    assert_eq!(
        texts_of(&blocks, "LINE"),
        vec![drawn.join(" ")],
        "case {case}: the LINE text must be the words the page draws, got {:?}",
        texts_of(&blocks, "LINE")
    );
    assert_eq!(
        of_type(&blocks, "PAGE").len(),
        1,
        "case {case}: one page of ink is one PAGE block, got {body}"
    );
}

/// Read every line of [`LINES`], drawn in `face` at `size`, through the inline `Document.Bytes`
/// source and assert each is reported as drawn.
async fn inline_pages_read_as_drawn(name: &str, face: &'static [u8], size: f32) {
    let router = emulator();
    for line in LINES {
        let case = format!("{line:?} in {name} at {size} pixels, enlarged {LARGER} times, inline");
        let request = json!({ "Document": raster_document(&page(line, face, size), ImageFormat::Png) });
        let (status, body) = call(&router, "DetectDocumentText", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: a page in a format Textract reads must be read, got {status} with {body}"
        );
        reads_as_drawn(&case, &body, line);
    }
}

/// RULE, through the inline source and the face the recogniser holds cuts of.
#[tokio::test]
async fn an_inline_page_of_one_stroke_letterforms_reads_as_drawn() {
    inline_pages_read_as_drawn("the reference face", ttf_noto_sans::REGULAR, 12.0).await;
}

/// The same for a face the recogniser holds NO template of, which is what a page rendered by any
/// other renderer is set in, drawn at another size.
#[tokio::test]
async fn an_inline_page_of_another_face_reads_as_drawn() {
    inline_pages_read_as_drawn("another sans-serif", dejavu::sans::regular(), 11.0).await;
}

/// RULE, through the `Document.S3Object` source: the same pages staged in the emulator's own
/// Amazon S3 and read by the object they name.
#[tokio::test]
async fn an_s3_sourced_page_of_one_stroke_letterforms_reads_as_drawn() {
    let router = emulator();
    given_bucket(&router).await;
    for (at, line) in LINES.iter().enumerate() {
        let case = format!("{line:?} staged as an object, read through S3Object");
        let key = format!("scans/one-stroke-{at}.png");
        let bytes = encode(&page(line, ttf_noto_sans::REGULAR, 12.0), ImageFormat::Png);
        given_object(&router, &key, &bytes).await;
        let request = json!({ "Document": s3_document(&key) });
        let (status, body) = call(&router, "DetectDocumentText", &request).await;
        assert_eq!(
            status, 200,
            "case {case}: a staged page in a format Textract reads must be read, got {status} \
             with {body}"
        );
        reads_as_drawn(&case, &body, line);
    }
}

/// The two sources are the same document source: ONE page's bytes, read inline and read as a
/// staged object, report the same words.
#[tokio::test]
async fn one_page_reads_alike_from_both_sources() {
    let router = emulator();
    given_bucket(&router).await;
    let line = LINES[0];
    let case = format!("{line:?} read inline and as an object");
    let drawn = page(line, dejavu::sans::regular(), 14.0);
    let bytes = encode(&drawn, ImageFormat::Png);
    let key = "scans/one-stroke-both-sources.png";
    given_object(&router, key, &bytes).await;
    let (inline_status, inline_body) = call(
        &router,
        "DetectDocumentText",
        &json!({ "Document": raster_document(&drawn, ImageFormat::Png) }),
    )
    .await;
    let (staged_status, staged_body) = call(
        &router,
        "DetectDocumentText",
        &json!({ "Document": s3_document(key) }),
    )
    .await;
    assert_eq!(
        (inline_status, staged_status),
        (200, 200),
        "case {case}: both sources must be read, got {inline_status} and {staged_status}"
    );
    reads_as_drawn(&case, &inline_body, line);
    reads_as_drawn(&case, &staged_body, line);
    assert_eq!(
        texts_of(&blocks_of(&inline_body), "WORD"),
        texts_of(&blocks_of(&staged_body), "WORD"),
        "case {case}: one page's bytes must read alike whichever source carried them"
    );
}
