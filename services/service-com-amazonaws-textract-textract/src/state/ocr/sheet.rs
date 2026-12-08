// SPDX-License-Identifier: CC0-1.0

//! WHERE the PAGE sits on the submitted raster: the sheet its marks stand on, measured off
//! the pixels.
//!
//! A raster submitted to Amazon Textract is ONE page (`Block$Page`: "A scanned image
//! (JPEG/PNG) provided to an asynchronous operation, even if it contains multiple document
//! pages, is considered a single-page document"), and `Block$BoundingBox` is "the bounding
//! box around the DETECTED page, text, …" — so what a `PAGE` block reports is where that one
//! page was found on what was submitted. A page rendered or scanned as a page covers the
//! whole raster; a page photographed or scanned inside a larger frame covers the part of it
//! the sheet sits in, and the frame around it is no part of any page.
//!
//! The two are told apart by measurement rather than by construction, and the boundary between
//! a sheet and what lies around it is measured from either side of it ([`page_inside`]):
//!
//! * by the one tone the GROUND carries. A frame is a band of ONE tone that reaches every
//!   corner of the raster, and what it leaves is a sheet standing on a tone of its own — the
//!   tone the page's marks stand on. So the band is taken in from the four edges and then
//!   CHECKED against what it leaves: a framed sheet stands on its own ground and carries next
//!   to none of the band's tone, while a band of the page's OWN ground is the page's margins —
//!   taken in as far as the page's marks, with more of that same ground lying between them —
//!   and the page then covers the whole raster ([`framed_page`]);
//! * by the one tone the SHEET carries. The ground a page is really photographed on carries no
//!   one tone at all — a surface with a grain or a weave, a desk carrying other things, a
//!   shadow lying across part of it — and nothing about such a ground says where the sheet
//!   ends. The sheet does: it IS the ground its own marks stand on, read off the middle of the
//!   raster, where the page a picture was taken of lies. The rows and columns carrying next to
//!   none of that ground are taken in from the four edges, and what they leave is a page only
//!   where they bounded it on every side and most of it is that ground
//!   ([`sheet_of_its_own_tone`]).
//!
//! The extent is therefore never the extent of the page's INK, which is the extent of the
//! blocks the page was read into rather than of the page they were detected on.
//!
//! Every one of those steps is a measurement of pixels a camera or a scanner really
//! produced, so none of them is held to a tone being flat. The band's tone and the spread
//! around it are both read off the band's own pixels ([`Band`]), so a frame lit unevenly
//! across the raster — or across a shadow falling over it — is still the one tone it is,
//! however far those pixels spread: what bounds that margin is the CHECK on what the band
//! leaves ([`SHEET_CARRIES_BAND`]) rather than a ceiling on the margin itself, so a margin
//! wide enough to swallow the sheet reports no page instead of the wrong one; a row or a
//! column carries the band while
//! all but a speck of it does ([`BAND_SPECKS`]), so the dust on a platen, the ringing a lossy
//! coding leaves along the sheet's edge and a stray bright pixel do not stop the band being
//! taken in; and each corner is read as the tone its own small patch agrees on, not as the
//! one pixel in the angle. What is NOT relaxed, in either measurement, is that a sheet is
//! bounded on EVERY side: a band is read as a frame only where it reaches every corner of the
//! raster, and a sheet of its own tone only where the frame around it was taken in from all
//! four edges. A sheet that runs off one edge — so part
//! of the raster's border is sheet and part of it is whatever lies beside it — is measured
//! over the whole raster instead: nothing here establishes where
//! such a sheet ends, and the whole of what was examined for a page is the one answer that
//! claims no boundary that was not measured.
//!
//! What is measured of a page is both its extent and its own OUTLINE — the four extreme
//! pixels of the sheet, which touch the box around it and follow the sheet's own shape — so a
//! `PAGE` block reports the fine-grained quadrilateral a sheet photographed out of square
//! covers as well as the coarse box around it, exactly as a line of ink reports the outline of
//! the marks it was read from ([`sheet_marks`]).

use image::GrayImage;

use super::*;

/// How far apart two grey levels may lie and still be the same tone of one page, in grey
/// levels, where the band's own pixels say nothing wider.
///
/// A scan or a photograph does not carry a flat tone: sensor noise, lossy coding and uneven
/// lighting move a sheet's own level about by a few levels across the page, so a margin is
/// needed to read one tone as one tone.
const SAME_TONE: f32 = 10.0;

