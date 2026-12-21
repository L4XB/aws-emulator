// SPDX-License-Identifier: CC0-1.0

//! What the NARROWING of the comparison keeps: the characters worth the close look
//! ([`super::candidates`]).
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/narrowed_comparison.rs`, which is the
//! module it is declared as; it is reached through a `#[path]` override only because the
//! tooling that added it could create a file but not rename one. Rename it and drop the
//! override on the next touch of this module.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::*;
use crate::state::ocr::test_pages::pixel_raster;
use crate::state::ocr::Ink;

/// The lines the rule is asserted over: capitals a face cuts around a bowl, around two bowls,
/// around a diagonal and around a fork, and figures — so the marks measured are of every
/// letterform a page is set with.
const LINES: &[&str] = &["QUARTERLY", "MEADOW", "BRICK", "SIGNAL", "2024"];

/// The pixel faces the pages are set in: small, middling and large.
const FACES: &[(&str, &MonoFont<'static>)] = &[
    ("6x10", &ascii::FONT_6X10),
    ("6x13", &ascii::FONT_6X13),
    ("8x13", &ascii::FONT_8X13),
    ("10x20", &ascii::FONT_10X20),
];

/// RULE: the narrowing keeps every character that could be the answer — for each mark of a
/// page, the character whose faces agree with that mark MOST over the whole bank is among the
/// characters the narrowing kept.
///
/// Why it matters: the narrowing exists to keep the work per mark a small multiple of the
/// bank's size, and what it must not do is lose the reading. A step that ranks the characters
/// on a measure which is NOT the one the answer is scored by — their proportions, which a
/// page's own rendering moves — drops the character the page drew before a single cell of its
/// cut is compared, and no later step can recover it: the `Y` of a page whose fork the
/// enlargement rounded is then read as the `V` the narrowing kept in its place.
#[test]
fn the_narrowing_keeps_the_character_the_whole_bank_names() {
    for (name, face) in FACES {
        for drawn in LINES {
            let page = pixel_raster(&[drawn], face);
            let ink = Ink::within(&page, None);
            let bands = ink.text_lines().expect("a page of ink carries a line");
            for band in bands {
                let line = line_of(&band.glyphs, band.top, band.bottom);
                for (at, glyph) in band.glyphs.iter().enumerate() {
                    let case = format!("{drawn:?} in {name}, mark {at}");
                    let coverage = |x: isize, y: isize| ink.coverage(x, y);
                    let mark =
                        Mark::measure(&coverage, (glyph.x0, glyph.x1, glyph.y0, glyph.y1), line);
                    // The character the WHOLE bank puts first, measured exactly, with no floor
                    // and no narrowing: the answer the narrowing may not lose.
                    let best = bank()
                        .iter()
                        .map(|held| (agreed_against(&mark, held, 0.0, 0).0, held.ch))
                        .reduce(|held, found| if found.0 > held.0 { found } else { held })
                        .expect("the bank holds characters");
                    let kept = candidates(&mark);
                    assert!(
                        kept.iter().any(|candidate| candidate.ch == best.1),
                        "case {case}: the narrowing must keep {:?}, which the whole bank agrees \
                         with best ({:.3}); it kept {:?}",
                        best.1,
                        best.0,
                        kept.iter().map(|candidate| candidate.ch).collect::<Vec<char>>()
                    );
                }
            }
        }
    }
}
