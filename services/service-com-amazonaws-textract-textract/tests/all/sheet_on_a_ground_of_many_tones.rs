// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the PAGE a raster carries when the sheet was photographed on a
//! ground that is NOT one even tone: a surface with a pattern or a grain, one carrying specks
//! in quantity, one that is part another sheet, one lying across a shadow.
//!
//! `Block$BoundingBox` is "the bounding box around the detected page, text, …" with Left/Top
//! "as a ratio of overall document page width/height", and a `PAGE` block "contains a list of
//! child `Block` objects that are detected on a document page". So a `PAGE` block reports
//! WHERE the one page of the submitted raster was detected — the sheet its marks stand on,
//! which is the whole raster for a page rendered or scanned as a page and the part of it the
//! sheet covers for a page sitting inside a larger frame — and that extent is a MEASUREMENT of
//! the submitted pixels. `crate::page_block_extent` pins the rule over pages drawn flat and
//! `crate::photographed_page_extent` over sheets standing on a ground of one tone, however
//! unevenly that tone is lit. What is pinned here is that the ground around the sheet does not
//! have to carry one tone AT ALL: a page photographed on a desk, on a patterned surface or
//! beside another document stands on whatever it was photographed on, and the sheet is still
//! the page.
//!
//! The rows differ along what the rule generalises over: how the ground varies (two tones in a
//! pattern, specks of another tone in quantity, two regions meeting inside the raster, a grain
//! laid over a shadow), whether the sheet lies square with the raster, which of the sheet and
//! the ground is the lighter tone, the coding the raster arrived in (lossless and lossy), and
//! the read path it is read through. Two rows are CONTROLS, where the measurement reports the
//! whole raster: a page whose own marks stand straight on that ground, with no sheet to find,
//! and a sheet running off the raster's own corner, whose boundary is not measured on every
//! side.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};

use crate::block_geometry::{assert_same_extent, bbox_of, polygon_of, Rect, WHOLE_SUBMITTED_PAGE};
use crate::document_extraction::{block_text, blocks_of, call, collapse, harness, of_type};
use crate::raster_documents::{raster_document, render, Paper};

/// The sheet a row draws, in pixels: big enough for three lines of text at the size
/// `Paper::plain` renders them, and smaller than the raster, so there is ground around it.
const SHEET: (u32, u32) = (400, 240);

/// The raster every row draws, in pixels.
const RASTER: (u32, u32) = (520, 380);

/// Where a sheet's top-left corner sits on that raster, in pixels.
const AT: (u32, u32) = (56, 64);

/// The lines a row draws: a heading, a labelled field and a total.
fn drawn_lines() -> Vec<&'static str> {
    vec!["SIMPARITY LEDGER", "Account Number: 48213", "Total Due 1250.00"]
}

/// How the ground around the sheet is drawn. Every one of them carries more than one tone, so
/// none of them is a band of the raster's border, and none of them carries a tone anywhere
/// near the sheet's own ground: a ground that carries the page's own tone across its rows says
/// nothing about where that page ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ground {
    /// Two tones in a pattern of square blocks: a weave, a tiled surface, a printed cloth.
    Pattern,
    /// One tone carrying specks of another in quantity: grain, dust, the texture of a desk.
    Specked,
    /// Two regions meeting inside the raster: the sheet lies beside another document, or half
    /// across the edge of the surface under it.
    TwoRegions,
    /// A grain laid over a shadow: a level that ramps across the raster with a scatter on top.
    GrainOverShadow,
}