/// How many times the band's OWN spread — the median distance of its pixels from its own
/// tone — a pixel may lie from that tone and still carry it.
///
/// What makes the margin a measurement rather than a constant: a frame photographed under
/// even light varies by a level or two and is held to [`SAME_TONE`], while one lit from the
/// side, or across a shadow, varies across the raster by much more and is still the one tone
/// it is — so the margin follows the band's own pixels however far they spread, and a sheet
/// is told from the ground around it at the ground's own evenness rather than at an evenness
/// no photograph carries.
///
/// The margin needs no ceiling of its own, because what the band leaves is CHECKED against
/// it ([`SHEET_CARRIES_BAND`]): a margin wide enough to reach as far as the sheet's own
/// ground, or as far as the page's ink, makes what taking the band in leaves carry that
/// band's tone, and then no page is reported inside the raster at all.
const BAND_SPREAD: f32 = 2.5;

/// How much of the raster's border must carry one tone for that tone to be a band at all, as
/// a share of that border.
///
/// The border of a framed raster is the frame, bar what the odd speck covers. A border that
/// carries two tones in quantity is no band: it is part sheet and part something else, and
/// where the sheet ends is then not measured here at all.
const BORDER_IS_ONE_TONE: f32 = 0.75;

/// How much of a row or a column may carry some other tone and still be part of the band, as
/// a share of that row or column.
///
/// A speck of dust, a dead pixel or the ringing a lossy coding leaves is no part of a page,
/// and a band of a real raster carries a few of them; the first row of a SHEET carries that
/// sheet across nearly the whole of its width, which is orders of magnitude more than this.
const BAND_SPECKS: f32 = 0.02;

/// How much of what the band leaves may carry the band's own tone for the band to be a frame
/// around a page rather than the margins of one, as a share of what it leaves.
///
/// A sheet a frame surrounds stands on a ground of its own, so next to none of it carries the
/// frame's tone — a corner of the band where the sheet lies out of square with the raster,
/// and the odd pixel where a mark of the page is drawn in that tone. The margins of an
/// unframed page are that page's own ground, which lies between its marks as well as around
/// them, so most of what taking those margins in leaves carries the band's tone — and taking
/// them in would report the extent of the page's INK as the extent of the page.
const SHEET_CARRIES_BAND: f32 = 0.35;

/// How far into the raster the patch a corner's tone is read from reaches, as a share of the
/// raster's shorter side: a corner is the tone its own few pixels agree on, so a speck
/// sitting exactly in the angle does not stand for the corner.
const CORNER_PATCH: f32 = 0.01;

/// How much of the raster, on each side, the patch the SHEET's own tone is read from covers.
///
/// The middle of the raster, because that is where a sheet photographed inside a frame lies:
/// a page is the subject of the picture taken of it, so the tone its marks stand on is the
/// tone the middle of that picture carries. Half of each side leaves a sheet measured even
/// where the frame around it takes a quarter of the raster on every edge, while keeping the
/// patch clear of that frame where it takes less.
const MIDDLE_PATCH: f32 = 0.5;

/// The most pixels the sheet's tone is read off, so the measurement allocates no more for a
/// raster of millions of pixels than for one of thousands.
///
/// The tone is a median over the middle of the raster, and a median over a GRID of it is that
/// same tone: the ground a page's marks stand on covers the middle of the picture, so every
/// other row and column of it carries that ground too. NOT an AWS limit.
const MIDDLE_SAMPLES: usize = 64 * 1024;

/// How much of a row or a column outside the sheet may carry the SHEET's own tone and still
/// be no part of it, as a share of that row or column.
///
/// The dual of [`BAND_SPECKS`], for the measurement that takes the frame in by the tone it is
/// NOT: a row of the ground around a sheet carries the odd pixel of whatever tone, while the
/// first row of the SHEET carries the sheet's own ground across nearly the whole of its width.
const FRAME_CARRIES_SHEET: f32 = 0.02;

/// How much of what the frame leaves must carry the sheet's own tone for it to be a sheet, as
/// a share of it.
///
/// A sheet is the ground its marks stand on: those marks cover a part of it — a page of dense
/// text a quarter — and the rest of it is that ground. So a leftover most of which is NOT that
/// ground is no sheet but something else that carries the tone in a patch of its own (the ink
/// of a page, a shadow, another object in the picture), and nothing inside the raster is then
/// reported as a page.
const SHEET_IS_ITS_OWN_GROUND: f32 = 0.75;

