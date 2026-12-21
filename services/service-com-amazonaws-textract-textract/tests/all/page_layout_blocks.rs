// SPDX-License-Identifier: CC0-1.0

//! What the LAYOUT of a page is: the `LAYOUT_*` blocks `AnalyzeDocument` answers a request that
//! asks for the `LAYOUT` feature with.
//!
//! THE RULE UNDER TEST: `AnalyzeDocumentRequest$FeatureTypes` documents "Add LAYOUT to the list
//! to return information about the layout of the document", and `Block$BlockType` names what
//! each of the layout blocks is — "`LAYOUT_TITLE` - The main title of the document",
//! "`LAYOUT_HEADER` - Text located in the top margin", "`LAYOUT_FOOTER` - Text located in the
//! bottom margin", "`LAYOUT_SECTION_HEADER` - The titles of sections within a document",
//! "`LAYOUT_PAGE_NUMBER` - The page number of the documents", "`LAYOUT_LIST` - Any information
//! grouped together in list form", "`LAYOUT_TABLE` - Indicates the location of a table",
//! "`LAYOUT_KEY_VALUE` - Indicates the location of form key-values" and "`LAYOUT_TEXT` - Text
//! that is present typically as a part of paragraphs". So each of them is a RUN OF THE PAGE'S
//! OWN LINES, named for the part the page sets that run as, and the request is answered — or
//! refused — on the document's own merits, like any other request this operation serves:
//! `NotImplemented` is not among the errors the operation models.
//!
//! The table spans what the rule generalises over: WHICH part of a page's layout a run of lines
//! is (a title, a section heading, a paragraph, a list, a table, a labelled field, a page
//! number, the matter of the top margin), over a page that carries every one of them, and the
//! answer the feature gets on a document that can be read against one that cannot.

use serde_json::{json, Value};

use service_com_amazonaws_textract_textract::ops::types::Block;
use service_com_amazonaws_textract_textract::state;

use crate::document_extraction::{blocks_of, call, error_code, error_message, harness, of_type};
use crate::raster_documents::{raster_document, render, Paper};

/// The sentence Amazon Textract states `UnsupportedDocumentException` with: fixed text, with no
/// part of it taken from the request.
const UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE: &str = "Request has unsupported document format";

/// A document whose bytes open like a PDF and whose page tree holds no page at all: a document
/// no page can be read out of, which is what the layout of a page is asked for ON.
const ZERO_PAGE_PDF: &[u8] = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n%%EOF\n";

/// How tall the page below sets the lines of its BODY, as a fraction of the page.
const BODY: f32 = 0.02;

/// One line of the page the derivation is asserted over: its text, where its top edge sits on
/// the page, how tall the page sets it, and which part of the page's layout it belongs to.
struct Row {
    text: &'static str,
    top: f32,
    height: f32,
    part: &'static str,
}

/// The page the derivation is asserted over: every part of a document's layout, each set where
/// a document sets it.
fn rows() -> Vec<Row> {
    vec![
        // The running header: one line in the band at the top of the page, clear of the body.
        Row {
            text: "SIMPARITY LEDGER",
            top: 0.01,
            height: BODY,
            part: "LAYOUT_HEADER",
        },
        // The main title: set larger than the body, above the text it heads.
        Row {
            text: "QUARTERLY REPORT",
            top: 0.14,
            height: 0.04,
            part: "LAYOUT_TITLE",
        },
        // A paragraph: two lines with no blank line between them.
        Row {
            text: "THE LEDGER CARRIES EVERY ENTRY",
            top: 0.26,
            height: BODY,
            part: "LAYOUT_TEXT",
        },
        Row {
            text: "OF THE QUARTER IT REPORTS",
            top: 0.29,
            height: BODY,
            part: "LAYOUT_TEXT",
        },
        // The heading of a section: set larger than the body, past the title.
        Row {
            text: "HOLDINGS",
            top: 0.36,
            height: 0.04,
            part: "LAYOUT_SECTION_HEADER",
        },
        // A list: a run of lines each opening with a mark of its own.
        Row {
            text: "- APPLE",
            top: 0.45,
            height: BODY,
            part: "LAYOUT_LIST",
        },
        Row {
            text: "- BRICK",
            top: 0.48,
            height: BODY,
            part: "LAYOUT_LIST",
        },
        // A table: a run of rows of cells.
        Row {
            text: "ITEM\tPRICE",
            top: 0.56,
            height: BODY,
            part: "LAYOUT_TABLE",
        },
        Row {
            text: "WIDGET\t1250.00",
            top: 0.59,
            height: BODY,
            part: "LAYOUT_TABLE",
        },
        // A labelled field: the key and the value of a form.
        Row {
            text: "ACCOUNT NUMBER: 48213",
            top: 0.67,
            height: BODY,
            part: "LAYOUT_KEY_VALUE",
        },
        // The page number, in the band at the foot of the page.
        Row {
            text: "PAGE 1 OF 2",
            top: 0.95,
            height: BODY,
            part: "LAYOUT_PAGE_NUMBER",
        },
    ]
}