impl Ground {
    /// The tone this ground carries at `(x, y)`.
    ///
    /// Each is a function of the pixel's own coordinates, so a row draws the same raster every
    /// time it runs and nothing here depends on a generator's state.
    fn level_at(self, x: u32, y: u32) -> u8 {
        match self {
            Self::Pattern => {
                if (x / 6 + y / 6).is_multiple_of(2) {
                    70
                } else {
                    150
                }
            }
            Self::Specked => {
                if (x * 7 + y * 13).is_multiple_of(8) {
                    20
                } else {
                    250
                }
            }
            Self::TwoRegions => {
                if x * 100 < RASTER.0 * 35 {
                    40
                } else {
                    235
                }
            }
            Self::GrainOverShadow => {
                let ramp = 20 + 100 * x / RASTER.0.max(1);
                let grain = (x * 31 + y * 17) % 21;
                (ramp + grain).min(255) as u8
            }
        }
    }
}

/// A sheet of its own tone carrying dark text: a grey sheet rather than a white one, so the
/// ground around it can stand clear of the sheet's own tone while the page's INK is still the
/// one thing on the raster that is ink at all.
fn sheet_paper() -> Paper {
    Paper {
        background: 200,
        ink: 0,
        ..Paper::plain()
    }
}

/// A sheet darker than the grounds it is laid on here, carrying light text: the rule does not
/// depend on which of the sheet and the ground is the lighter tone.
fn dark_sheet_paper() -> Paper {
    Paper {
        background: 100,
        ink: 255,
        ..Paper::plain()
    }
}

/// What the PAGE box of a row must report.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Expect {
    /// The sheet this row drew, measured where it drew it.
    Sheet,
    /// The whole of what was submitted, because no sheet inside it was bounded on every side.
    WholeRaster,
}

/// One row of the table: the raster that is submitted and what its PAGE must report.
struct Case {
    name: &'static str,
    /// The lines drawn on the page; empty for a page carrying no marks.
    lines: Vec<&'static str>,
    /// How those lines are drawn.
    paper: Paper,
    /// Whether a SHEET of the page's own ground is laid on the raster at all: `false` draws
    /// the marks straight onto the ground, which is a page photographed inside no frame.
    sheet: bool,
    ground: Ground,
    /// How far the sheet's bottom row is shifted right of its top row, in pixels: a sheet
    /// photographed out of square with the frame around it.
    shear: u32,
    /// Where the sheet's top-left corner sits.
    at: (u32, u32),
    format: ImageFormat,
    operation: &'static str,
    /// The `FeatureTypes` of an `AnalyzeDocument` row; empty for text detection.
    features: Vec<&'static str>,
    /// How far a reported edge may sit from the drawn one, in pixels of the submitted raster:
    /// one pixel for a row whose pixels arrive as they were drawn, and a few for one coded
    /// lossily, whose edges arrive with the ringing such a coding leaves around them.
    tolerance: f64,
    expect: Expect,
}

impl Case {
    /// A sheet standing on `ground`, read through `DetectDocumentText`.
    fn on(name: &'static str, ground: Ground) -> Self {
        Self {
            name,
            lines: drawn_lines(),
            paper: sheet_paper(),
            sheet: true,
            ground,
            shear: 0,
            at: AT,
            format: ImageFormat::Png,
            operation: "DetectDocumentText",
            features: Vec::new(),
            tolerance: 1.0,
            expect: Expect::Sheet,
        }
    }
}

