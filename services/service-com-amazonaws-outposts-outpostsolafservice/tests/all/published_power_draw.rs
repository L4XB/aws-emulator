// SPDX-License-Identifier: CC0-1.0

//! Cover for the PRECISION the published power draw of a hardware configuration
//! reaches the wire at, driven over the wire through the same front door as every
//! other suite (the harness in [`crate::site_and_outpost_lifecycle`]).
//!
//! The rule under test, stated once and then exercised over a SET of inputs:
//! `CatalogItem$PowerKva` targets `CatalogItemPowerKva`, which
//! `smithy_query(query="shape", shape="CatalogItemPowerKva")` reports as a `float` —
//! a SINGLE-PRECISION number. The figure the catalog publishes for a configuration is
//! therefore held and reported at single precision: the number a read carries narrows
//! back to exactly the published single-precision figure, it sits within half a
//! single-precision step of the decimal that figure is written as, and every read of
//! one published configuration reports that one figure (the single-item read and the
//! catalog listing agree).
//!
//! A decimal that lies strictly between two adjacent single-precision values is
//! consequently not a figure this member can carry at all: what a `float` holds is the
//! nearest single-precision value, and that value is what every read reports.
//!
//! The comparison is made at the member's OWN precision rather than on the double a
//! JSON number parses to, because the number in the body is a rendering of a
//! single-precision value and a double parsed back out of it is only as exact as the
//! parser that read it.

use std::collections::BTreeMap;

use serde_json::Value;

use service_com_amazonaws_outposts_outpostsolafservice::state::catalog_item_catalog;

use crate::site_and_outpost_lifecycle::{segment, text, Outposts};

/// The modelled `MaxResults1000` maximum (range 1..1000), so one call exhausts the
/// catalog.
const WHOLE_CATALOG: &str = "?MaxResults=1000";

/// Published power draws, in kVA, whose decimal is NOT a single-precision value, with
/// the configuration each is published for.
///
/// Source: the figures the service's own published catalog carries for these codes
/// (`CatalogConfiguration::power_kva`). Each row spans a different decimal shape — two
/// and three decimal places, a figure below and above ten kVA, and a figure that ends
/// in a tenth — and none of them is exactly representable in single precision, which
/// is what makes the single-precision rendering observable at all.
const PUBLISHED_POWER_DRAWS: &[(&str, f64)] = &[
    ("OR-FWTFFXJ", 6.39),
    ("OR-H2X6KJ3", 14.162),
    ("OR-HSZHMMF", 14.53),
    ("OR-O5R8AD6", 13.16),
    ("OR-J5QK9WN", 15.6),
];

/// The `CatalogItems` of one answer.
fn items(output: &Value) -> Vec<Value> {
    output
        .get("CatalogItems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The whole published catalog as a lookup from published code to the item published
/// under it.
async fn catalog(outposts: &Outposts) -> BTreeMap<String, Value> {
    items(
        &outposts
            .ok("GET", &format!("/catalog/items{WHOLE_CATALOG}"), None)
            .await,
    )
    .iter()
    .map(|item| (text(item, "CatalogItemId"), item.clone()))
    .collect()
}

/// `GetCatalogItem` for one published code, requiring HTTP 200.
async fn get_item(outposts: &Outposts, sku: &str) -> Value {
    outposts
        .ok("GET", &format!("/catalog/item/{}", segment(sku)), None)
        .await
        .get("CatalogItem")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The `PowerKva` one reported item carries.
fn power_kva(item: &Value) -> Option<f64> {
    item.get("PowerKva").and_then(Value::as_f64)
}

/// Over the WHOLE published catalog: the figure a read carries is the published
/// single-precision figure, and the single-item read reports the same one.
#[tokio::test]
async fn every_published_power_draw_is_its_single_precision_figure() {
    let outposts = Outposts::new();
    let published = catalog(&outposts).await;
    let configurations = catalog_item_catalog();

    assert!(
        !configurations.is_empty(),
        "the catalog must publish configurations to read a power draw of"
    );
    for record in &configurations {
        let case = record
            .item
            .catalog_item_id
            .clone()
            .unwrap_or_else(|| panic!("every published configuration carries its code"));
        let figure = record
            .item
            .power_kva
            .unwrap_or_else(|| panic!("case {case:?}: must publish a power draw"));
        let item = published
            .get(&case)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this code"));
        let reported = power_kva(item)
            .unwrap_or_else(|| panic!("case {case:?}: must report PowerKva, got {item:?}"));
        assert_eq!(
            (reported as f32).to_bits(),
            figure.to_bits(),
            "case {case:?}: the reported figure must narrow back to the published \
             single-precision one {figure}, got {reported}"
        );
        let read = get_item(&outposts, &case).await;
        let single = power_kva(&read)
            .unwrap_or_else(|| panic!("case {case:?}: must report PowerKva, got {read:?}"));
        assert_eq!(
            (single as f32).to_bits(),
            figure.to_bits(),
            "case {case:?}: one configuration has one power draw however it is read, got \
             {single} from the single read and {reported} from the listing"
        );
    }
}

/// A published decimal reaches the wire as the single-precision value nearest it —
/// not as the decimal itself widened to double.
#[tokio::test]
async fn a_published_decimal_is_reported_at_single_precision() {
    let outposts = Outposts::new();
    let published = catalog(&outposts).await;

    for (sku, decimal) in PUBLISHED_POWER_DRAWS {
        let case = *sku;
        let item = published
            .get(case)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this code"));
        let reported = power_kva(item)
            .unwrap_or_else(|| panic!("case {case:?}: must report PowerKva, got {item:?}"));
        let single = *decimal as f32;
        let expected = f64::from(single);
        assert_ne!(
            expected.to_bits(),
            decimal.to_bits(),
            "case {case:?}: this row must name a decimal single precision cannot hold \
             exactly, got {decimal}"
        );
        assert_eq!(
            (reported as f32).to_bits(),
            single.to_bits(),
            "case {case:?}: expected {decimal} at single precision ({expected}), got \
             {reported}"
        );
        // The reported figure is the published decimal rounded to single precision,
        // so it sits within half a single-precision step of that decimal and never
        // further — a figure rounded to fewer digits, or taken from another row, would
        // not.
        let step = f64::from(f32::EPSILON) * decimal.abs();
        assert!(
            (reported - decimal).abs() <= step / 2.0,
            "case {case:?}: expected {decimal} within half a single-precision step \
             ({step}), got {reported}"
        );
    }
}