/// A rectangle of the raster, in pixels, as `x0..=x1` by `y0..=y1`.
pub(super) struct Bounds {
    pub(super) x0: usize,
    pub(super) x1: usize,
    pub(super) y0: usize,
    pub(super) y1: usize,
}

impl Bounds {
    /// Whether the pixel `(x, y)` of the raster lies in this rectangle.
    pub(super) fn holds(&self, x: usize, y: usize) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }
}

/// Where the PAGE was detected on a submitted raster: what a `PAGE` block reports of it,
/// and which pixels of the raster it covers.
///
/// The pixels come back with the measurement because the page is where its CHARACTERS are
/// read as well as what the `PAGE` block reports: what lies outside a detected sheet is the
/// frame it was photographed in, no part of any page, so it takes no part in telling the
/// page's ink from its ground ([`super::Ink::within`]).
pub(super) struct DetectedPage {
    /// The page's extent and its own outline, as a `PAGE` block reports them.
    pub(super) marks: Marks,
    /// The pixels the page covers, for a page covering PART of the raster; `None` where the
    /// page is the whole of what was submitted, which is the whole of what was examined for
    /// it.
    pub(super) pixels: Option<Bounds>,
}

/// The one TONE a band of the raster carries, and how far its own pixels vary from it.
///
/// Both measured off the band's pixels, so what counts as that tone follows the raster that
/// was submitted rather than a fixed margin: see [`BAND_SPREAD`].
struct Band {
    tone: f32,
    tolerance: f32,
}

impl Band {
    /// Whether a pixel at grey `level` carries this band's tone.
    fn carries(&self, level: f32) -> bool {
        (level - self.tone).abs() <= self.tolerance
    }
}

/// WHICH measurement established where the sheet ends, and so what it says a pixel of that
/// sheet is.
///
/// The two measurements bound the same boundary from opposite sides, and each of them reads
/// its own tone off the raster: a frame of ONE tone is told by the tone it carries, so what it
/// leaves is every pixel that does NOT carry it; a frame of no one tone is told by the tone it
/// LACKS — the sheet's own ground — so what it leaves is every pixel that does. Which one
/// bounded the sheet therefore decides which pixels inside the box around it are the sheet's
/// own, which is what its OUTLINE is measured over ([`sheet_marks`]).
enum Bounded {
    /// By the one tone the frame carries: a pixel of the sheet is a pixel that does not carry
    /// it ([`framed_page`]).
    ByItsFrame(Band),
    /// By the one tone the SHEET carries: a pixel of the sheet is a pixel that carries it
    /// ([`sheet_of_its_own_tone`]).
    ByItsOwnTone(Band),
}

impl Bounded {
    /// Whether a pixel at grey `level`, inside the box measured around the sheet, is a pixel
    /// of that sheet.
    fn holds_sheet(&self, level: f32) -> bool {
        match self {
            Self::ByItsFrame(frame) => !frame.carries(level),
            Self::ByItsOwnTone(sheet) => sheet.carries(level),
        }
    }
}

/// Where the PAGE was detected on the submitted raster, as fractions of the raster's own
/// width and height, measured in the frame the page was submitted in: the box around the
/// sheet and the outline of the sheet's own corners, with the pixels that sheet covers.
pub(super) fn detected_page(gray: &GrayImage) -> DetectedPage {
    let whole = DetectedPage {
        marks: Marks::whole_page(),
        pixels: None,
    };
    let (width, height) = (gray.width() as usize, gray.height() as usize);
    if width == 0 || height == 0 {
        return whole;
    }
    let everything = Bounds {
        x0: 0,
        x1: width - 1,
        y0: 0,
        y1: height - 1,
    };
    // Nothing frames the raster: the page is the whole of what was examined for it, and the
    // corners of that page are the raster's own.
    let Some((page, bounded)) = page_inside(gray, &everything) else {
        return whole;
    };
    let marks = sheet_marks(gray, &page, &bounded, width, height);
    DetectedPage {
        marks,
        pixels: Some(page),
    }
}