/// The rows a sheet is measured on, read through the text-detection path.
fn measured_cases() -> Vec<Case> {
    vec![
        Case::on("a sheet on a ground of two tones in a pattern", Ground::Pattern),
        Case::on(
            "a sheet on a ground carrying specks of another tone in quantity",
            Ground::Specked,
        ),
        Case::on(
            "a sheet on a ground of two regions meeting inside the raster",
            Ground::TwoRegions,
        ),
        Case::on(
            "a sheet on a ground of grain laid over a shadow",
            Ground::GrainOverShadow,
        ),
        // A sheet lying out of square with the raster: its rows are shifted across as it goes
        // down, so the ground reaches into the corners of the box around it.
        Case {
            shear: 24,
            ..Case::on(
                "a sheet lying out of square on a patterned ground",
                Ground::Pattern,
            )
        },
        // Polarity: a sheet darker than the ground around it, carrying light ink.
        Case {
            paper: dark_sheet_paper(),
            ..Case::on("a dark sheet in light ink on a specked ground", Ground::Specked)
        },
        // The same page coded lossily, which moves every tone of it about and leaves ringing
        // along the sheet's own edge.
        Case {
            format: ImageFormat::Jpeg,
            tolerance: 4.0,
            ..Case::on(
                "a sheet in a lossy coding on a ground of two regions",
                Ground::TwoRegions,
            )
        },
        // A sheet carrying no marks at all: the page is the sheet it was detected on, whether
        // or not anything was read off it.
        Case {
            lines: Vec::new(),
            ..Case::on("a sheet carrying no marks on a patterned ground", Ground::Pattern)
        },
        // The analysis path assembles its own response around the same blocks.
        Case {
            operation: "AnalyzeDocument",
            features: vec!["FORMS", "TABLES"],
            ..Case::on("the analysis path over a sheet on a patterned ground", Ground::Pattern)
        },
    ]
}

/// The CONTROL rows, where nothing inside the raster is measured as a sheet.
fn control_cases() -> Vec<Case> {
    vec![
        // The page's own marks stand straight on that ground, so the ground IS the page's own
        // and the page covers the whole raster: the box around its ink is the extent of its
        // children, not of the page.
        Case {
            sheet: false,
            at: (40, 40),
            expect: Expect::WholeRaster,
            ..Case::on(
                "a page whose marks stand straight on a patterned ground",
                Ground::Pattern,
            )
        },
        // The sheet runs off the raster's top-left corner, so part of the border is sheet and
        // part of it is the ground beside it. Where that sheet ends is then not measured on
        // every side, and the whole of what was examined for a page is reported.
        Case {
            at: (0, 0),
            expect: Expect::WholeRaster,
            ..Case::on(
                "a sheet running off the raster's own corner on a patterned ground",
                Ground::Pattern,
            )
        },
    ]
}

/// The raster one row submits: what it drew, on the ground it drew around it.
fn raster_of(case: &Case) -> GrayImage {
    let drawn = if case.lines.is_empty() {
        GrayImage::from_pixel(1, 1, Luma([case.paper.background]))
    } else {
        render(&case.lines, case.paper)
    };
    let mut raster = GrayImage::from_pixel(RASTER.0, RASTER.1, Luma([0]));
    for y in 0..RASTER.1 {
        for x in 0..RASTER.0 {
            raster.put_pixel(x, y, Luma([case.ground.level_at(x, y)]));
        }
    }
    if case.sheet {
        // The sheet, with the drawn lines on it: its own ground covers the raster's wherever
        // it lies, which is what makes it a sheet rather than marks on that ground.
        let (width, height) = (SHEET.0.max(drawn.width()), SHEET.1.max(drawn.height()));
        for y in 0..height {
            let row = case.at.1 + y;
            let shift = case.shear * y / height;
            for x in 0..width {
                let column = case.at.0 + x + shift;
                if column >= RASTER.0 || row >= RASTER.1 {
                    continue;
                }
                let level = if x < drawn.width() && y < drawn.height() {
                    drawn.get_pixel(x, y).0[0]
                } else {
                    case.paper.background
                };
                raster.put_pixel(column, row, Luma([level]));
            }
        }
    } else {
        // The marks alone, standing on the ground the raster already carries.
        for y in 0..drawn.height() {
            for x in 0..drawn.width() {
                let level = drawn.get_pixel(x, y).0[0];
                let (column, row) = (case.at.0 + x, case.at.1 + y);
                if level != case.paper.background && column < RASTER.0 && row < RASTER.1 {
                    raster.put_pixel(column, row, Luma([level]));
                }
            }
        }
    }
    raster
}

