// SPDX-License-Identifier: CC0-1.0

//! Telling apart the pairs of characters one STROKE OF A LETTERFORM separates, off the
//! recogniser itself.
//!
//! A page drawn small and enlarged leaves one character and the same character with one stroke
//! more or less standing nearest one another: the bowl of a `6` that closes into an `8`, the arm
//! of an `F` that bows into a `P`, the shoulder of a `W` against the bowl of a `U`. Those are
//! exactly the strokes that separate one reference number, code or token from the next, so a
//! reading that loses them comes back structurally perfect and silently wrong.
//!
//! Each row draws one such pair side by side inside a word of characters no pair of the bank
//! holds nearest anything, so what the row asserts is the pair rather than its neighbours.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/letterform_pairs.rs`, which is the module it
//! is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use embedded_graphics::mono_font::{ascii, MonoFont};
use image::ImageFormat;

use crate::state::ocr::read_raster;
use crate::state::ocr::test_pages::{characters, enlarged_pixel_page, LARGER};

/// The pairs a page drawn small and enlarged leaves standing nearest one another: one character
/// and the same character with ONE STROKE more or less.
///
/// Source: the pairs the bank's own faces cut from one letterform and a stroke, over the
/// capitals and figures a token is set with — a bowl that closes (`6`/`8`, `D`/`B`), an arm
/// against a bowl (`F`/`P`), a leg (`P`/`R`), a shoulder against a bowl (`W`/`U`), a crossbar
/// against two diagonals (`H`/`M`), a bar against an arm (`Z`/`2`), a spine (`S`/`5`) and a
/// terminal that closes (`C`/`G`).
const PAIRS: &[&str] = &[
    "68", "DB", "FP", "PR", "WU", "HM", "Z2", "S5", "CG", "90", "9G", "8B", "6G", "4A", "7T",
    "6B", "9B", "3B", "5B", "6P", "9P",
];

/// Both characters of each pair, drawn side by side and enlarged, read as the two characters
/// drawn rather than as one of them twice.
fn each_pair_is_read_as_drawn(name: &str, font: &MonoFont<'static>) {
    for pair in PAIRS {
        let drawn = format!("AX{pair}XA");
        let case = format!("{pair:?} in {name}, enlarged {LARGER} times");
        let page = enlarged_pixel_page(&[drawn.as_str()], font);
        let read = read_raster(&page, ImageFormat::Png)
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        assert_eq!(
            characters(&read.text),
            drawn,
            "case {case}: the characters drawn must be the characters read, got {:?}",
            read.text
        );
    }
}

/// RULE: a pair one stroke apart, drawn in a pixel face and enlarged, reads as the characters
/// drawn — at the raster a page of small text is set at.
#[test]
fn each_pair_a_stroke_apart_is_read_as_drawn_at_a_small_raster() {
    each_pair_is_read_as_drawn("6x10", &ascii::FONT_6X10);
}

/// The same at the raster a document of ordinary size is set at.
#[test]
fn each_pair_a_stroke_apart_is_read_as_drawn_at_a_middling_raster() {
    each_pair_is_read_as_drawn("7x13", &ascii::FONT_7X13);
}
