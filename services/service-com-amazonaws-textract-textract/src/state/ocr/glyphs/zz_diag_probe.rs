// SPDX-License-Identifier: CC0-1.0

//! What the ink two characters are DRAWN APART by says about a mark: the measure a reading the
//! blurred grids left tied is settled on ([`super::carried_apart`]).
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/the_stroke_they_are_drawn_apart_by.rs`,
//! which is the module it is declared as; it is reached through a `#[path]` override only
//! because the tooling that added it could create a file but not rename one. Rename it and drop
//! the override on the next touch of this module.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::*;
use crate::state::ocr::test_pages::pixel_raster;
use crate::state::ocr::Ink;

/// The pairs the measure is asserted over: a character, and the character the same face draws
/// as that character AND ONE STROKE MORE — the bar that closes the `C` of a `G`, the tail of a
/// `Q` on the ring of an `O`, the waist of a `B` on the bowl of a `D`, the leg of an `R` on the
/// bowl of a `P`, the foot of an `E` on the arms of an `F`, the stem of a `Y` below the fork of
/// a `V`, the middle diagonal of an `M` beside the one of an `N`.
const PAIRS: &[(char, char)] = &[
    ('C', 'G'),
    ('O', 'Q'),
    ('O', 'D'),
    ('D', 'B'),
    ('P', 'R'),
    ('F', 'E'),
    ('V', 'Y'),
    ('N', 'M'),
];

/// The pixel faces the pages are set in.
const FACES: &[(&str, &MonoFont<'static>)] = &[
    ("6x10", &ascii::FONT_6X10),
    ("6x13", &ascii::FONT_6X13),
    ("7x13", &ascii::FONT_7X13),
    ("8x13", &ascii::FONT_8X13),
    ("9x15", &ascii::FONT_9X15),
    ("10x20", &ascii::FONT_10X20),
];

/// How much of the ink `rich` draws and `poor` does not a mark drawn as `drawn` carries, as
/// [`carried_apart`] measures it off a page set in `face` and enlarged.
fn carried_share(face: &MonoFont<'static>, drawn: char, poor: char, rich: char) -> Option<f32> {
    // Between two marks of its own line: the frame a mark is measured in is read off the line it
    // stands on.
    let line = format!("H{drawn}H");
    let page = pixel_raster(&[&line], face);
    let ink = Ink::within(&page, None);
    let band = ink
        .text_lines()
        .expect("a page of ink carries a line")
        .into_iter()
        .next()
        .expect("one line of ink");
    let measured_line = line_of(&band.glyphs, band.top, band.bottom);
    let glyph = band.glyphs.get(1)?;
    let coverage = |x: isize, y: isize| ink.coverage(x, y);
    let mark = Mark::measure(
        &coverage,
        (glyph.x0, glyph.x1, glyph.y0, glyph.y1),
        measured_line,
    );
    let candidate = |ch: char| -> Option<Candidate> {
        let (held, glyph) = bank().iter().enumerate().find(|(_, held)| held.ch == ch)?;
        let (score, face) = agreed_against(&mark, glyph, 0.0, 0);
        Some(Candidate {
            ch,
            held,
            score,
            face,
            only_class: false,
        })
    };
    let (one, other) = (candidate(rich)?, candidate(poor)?);
    carried_apart(&mark, &one, &other).and_then(|(ours, _)| ours)
}

/// RULE: the share of a stroke a mark CARRIES is evidence about which of the two characters it
/// is — a mark drawn as the character WITH the stroke carries more of that stroke than a mark
/// drawn as the character without it, in every face and at every size.
///
/// What it is about: most of either character is the same ink in the same cells, and that
/// shared ink lies a cell or less from where the stroke stands, so a measure taken over the
/// mark's WHOLE ink reports the shared strokes as the stroke and tells the two characters apart
/// the wrong way round — a `D` as the `B` whose waist its own stem and bowl stand under, an `O`
/// as the `Q` whose tail its own bowl stands under.
#[test]
fn the_stroke_two_characters_are_drawn_apart_by_separates_them() {
    for (name, face) in FACES {
        for (poor, rich) in PAIRS {
            let case = format!("{poor}/{rich} in {name}");
            let with = carried_share(face, *rich, *poor, *rich)
                .unwrap_or_else(|| panic!("case {case}: the two are drawn apart by ink enough to \
                                           measure"));
            let without = carried_share(face, *poor, *poor, *rich).unwrap_or(0.0);
            assert!(
                with > without,
                "case {case}: the mark drawn as {rich:?} must carry more of the stroke than the \
                 mark drawn as {poor:?}, got {with} against {without}"
            );
        }
    }
}