/// The page a frame leaves INSIDE this raster and what bounded it, or `None` when nothing
/// inside the raster is measured as a page.
///
/// Two measurements, each of one tone read off the raster's own pixels, and a page is reported
/// where either of them bounds a sheet on every side: the frame measured as the one tone it
/// CARRIES ([`framed_page`]), which is a sheet photographed on an even ground, and the frame
/// measured as the one tone it LACKS ([`sheet_of_its_own_tone`]), which is the same sheet on a
/// ground that carries no one tone — a surface with a grain or a pattern, a shadow falling
/// across part of it, another sheet's edge beside it. The ground a page was photographed on is
/// whatever it was photographed on, so what tells the sheet from it is the SHEET's own
/// evenness where that ground has none of its own.
///
/// The frame's own tone is asked for first, because it is the measurement that reads the
/// boundary off the frame itself: where the ground around a sheet is one tone, taking that
/// tone in says where the sheet ends without anything being assumed about the sheet — and
/// where taking it in ESTABLISHED that the band is the page's own margins ([`Framed::Margins`])
/// that is the answer, since a page's margins are its own ground whichever side they are
/// measured from.
fn page_inside(gray: &GrayImage, everything: &Bounds) -> Option<(Bounds, Bounded)> {
    match framed_page(gray, everything) {
        Framed::Page(page, frame) => Some((page, Bounded::ByItsFrame(frame))),
        Framed::Margins => None,
        Framed::Nothing => {
            let (page, sheet) = sheet_of_its_own_tone(gray, everything)?;
            Some((page, Bounded::ByItsOwnTone(sheet)))
        }
    }
}

/// The sheet inside `page`, as the box around it and the OUTLINE of its own corners.
///
/// The outline's four points are the four EXTREME pixels of the sheet — the topmost, the
/// rightmost, the bottommost and the leftmost pixel inside those bounds that the measurement
/// that found the sheet reads as part of it ([`Bounded::holds_sheet`]) — each at the corner of
/// its own pixel facing away from the others. Every
/// one of them is a pixel of the sheet that was really found, so the outline lies inside the
/// box and touches each of its edges, and it follows the sheet's own shape: a sheet lying out
/// of square with the frame around it outlines the quadrilateral it covers rather than
/// restating the corners of the box around it, exactly as a line of ink outlines the marks it
/// was read from ([`Ink::marks`]). A sheet square with that frame outlines its own four
/// corners, which are the box's.
fn sheet_marks(
    gray: &GrayImage,
    page: &Bounds,
    bounded: &Bounded,
    width: usize,
    height: usize,
) -> Marks {
    let mut extremes = Extremes::default();
    for y in page.y0..=page.y1 {
        for x in page.x0..=page.x1 {
            if bounded.holds_sheet(level_at(gray, x, y)) {
                extremes.mark(x, y);
            }
        }
    }
    let page_width = width.max(1) as f32;
    let page_height = height.max(1) as f32;
    // A pixel covers the cell `x..x+1` by `y..y+1` of the raster, which is the same cell the
    // box below is measured over, so a corner of the outline and the edge of the box it
    // touches are the same number.
    let corner = |(x, y): (usize, usize), rightwards: bool, downwards: bool| Vertex {
        x: ((x + usize::from(rightwards)) as f32 / page_width).clamp(0.0, 1.0),
        y: ((y + usize::from(downwards)) as f32 / page_height).clamp(0.0, 1.0),
    };
    Marks {
        rect: Rect {
            left: (page.x0 as f32 / page_width).clamp(0.0, 1.0),
            top: (page.y0 as f32 / page_height).clamp(0.0, 1.0),
            width: ((page.x1 + 1 - page.x0) as f32 / page_width).clamp(0.0, 1.0),
            height: ((page.y1 + 1 - page.y0) as f32 / page_height).clamp(0.0, 1.0),
        },
        outline: [
            corner(extremes.top.unwrap_or((page.x0, page.y0)), false, false),
            corner(extremes.right.unwrap_or((page.x1, page.y0)), true, false),
            corner(extremes.bottom.unwrap_or((page.x1, page.y1)), true, true),
            corner(extremes.left.unwrap_or((page.x0, page.y1)), false, true),
        ],
    }
}

