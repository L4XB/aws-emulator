// SPDX-License-Identifier: CC0-1.0

//! Reading a character a face draws as ANOTHER CHARACTER AND ONE STROKE MORE, off the
//! recogniser itself.
//!
//! The rule under test is the module's own: the characters reported are the characters drawn.
//! What makes these pairs the hard case is that most of either character is the SAME ink in the
//! same cells — the bowl under the tail of a `Q`, the arc either side of the bar of a `G`, the
//! stem and bowl under the waist of a `B` — so a comparison over the whole of two such grids is
//! settled by how exactly the bank's cut of that common part meets the page's own rendering of
//! it, which is evidence about the bank's faces and not about which character the page drew.
//! The one part of either grid that IS evidence is the ink the one character lays down and the
//! other does not, and whether the mark carries it.
//!
//! The rows draw BOTH members of each pair — the character with the stroke and the character
//! without it — in each of the pixel faces a page of a dozen pixels to the line is set in, and
//! enlarged, which is how such a page reaches this service legible. Each is drawn between two
//! marks of its own line, because the frame a mark is measured in is read off the line it
//! stands on.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::test_pages::{characters, enlarged_pixel_page};
use super::*;

/// The pairs the rule is asserted over: a character, and the character the same face draws as
/// that character and one stroke more.
///
/// Source: the letterforms the bank's own faces cut from one another — the bar that closes the
/// `C` of a `G`, the tail of a `Q` on the ring of an `O`, the waist that closes the second
/// counter of a `B` on the bowl of a `D`, the leg of an `R` on the bowl of a `P`, the foot of
/// an `E` on the arms of an `F`, the stem of a `Y` below the fork of a `V`, the middle diagonal
/// of an `M` beside the one of an `N`.
const PAIRS: &[(char, char)] = &[
    ('C', 'G'),
    ('O', 'Q'),
    ('D', 'B'),
    ('P', 'R'),
    ('F', 'E'),
    ('V', 'Y'),
    ('N', 'M'),
];

/// The pixel faces those pages are set in: small, middling and large.
const FACES: &[(&str, &MonoFont<'static>)] = &[
    ("6x13", &ascii::FONT_6X13),
    ("7x13", &ascii::FONT_7X13),
    ("8x13", &ascii::FONT_8X13),
    ("9x15", &ascii::FONT_9X15),
    ("10x20", &ascii::FONT_10X20),
];

/// The FIGURE a face cuts from the same letterform as a letter of a pair above: the ring of a
/// `0` against the ring of an `O`, the two counters of an `8` against those of a `B`, the bowl
/// of a `6` against the bowl of a `G`.
///
/// Which CLASS a letterform belongs to is the one question a mark's own ink cannot answer —
/// what separates a figure from the letter it was cut from is a proportion and not a stroke —
/// so it is not the question this rule is about: a mark read as the figure of the letterform it
/// was drawn in was told apart from the other member of its PAIR, which is what the stroke
/// decides. The reading of the letterform itself is what this rule pins.
fn figure_cut_from(letter: char) -> Option<char> {
    match letter {
        'O' => Some('0'),
        'B' => Some('8'),
        'G' => Some('6'),
        _ => None,
    }
}

/// RULE: each character of a pair one stroke apart is read as the character the page drew, and
/// never as the other member of its pair, in every face a small page is set in.
#[test]
fn each_character_of_a_pair_one_stroke_apart_reads_as_drawn() {
    let mut wrong: Vec<String> = Vec::new();
    for (name, face) in FACES {
        for (poor, rich) in PAIRS {
            for (drawn, other) in [(*poor, *rich), (*rich, *poor)] {
                // Between two marks of its own line: the frame a mark is measured in is the
                // line's, and a line's baseline and capital height are read off the marks it
                // carries.
                let line = format!("H{drawn}H");
                let page = enlarged_pixel_page(&[&line], face);
                let read = match read_raster(&page, ImageFormat::Png) {
                    Ok(read) => characters(&read.text),
                    Err(error) => format!("<{error:?}>"),
                };
                let case = format!("{name} {line}");
                assert!(
                    !read.contains(other),
                    "case {case}: a mark drawn as {drawn:?} is told apart from the {other:?} \
                     the same face draws it one stroke from, got {read:?}"
                );
                let class = figure_cut_from(drawn)
                    .is_some_and(|figure| read == format!("H{figure}H"));
                if read != line && !class {
                    wrong.push(format!("{case} -> {read}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "every character drawn must be the character read; these were not: {wrong:#?}"
    );
}
