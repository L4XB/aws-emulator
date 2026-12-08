// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose letters the rendering drew TOUCHING, or whose coding broke them.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so for any ASCII a legible
//! page draws, every `WORD` block's `Text` is exactly the characters drawn on it — none
//! substituted for a lookalike, none inserted and none dropped — whichever read path the page
//! reached.
//!
//! What makes that hard is not the size a page is drawn at but what its rendering did to the
//! marks of one word:
//!
//! * two letters SET TIGHT share a run of inked columns, and a run of two letters is shaped
//!   like some third character as often as not — `BI` like an `M`, `SL` like an `E`, `IT` like
//!   an `R` — so a reading that takes a run for one character reports a character the page
//!   never drew and loses the two it did;
//! * the stroke that tells one character from another is a small part of either — the middle
//!   bar of a `B` against the one bowl of a `D`, the leg of an `R` against the arm of an `F` —
//!   so a rendering that leaves a stroke faint, or a comparison that weighs where the two
//!   characters agree instead of where they are drawn apart, reads the character drawn with
//!   fewer strokes;
//! * a lossy coding breaks a stroke into pieces and leaves pinholes of ground inside it, so
//!   ink that is one stroke around one counter counts as a dozen of either — and a reading
//!   that holds those counts against every character of its bank names no character at all,
//!   which drops a word the page really carries.
//!
//! The rows differ along what the rule generalises over: the face the page is set in and the
//! raster it is cut at, how tight the letters are set, and the format the page is submitted in
//! (a lossy coding leaves a halo around every stroke and speckles the ground), over both
//! synchronous read paths. Every page is rendered here from known text, so each assertion is a
//! round trip through real pixels.
//!
//! What is asserted for a page drawn small and ENLARGED before it was submitted — where every
//! stroke arrives as a ramp pixels wide and neighbouring letters' halos meet — is
//! `crate::enlarged_pages`', and for a page of SEVERAL pages read asynchronously
//! `crate::pdf_drawn_pages`' (`a_document_of_several_drawn_pages_is_read_page_by_page`): each
//! page's words come from the picture that page draws, by the same recognition this suite
//! drives through the synchronous paths.