/// What taking the one tone the raster's BORDER carries in from its edges established.
///
/// Three outcomes, because two of them say different things about the same `None`: a band that
/// was taken in and left the page's own ground behind has ESTABLISHED that the page covers the
/// whole raster, while a border that carries no one tone — or one whose tone nothing could be
/// told apart by — has established nothing, and the sheet is then measured by its own tone
/// instead ([`page_inside`]).
enum Framed {
    /// The frame left a sheet standing on a ground of its own: the page is the bounds, and the
    /// band is what tells a pixel of that sheet from the frame reaching into the box around it
    /// ([`sheet_marks`]).
    Page(Bounds, Band),
    /// The band was taken in and what it left carries that same tone: the band is the page's
    /// own MARGINS, which lie between its marks as well as around them, so the page covers the
    /// whole raster.
    Margins,
    /// Nothing was told apart: the raster's border carries no one tone, or its corners do not
    /// agree on one, or the margin that reads that tone as one tone reads the whole raster as
    /// it, or not one row or column of the border could be taken in.
    Nothing,
}

/// What taking the raster's border band in leaves: see [`Framed`].
///
/// The candidate band is the tone the raster's border carries and its four corners agree on;
/// it is taken in from the four edges, and what it leaves is a page only if it stands on a
/// ground of its own.
fn framed_page(gray: &GrayImage, whole: &Bounds) -> Framed {
    let Some(band) = border_band(gray, whole) else {
        return Framed::Nothing;
    };
    // Take the band in from each edge: a row or a column carrying nothing but its tone — bar
    // the specks any real raster carries — carries no part of a page.
    let row_is_band = |y: usize| {
        carried_share(gray, &band, (whole.x0..=whole.x1).map(|x| (x, y))) >= 1.0 - BAND_SPECKS
    };
    let mut y0 = whole.y0;
    while y0 <= whole.y1 && row_is_band(y0) {
        y0 += 1;
    }
    if y0 > whole.y1 {
        // Every row of the raster carries the band: the margin that reads its border as one
        // tone reads the whole of it as that tone, so this measurement told nothing apart.
        return Framed::Nothing;
    }
    let mut y1 = whole.y1;
    while y1 > y0 && row_is_band(y1) {
        y1 -= 1;
    }
    let column_is_band =
        |x: usize| carried_share(gray, &band, (y0..=y1).map(|y| (x, y))) >= 1.0 - BAND_SPECKS;
    let mut x0 = whole.x0;
    while x0 <= whole.x1 && column_is_band(x0) {
        x0 += 1;
    }
    // The column scan always stops inside the raster: row `y0` is the first row that is not
    // all band, so some column of it is not band either. The bound is kept so the scan
    // cannot walk off the raster if that ever stops holding.
    if x0 > whole.x1 {
        return Framed::Nothing;
    }
    let mut x1 = whole.x1;
    while x1 > x0 && column_is_band(x1) {
        x1 -= 1;
    }
    let page = Bounds { x0, x1, y0, y1 };
    // A band not one row or column of which could be taken in has told nothing apart either:
    // what it leaves is the whole raster, which is no measurement of a boundary inside it.
    if page.x0 == whole.x0 && page.x1 == whole.x1 && page.y0 == whole.y0 && page.y1 == whole.y1 {
        return Framed::Nothing;
    }
    // What the band left is a page only if it stands on a ground of its own: a band of the
    // page's own tone is that page's margins (see [`SHEET_CARRIES_BAND`]).
    if band_share(gray, &page, &band) > SHEET_CARRIES_BAND {
        return Framed::Margins;
    }
    Framed::Page(page, band)
}

