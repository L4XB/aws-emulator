// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose own rendering RAN TWO STROKES TOGETHER, end to end through
//! [`super::read_raster`].
//!
//! The rule under test, over a table of pages rather than one recorded page: what a mark's ink
//! is made of is evidence about which character the page drew, and a page's own rendering puts
//! marks of its own into that ink — at the size a document is drawn at, or once it has been
//! resampled to be legible, two strokes a pixel apart MERGE. Two strokes that merge CLOSE the
//! ground between them: the tail of a figure that reaches back under its own bowl, the arm of a
//! letter that meets its stem. That ground is not a counter of the character, so the character
//! read is still the one the ink is shaped like and not the one drawn around a counter more — a
//! `9` whose tail the rendering joined to its bowl is a `9`, not an `8`.
//!
//! The rows differ along what the rule generalises over: the face the page is set in, how far
//! the page was enlarged to be legible, the figures it draws — ones whose tail or spine stands
//! away from their own bowl, which is where such a join lands — and how much ink the rendering
//! left where it joined them: none, and the halo a resampling leaves between two strokes. A
//! join carrying a STROKE's own ink is no case of this rule: there the ground really is enclosed
//! by ink the page drew as a stroke, and which counters those are is
//! [`super::glyphs::counted_ink`]'s own assertion.
//!
//! TODO: this file belongs at `src/state/ocr/merged_strokes.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::test_pages::{characters, pixel_raster};
use super::*;

/// How much ink the page's own rendering left where it ran two strokes together, as the share of
/// a solid stroke a pixel carries: nothing, and the halo a resampling leaves between two
/// strokes. The halo carries ink the floor that tells ink from ground clears
/// ([`super::INK_FLOOR`]), so it really does enclose the ground beside it.
const JOINED: [(&str, Option<f32>); 2] = [
    ("nothing joined", None),
    ("the halo a resampling leaves", Some(0.45)),
];

/// The figures the rule is asserted over: the ones a face draws with a stroke that stands away
/// from their own bowl — the tail of a `9`, the spine of a `5`, the flag of a `7` — which is
/// where a rendering that merges two strokes closes ground that is no counter of theirs.
const FIGURES: [&str; 3] = ["99887", "9087", "6859"];

/// Join the strokes of every mark of `page` across the ground at its lower left — where a
/// figure's tail stands away from its own bowl — with ink of `strength`, as a resampling that
/// ran the two together would leave it.
fn join_strokes(page: &mut GrayImage, strength: f32) {
    let ink = Ink::within(page, None);
    let bands = ink.text_lines().expect("a page of ink carries a line of it");
    let level = (255.0 * (1.0 - strength)) as u8;
    for band in bands {
        for glyph in band.glyphs {
            let (wide, high) = (glyph.x1 + 1 - glyph.x0, glyph.y1 + 1 - glyph.y0);
            let across = glyph.x0 + wide / 6;
            for down in (glyph.y0 + high / 2)..(glyph.y0 + high * 7 / 8) {
                for at in across..(across + (wide / 8).max(1)) {
                    if at < page.width() as usize && down < page.height() as usize {
                        page.put_pixel(at as u32, down as u32, image::Luma([level]));
                    }
                }
            }
        }
    }
}

/// The figures of a page read as the figures drawn, whatever the page's own rendering ran
/// together where a figure's stroke stands away from its bowl.
#[test]
fn a_figure_whose_strokes_the_rendering_joined_reads_as_that_figure() {
    let faces: [(&str, &MonoFont<'static>); 2] =
        [("6x10", &ascii::FONT_6X10), ("7x13", &ascii::FONT_7X13)];
    for (name, face) in faces {
        // How much further the page is enlarged past the enlargement [`pixel_raster`] gives it:
        // a page a caller resampled once to be legible, and one resampled again past that,
        // which is what rounds every stroke of it into the ones beside it.
        for again in [1u32, 2] {
            for (joined, strength) in JOINED {
                for drawn in FIGURES {
                    let case = format!(
                        "{drawn:?} set in {name}, enlarged {again} times again, with {joined} \
                         where its strokes stand apart"
                    );
                    let page = pixel_raster(&[drawn], face);
                    let mut page = if again == 1 {
                        page
                    } else {
                        image::imageops::resize(
                            &page,
                            page.width() * again,
                            page.height() * again,
                            image::imageops::FilterType::Lanczos3,
                        )
                    };
                    if let Some(strength) = strength {
                        join_strokes(&mut page, strength);
                    }
                    let mut bytes = Cursor::new(Vec::new());
                    page.write_to(&mut bytes, ImageFormat::Png)
                        .expect("a grey page encodes as a PNG");
                    let read = read_raster(&bytes.into_inner(), ImageFormat::Png)
                        .unwrap_or_else(|error| {
                            panic!("case {case}: the page must be read, got {error:?}")
                        });
                    assert_eq!(
                        characters(&read.text),
                        drawn,
                        "case {case}: the figures read are the figures drawn, got {:?}",
                        read.text
                    );
                }
            }
        }
    }
}