use embedded_graphics::geometry::Point;
use embedded_graphics::mono_font::{ascii, MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::text::Text;
use embedded_graphics::Drawable;
use image::{GrayImage, ImageFormat, Luma};
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::Canvas;

/// The lines every page here draws: the letter pairs a tight setting runs together — a bowl
/// against a stem (`BI`), a stem against a bowl (`IR`), two flat-sided letters (`SL`), a stem
/// under a bar (`IT`) — and the figures a reference is set with, so more than one glyph class
/// is read.
const LINES: &[&str] = &["BIRCH SLATE", "GRANITE 48213"];

/// One page of the table.
struct Page {
    case: &'static str,
    /// The pixel face the page is set in, at that face's own raster.
    font: &'static MonoFont<'static>,
    /// How many columns TIGHTER than the face's own cell each letter is set: one column takes
    /// the gap between two letters away, so their ink shares a run of columns.
    tighter: u32,
    /// How many times larger the page is made before it is submitted: a page drawn small and
    /// enlarged is how a screen capture or a thumbnail reaches this service, and every stroke
    /// of it arrives as a ramp pixels wide.
    larger: u32,
    format: ImageFormat,
}

/// The pages the rule is asserted over.
fn pages() -> Vec<Page> {
    vec![
        Page {
            case: "7x13, letters set a column tight",
            font: &ascii::FONT_7X13,
            tighter: 1,
            larger: 1,
            format: ImageFormat::Png,
        },
        Page {
            case: "9x15, letters set a column tight, submitted as a JPEG",
            font: &ascii::FONT_9X15,
            tighter: 1,
            larger: 1,
            format: ImageFormat::Jpeg,
        },
        Page {
            case: "10x20, letters set a column tight",
            font: &ascii::FONT_10X20,
            tighter: 1,
            larger: 1,
            format: ImageFormat::Png,
        },
    ]
}

/// Draw `lines` in `font`, advancing the pen `tighter` columns less than that face's own cell,
/// and enlarge the page `larger` times.
///
/// Each character is drawn on its own so the pen can advance by less than a cell: that is what
/// sets two letters' ink in one run of columns, which is the page this suite is about. The
/// surface they are drawn onto is `crate::typefaces`' own draw target, since what differs here
/// is the pen and not the surface. The enlargement is the `image` crate's Lanczos resampling,
/// which is what an image editor, a viewer or a browser enlarges a page with.
fn tight_page(lines: &[&str], font: &MonoFont<'static>, tighter: u32, larger: u32) -> GrayImage {
    let cell = font.character_size;
    let advance = cell.width.saturating_sub(tighter).max(1) as usize;
    let pitch = cell.height as usize + 5;
    let margin = 12usize;
    let columns = lines.iter().map(|line| line.chars().count()).max().unwrap_or(0);
    let width = margin * 2 + columns * advance + cell.width as usize;
    let height = margin * 2 + lines.len() * pitch;
    let mut canvas = Canvas {
        width,
        height,
        lit: vec![false; width * height],
    };
    let style = MonoTextStyle::new(font, BinaryColor::On);
    for (row, line) in lines.iter().enumerate() {
        let baseline = (margin + row * pitch + cell.height as usize) as i32;
        for (at, character) in line.chars().enumerate() {
            let pen = Point::new((margin + at * advance) as i32, baseline);
            let drawn = character.to_string();
            // `Infallible`: the target above cannot fail, so this cannot.
            let _ = Text::new(&drawn, pen, style).draw(&mut canvas);
        }
    }
    let mut page = GrayImage::from_pixel(width as u32, height as u32, Luma([245]));
    for y in 0..height {
        for x in 0..width {
            if canvas.lit[y * width + x] {
                page.put_pixel(x as u32, y as u32, Luma([0]));
            }
        }
    }
    if larger <= 1 {
        return page;
    }
    image::imageops::resize(
        &page,
        width as u32 * larger,
        height as u32 * larger,
        image::imageops::FilterType::Lanczos3,
    )
}

/// The words `LINES` draws, in reading order.
fn drawn_words() -> Vec<String> {
    LINES
        .iter()
        .flat_map(|line| line.split_whitespace())
        .map(ToString::to_string)
        .collect()
}

/// Read every page of the table through `operation` and assert its `WORD` blocks are the words
/// drawn on it, each spelled as it was drawn.
async fn each_page_is_read_as_the_characters_drawn(operation: &str) {
    let router = harness();
    for page in pages() {
        let drawn = tight_page(LINES, page.font, page.tighter, page.larger);
        let mut request = json!({ "Document": raster_document(&drawn, page.format) });
        if operation == "AnalyzeDocument" {
            request["FeatureTypes"] = json!(["FORMS"]);
        }
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {:?} through {operation}: a page in a format Textract reads must be read, got \
             {status} with {body}",
            page.case
        );
        let blocks = blocks_of(&body);
        assert_eq!(
            texts_of(&blocks, "WORD"),
            drawn_words(),
            "case {:?} through {operation}: the WORD blocks must be the words drawn, each \
             spelled as it was drawn",
            page.case
        );
        assert_eq!(
            texts_of(&blocks, "LINE"),
            LINES.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "case {:?} through {operation}: the LINE blocks must report the lines the page was \
             drawn from",
            page.case
        );
    }
}

/// RULE, through the detection path: a page whose letters are set tight reads as the characters
/// it was drawn with.
#[tokio::test]
async fn a_page_of_letters_set_tight_is_detected_as_the_characters_drawn() {
    each_page_is_read_as_the_characters_drawn("DetectDocumentText").await;
}

/// The same through the analysis path: the two synchronous read paths derive their blocks from
/// one reading, so the characters of a page are the same characters whichever was asked.
#[tokio::test]
async fn a_page_of_letters_set_tight_is_analysed_as_the_characters_drawn() {
    each_page_is_read_as_the_characters_drawn("AnalyzeDocument").await;
}