/// The document those rows describe: the text of the page, and where each of its lines was
/// measured on it.
fn content(rows: &[Row]) -> state::DocumentContent {
    let page: String = rows
        .iter()
        .map(|row| format!("{}\n", row.text))
        .collect::<Vec<String>>()
        .concat();
    let lines: Vec<state::ocr::MeasuredLine> = rows
        .iter()
        .map(|row| {
            let words: Vec<&str> = row.text.split_whitespace().collect();
            let step = 0.5 / words.len().max(1) as f32;
            state::ocr::MeasuredLine {
                confidence: 90.0,
                words: words
                    .iter()
                    .enumerate()
                    .map(|(at, _)| state::ocr::MeasuredWord {
                        marks: state::ocr::Marks::of_rect(state::ocr::Rect {
                            left: 0.1 + step * at as f32,
                            top: row.top,
                            width: step,
                            height: row.height,
                        }),
                        confidence: 90.0,
                    })
                    .collect(),
            }
        })
        .collect();
    state::DocumentContent {
        pages: vec![page],
        confidence: 90.0,
        measured: vec![state::MeasuredPage {
            lines,
            rotation: 0.0,
            page: state::ocr::Marks::of_rect(state::ocr::Rect {
                left: 0.0,
                top: 0.0,
                width: 1.0,
                height: 1.0,
            }),
        }],
    }
}

