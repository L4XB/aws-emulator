// SPDX-License-Identifier: CC0-1.0

//! Pages the tests of this module and of [`super::glyphs`] draw, for the recogniser to read,
//! and the token alphabet they set on them.
//!
//! A page set in one of the X11 FIXED bitmap faces (`embedded_graphics::mono_font::ascii`) at
//! that face's own raster and then ENLARGED, which is how a screen-rendered or low-resolution
//! document reaches this service legible: every stroke the face draws one pixel wide becomes a
//! soft ramp several pixels across, and the thin ones lose part of themselves to the floor that
//! tells ink from ground. Beside it, a page set in an OUTLINE face on a sheet sized for a page
//! rather than for its text, which is what a caller's own renderer hands over.
//!
//! `embedded_graphics` draws a bitmap face's glyphs rather than handing out their bits, so the
//! bitmap page is drawn into the smallest draw target there is and read back off it.

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, Point, Size};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::text::Text;
use embedded_graphics::{Drawable, Pixel};

use super::*;

/// How many times larger the pages below are made: enough that a page drawn a dozen pixels to
/// the line is legible, which is why a caller enlarges one at all.
pub(super) const LARGER: u32 = 6;

/// The alphabet the TOKENS of these suites are drawn from: capitals and figures with the glyph
/// pairs no reader tells apart at a legible size left out (`0`/`O`, `1`/`I`, `Q`), as in
/// [`super::upscaled`].
pub(super) const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPRSTUVWXYZ";

/// Where each row's token starts in [`ALPHABET`]: the blocks of it taken in turn, so that the
/// four tokens between them draw every character of it.
pub(super) const BLOCKS: [usize; 4] = [0, 8, 16, 23];

/// A token of eight characters of [`ALPHABET`] from `from`: a run no dictionary holds, so every
/// character of it is named from the ink alone.
pub(super) fn token(from: usize) -> String {
    (0..8)
        .map(|at| ALPHABET[(from + at) % ALPHABET.len()] as char)
        .collect()
}

/// The smallest draw target there is: it records which of its pixels a face turned on.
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

/// `lines` drawn with `font` at that face's own raster and enlarged [`LARGER`] times, as the grey
/// page the recogniser measures.
///
/// The enlargement is the `image` crate's Lanczos resampling, which is what an image editor, a
/// viewer or a browser enlarges a page with: the filter reconstructs the page's own ink between
/// its pixels, so every stroke of the result is a ramp several pixels wide.
pub(super) fn pixel_raster(lines: &[&str], font: &MonoFont<'static>) -> image::GrayImage {
    let cell = font.character_size;
    let margin = 12usize;
    let pitch = cell.height as usize + 6;
    let width = margin * 2
        + lines.iter().map(|line| line.chars().count()).max().unwrap_or(0)
            * cell.width.max(1) as usize;
    let height = margin * 2 + lines.len() * pitch;
    let mut canvas = Canvas {
        width,
        height,
        lit: vec![false; width * height],
    };
    let style = MonoTextStyle::new(font, BinaryColor::On);
    for (row, line) in lines.iter().enumerate() {
        let at = Point::new(
            margin as i32,
            (margin + row * pitch + cell.height as usize) as i32,
        );
        // `Infallible`: the target above cannot fail, so this cannot.
        let _ = Text::new(line, at, style).draw(&mut canvas);
    }
    let mut drawn = image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([255]));
    for y in 0..height {
        for x in 0..width {
            if canvas.lit[y * width + x] {
                drawn.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    image::imageops::resize(
        &drawn,
        width as u32 * LARGER,
        height as u32 * LARGER,
        image::imageops::FilterType::Lanczos3,
    )
}

/// The same page as the PNG a caller submits.
pub(super) fn enlarged_pixel_page(lines: &[&str], font: &MonoFont<'static>) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    pixel_raster(lines, font)
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// `lines` drawn with an OUTLINE face at `size` pixels on a sheet `width` pixels across, its
/// lines `pitch` apart, and the whole sheet enlarged `larger` times with `filter`, as a PNG.
///
/// The sheet is sized for a PAGE rather than for the text it carries, which is how a caller's own
/// renderer hands one over: the text stands in one corner of it and the rest is ground.
pub(super) fn enlarged_outline_sheet(
    lines: &[&str],
    face: &[u8],
    size: f32,
    (width, pitch): (usize, usize),
    larger: u32,
    filter: image::imageops::FilterType,
) -> Vec<u8> {
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let margin = 10usize;
    let height = pitch * lines.len() + 2 * margin;
    let mut drawn = image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([255]));
    for (row, line) in lines.iter().enumerate() {
        // The row its glyphs stand on: a line of a grotesque sets its capitals about four fifths
        // of the size above its own baseline.
        let baseline = margin + row * pitch + (size * 0.8) as usize;
        let mut pen = margin as f32;
        for ch in line.chars() {
            let (glyph, bitmap) = font.rasterize(ch, size);
            for y in 0..glyph.height {
                for x in 0..glyph.width {
                    let coverage = bitmap[y * glyph.width + x];
                    if coverage == 0 {
                        continue;
                    }
                    // `ymin` is how far the foot of the glyph's ink box stands above the
                    // baseline, so its top row is that much more than its height above it.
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
                        image::Luma([held.min(255u8.saturating_sub(coverage))]),
                    );
                }
            }
            pen += font.metrics(ch, size).advance_width;
        }
    }
    let enlarged = image::imageops::resize(
        &drawn,
        width as u32 * larger,
        height as u32 * larger,
        filter,
    );
    let mut out = Cursor::new(Vec::new());
    enlarged
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// The characters of `text`, with the whitespace left out: WHERE a line is broken into words is
/// the separation rule's ([`super::figures`]), not the reading's.
pub(super) fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}
