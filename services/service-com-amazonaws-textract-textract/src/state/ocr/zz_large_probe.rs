// SPDX-License-Identifier: CC0-1.0

//! How many PAGES a submitted raster container states, which is what a read path takes a
//! document on for ([`super::raster_pages`]).
//!
//! TODO: this file belongs at `src/state/ocr/container_pages.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use image::codecs::tiff::TiffEncoder;
use tiff::encoder::colortype::Gray8;
use tiff::encoder::TiffEncoder as MultiPageEncoder;

use super::*;

/// One page of pixels, as small as a page can be and still carry a mark.
fn page(width: u32, height: u32) -> image::GrayImage {
    image::GrayImage::from_pixel(width, height, image::Luma([255]))
}

/// A TIFF holding `frames` pages, written one frame after another into one container — which
/// is how a scanner, a fax gateway or an image editor writes a multi-page TIFF.
fn tiff_of(frames: usize, (width, height): (u32, u32)) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    {
        let mut encoder = MultiPageEncoder::new(&mut out).expect("a TIFF container opens");
        for _ in 0..frames {
            let pixels = vec![255u8; (width * height) as usize];
            encoder
                .write_image::<Gray8>(width, height, &pixels)
                .expect("a frame is written");
        }
    }
    out.into_inner()
}

/// The same container as `image` itself writes one: a TIFF of a single page.
fn one_page_tiff((width, height): (u32, u32)) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    page(width, height)
        .write_with_encoder(TiffEncoder::new(&mut out))
        .expect("a grey page encodes as a TIFF");
    out.into_inner()
}

/// A page in each of the other raster formats this service reads.
fn encoded(format: ImageFormat, (width, height): (u32, u32)) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    page(width, height)
        .write_to(&mut out, format)
        .expect("a grey page encodes");
    out.into_inner()
}

/// RULE: the pages a raster container states are its own — the FRAMES of a TIFF, and the one
/// page every other raster format this service reads holds.
#[test]
fn a_raster_container_states_the_pages_it_holds() {
    let size = (24u32, 16u32);
    let cases: Vec<(String, Vec<u8>, usize)> = vec![
        ("a TIFF of one frame".to_string(), one_page_tiff(size), 1),
        ("a TIFF of two frames".to_string(), tiff_of(2, size), 2),
        ("a TIFF of three frames".to_string(), tiff_of(3, size), 3),
        ("a TIFF of five frames".to_string(), tiff_of(5, size), 5),
        (
            "a PNG".to_string(),
            encoded(ImageFormat::Png, size),
            1,
        ),
        (
            "a JPEG".to_string(),
            encoded(ImageFormat::Jpeg, size),
            1,
        ),
    ];
    for (case, bytes, pages) in cases {
        let format = raster_format(&bytes)
            .unwrap_or_else(|| panic!("case {case}: the bytes name a raster format"));
        assert_eq!(
            raster_pages(&bytes, format),
            Some(pages),
            "case {case}: the container states the pages it holds"
        );
    }
}

/// RULE: a document of more pages than a read path processes is refused for the pages it holds,
/// whichever of them the container carries; a document inside that count is taken on.
#[test]
fn a_container_of_more_pages_than_the_path_reads_is_refused() {
    let size = (24u32, 16u32);
    let cases: Vec<(String, Vec<u8>, bool)> = vec![
        ("a TIFF of one frame".to_string(), one_page_tiff(size), true),
        ("a TIFF of two frames".to_string(), tiff_of(2, size), false),
        ("a TIFF of four frames".to_string(), tiff_of(4, size), false),
        ("a PNG".to_string(), encoded(ImageFormat::Png, size), true),
    ];
    for (case, bytes, synchronous) in cases {
        let taken = crate::state::pages_within(&bytes, crate::state::Reads::OnePage);
        assert_eq!(
            taken.is_ok(),
            synchronous,
            "case {case}: a synchronous path takes on a single-page document and no other, got \
             {taken:?}"
        );
        if let Err(reason) = taken {
            assert_eq!(
                reason,
                crate::state::Unreadable::UnsupportedFormat,
                "case {case}: the refusal is the one this service states for a document it does \
                 not process"
            );
        }
        // Every one of them is inside what an asynchronous job reads.
        assert!(
            crate::state::pages_within(&bytes, crate::state::Reads::EveryPage).is_ok(),
            "case {case}: an asynchronous job reads a document of many pages"
        );
    }
}