/// The box the sheet this row drew covers on the raster, as the page-relative fractions
/// `BoundingBox` is expressed in: the test's own record of where it put that sheet, clipped to
/// the raster it placed it on.
fn drawn_sheet(case: &Case) -> Rect {
    let left = case.at.0.min(RASTER.0 - 1);
    let top = case.at.1.min(RASTER.1 - 1);
    let right = (case.at.0 + SHEET.0 + case.shear).min(RASTER.0);
    let bottom = (case.at.1 + SHEET.1).min(RASTER.1);
    Rect {
        left: f64::from(left) / f64::from(RASTER.0),
        top: f64::from(top) / f64::from(RASTER.1),
        width: f64::from(right - left) / f64::from(RASTER.0),
        height: f64::from(bottom - top) / f64::from(RASTER.1),
    }
}

/// What this row's PAGE box must be, and how it is named in an assertion.
fn expected_extent(case: &Case) -> (&'static str, Rect) {
    match case.expect {
        Expect::Sheet => ("the sheet this row drew", drawn_sheet(case)),
        Expect::WholeRaster => ("the whole of what was submitted", WHOLE_SUBMITTED_PAGE),
    }
}

/// Every block of the answer this row's raster comes back with.
async fn blocks_for(case: &Case) -> Vec<Value> {
    let router = harness();
    let document = raster_document(&raster_of(case), case.format);
    let request = if case.features.is_empty() {
        json!({ "Document": document })
    } else {
        json!({ "Document": document, "FeatureTypes": case.features })
    };
    let (status, body) = call(&router, case.operation, &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: a readable page must answer 200, got {status} with {body}",
        case.name
    );
    let blocks = blocks_of(&body);
    let pages = of_type(&blocks, "PAGE");
    assert_eq!(
        pages.len(),
        1,
        "case {:?}: one submitted raster is one PAGE block, got {} of them in {blocks:?}",
        case.name,
        pages.len()
    );
    blocks
}

/// The one PAGE block of those.
fn page_block_of(case: &Case, blocks: &[Value]) -> Value {
    of_type(blocks, "PAGE")
        .first()
        .map(|page| (*page).clone())
        .unwrap_or_else(|| panic!("case {:?}: one submitted raster is one PAGE block", case.name))
}

/// Every row's PAGE box is the extent the row drew, and its polygon is measured over the same
/// pixels: four points inside that box, touching each of its edges.
async fn assert_each_page_is_measured(cases: Vec<Case>) {
    let mut reported: Vec<(&str, Expect, Rect)> = Vec::new();
    for case in cases {
        let blocks = blocks_for(&case).await;
        let page = page_block_of(&case, &blocks);
        let page_box = bbox_of(case.name, &page);
        let tol = case.tolerance / f64::from(RASTER.0.min(RASTER.1));
        let (what, expected) = expected_extent(&case);
        assert_same_extent(case.name, what, &page_box, &expected, tol);

        let polygon = polygon_of(case.name, &page);
        assert_eq!(
            polygon.len(),
            4,
            "case {:?}: the page is outlined by the four corners of what was measured, got \
             {polygon:?}",
            case.name
        );
        let slack = 1.0 / f64::from(RASTER.0.min(RASTER.1));
        for (x, y) in &polygon {
            let point = Rect {
                left: *x,
                top: *y,
                width: 0.0,
                height: 0.0,
            };
            assert!(
                point.within(&page_box, slack),
                "case {:?}: every point of the page's outline lies inside the box around it \
                 {page_box:?}, got ({x}, {y})",
                case.name
            );
        }
        for (edge, touched) in [
            ("left", polygon.iter().any(|(x, _)| (x - page_box.left).abs() <= slack)),
            ("top", polygon.iter().any(|(_, y)| (y - page_box.top).abs() <= slack)),
            (
                "right",
                polygon.iter().any(|(x, _)| (x - page_box.right()).abs() <= slack),
            ),
            (
                "bottom",
                polygon.iter().any(|(_, y)| (y - page_box.bottom()).abs() <= slack),
            ),
        ] {
            assert!(
                touched,
                "case {:?}: the outline is measured over the same pixels as the box, so a point \
                 of it touches the box's {edge} edge; got {polygon:?} in {page_box:?}",
                case.name
            );
        }
        // The page's ink is read INSIDE the sheet that was measured: what lies around it is
        // the ground the sheet was photographed on, no part of any page, so the lines drawn on
        // the sheet are the lines the answer reports. Asserted over the rows whose sheet lies
        // SQUARE with the raster: a sheet out of square leaves the ground in the corners of
        // the box around it, and what the marks in those corners are read as is
        // `crate::turned_sheet_block_geometry`'s assertion rather than this suite's.
        if case.expect == Expect::Sheet && !case.lines.is_empty() && case.shear == 0 {
            let read: Vec<String> = of_type(&blocks, "LINE")
                .iter()
                .map(|line| collapse(block_text(line)))
                .collect();
            let drawn: Vec<String> = case.lines.iter().map(|line| collapse(line)).collect();
            assert_eq!(
                read, drawn,
                "case {:?}: the lines drawn on the sheet are the lines read off it, got {read:?}",
                case.name
            );
        }
        reported.push((case.name, case.expect, page_box));
    }

    // Across the rows: no row passed by reporting what was examined for the page.
    for (case, expect, page_box) in &reported {
        let whole = page_box.width > 0.99 && page_box.height > 0.99;
        assert_eq!(
            whole,
            *expect == Expect::WholeRaster,
            "case {case:?}: a sheet bounded inside a ground is detected over the sheet and a \
             page inside no measured frame over the whole raster, got {page_box:?}"
        );
    }
}