/// The `Text` of the `LINE` blocks a layout block names as its children, in the order it names
/// them.
fn children_of(blocks: &[Block], block: &Block) -> Vec<String> {
    let ids: Vec<&str> = block
        .relationships
        .as_ref()
        .map(|relationships| {
            relationships
                .iter()
                .filter(|relationship| relationship.r#type.as_deref() == Some("CHILD"))
                .filter_map(|relationship| relationship.ids.as_ref())
                .flatten()
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default();
    ids.iter()
        .filter_map(|id| {
            blocks
                .iter()
                .find(|held| held.id.as_deref() == Some(id) && held.block_type.as_deref() == Some("LINE"))
        })
        .map(|line| line.text.clone().unwrap_or_default())
        .collect()
}

/// RULE: the layout blocks of a page are the runs of its own lines, each named for the part the
/// page sets that run as, and each naming exactly the lines of its run.
#[test]
fn every_part_of_a_page_is_reported_as_the_layout_block_it_is() {
    let rows = rows();
    let content = content(&rows);
    let blocks = state::blocks(
        "a-document-key",
        &content,
        state::FeatureSet {
            forms: false,
            tables: false,
            layout: true,
        },
    );
    // What the page lays out, group by group: the part, and the lines of that group.
    let mut expected: Vec<(&str, Vec<String>)> = Vec::new();
    for row in &rows {
        match expected.last_mut() {
            Some((part, lines)) if *part == row.part => lines.push(row.text.to_string()),
            _ => expected.push((row.part, vec![row.text.to_string()])),
        }
    }
    let layout: Vec<&Block> = blocks
        .iter()
        .filter(|block| {
            block
                .block_type
                .as_deref()
                .is_some_and(|kind| kind.starts_with("LAYOUT_"))
        })
        .collect();
    let reported: Vec<(String, Vec<String>)> = layout
        .iter()
        .map(|block| {
            (
                block.block_type.clone().unwrap_or_default(),
                children_of(&blocks, block),
            )
        })
        .collect();
    let wanted: Vec<(String, Vec<String>)> = expected
        .iter()
        .map(|(part, lines)| ((*part).to_string(), lines.clone()))
        .collect();
    assert_eq!(
        reported, wanted,
        "the page's layout must be its own runs of lines, each named for the part it is"
    );
    // Every layout block carries where it was measured and what it was read with, and the PAGE
    // block names it as one of the blocks detected on the page.
    let page = of_type_owned(&blocks, "PAGE");
    let page_children: Vec<&str> = page
        .first()
        .and_then(|page| page.relationships.as_ref())
        .map(|relationships| {
            relationships
                .iter()
                .filter(|relationship| relationship.r#type.as_deref() == Some("CHILD"))
                .filter_map(|relationship| relationship.ids.as_ref())
                .flatten()
                .map(String::as_str)
                .collect()
        })
        .unwrap_or_default();
    for block in &layout {
        let kind = block.block_type.clone().unwrap_or_default();
        assert!(
            block.geometry.is_some(),
            "case {kind}: a layout block reports where it was measured"
        );
        assert!(
            block.confidence.is_some_and(|score| score > 0.0),
            "case {kind}: a layout block reports the score its own characters were read with"
        );
        assert!(
            block
                .id
                .as_deref()
                .is_some_and(|id| page_children.contains(&id)),
            "case {kind}: the PAGE block names every block detected on the page"
        );
    }
}

/// The blocks of `kind`, as this suite reads them off a derived list.
fn of_type_owned<'a>(blocks: &'a [Block], kind: &str) -> Vec<&'a Block> {
    blocks
        .iter()
        .filter(|block| block.block_type.as_deref() == Some(kind))
        .collect()
}

/// RULE, over the wire: a request that asks for the layout of a document is answered on the
/// document's own merits — read when a page can be read out of it, and refused with
/// `UnsupportedDocumentException` when none can — whichever features it asks for.
#[tokio::test]
async fn the_layout_feature_is_answered_on_the_documents_own_merits() {
    let router = harness();
    let page = render(
        &["QUARTERLY REPORT", "ACCOUNT NUMBER: 48213"],
        Paper {
            scale: 4,
            ..Paper::plain()
        },
    );
    // Every feature list that asks for the layout, alone and beside the other derived
    // features: the layout of a page is the same layout whichever of them it is asked with.
    let feature_lists: Vec<Value> = vec![
        json!(["LAYOUT"]),
        json!(["LAYOUT", "TABLES"]),
        json!(["FORMS", "LAYOUT"]),
    ];
    for features in feature_lists {
        let case = format!("a readable page with FeatureTypes {features}");
        let (status, body) = call(
            &router,
            "AnalyzeDocument",
            &json!({
                "Document": raster_document(&page, image::ImageFormat::Png),
                "FeatureTypes": features,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: a readable document must be read, got {status} with {body}"
        );
        assert_eq!(
            body["DocumentMetadata"]["Pages"].as_u64(),
            Some(1),
            "case {case}: one raster is one page, got {body}"
        );
        let blocks = blocks_of(&body);
        assert_eq!(
            of_type(&blocks, "PAGE").len(),
            1,
            "case {case}: the page itself is reported once, got {blocks:?}"
        );
        let layout: Vec<&Value> = blocks
            .iter()
            .filter(|block| {
                block
                    .get("BlockType")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.starts_with("LAYOUT_"))
            })
            .collect();
        assert!(
            !layout.is_empty(),
            "case {case}: a page of text lays its lines out in parts, got {blocks:?}"
        );
        // Every layout block names the LINE blocks of its own run.
        let line_ids: Vec<&str> = of_type(&blocks, "LINE")
            .iter()
            .filter_map(|line| line.get("Id").and_then(Value::as_str))
            .collect();
        for block in layout {
            let kind = block
                .get("BlockType")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let children: Vec<&str> = block
                .get("Relationships")
                .and_then(Value::as_array)
                .map(|relationships| {
                    relationships
                        .iter()
                        .filter(|relationship| {
                            relationship.get("Type").and_then(Value::as_str) == Some("CHILD")
                        })
                        .filter_map(|relationship| relationship.get("Ids").and_then(Value::as_array))
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                !children.is_empty()
                    && children.iter().all(|child| line_ids.contains(child)),
                "case {case}: the {kind} block names the lines of its own run, got {block}"
            );
        }
    }

    // The other side of the same rule: the layout of a document no page can be read out of is
    // refused exactly as every other read of it is.
    let (status, body) = call(
        &router,
        "AnalyzeDocument",
        &json!({
            "Document": { "Bytes": aws_smithy_types::base64::encode(ZERO_PAGE_PDF) },
            "FeatureTypes": ["LAYOUT"],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a document no page can be read out of must be refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "UnsupportedDocumentException",
        "expected UnsupportedDocumentException, got {body}"
    );
    assert_eq!(
        error_message(&body),
        UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE,
        "expected the message {UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE:?}, got {:?}",
        error_message(&body)
    );
}
