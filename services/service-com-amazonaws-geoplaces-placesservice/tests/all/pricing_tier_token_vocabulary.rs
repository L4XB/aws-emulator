// SPDX-License-Identifier: CC0-1.0

//! The VOCABULARY the pricing tier is spelled in.
//!
//! `PricingBucket` is "the pricing bucket for which the query is charged at"
//! (`GeocodeResponse$PricingBucket`), `@required` on every Places response and
//! bound to `@httpHeader(x-amz-geo-pricing-bucket)`. The model enumerates no
//! values, so the tokens are recorded behaviour — and the rule under test is that
//! a token names a BILLING TIER in the pricing vocabulary, never the request value
//! that selected it: `IntendedUse: Storage` says what the caller will do with the
//! results, while the tier it puts the call in is reported as `Stored`.
//!
//! The rows are every operation whose own `*IntendedUse` enum declares `Storage`
//! (`GetPlaceIntendedUse`, `GeocodeIntendedUse`, `ReverseGeocodeIntendedUse`,
//! `SearchTextIntendedUse`, `SearchNearbyIntendedUse` — each `SingleUse |
//! Storage`), crossed with the uses a request can declare and with asking for
//! additional features as well, plus the two type-ahead operations whose enums
//! declare `SingleUse` alone (`AutocompleteIntendedUse`, `SuggestIntendedUse`), so
//! no operation can report the request's own token for a tier.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use crate::additional_feature_gating::request_as;
use crate::places_catalog::{
    assert_success, with_world_search_area, Emulator, Place, PRICING_BUCKET_HEADER,
    VALIDATION_EXCEPTION,
};

/// The tier a request that persists its results is charged in: the rate the
/// per-operation docs call "a higher rate", reported under the pricing
/// vocabulary's own token.
const STORED: &str = "Stored";

/// Every value the `*IntendedUse` enums declare — what the caller will do with the
/// results, which is the REQUEST's vocabulary and never a tier token.
const INTENDED_USES: [&str; 2] = ["SingleUse", "Storage"];

/// The `IntendedUse` value that declares the results will be persisted.
const STORAGE_USE: &str = "Storage";

/// One operation, with what its own enums admit.
struct Row {
    operation: &'static str,
    /// Does this operation's `*IntendedUse` enum declare `Storage`?
    stores: bool,
    /// Values of this operation's own `*AdditionalFeature` enum beyond the core
    /// result, so the stored tier can be checked against a request that also asks
    /// for features.
    beyond_core: &'static [&'static str],
}

/// Every operation of this service, with the `IntendedUse` and `AdditionalFeatures`
/// values its own enums declare.
const ROWS: [Row; 7] = [
    Row {
        operation: "GetPlace",
        stores: true,
        beyond_core: &["TimeZone", "Access"],
    },
    Row {
        operation: "Geocode",
        stores: true,
        beyond_core: &["TimeZone", "Access"],
    },
    Row {
        operation: "ReverseGeocode",
        stores: true,
        beyond_core: &["TimeZone", "Access"],
    },
    Row {
        operation: "SearchText",
        stores: true,
        beyond_core: &["TimeZone", "Access"],
    },
    Row {
        operation: "SearchNearby",
        stores: true,
        beyond_core: &["TimeZone", "Access"],
    },
    Row {
        operation: "Suggest",
        stores: false,
        beyond_core: &[],
    },
    Row {
        operation: "Autocomplete",
        stores: false,
        beyond_core: &[],
    },
];

/// The tier one request is charged in, as its own response header reports it.
async fn charged(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    place: &Place,
    asked: &[&str],
    intended_use: Option<&str>,
) -> String {
    let (path, body) = request_as(operation, place, asked, intended_use);
    let call = match body {
        Some(body) => {
            emulator
                .post(&path, &with_world_search_area(&path, body))
                .await
        }
        None => emulator.get(&path).await,
    };
    assert_success(case, &call);
    call.header(PRICING_BUCKET_HEADER)
}

/// A stored-results request is charged in the stored tier, reported under the
/// pricing vocabulary's token and never under the `IntendedUse` value that put the
/// call in that tier.
#[tokio::test]
async fn the_stored_tier_is_reported_under_its_pricing_token() {
    let emulator = Emulator::new();
    let place = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Space Needle")
        .expect("the catalog seeds the Space Needle");

    for row in &ROWS {
        // The tier a core query of this operation is charged in, which no request
        // value names either.
        let case = format!("{}/single-use", row.operation);
        let base = charged(
            &emulator,
            &case,
            row.operation,
            &place,
            &[],
            Some(INTENDED_USES[0]),
        )
        .await;
        assert!(
            !INTENDED_USES.contains(&base.as_str()),
            "case {case}: the tier is a pricing token, never one of the \
             {INTENDED_USES:?} request values, got {base:?}"
        );

        if !row.stores {
            // This operation's enum declares `SingleUse` alone, so it has no
            // stored tier to report at all.
            assert_ne!(
                base, STORED,
                "case {case}: this operation models no stored use, so it must not \
                 report the {STORED:?} tier, got {base:?}"
            );
            continue;
        }

        // Asking to persist the results, with nothing else asked for and then with
        // every feature this operation's enum admits: the tier is the stored one
        // either way.
        let sets: Vec<Vec<&str>> = vec![Vec::new(), row.beyond_core.to_vec()];
        for asked in sets {
            let case = format!(
                "{}/storage/{}",
                row.operation,
                if asked.is_empty() {
                    "nothing-asked".to_string()
                } else {
                    asked.join("+")
                }
            );
            let bucket = charged(
                &emulator,
                &case,
                row.operation,
                &place,
                &asked,
                Some(STORAGE_USE),
            )
            .await;
            assert_eq!(
                bucket, STORED,
                "case {case}: expected the {STORED:?} tier for a request that persists \
                 its results, got {bucket:?}"
            );
            assert!(
                !INTENDED_USES.contains(&bucket.as_str()),
                "case {case}: the tier is a pricing token, never one of the \
                 {INTENDED_USES:?} request values, got {bucket:?}"
            );
            assert_ne!(
                bucket, row.operation,
                "case {case}: the tier is a pricing token, never the operation name"
            );
            assert_ne!(
                bucket, base,
                "case {case}: a stored result is charged at a higher rate, so its tier \
                 must differ from the single-use one, both were {bucket:?}"
            );
        }
    }
}

/// An operation whose own `IntendedUse` enum declares `SingleUse` alone has no stored
/// tier to report at all: a request of one that declares the stored value names a value
/// its enum does not admit and is refused, so no tier is announced for it.
#[tokio::test]
async fn an_operation_that_models_no_stored_use_has_no_stored_tier() {
    let emulator = Emulator::new();
    let place = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Space Needle")
        .expect("the catalog seeds the Space Needle");

    for row in ROWS.iter().filter(|row| !row.stores) {
        let case = format!("{}/storage-not-modeled", row.operation);
        let (path, body) = request_as(row.operation, &place, &[], Some(STORAGE_USE));
        let body = body.expect("the type-ahead operations take a request body");
        let call = emulator
            .post(&path, &with_world_search_area(&path, body))
            .await;
        assert_eq!(
            call.status, 400,
            "case {case}: expected the value to be refused, got {} with {:?}",
            call.status,
            call.json()
        );
        assert_eq!(
            call.error_code(),
            VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {:?}",
            call.error_code()
        );
        assert!(
            call.header(PRICING_BUCKET_HEADER).is_empty(),
            "case {case}: a refusal announces no tier, got {:?}",
            call.header(PRICING_BUCKET_HEADER)
        );
    }
}