/// RULE: a sheet photographed on a ground that carries no one tone is still measured as the
/// page, over the pixels it covers.
#[tokio::test]
async fn a_page_is_measured_on_a_ground_of_many_tones() {
    let cases: Vec<Case> = measured_cases()
        .into_iter()
        .filter(|case| case.operation == "DetectDocumentText")
        .collect();
    assert!(
        cases.len() > 1,
        "the rule is asserted over a table of rasters, got {} row(s)",
        cases.len()
    );
    assert_each_page_is_measured(cases).await;
}

/// The same rule through the analysis path, which assembles its own response around the same
/// blocks.
#[tokio::test]
async fn the_analysis_path_measures_the_same_page() {
    let cases: Vec<Case> = measured_cases()
        .into_iter()
        .filter(|case| case.operation == "AnalyzeDocument")
        .collect();
    assert!(
        !cases.is_empty(),
        "the analysis path is one of the rows the rule is asserted over"
    );
    assert_each_page_is_measured(cases).await;
}

/// The CONTROLS: what is reported where no sheet inside the raster was bounded on every side.
#[tokio::test]
async fn a_page_inside_no_measured_frame_reports_the_whole_raster() {
    assert_each_page_is_measured(control_cases()).await;
}

/// The same pixels read twice report the same page: the extent is a MEASUREMENT of the
/// submitted raster, so two readings of one raster — each by an emulator of its own, so
/// neither answers out of the other's stored text — agree to the last bit.
#[tokio::test]
async fn two_readings_of_one_textured_raster_report_the_same_page() {
    let case = Case::on("a sheet on a ground of two tones in a pattern", Ground::Pattern);
    let document = raster_document(&raster_of(&case), case.format);
    let request = json!({ "Document": document });

    let mut answers: Vec<Vec<Value>> = Vec::new();
    for _ in 0..2 {
        let router = harness();
        let (status, body) = call(&router, "DetectDocumentText", &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: a readable page must answer 200, got {status} with {body}",
            case.name
        );
        answers.push(blocks_of(&body));
    }

    assert!(
        answers[0].len() > 1,
        "case {:?}: the sheet carries text, so it is read into more than a PAGE block, got {:?}",
        case.name,
        answers[0]
    );
    assert_eq!(
        answers[0], answers[1],
        "case {:?}: two readings of one raster report the same blocks, got {:?} and {:?}",
        case.name, answers[0], answers[1]
    );
}
