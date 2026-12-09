// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`super::one_stroke_letterforms`] over a page set in a PIXEL FACE.
//!
//! A page drawn a dozen pixels to the line sets every stroke of every letter one pixel wide, so
//! the stroke that tells one letterform from the next — the leg of an `R`, the foot of an `E` —
//! is a pixel of the page and a fraction of a cell of the frame a mark is named in. Enlarged to
//! be legible, that pixel becomes a soft ramp beside the strokes the two characters share. The
//! rows are the X11 fixed faces' own rasters (`embedded_graphics::mono_font::ascii`, the source
//! of the list below), which is what a scanned or screen-rendered document of that size carries.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::test_pages::{characters, enlarged_pixel_page, LARGER};
use super::*;

/// The words the rule is asserted over: set with the letters of one-stroke pairs and nothing
/// else.
const WORDS: &[&str] = &["CEDAR", "PEPPER"];

/// RULE: a word of one-stroke letterforms set in a pixel face and enlarged reads as the
/// characters it was drawn with, at each of the rasters such a face is cut at.
#[test]
fn a_word_of_one_stroke_letterforms_of_a_pixel_face_reads_as_drawn() {
    let faces: [(&str, &MonoFont<'static>); 2] =
        [("6x10", &ascii::FONT_6X10), ("7x13", &ascii::FONT_7X13)];
    for (name, font) in faces {
        for word in WORDS {
            let case = format!("{word:?} in {name}, enlarged {LARGER} times");
            let read = read_raster(&enlarged_pixel_page(&[word], font), ImageFormat::Png)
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
