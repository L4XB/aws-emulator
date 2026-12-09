// SPDX-License-Identifier: CC0-1.0

//! Reading a page a CALLER's own renderer drew: a line of text set small on a WIDE SHEET in a
//! face the recogniser holds no template of, enlarged before it was submitted.
//!
//! This is the page a client renders in-process and hands over as `Document.Bytes`: a sheet
//! sized for the page rather than for the text, a label and a TOKEN of capitals and figures set
//! on it, and the whole sheet resampled several times larger so that text drawn for a screen is
//! legible as a document. Most of such a sheet is ground, the text stands in one corner of it,
//! and every stroke of that text is a ramp pixels wide by the time it arrives.
//!
//! The face is DejaVu Sans, which no family of the bank is a cut of ([`super::glyphs`] holds an
//! 8x8 bitmap font, a pre-rasterised sans-serif, the X11 fixed faces and Noto Sans), beside Noto
//! Sans itself: a reading that held its own templates for the page's own face would read the
//! difference between two grotesques as a difference of character, so the rule has to hold for
//! both. The tokens are the blocks of the alphabet taken in turn, so every character of it is
//! drawn by some row.
//!
//! TODO: this file belongs at `src/state/ocr/enlarged_wide_sheets.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use super::test_pages::{characters, enlarged_outline_sheet, token, BLOCKS, LARGER};
use super::*;

/// How wide the sheet is and how far apart it sets its lines, in pixels before it is enlarged: a
/// sheet sized for a page rather than for the text it carries, so most of it is ground.
const SHEET: (usize, usize) = (420, 40);

/// The size, in pixels, the text is set at on that sheet.
const SIZE: f32 = 28.0;

/// Every character of the alphabet, drawn in `face` on such a sheet, read as the character drawn.
fn each_token_is_read_as_drawn(name: &str, face: &[u8], filter: image::imageops::FilterType) {
    for from in BLOCKS {
        let token = token(from);
        let label = format!("SIM2REAL     {token}");
        let lines = [label.as_str(), "TEXTRACT     CHECK"];
        let case = format!("{token:?} in {name}, enlarged {LARGER} times with {filter:?}");
        let page = enlarged_outline_sheet(&lines, face, SIZE, SHEET, LARGER, filter);
        let read = read_raster(&page, ImageFormat::Png)
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        assert_eq!(
            characters(&read.text),
            characters(&lines.join("")),
            "case {case}: the characters drawn must be the characters read, got {:?}",
            read.text
        );
    }
}

/// RULE: a line set small on a wide sheet in a face the bank holds no cut of, enlarged before it
/// was submitted, reads as the characters it was drawn with.
#[test]
fn a_wide_sheet_of_another_face_is_read_as_the_characters_drawn() {
    each_token_is_read_as_drawn(
        "DejaVu Sans",
        dejavu::sans::regular(),
        image::imageops::FilterType::Lanczos3,
    );
}

/// The same sheet set in the bank's own grotesque and enlarged by a Catmull-Rom filter, which
/// leaves the strokes a ramp of its own width.
#[test]
fn a_wide_sheet_enlarged_by_another_filter_is_read_as_the_characters_drawn() {
    each_token_is_read_as_drawn(
        "Noto Sans",
        ttf_noto_sans::REGULAR,
        image::imageops::FilterType::CatmullRom,
    );
}