/// The sheet a frame of NO ONE TONE leaves on this raster, and the tone that sheet's own
/// marks stand on, or `None` when nothing inside the raster is measured as a sheet.
///
/// The second way the same boundary is measured ([`page_inside`]), for the ground a page is
/// really photographed on: a surface with a grain or a weave, a desk carrying other things, a
/// shadow falling across part of it, the edge of another sheet beside it. Such a ground
/// carries no one tone to take in, so nothing about it says where the sheet ends — but the
/// SHEET carries one, because a sheet IS the ground its own marks stand on. That tone is read
/// off the middle of the raster ([`middle_tone`]), where the page a picture was taken OF lies,
/// and the rows and columns carrying next to none of it ([`FRAME_CARRIES_SHEET`]) are then
/// taken in from the four edges exactly as a band of one tone is.
///
/// What that leaves is reported as a page only where the measurement really bounded a sheet:
///
/// * on EVERY side. A sheet is reported where the frame around it was taken in from all four
///   edges; a boundary measured on three of them is a sheet running off the fourth, where what
///   lies beyond the raster was never examined, so nothing here establishes where that sheet
///   ends and the whole of what was examined is the one answer that claims no boundary that
///   was not measured;
/// * as the sheet's own ground. Most of what the frame leaves carries that ground
///   ([`SHEET_IS_ITS_OWN_GROUND`]), bar the marks standing on it, so a leftover that is mostly
///   something else — a part of the ground that carries the tone in a patch of its own — is no
///   sheet.
fn sheet_of_its_own_tone(gray: &GrayImage, whole: &Bounds) -> Option<(Bounds, Band)> {
    let sheet = middle_tone(gray, whole)?;
    // Take the frame in from each edge: a row or a column carrying next to none of the
    // sheet's own ground is no part of the sheet.
    let row_is_frame = |y: usize| {
        carried_share(gray, &sheet, (whole.x0..=whole.x1).map(|x| (x, y))) <= FRAME_CARRIES_SHEET
    };
    let mut y0 = whole.y0;
    while y0 < whole.y1 && row_is_frame(y0) {
        y0 += 1;
    }
    let mut y1 = whole.y1;
    while y1 > y0 && row_is_frame(y1) {
        y1 -= 1;
    }
    let column_is_frame =
        |x: usize| carried_share(gray, &sheet, (y0..=y1).map(|y| (x, y))) <= FRAME_CARRIES_SHEET;
    let mut x0 = whole.x0;
    while x0 < whole.x1 && column_is_frame(x0) {
        x0 += 1;
    }
    let mut x1 = whole.x1;
    while x1 > x0 && column_is_frame(x1) {
        x1 -= 1;
    }
    // Bounded on every side, and standing on its own ground, or no page was measured inside
    // the raster at all.
    if y0 == whole.y0 || y1 == whole.y1 || x0 == whole.x0 || x1 == whole.x1 {
        return None;
    }
    let page = Bounds { x0, x1, y0, y1 };
    if band_share(gray, &page, &sheet) < SHEET_IS_ITS_OWN_GROUND {
        return None;
    }
    Some((page, sheet))
}

/// The tone the MIDDLE of the raster carries and how far its own pixels vary from it: the
/// ground a photographed page's marks stand on.
///
/// A median over the middle rather than one pixel of it: the page's own marks cover part of
/// that middle, and the median of the patch is the ground they stand on rather than a level
/// between the ink and the ground. The margin around it is the patch's own spread, never under
/// [`SAME_TONE`], for the same reason a band's is measured off the band ([`BAND_SPREAD`]): a
/// sheet photographed under uneven light carries its ground at a level that moves across the
/// page, and it is one ground all the same.
fn middle_tone(gray: &GrayImage, whole: &Bounds) -> Option<Band> {
    let middle = |low: usize, high: usize| {
        let side = high - low + 1;
        let reach = ((side as f32 * MIDDLE_PATCH) as usize).clamp(1, side);
        let from = low + (side - reach) / 2;
        (from, from + reach - 1)
    };
    let (x0, x1) = middle(whole.x0, whole.x1);
    let (y0, y1) = middle(whole.y0, whole.y1);
    // One sample every `step` pixels each way, so the tone of a raster of millions of pixels
    // is read off no more of them than that of a raster of thousands: see [`MIDDLE_SAMPLES`].
    // The step is rounded UP, so its square really covers the ratio and the samples taken stay
    // under that ceiling rather than a multiple of it.
    let patch = (x1 - x0 + 1).saturating_mul(y1 - y0 + 1);
    let ratio = patch.div_ceil(MIDDLE_SAMPLES).max(1);
    let mut step = ratio.isqrt().max(1);
    if step.saturating_mul(step) < ratio {
        step += 1;
    }
    let mut levels: Vec<f32> = Vec::new();
    for y in (y0..=y1).step_by(step) {
        for x in (x0..=x1).step_by(step) {
            levels.push(level_at(gray, x, y));
        }
    }
    let tone = median(&mut levels)?;
    let mut spreads: Vec<f32> = levels.iter().map(|level| (level - tone).abs()).collect();
    let spread = median(&mut spreads).unwrap_or(0.0);
    Some(Band {
        tone,
        tolerance: (BAND_SPREAD * spread).max(SAME_TONE),
    })
}

/// How much of `page` carries `band`'s own tone, as a share of it.
fn band_share(gray: &GrayImage, page: &Bounds, band: &Band) -> f32 {
    let pixels = (page.y0..=page.y1).flat_map(|y| (page.x0..=page.x1).map(move |x| (x, y)));
    carried_share(gray, band, pixels)
}

