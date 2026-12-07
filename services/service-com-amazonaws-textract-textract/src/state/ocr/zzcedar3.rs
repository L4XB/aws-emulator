// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`super::one_stroke_letterforms`] over a page submitted AS IT WAS DRAWN.
//!
//! A caller enlarges a small page to make it legible, and a caller also submits one as the
//! renderer left it: a sheet several times wider than the words on it, with a line of text drawn
//! at the size a screen sets one. Nothing then spreads the stroke that tells two letterforms
//! apart over the cells beside it, but there is also no more of that stroke than the few pixels
//! the rasteriser gave it, and most of the sheet carries no ink at all.
//!
//! The rows are the sizes such a page is set at, in a face the recogniser holds cuts of and one
//! it holds none of.

use super::*;

/// The sheet the rows below are drawn on: wide and shallow, with the line of text set at its
/// top left, which is what a renderer hands back for one line of text.
const SHEET: (u32, u32) = (420, 60);

/// Where that line's first glyph stands on the sheet.
const AT: (i32, i32) = (10, 10);

/// The words the rule is asserted over: set with the letters of one-stroke pairs and nothing
/// else.
const WORDS: &[&str] = &["CEDAR", "PROPER"];

/// Draw `line` on [`SHEET`] with the proportional outline face `face` at `size` pixels, as a
/// PNG, and submit it at the size it was drawn.
fn page(line: &str, face: &[u8], size: f32) -> Vec<u8> {
    let ground = 255u8;
    let (width, height) = SHEET;
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let metrics = font
        .horizontal_line_metrics(size)
        .expect("the face sets its lines");
    let mut drawn = image::GrayImage::from_pixel(width, height, image::Luma([ground]));
    let baseline = AT.1 + metrics.ascent.ceil() as i32;
    let mut pen = AT.0 as f32;
    for ch in line.chars() {
        let (glyph, bitmap) = font.rasterize(ch, size);
        for y in 0..glyph.height {
            for x in 0..glyph.width {
                let coverage = bitmap[y * glyph.width + x];
                if coverage == 0 {
                    continue;
                }
                // `ymin` is how far the foot of the glyph's ink box stands above the baseline,
                // so its top row is that much more than its height above it.
                let at_x = pen as i32 + glyph.xmin + x as i32;
                let above = glyph.height as i32 + glyph.ymin;
                let at_y = baseline - above + y as i32;
                if at_x < 0 || at_y < 0 || at_x >= width as i32 || at_y >= height as i32 {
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
    let mut out = Cursor::new(Vec::new());
    drawn
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// The characters of `text`, with the whitespace left out.
fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// RULE: a word of one-stroke letterforms drawn on a wide sheet at the size a screen sets one
/// reads as the characters it was drawn with, in either family of face.
#[test]
fn a_word_of_one_stroke_letterforms_of_a_small_page_reads_as_drawn() {
    let faces: [(&str, &[u8], f32); 2] = [
        ("the reference face", ttf_noto_sans::REGULAR, 16.0),
        ("another sans-serif", dejavu::sans::regular(), 16.0),
    ];
    for (name, face, size) in faces {
        for word in WORDS {
            let case = format!("{word:?} in {name} at {size} pixels on a {SHEET:?} sheet");
            let read = read_raster(&page(word, face, size), ImageFormat::Png)
                .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
            assert_eq!(
                characters(&read.text),
                *word,
                "case {case}: the characters drawn must be the characters read, got {:?}",
                read.text
            );
        }
    }
}
