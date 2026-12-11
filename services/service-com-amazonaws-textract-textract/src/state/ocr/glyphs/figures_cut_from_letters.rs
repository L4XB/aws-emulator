// SPDX-License-Identifier: CC0-1.0

//! Which of a FIGURE and a LETTER a mark is, where the ink alone cannot say.
//!
//! A face cuts some of its figures from the same letterform as one of its letters — the ring of
//! its `0` and of its `O`, the spine of its `5` and of its `S`, the bowl of its `6` and of its
//! `G`, the two counters of its `8` and of its `B` — and sets the two in different WIDTHS. Such
//! a pair is the one thing the ink of a single mark cannot separate: the two are the same
//! strokes in the same places, so the grids, the shape counts and the ink as drawn all meet them
//! alike, and what is left to measure is the proportion. That is why a mark whose ink agrees with
//! both is settled by the mark's own width against the face's two cuts ([`super::set_apart`]).
//!
//! What must NOT be settled that way is a figure and a letter of two DIFFERENT letterforms — a
//! `7` beside a `T`, an `8` beside an `A`, a `7` beside a `J`. Those two are told apart by the
//! whole of either grid, which is the measure the reading is taken from; handing them to the
//! width instead names a character the ink put behind, and the width of ONE face's cut is a
//! coarse thing to name a character on — a page is set in its own face, not in the bank's.
//!
//! The rows differ along what the rule generalises over: both ways round (a pair cut from one
//! letterform, and a figure beside a letter of another), every face of the bank that draws the
//! pair, and — for the pages — the face and the size the page is set at.

use super::*;

/// The figure and letter pairs a face cuts from ONE letterform, as [`CUT_FROM_ONE_LETTERFORM`]
/// holds them.
const ONE_LETTERFORM: &[(char, char)] = CUT_FROM_ONE_LETTERFORM;

/// Figure and letter pairs of TWO letterforms: a figure beside a letter whose strokes are not
/// the figure's — the bar and diagonal of a `7` against the bar and stem of a `T`, the two
/// counters of an `8` against the apex of an `A`, the hook of a `7` against the hook of a `J`,
/// the bowl of a `6` against the bars of an `E`.
///
/// Source: the bank's own cuts — each of these pairs lays its ink in different cells of the
/// frame in every face of it, which is what the grids measure and this does not.
const TWO_LETTERFORMS: &[(char, char)] = &[
    ('7', 'T'),
    ('7', 'J'),
    ('8', 'A'),
    ('4', 'A'),
    ('6', 'E'),
    ('3', 'E'),
    ('9', 'P'),
    ('2', 'S'),
];

/// The cut of `ch` in `face`, where that face draws it.
fn cut_of(ch: char, face: usize) -> Option<&'static Mark> {
    bank()
        .iter()
        .find(|glyph| glyph.ch == ch)?
        .faces
        .iter()
        .find(|cut| cut.face == face)
        .map(|cut| &cut.ink)
}

