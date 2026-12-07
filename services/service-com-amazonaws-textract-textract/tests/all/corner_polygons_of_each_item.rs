// SPDX-License-Identifier: CC0-1.0

//! What a block's `Geometry$Polygon` NAMES: the four CORNERS of the quadrilateral the
//! recognized item covers, each one a corner of that block's own `BoundingBox` for an item
//! read along the page's own rows, listed clockwise from the corner the item was read from.
//!
//! The rule under test, over a table of drawn pages rather than one recorded page.
//! `Geometry$BoundingBox` is "an axis-aligned COARSE representation of the location of the
//! recognized item on the document page" and `Geometry$Polygon` is, "within the bounding
//! box, a FINE-GRAINED polygon around the recognized item", so the two describe ONE item at
//! two grains: the box is the axis-aligned rectangle around it, and the polygon is the
//! quadrilateral it covers. The grain the polygon adds is therefore that quadrilateral's own
//! SKEW against the page's axes — nothing else — so an item whose quadrilateral is square
//! with the page reports exactly the four corners of its own box, in the order its leading
//! corner puts them: `Polygon[0]` is the corner the item was READ from (the top-left one for
//! a page read as submitted, and the corner a quarter turn started at for a page read
//! turned), then round the item clockwise. Every item of a page read along its own rows is
//! such an item — a `LINE`, a `WORD`, a `KEY_VALUE_SET`, a `TABLE`, a `CELL` — and so is the
//! `PAGE` of a page submitted AS a page.
//!
//! What a client does with that is index it: `Polygon[0]` is taken for the item's leading
//! corner when a crop, a redaction box or a click-to-source highlight is drawn, and the
//! quadrilateral is drawn point by point. A polygon that names an interior point of the box
//! instead — the apex of some glyph inside the item — draws a transposed quadrilateral and
//! puts the leading corner inside the item.
//!
//! The rows differ along what the rule generalises over: how many lines and words the page
//! carries, where on the page the ink sits, the size it is drawn at, the polarity of the ink,
//! the coding the raster arrives in, the quarter turn the page is submitted at, and the read
//! path (`DetectDocumentText`, and `AnalyzeDocument` for `FORMS` and for `TABLES`, so the
//! analysis-only blocks are held to the same rule).
//!
//! Every page here is DRAWN in this suite, so what is asserted is the geometry of the ink
//! that was really put on it and never a recorded answer. `crate::block_outlines` pins the
//! same rule against the inscription invariant,
//! `crate::sheet_outline_and_line_extent` owns its other half — a sheet photographed out of
//! square with the frame around it covers a quadrilateral its box does NOT state, and
//! outlines that — and `crate::turned_sheet_block_geometry` owns the starting corner of a
//! page read at a turn on such a sheet.

use image::ImageFormat;
use serde_json::{json, Value};

use crate::block_geometry::{bbox_of, polygon_of, Rect};
use crate::document_extraction::{
    assert_block_graph, block_id, block_type, blocks_of, call, drawn_lines, harness, of_type,
};
use crate::page_block_extent::{corners_of, turned};
use crate::raster_documents::{raster_document, render, Paper};

/// One row of the table: the page that is drawn, how it is drawn, the quarter turns it is
/// submitted at, and the read path it is read through.
struct Case {
    name: &'static str,
    lines: Vec<String>,
    paper: Paper,
    /// Clockwise quarter turns applied to the drawn page before it is submitted, which is
    /// what decides the corner every polygon of the answer starts at.
    turns: u8,
    format: ImageFormat,
    operation: &'static str,
    /// The `FeatureTypes` an `AnalyzeDocument` row asks for; empty for text detection.
    features: Vec<&'static str>,
}

