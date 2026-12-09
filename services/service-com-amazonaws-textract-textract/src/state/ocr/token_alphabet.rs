// SPDX-License-Identifier: CC0-1.0

//! Reading a page set in an X11 FIXED PIXEL FACE and enlarged, off the recogniser itself.
//!
//! A document rendered on screen or scanned at a low resolution is set in a bitmap face whose
//! capitals stand a dozen pixels tall, and reaches this service enlarged to be legible. Such a
//! face draws the stroke that tells one character from the next — the crossbar of an `H` against
//! the diagonals of an `M`, the bar of a `B` against the bowl of a `D`, the shoulder of a `W`
//! against the bowl of a `U` — one pixel wide, which the enlargement turns into a soft ramp
//! beside the strokes the two characters share. None of that is the character a stroke draws, so
//! the rule here is the module's own: the characters reported are the characters drawn, whatever
//! raster the face is cut at and however much larger the page was made.
//!
//! What such a page asks of the naming, which [`super::upscaled`] (a proportional outline face)
//! and [`super::tokens`] do not, is that a MONOSPACED cut be named for the character it is: a
//! fixed face sets every character on one advance, so its narrow letters grow serifs and its
//! wide ones lose their shoulders, and the ink of one character then falls where the bank's cut
//! of another character lays its own.
//!
//! The rows draw a label and a TOKEN of capitals and figures — a run no dictionary holds, so
//! every character of it is named from the ink alone — and the tokens are the blocks of the
//! alphabet taken in turn, so every character of it is drawn by some row.

use embedded_graphics::mono_font::{ascii, MonoFont};

use super::test_pages::{characters, enlarged_pixel_page, token, BLOCKS, LARGER};
use super::*;

/// Every character of the alphabet, drawn in `font` and enlarged, read as the character drawn.
fn each_token_is_read_as_drawn(name: &str, font: &MonoFont<'static>) {
    for from in BLOCKS {
        let token = token(from);
        let label = format!("SIM2REAL     {token}");
        let lines = [label.as_str(), "TEXTRACT     CHECK"];
        let case = format!("{token:?} in {name}, enlarged {LARGER} times");
        let read = enlarged_pixel_page(&lines, font);
        let read = read_raster(&read, ImageFormat::Png)
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        assert_eq!(
            characters(&read.text),
            characters(&lines.join("")),
            "case {case}: the characters drawn must be the characters read, got {:?}",
            read.text
        );
    }
}

/// RULE: a page set in a pixel face and enlarged reads as the characters it was drawn with, at
/// the raster a document of ordinary size is set at.
#[test]
fn a_page_of_a_pixel_face_is_read_as_the_characters_drawn() {
    each_token_is_read_as_drawn("7x13", &ascii::FONT_7X13);
}

/// The same at the largest raster such a face is cut at, where every stroke of a character is a
/// pixel of a dozen rather than one of six.
#[test]
fn a_page_of_a_large_pixel_face_is_read_as_the_characters_drawn() {
    each_token_is_read_as_drawn("9x15", &ascii::FONT_9X15);
}