/// Every face of the bank that draws both characters of `pair`.
fn faces_drawing(pair: (char, char)) -> Vec<usize> {
    bank()
        .iter()
        .find(|glyph| glyph.ch == pair.0)
        .map(|glyph| {
            glyph
                .faces
                .iter()
                .map(|cut| cut.face)
                .filter(|face| cut_of(pair.1, *face).is_some())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a figure and the letter it is cut from are one letterform at two proportions, and a
/// figure and a letter of another letterform are not — so only the first kind is a pair the
/// mark's own width settles.
#[test]
fn only_a_figure_and_the_letter_it_is_cut_from_are_one_letterform() {
    for (figure, letter) in ONE_LETTERFORM {
        assert!(
            cut_from(*figure, *letter) && cut_from(*letter, *figure),
            "case {figure:?}/{letter:?}: a figure and the letter it is cut from are one \
             letterform, whichever way round they are asked about"
        );
    }
    for (figure, letter) in TWO_LETTERFORMS {
        assert!(
            !cut_from(*figure, *letter) && !cut_from(*letter, *figure),
            "case {figure:?}/{letter:?}: a figure and a letter of ANOTHER letterform are two \
             letterforms, so the ink tells them apart and the width has nothing to say"
        );
    }
    // A character is the same letterform as itself, and no bare stem is a pair at all: which of
    // the stems a bar is, is what the face that drew it says and the word it stands in settles.
    for ch in ['0', 'O', '8', 'B', '7', 'T'] {
        assert!(
            cut_from(ch, ch),
            "case {ch:?}: a character is its own letterform"
        );
    }
    for stem in STEMS {
        assert!(
            !cut_from(*stem, *stem) && !cut_from(*stem, '0'),
            "case {stem:?}: a bare stem is no part of a figure-and-letter pair"
        );
    }
}

/// RULE: where a face sets the two cuts of such a pair APART, the mark's own width names the
/// one it stands nearer; where the face sets them alike, the width says nothing.
///
/// Asserted with the bank's OWN cuts standing in for a mark, which is the one case where what
/// the answer must be is known without measuring any ink: the cut of a character, measured as a
/// mark, carries that character's own width exactly.
#[test]
fn the_width_names_the_cut_of_the_pair_the_mark_stands_nearer() {
    let mut measured = 0usize;
    for (figure, letter) in ONE_LETTERFORM {
        for face in faces_drawing((*figure, *letter)) {
            let (Some(figure_cut), Some(letter_cut)) =
                (cut_of(*figure, face), cut_of(*letter, face))
            else {
                continue;
            };
            let apart = (figure_cut.width - letter_cut.width).abs();
            for (ch, cut) in [(*figure, figure_cut), (*letter, letter_cut)] {
                let case = format!(
                    "the cut of {ch:?} in face {face} against {figure:?}/{letter:?}, set \
                     {apart:.3} capitals apart"
                );
                let named = set_apart(cut, *figure, *letter, Some(face));
                if apart > WIDTHS_ALIKE {
                    measured += 1;
                    assert_eq!(
                        named,
                        Some(ch),
                        "case {case}: the face sets the two apart, so the width names the \
                         character whose cut this is"
                    );
                } else {
                    assert_eq!(
                        named, None,
                        "case {case}: the face sets the two alike, so the width says nothing"
                    );
                }
            }
        }
    }
    assert!(
        measured > 0,
        "the bank must hold faces that set a figure and the letter it is cut from apart, or \
         there is nothing for the width to measure"
    );
}

/// RULE, end to end through the recogniser: on a page that draws a figure beside a letter,
/// NEITHER of the two is read as the other — the pair cut from one letterform because the
/// mark's own width names the cut it stands nearer, and the pair of two letterforms because the
/// grids tell those apart and the width may not override them.
///
/// The pages are set SMALL and enlarged, which is where it bites: at a dozen pixels to the line
/// the two agree closely enough on every measure for the pair to come down to whatever is asked
/// last. What each mark is read as OTHERWISE is the recogniser's own business — a page set that
/// small loses strokes the page drew, which [`super::super::upscaled`] asserts over — so what is
/// pinned here is the pair.
#[test]
fn neither_a_figure_nor_the_letter_beside_it_is_read_as_the_other() {
    // The pairs set five to a row, each character apart from the next, so that what is asserted
    // is the NAMING of one mark rather than where a run of ink is cut — and so that every row
    // carries a line's worth of marks for its own baseline and capital height to be read off.
    let pairs: Vec<(char, char)> = TWO_LETTERFORMS
        .iter()
        .chain(ONE_LETTERFORM)
        .copied()
        .collect();
    for size in [10.0f32, 12.0, 14.0] {
        for start in (0..pairs.len()).step_by(5) {
            // Five pairs to a row, taken cyclically, so that every row carries the same ten
            // marks' worth of ink: a line of a mark or two is no line for a baseline and a
            // capital height to be read off.
            let group: Vec<(char, char)> =
                (0..5).map(|at| pairs[(start + at) % pairs.len()]).collect();
            let group = group.as_slice();
            let drawn: String = group
                .iter()
                .map(|(figure, letter)| format!("{figure} {letter}"))
                .collect::<Vec<_>>()
                .join(" ");
            let case = format!("{drawn:?} set at {size} pixels and enlarged");
            let page = crate::state::ocr::test_pages::enlarged_outline_sheet(
                &[&drawn],
                ttf_noto_sans::REGULAR,
                size,
                (420, 20),
                6,
                image::imageops::FilterType::CatmullRom,
            );
            let read = crate::state::ocr::read_raster(&page, image::ImageFormat::Png)
                .unwrap_or_else(|error| panic!("case {case}: the page must be read, {error:?}"));
            let characters: Vec<char> =
                read.text.chars().filter(|ch| !ch.is_whitespace()).collect();
            let want: Vec<char> = drawn.chars().filter(|ch| !ch.is_whitespace()).collect();
            assert_eq!(
                characters.len(),
                want.len(),
                "case {case}: a page of {} marks is read as that many characters, got {:?}",
                want.len(),
                read.text
            );
            for (at, (drawn_char, read_char)) in want.iter().zip(characters.iter()).enumerate() {
                let partner = group
                    .iter()
                    .flat_map(|(figure, letter)| {
                        [(*figure, *letter), (*letter, *figure)].into_iter()
                    })
                    .find(|(ch, _)| ch == drawn_char)
                    .map(|(_, partner)| partner);
                assert_ne!(
                    Some(*read_char),
                    partner,
                    "case {case}: mark {at} was drawn {drawn_char:?} and must not be read as \
                     the {partner:?} it stands beside, got {:?}",
                    read.text
                );
            }
        }
    }
}
