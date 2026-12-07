// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`super::one_stroke_letterforms`] over a page set in a PIXEL face.
//!
//! A page drawn a dozen pixels to the line sets every stroke of every letter one pixel wide, so
//! the stroke that tells one letterform from the next — the leg of an `R`, the foot of an `E` —
//! is a pixel of the page and a fraction of a cell of the frame a mark is named in. Enlarged to
//! be legible, that pixel becomes a soft ramp beside the strokes the two characters share. The
//! rows are the X11 fixed faces' own rasters (`embedded_graphics::mono_font::ascii`, the source
//! of the list below), which is what a scanned or screen-rendered document of that size carries.

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point, Size};
use embedded_graphics::mono_font::{ascii, MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::Text;
use embedded_graphics::{Drawable, Pixel};

use super::*;

/// How many times larger the pages below are made, as in [`super::one_stroke_letterforms`].
const LARGER: u32 = 6;

/// The words the rule is asserted over: set with the letters of one-stroke pairs and nothing
/// else.
const WORDS: &[&str] = &["CEDAR", "PEPPER"];

/// The smallest draw target there is: it records which of its pixels a face turned on.
///
/// `embedded_graphics` draws a bitmap face's glyphs rather than handing out their bits, so a
/// page set in one is drawn into this and read off it.
struct Canvas {
    width: usize,
    height: usize,
    lit: Vec<bool>,
}

impl Dimensions for Canvas {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            Point::zero(),
            Size::new(self.width as u32, self.height as u32),
        )
    }
}

impl DrawTarget for Canvas {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, colour) in pixels {
            let inside = point.x >= 0
                && point.y >= 0
                && (point.x as usize) < self.width
                && (point.y as usize) < self.height;
            if inside && colour == BinaryColor::On {
                self.lit[point.y as usize * self.width + point.x as usize] = true;
            }
        }
        Ok(())
    }
}

/// Draw `line` with one of the X11 fixed bitmap faces at that face's own raster and enlarge the
/// page [`LARGER`] times, as a PNG.
fn page(line: &str, font: &MonoFont<'static>) -> Vec<u8> {
    let cell = font.character_size;
    let margin = 12usize;
    let width = margin * 2 + line.chars().count() * cell.width.max(1) as usize;
    let height = margin * 2 + cell.height as usize + 5;
    let mut canvas = Canvas {
        width,
        height,
        lit: vec![false; width * height],
    };
    let style = MonoTextStyle::new(font, BinaryColor::On);
    let at = Point::new(margin as i32, (margin + cell.height as usize) as i32);
    // `Infallible`: the target above cannot fail, so this cannot.
    let _ = Text::new(line, at, style).draw(&mut canvas);
    let mut drawn = image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([255]));
    for y in 0..height {
        for x in 0..width {
            if canvas.lit[y * width + x] {
                drawn.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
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

/// The characters of `text`, with the whitespace left out.
fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// RULE: a word of one-stroke letterforms set in a pixel face and enlarged reads as the
/// characters it was drawn with, at each of the rasters such a face is cut at.
#[test]
fn a_word_of_one_stroke_letterforms_of_a_pixel_face_reads_as_drawn() {
    let faces: [(&str, &MonoFont<'static>); 2] = [("6x10", &ascii::FONT_6X10), ("7x13", &ascii::FONT_7X13)];
    for (name, font) in faces {
        for word in WORDS {
            let case = format!("{word:?} in {name}, enlarged {LARGER} times");
            let read = read_raster(&page(word, font), ImageFormat::Png)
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