fn lines(text: &str) -> Vec<String> {
    drawn_lines(text)
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "three lines of printed text",
            lines: lines("SIMPARITY LEDGER\nAccount Number: 48213\nTotal Due 1250.00"),
            paper: Paper::plain(),
            turns: 0,
            format: ImageFormat::Png,
            operation: "DetectDocumentText",
            features: Vec::new(),
        },
        Case {
            name: "one word, which no space divides, drawn large and far from the corner",
            lines: lines("SIMPARITY"),
            paper: Paper {
                scale: 4,
                margin: 28,
                ..Paper::plain()
            },
            turns: 0,
            format: ImageFormat::Png,
            operation: "DetectDocumentText",
            features: Vec::new(),
        },
        Case {
            name: "light ink on a dark page in a lossy coding",
            lines: lines("TOTAL 1250.00\nPAID 0.00"),
            paper: Paper {
                scale: 3,
                margin: 11,
                background: 14,
                ink: 242,
                ..Paper::plain()
            },
            turns: 0,
            format: ImageFormat::Jpeg,
            operation: "DetectDocumentText",
            features: Vec::new(),
        },
        Case {
            name: "a page submitted a quarter turn clockwise",
            lines: lines("SIMPARITY LEDGER\nTotal Due 1250.00"),
            paper: Paper::plain(),
            turns: 1,
            format: ImageFormat::Png,
            operation: "DetectDocumentText",
            features: Vec::new(),
        },
        Case {
            name: "a page submitted upside down",
            lines: lines("SIMPARITY LEDGER\nTotal Due 1250.00"),
            paper: Paper::plain(),
            turns: 2,
            format: ImageFormat::Png,
            operation: "DetectDocumentText",
            features: Vec::new(),
        },
        Case {
            name: "a page submitted three quarters of a turn, analysed for forms",
            lines: lines("Account Number: 48213\nTotal Due 1250.00"),
            paper: Paper::plain(),
            turns: 3,
            format: ImageFormat::Png,
            operation: "AnalyzeDocument",
            features: vec!["FORMS"],
        },
        Case {
            name: "a labelled page analysed for forms",
            lines: lines("Account Number: 48213\nTotal Due 1250.00"),
            paper: Paper {
                scale: 3,
                margin: 9,
                ..Paper::plain()
            },
            turns: 0,
            format: ImageFormat::Png,
            operation: "AnalyzeDocument",
            features: vec!["FORMS"],
        },
        Case {
            name: "a page carrying a table, analysed for tables",
            lines: lines("Item\tPrice\nPen\t2.50\nPad\t11.75"),
            paper: Paper::plain(),
            turns: 0,
            format: ImageFormat::Png,
            operation: "AnalyzeDocument",
            features: vec!["TABLES"],
        },
    ]
}

/// What the `Polygon` of an item square with the page must be: the corners of its own box,
/// started at the corner a page read at `turns` quarter turns was read from.
fn expected_polygon(rect: &Rect, turns: usize) -> Vec<(f64, f64)> {
    let corners = corners_of(rect);
    (0..corners.len())
        .map(|step| corners[(step + turns) % corners.len()])
        .collect()
}

/// The quarter turns the page's characters were read at, as the `WORD` blocks report them in
/// `Geometry$RotationAngle` — asserted to be the turn the row SUBMITTED its page at, so the
/// corner the polygons are expected to start from is this suite's own and not the answer's.
fn read_turns(case: &Case, blocks: &[Value]) -> usize {
    let angle = of_type(blocks, "WORD")
        .first()
        .and_then(|word| {
            word.get("Geometry")
                .and_then(|geometry| geometry.get("RotationAngle"))
                .and_then(Value::as_f64)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: a WORD block must report its RotationAngle",
                case.name
            )
        });
    let submitted = f64::from(u16::from(case.turns % 4)) * 90.0;
    assert!(
        (angle - submitted).abs() < 1e-6,
        "case {:?}: the page was drawn upright and submitted at {submitted}°, so its words were \
         read at that turn, got {angle}",
        case.name
    );
    usize::from(case.turns % 4)
}