/// How much of `pixels` carries `band`'s own tone, as a share of them, or `0.0` for none at
/// all.
fn carried_share(
    gray: &GrayImage,
    band: &Band,
    pixels: impl Iterator<Item = (usize, usize)>,
) -> f32 {
    let mut seen = 0usize;
    let mut carried = 0usize;
    for (x, y) in pixels {
        seen += 1;
        if band.carries(level_at(gray, x, y)) {
            carried += 1;
        }
    }
    if seen == 0 {
        return 0.0;
    }
    carried as f32 / seen as f32
}

/// The tone the raster's BORDER carries, or `None` when it carries no one tone or its
/// corners do not agree on one.
///
/// The tone is the border's median level and the margin around it its own spread
/// ([`BAND_SPREAD`]), so a band is measured as the band it is rather than as a flat level it
/// never carries. A band that frames the page reaches every corner of the raster, so corners
/// carrying another tone are no band however much of the border agrees.
fn border_band(gray: &GrayImage, whole: &Bounds) -> Option<Band> {
    let mut levels: Vec<f32> = Vec::new();
    for x in whole.x0..=whole.x1 {
        levels.push(level_at(gray, x, whole.y0));
        levels.push(level_at(gray, x, whole.y1));
    }
    for y in whole.y0..=whole.y1 {
        levels.push(level_at(gray, whole.x0, y));
        levels.push(level_at(gray, whole.x1, y));
    }
    let tone = median(&mut levels)?;
    let mut spreads: Vec<f32> = levels.iter().map(|level| (level - tone).abs()).collect();
    let spread = median(&mut spreads).unwrap_or(0.0);
    // As far as the band's own pixels spread, and never under [`SAME_TONE`]: the margin is
    // measured off the band rather than fixed, so a ground lit across the raster is the one
    // tone it is. What that margin leaves is checked against it below, which is what bounds
    // it (see [`BAND_SPREAD`]).
    let tolerance = (BAND_SPREAD * spread).max(SAME_TONE);
    let band = Band { tone, tolerance };
    let carried = levels.iter().filter(|level| band.carries(**level)).count();
    if (carried as f32 / levels.len() as f32) < BORDER_IS_ONE_TONE {
        return None;
    }
    for (x, y) in corners(whole) {
        if !band.carries(corner_tone(gray, whole, x, y)?) {
            return None;
        }
    }
    Some(band)
}

/// The four corners of `whole`, as pixels of the raster.
fn corners(whole: &Bounds) -> [(usize, usize); 4] {
    [
        (whole.x0, whole.y0),
        (whole.x1, whole.y0),
        (whole.x0, whole.y1),
        (whole.x1, whole.y1),
    ]
}

/// The tone the corner at `(x, y)` carries: the median level of the small patch of the
/// raster reaching in from it ([`CORNER_PATCH`]), so one speck in the angle does not stand
/// for the corner.
fn corner_tone(gray: &GrayImage, whole: &Bounds, x: usize, y: usize) -> Option<f32> {
    let side = (whole.x1 - whole.x0 + 1).min(whole.y1 - whole.y0 + 1);
    let reach = ((side as f32 * CORNER_PATCH) as usize).clamp(1, side);
    let span = |at: usize, low: usize, high: usize| -> std::ops::RangeInclusive<usize> {
        if at == low {
            low..=(low + reach - 1).min(high)
        } else {
            at.saturating_sub(reach - 1).max(low)..=at
        }
    };
    let mut levels: Vec<f32> = Vec::new();
    for py in span(y, whole.y0, whole.y1) {
        for px in span(x, whole.x0, whole.x1) {
            levels.push(level_at(gray, px, py));
        }
    }
    median(&mut levels)
}

/// The grey level of the pixel at `(x, y)`.
fn level_at(gray: &GrayImage, x: usize, y: usize) -> f32 {
    f32::from(gray.get_pixel(x as u32, y as u32).0[0])
}

/// The median of `levels`, which it sorts, or `None` when there are none.
///
/// A median rather than a mean: one speck of another tone moves a mean of a few pixels about,
/// while the median of a band's pixels is the band's own tone.
fn median(levels: &mut [f32]) -> Option<f32> {
    if levels.is_empty() {
        return None;
    }
    levels.sort_by(f32::total_cmp);
    Some(levels[levels.len() / 2])
}
