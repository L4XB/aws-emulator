// SPDX-License-Identifier: CC0-1.0

//! Reading a page a renderer handed over as a PAGE: lines set LARGE in a proportional face on a
//! sheet sized for the page rather than for its text.
//!
//! The rule under test is the module's own: the characters reported are the characters drawn.
//! What such a page asks of the reading, which a page drawn small and enlarged does not, is that
//! the one stroke a letterform carries beside another's — the tail of a `Q` below the ring of an
//! `O`, the bar that closes the `C` of a `G` — decides which character the ink is, even where
//! the page was set in a face the bank holds no cut of and every cut it does hold meets the rest
//! of the two letterforms about as closely.
//!
//! The rows differ along what the rule generalises over: the proportional face the page is set
//! in (the one the bank holds cuts of, and another it holds none of) and the size its text is
//! set at, from the size a heading is set at to the size a poster is.
//!
//! TODO: this file belongs at `src/state/ocr/large_pages.rs`, which is the module it is declared
//! as; it is reached through a `#[path]` override only because the tooling that added it could
//! create a file but not rename one. Rename it and drop the override on the next touch of this
//! module.

use super::test_pages::characters;
use super::*;

/// The sheet those pages are drawn on: sized for a PAGE rather than for the text it carries,
/// which is how a caller's own renderer hands one over.
const SHEET: (u32, u32) = (900, 400);

/// Where the text stands on it.
const MARGIN: usize = 20;

/// The lines the rule is asserted over: words set with the letterforms one stroke tells apart —
/// the `Q` of a ring and a tail, the `G` of an arc and a bar, the `R` of a bowl and a leg.
const LINES: &[&str] = &["QUARTERLY", "LEDGER"];

/// Draw `lines` with the proportional outline face `face` at `size` pixels on [`SHEET`], as a
/// PNG.
fn page(lines: &[&str], face: &[u8], size: f32) -> Vec<u8> {
    let ground = 255u8;
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let metrics = font
        .horizontal_line_metrics(size)
        .expect("the face sets its lines");
    let (width, height) = SHEET;
    let mut drawn = image::GrayImage::from_pixel(width, height, image::Luma([ground]));
    for (row, line) in lines.iter().enumerate() {
        let baseline =
            MARGIN + row * (metrics.new_line_size.ceil() as usize) + metrics.ascent as usize;
        let mut pen = MARGIN as f32;
        for ch in line.chars() {
            let (glyph, bitmap) = font.rasterize(ch, size);
            for y in 0..glyph.height {
                for x in 0..glyph.width {
                    let coverage = bitmap[y * glyph.width + x];
                    if coverage == 0 {
                        continue;
                    }
                    // `ymin` is how far the foot of the glyph's ink box stands above the
                    // baseline, so its top row is that much more than its height above it.
                    let at_x = pen as isize + glyph.xmin as isize + x as isize;
                    let above = glyph.height as isize + glyph.ymin as isize;
                    let at_y = baseline as isize - above + y as isize;
                    if at_x < 0 || at_y < 0 || at_x >= width as isize || at_y >= height as isize {
                        continue;
                    }
                    let (at_x, at_y) = (at_x as u32, at_y as u32);
                    let held = drawn.get_pixel(at_x, at_y).0[0];
                    drawn.put_pixel(
                        at_x,
                        at_y,
                        image::Luma([held.min(ground.saturating_sub(coverage))]),
                    );
                }
            }
            pen += font.metrics(ch, size).advance_width;
        }
    }
    let mut out = Cursor::new(Vec::new());
    drawn
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// RULE: a page set large on a sheet of its own reads as the characters it was drawn with, in
/// either proportional face and at every size a heading is set at.
#[test]
fn a_page_set_large_on_a_sheet_reads_as_the_characters_drawn() {
    let mut wrong: Vec<String> = Vec::new();
    for (name, face) in [
        ("the reference face", ttf_noto_sans::REGULAR),
        ("another sans-serif", dejavu::sans::regular()),
    ] {
        for size in [32.0f32, 48.0, 56.0, 64.0, 72.0] {
            let read = match read_raster(&page(LINES, face, size), ImageFormat::Png) {
                Ok(read) => read
                    .text
                    .lines()
                    .map(characters)
                    .collect::<Vec<String>>()
                    .join("/"),
                Err(error) => format!("<{error:?}>"),
            };
            if read != LINES.join("/") {
                wrong.push(format!("{name} at {size} pixels: {read}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "every page must read as the lines it was drawn with, these did not: {wrong:#?}"
    );
}