/// The blocks one row comes back with, over an emulator of its own.
async fn blocks_of_case(case: &Case) -> Vec<Value> {
    let drawn: Vec<&str> = case.lines.iter().map(String::as_str).collect();
    let page = turned(&render(&drawn, case.paper), case.turns);
    let document = raster_document(&page, case.format);
    let request = if case.features.is_empty() {
        json!({ "Document": document })
    } else {
        json!({ "Document": document, "FeatureTypes": case.features })
    };
    let router = harness();
    let (status, body) = call(&router, case.operation, &request).await;
    assert_eq!(
        status, 200,
        "case {:?}: a readable page must answer 200, got {status} with {body}",
        case.name
    );
    let blocks = blocks_of(&body);
    assert_block_graph(case.name, &body, &blocks, None);
    assert!(
        !of_type(&blocks, "WORD").is_empty(),
        "case {:?}: the page carries ink, so it must come back with WORD blocks, got {blocks:?}",
        case.name
    );
    blocks
}

/// RULE: every block of the answer outlines its item with the four corners of that item's own
/// box, clockwise from the corner the item was read from.
#[tokio::test]
async fn every_block_outlines_its_item_with_that_items_own_corners() {
    for case in cases() {
        let blocks = blocks_of_case(&case).await;
        let turns = read_turns(&case, &blocks);

        for block in &blocks {
            let rect = bbox_of(case.name, block);
            let polygon = polygon_of(case.name, block);
            let expected = expected_polygon(&rect, turns);
            assert_eq!(
                polygon.len(),
                4,
                "case {:?}: the {} block {} outlines its item with four points, got \
                 {polygon:?}",
                case.name,
                block_type(block),
                block_id(block)
            );
            // Each point is one of the box's own corners, and they are the FOUR of them in
            // the order the leading corner puts them: no point lies inside an edge, and no
            // corner is named twice or skipped.
            for (index, (point, want)) in polygon.iter().zip(expected.iter()).enumerate() {
                assert!(
                    (point.0 - want.0).abs() < 1e-6 && (point.1 - want.1).abs() < 1e-6,
                    "case {:?}: the {} block {} was read at {}°, so point {index} of its \
                     Polygon is the corner {want:?} of its own BoundingBox {rect:?}, got \
                     {point:?} in {polygon:?}",
                    case.name,
                    block_type(block),
                    block_id(block),
                    turns * 90
                );
            }
        }
    }
}

/// RULE, the consequence a client reads the list by: `Polygon[0]` is the corner the item was
/// read from, so for a page read as it was submitted it is the item's top-left corner and the
/// list runs clockwise from there, while a page read at a turn starts at the corner that turn
/// started at and keeps the same traversal.
#[tokio::test]
async fn the_first_point_is_the_corner_the_item_was_read_from() {
    for case in cases() {
        let blocks = blocks_of_case(&case).await;
        let turns = read_turns(&case, &blocks);

        for block in &blocks {
            let rect = bbox_of(case.name, block);
            let polygon = polygon_of(case.name, block);
            let leading = corners_of(&rect)[turns % 4];
            assert!(
                (polygon[0].0 - leading.0).abs() < 1e-6 && (polygon[0].1 - leading.1).abs() < 1e-6,
                "case {:?}: the {} block {} was read at {}°, so the first point of its Polygon \
                 is the corner {leading:?} it was read from, got {:?} in {polygon:?} around \
                 {rect:?}",
                case.name,
                block_type(block),
                block_id(block),
                turns * 90,
                polygon[0]
            );
            // Clockwise from there: the next point shares one coordinate with it and differs
            // in the other, three times round, which only a traversal of the quadrilateral
            // does — a diagonal pairing does not. An item of no extent at all has one corner
            // four times over and nothing to traverse, so it is left to the check above.
            if rect.width <= 1e-6 || rect.height <= 1e-6 {
                continue;
            }
            for index in 0..polygon.len() {
                let (here, next) = (polygon[index], polygon[(index + 1) % polygon.len()]);
                let shares_x = (here.0 - next.0).abs() < 1e-6;
                let shares_y = (here.1 - next.1).abs() < 1e-6;
                assert!(
                    shares_x != shares_y,
                    "case {:?}: the {} block {} traverses its quadrilateral edge by edge, so \
                     point {index} {here:?} and the next {next:?} share exactly one \
                     coordinate, got {polygon:?}",
                    case.name,
                    block_type(block),
                    block_id(block)
                );
            }
        }
    }
}
