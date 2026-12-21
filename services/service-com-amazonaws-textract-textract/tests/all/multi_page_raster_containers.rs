// SPDX-License-Identifier: CC0-1.0

//! How many PAGES a submitted document holds, and which read path takes it on, end to end over
//! the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: Textract.<Operation>`).
//!
//! THE RULE UNDER TEST: Amazon Textract splits its page ceiling by PATH — a synchronous
//! operation takes a SINGLE-PAGE document, while an asynchronous job reads a document of many
//! pages — and how many pages a document holds is a fact the submitted CONTAINER states: the
//! frames of a TIFF, which a multi-page TIFF chains one after another, and the page tree of a
//! PDF. So a document whose container states more pages than the path reading it processes is
//! refused from that count, before a page of it is selected: `UnsupportedDocumentException`
//! (HTTP 400) with the one sentence the service states for a document it does not process, and
//! no result of any kind — never a reading of the first page reported as a one-page document,
//! which loses every page after it while telling the caller the document had one.
//!
//! The table spans what the rule generalises over: how many pages the container holds (one,
//! two, three), the raster format it holds them in (a TIFF against the single-page formats), the
//! OPERATION that read it — every synchronous path that takes a document, and the asynchronous
//! one, whose ceiling is its own — and, for `AnalyzeID`, WHERE in `DocumentPages` the multi-page
//! entry stands, since each entry of that list is one page of an identity document in its own
//! right.

use image::codecs::tiff::TiffEncoder;
use serde_json::{json, Value};
use tiff::encoder::colortype::Gray8;
use tiff::encoder::TiffEncoder as MultiPageEncoder;

use crate::document_extraction::{error_code, error_message};
use crate::raster_documents::{encode, render, Paper};
use crate::s3_sourced_documents::{call, emulator, given_bucket, given_object, BUCKET};

/// The sentence Amazon Textract states `UnsupportedDocumentException` with: fixed text, with no
/// part of it taken from the request.
const UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE: &str = "Request has unsupported document format";

/// One page of real pixels, as the pages of the containers below are drawn.
fn drawn_page() -> image::GrayImage {
    render(
        &["SIMPARITY LEDGER", "Account Number: 48213"],
        Paper {
            scale: 4,
            ..Paper::plain()
        },
    )
}

/// A TIFF holding `frames` pages, written one frame after another into one container — which is
/// how a scanner, a fax gateway or an image editor writes a multi-page TIFF.
fn multi_page_tiff(frames: usize) -> Vec<u8> {
    let page = drawn_page();
    let (width, height) = (page.width(), page.height());
    let pixels = page.into_raw();
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut encoder = MultiPageEncoder::new(&mut out).expect("a TIFF container opens");
        for _ in 0..frames {
            encoder
                .write_image::<Gray8>(width, height, &pixels)
                .expect("a frame is written");
        }
    }
    out.into_inner()
}

/// The same page as a TIFF of ONE frame, written the way `image` itself writes one.
fn one_page_tiff() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    drawn_page()
        .write_with_encoder(TiffEncoder::new(&mut out))
        .expect("a grey page encodes as a TIFF");
    out.into_inner()
}

/// The document member these bytes are submitted in.
fn inline(bytes: &[u8]) -> Value {
    json!({ "Bytes": aws_smithy_types::base64::encode(bytes) })
}

/// One row of the container table: the bytes, and whether a synchronous path takes it on.
struct Container {
    name: &'static str,
    bytes: Vec<u8>,
    /// Whether the container states a single page, which is what a synchronous operation reads.
    one_page: bool,
}

fn containers() -> Vec<Container> {
    vec![
        Container {
            name: "a TIFF of one frame",
            bytes: one_page_tiff(),
            one_page: true,
        },
        Container {
            name: "a PNG",
            bytes: encode(&drawn_page(), image::ImageFormat::Png),
            one_page: true,
        },
        Container {
            name: "a JPEG",
            bytes: encode(&drawn_page(), image::ImageFormat::Jpeg),
            one_page: true,
        },
        Container {
            name: "a TIFF of two frames",
            bytes: multi_page_tiff(2),
            one_page: false,
        },
        Container {
            name: "a TIFF of three frames",
            bytes: multi_page_tiff(3),
            one_page: false,
        },
    ]
}

/// Every synchronous request a document is submitted through, with the member each carries it
/// in: `AnalyzeID` takes a LIST of pages, and the multi-page entry is submitted both alone and
/// after a legal one-page entry.
fn synchronous_requests(bytes: &[u8]) -> Vec<(&'static str, String, Value)> {
    let document = inline(bytes);
    vec![
        (
            "DetectDocumentText",
            "Document".to_string(),
            json!({ "Document": document.clone() }),
        ),
        (
            "AnalyzeDocument",
            "Document".to_string(),
            json!({ "Document": document.clone(), "FeatureTypes": ["TABLES"] }),
        ),
        (
            "AnalyzeExpense",
            "Document".to_string(),
            json!({ "Document": document.clone() }),
        ),
        (
            "AnalyzeID",
            "the only entry of DocumentPages".to_string(),
            json!({ "DocumentPages": [document.clone()] }),
        ),
        (
            "AnalyzeID",
            "the second entry of DocumentPages".to_string(),
            json!({ "DocumentPages": [inline(&one_page_tiff()), document] }),
        ),
    ]
}

/// RULE: a synchronous read path takes on a document whose container states ONE page and
/// refuses one that states more, with the refusal the service states for a document it does not
/// process.
#[tokio::test]
async fn a_synchronous_path_refuses_a_container_of_more_than_one_page() {
    let router = emulator();
    for container in containers() {
        for (operation, member, request) in synchronous_requests(&container.bytes) {
            let case = format!("{} as {member} / {operation}", container.name);
            let (status, body) = call(&router, operation, &request).await;
            if container.one_page {
                assert_eq!(
                    status, 200,
                    "case {case}: a single-page document must be read, got {status} with {body}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case}: a document of more pages than a synchronous operation reads must \
                 be refused, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "UnsupportedDocumentException",
                "case {case}: expected UnsupportedDocumentException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE,
                "case {case}: expected the message {UNSUPPORTED_DOCUMENT_FORMAT_MESSAGE:?}, got \
                 {:?}",
                error_message(&body)
            );
            assert!(
                body.get("DocumentMetadata").is_none()
                    && body.get("Blocks").is_none()
                    && body.get("IdentityDocuments").is_none()
                    && body.get("ExpenseDocuments").is_none(),
                "case {case}: a refusal carries no result and no metadata about the document it \
                 refused, got {body}"
            );
        }
    }
}

/// RULE, on the other side of the same ceiling: the ASYNCHRONOUS path reads a document of many
/// pages, so a container the synchronous paths refuse for its page count is one it takes on.
#[tokio::test]
async fn an_asynchronous_job_takes_on_a_container_of_several_pages() {
    let router = emulator();
    given_bucket(&router).await;
    for (index, container) in containers().iter().enumerate() {
        let key = format!("container-{index}");
        given_object(&router, &key, &container.bytes).await;
        let case = format!("{} through StartDocumentTextDetection", container.name);
        let (status, body) = call(
            &router,
            "StartDocumentTextDetection",
            &json!({ "DocumentLocation": { "S3Object": { "Bucket": BUCKET, "Name": key } } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: an asynchronous job reads a document of many pages, so the submit is \
             taken on, got {status} with {body}"
        );
        assert!(
            body["JobId"].as_str().is_some_and(|job| !job.is_empty()),
            "case {case}: an accepted submit answers with a JobId, got {body}"
        );
    }
}
