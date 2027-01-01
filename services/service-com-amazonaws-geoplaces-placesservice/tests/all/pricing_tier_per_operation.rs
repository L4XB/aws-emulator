// SPDX-License-Identifier: CC0-1.0

//! The pricing tier each operation's response is charged in.
//!
//! `PricingBucket` is "the pricing bucket for which the query is charged at"
//! (`GeocodeResponse$PricingBucket`), `@required` on every Places response and
//! bound to `@httpHeader(x-amz-geo-pricing-bucket)`. The model enumerates no
//! values, so the tiers are recorded behaviour: a query that asks for nothing in
//! particular is charged in the tier of the operation that answered it — the
//! catalog searches share one, while the type-ahead operations, which complete
//! what a user is typing, share another — and a declared storage use moves it.
//!
//! The rows are every implemented operation (this crate's `OPERATIONS.md`), so the
//! table spans the whole surface the header rides on rather than one recorded
//! request, and the operations that model `IntendedUse: Storage` ("will be charged
//! at a higher rate") are called at that use too.

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_success, with_world_search_area, Emulator, PRICING_BUCKET_HEADER,
};

/// The tier the catalog-search operations' core queries are charged in.
const CORE: &str = "Core";

/// The tier the type-ahead operations — the completion operation and the
/// suggestion operation — are charged in.
const LABEL: &str = "Label";

/// The tier a request that declares `IntendedUse: Storage` is charged in. The
/// tier is a pricing token of its own, not the request value that selects it.
const STORED: &str = "Stored";

/// A row of the tier table: an operation, a request it answers, and the tier that
/// request is charged in.
struct TierRow {
    operation: &'static str,
    route: &'static str,
    body: Value,
    expected: &'static str,
    /// Does this operation model `IntendedUse: Storage`? Autocomplete and Suggest
    /// model only `SingleUse` ("currently, Autocomplete does not support storage of
    /// results"), so neither has a storage-priced variant.
    stores: bool,
}

#[tokio::test]
async fn the_pricing_tier_is_resolved_per_operation() {
    let emulator = Emulator::new();
    let needle = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Space Needle")
        .expect("the catalog seeds the Space Needle");
    let position = json!([needle.position[0], needle.position[1]]);

    let rows = [
        TierRow {
            operation: "Geocode",
            route: "/v2/geocode",
            body: json!({"QueryText": "Space Needle"}),
            expected: CORE,
            stores: true,
        },
        TierRow {
            operation: "SearchText",
            route: "/v2/search-text",
            body: json!({"QueryText": "Space Needle"}),
            expected: CORE,
            stores: true,
        },
        TierRow {
            operation: "SearchNearby",
            route: "/v2/search-nearby",
            body: json!({"QueryPosition": position.clone(), "QueryRadius": 2_000}),
            expected: CORE,
            stores: true,
        },
        TierRow {
            operation: "ReverseGeocode",
            route: "/v2/reverse-geocode",
            body: json!({"QueryPosition": position, "QueryRadius": 100}),
            expected: CORE,
            stores: true,
        },
        TierRow {
            operation: "Autocomplete",
            route: "/v2/autocomplete",
            body: json!({"QueryText": "Space Need"}),
            expected: LABEL,
            stores: false,
        },
        TierRow {
            operation: "Suggest",
            route: "/v2/suggest",
            body: json!({"QueryText": "Space Need"}),
            expected: LABEL,
            stores: false,
        },
    ];

    let mut seen: Vec<(&str, String)> = Vec::new();
    for row in rows {
        let call = emulator
            .post(row.route, &with_world_search_area(row.route, row.body.clone()))
            .await;
        assert_success(row.operation, &call);
        let bucket = call.header(PRICING_BUCKET_HEADER);
        assert_eq!(
            bucket, row.expected,
            "case {}: expected the {:?} pricing tier, got {bucket:?}",
            row.operation, row.expected
        );
        assert_ne!(
            bucket, row.operation,
            "case {}: the bucket is a pricing tier, never the operation name",
            row.operation
        );
        seen.push((row.operation, bucket));

        if row.stores {
            let mut storage = row.body.clone();
            storage["IntendedUse"] = json!("Storage");
            let case = format!("{}-storage", row.operation);
            let call = emulator
                .post(row.route, &with_world_search_area(row.route, storage))
                .await;
            assert_success(&case, &call);
            let bucket = call.header(PRICING_BUCKET_HEADER);
            assert_eq!(
                bucket, STORED,
                "case {case}: expected a stored result to be charged in the {STORED:?} tier, \
                 got {bucket:?}"
            );
        }
    }

    // GetPlace is a GET taking `intended-use` in the query string, under the same
    // rule as the POST rows.
    for (case, query, expected) in [
        ("GetPlace", "", CORE),
        ("GetPlace-storage", "?intended-use=Storage", STORED),
    ] {
        let call = emulator
            .get(&format!("/v2/place/{}{query}", needle.place_id))
            .await;
        assert_success(case, &call);
        let bucket = call.header(PRICING_BUCKET_HEADER);
        assert_eq!(
            bucket, expected,
            "case {case}: expected the {expected:?} pricing tier, got {bucket:?}"
        );
    }
    seen.push(("GetPlace", CORE.to_string()));

    // The header is not one global token: the tier the type-ahead operations
    // report differs from the one every catalog-search operation reports.
    const TYPE_AHEAD: [&str; 2] = ["Autocomplete", "Suggest"];
    /// One operation and the tier its response reported, as the table collected it.
    type Charged<'a> = &'a (&'static str, String);
    let (type_ahead, searches): (Vec<Charged<'_>>, Vec<Charged<'_>>) = seen
        .iter()
        .partition(|(operation, _)| TYPE_AHEAD.contains(operation));
    assert_eq!(
        type_ahead.len(),
        TYPE_AHEAD.len(),
        "case the-type-ahead-operations: the table drives {TYPE_AHEAD:?}, got {seen:?}"
    );
    assert!(
        type_ahead.iter().all(|(_, bucket)| *bucket == LABEL),
        "case the-type-ahead-operations: expected the {LABEL:?} tier for every one, \
         got {seen:?}"
    );
    assert!(
        searches.iter().all(|(_, bucket)| *bucket == CORE),
        "case the-catalog-search-operations: expected the {CORE:?} tier for every one, \
         got {seen:?}"
    );
}
