// SPDX-License-Identifier: CC0-1.0

//! Reading a word set in ONE-STROKE LETTERFORMS off the recogniser itself.
//!
//! The pairs a reading gets wrong at the sizes a document is set at are the pairs a face cuts
//! from one letterform and one stroke more: the leg of an `R` against the bowl of a `P`, the
//! foot of an `E` against the arm of an `F`, the bar of a `G` against the opening of a `C`, the
//! stroke that closes the counter of an `8` against the one of a `6`. Most of either character
//! is the same ink in the same cells, so a comparison over the whole of two such grids is
//! settled by how exactly the bank's cut of that COMMON part meets the page's own rendering of
//! it — evidence about the bank's faces, not about which character the page drew — and the
//! reading comes back as the character with the stroke the page did draw missing, or with one
//! it never drew.
//!
//! The rule under test is the module's own: the characters reported are the characters drawn.
//! The rows draw words made of exactly those pairs, in the two proportional faces a document is
//! set in — one the bank holds cuts of and one it holds none of — at the sizes a small page is
//! set at, and enlarged to be legible, which is how such a page reaches this service.

use super::*;

/// How many times larger the pages below are made: enough that a page drawn a dozen pixels to
/// the line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 6;

/// The words the rule is asserted over: each is set with the letters of one-stroke pairs and
/// nothing else, so every mark of it is one of the readings this suite is about.
const WORDS: &[&str] = &["CEDAR", "PROPER", "FEEDER", "CARGO"];

/// Draw one line with the proportional outline face `face` at `size` pixels and enlarge the
/// page [`LARGER`] times, as a PNG.
///
/// The enlargement is the `image` crate's Lanczos resampling, which is what an image editor, a
/// viewer or a browser enlarges a page with: every stroke of the result is a ramp several
/// pixels wide, and the thinnest of them — the leg of an `R`, the foot of an `E` — lose part of
/// themselves to the floor that tells ink from ground.
fn page(line: &str, face: &[u8], size: f32) -> Vec<u8> {
    let ground = 255u8;
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let metrics = font
        .horizontal_line_metrics(size)
        .expect("the face sets its lines");
    let margin = (size * 1.5).ceil() as usize;
    let width = margin * 2
        + line
            .chars()
            .map(|ch| font.metrics(ch, size).advance_width.ceil() as usize)
            .sum::<usize>();
    let height = margin * 2 + metrics.new_line_size.ceil() as usize;
    let mut drawn =
        image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([ground]));
    let baseline = margin + metrics.ascent.ceil() as usize;
    let mut pen = margin as f32;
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
    let enlarged = image::imageops::resize(
        &drawn,
        width as u32 * LARGER,
        height as u32 * LARGER,
        image::imageops::FilterType::Lanczos3,
    );
    let mut out = Cursor::new(Vec::new());
    enlarged
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// The characters of `text`, with the whitespace left out: where a line is broken into words is
/// the separation rule's, not this one's.
fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// Read every word of [`WORDS`] set in `face` at each of `sizes` and assert the characters
/// reported are the characters drawn.
fn every_word_reads_as_drawn(name: &str, face: &'static [u8], sizes: &[f32]) {
    for size in sizes {
        for word in WORDS {
            let case = format!("{word:?} in {name} at {size} pixels, enlarged {LARGER} times");
            let read = read_raster(&page(word, face, *size), ImageFormat::Png)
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

/// RULE: a word of one-stroke letterforms set in the reference face reads as the characters it
/// was drawn with, at each of the sizes a small page is set at.
#[test]
fn a_word_of_one_stroke_letterforms_reads_as_drawn() {
    every_word_reads_as_drawn("the reference face", ttf_noto_sans::REGULAR, &[10.0, 12.0]);
}

/// The same for a face the recogniser holds NO template of, which is what a document rendered
/// by any other renderer is set in.
#[test]
fn a_word_of_one_stroke_letterforms_of_another_face_reads_as_drawn() {
    every_word_reads_as_drawn("another sans-serif", dejavu::sans::regular(), &[11.0, 14.0]);
}
