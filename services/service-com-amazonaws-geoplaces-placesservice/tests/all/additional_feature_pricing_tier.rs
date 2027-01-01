// SPDX-License-Identifier: CC0-1.0

//! Which pricing tier a request is charged in, and what decides it.
//!
//! `PricingBucket` is "the pricing bucket for which the query is charged at"
//! (`GeocodeResponse$PricingBucket`), `@required` on every Places response and
//! bound to `@httpHeader(x-amz-geo-pricing-bucket)`. The model enumerates no
//! values, so the tiers are recorded behaviour, and the rule under test is which
//! tier a given request falls in: a request that asks for `AdditionalFeatures`
//! beyond the core result is answered with data beside the core fields and is
//! charged in the feature tier, whichever operation served it; a request that
//! names the core-fields value alone asked to be charged for the core fields, so
//! it falls in the core tier whichever operation served it; and a request that
//! names no feature at all stays in that operation's own tier.
//!
//! The rows are every operation that declares `AdditionalFeatures` (this crate's
//! `OPERATIONS.md`), each asked in the feature sets its OWN `*AdditionalFeature`
//! enum admits — nothing, each value alone, every value at once, and the `Core`
//! value where the enum declares it — so the table spans the whole surface the
//! header rides on rather than one recorded request.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use crate::additional_feature_gating::request_as;
use crate::places_catalog::{
    assert_success, with_world_search_area, Emulator, Place, PRICING_BUCKET_HEADER,
};

/// The tier the catalog-search operations' core queries are charged in, and the
/// tier any request that names the core fields by name falls in.
const CORE: &str = "Core";

/// The tier the type-ahead operations' core queries are charged in.
const LABEL: &str = "Label";

/// The tier a request that declares `IntendedUse: Storage` is charged in: the
/// per-operation docs say such a request "will be charged at a higher rate". The
/// tier is spelled in the PRICING vocabulary, apart from the request value that
/// selects it ([`STORAGE_USE`]).
const STORED: &str = "Stored";

/// The `IntendedUse` value that says the caller will persist the results, from
/// `GeocodeIntendedUse` (SingleUse | Storage).
const STORAGE_USE: &str = "Storage";

/// The tier a request that asks for additional features is charged in.
const ADVANCED: &str = "Advanced";

/// The `AdditionalFeatures` value that names the CORE fields a response carries
/// anyway, declared by `SuggestAdditionalFeature` and
/// `AutocompleteAdditionalFeature`: asking for it asks for nothing extra.
const CORE_FEATURE: &str = "Core";

/// One operation that declares `AdditionalFeatures`, with the feature values its
/// own enum admits and the tier its core query is charged in.
struct Priced {
    operation: &'static str,
    /// Every value of this operation's own `*AdditionalFeature` enum BEYOND
    /// `Core`, from `smithy_query(query="shape",shape="<Op>AdditionalFeature")`.
    /// Each list's `@length` maximum equals the number of values the enum
    /// declares, so asking for all of them at once is a request the member admits.
    beyond_core: &'static [&'static str],
    /// Does this operation's enum declare the `Core` value at all?
    declares_core: bool,
    /// The tier this operation's core query is charged in.
    base: &'static str,
    /// Does this operation model `IntendedUse: Storage`? Autocomplete and Suggest
    /// model only `SingleUse`, so neither has a storage-priced variant.
    stores: bool,
}

/// Every operation that declares `AdditionalFeatures`, with the values of its own
/// enum (`GetPlaceAdditionalFeature`, `GeocodeAdditionalFeature`,
/// `ReverseGeocodeAdditionalFeature`, `SearchTextAdditionalFeature`,
/// `SearchNearbyAdditionalFeature`, `SuggestAdditionalFeature`,
/// `AutocompleteAdditionalFeature`).
const PRICED: [Priced; 7] = [
    Priced {
        operation: "GetPlace",
        beyond_core: &[
            "TimeZone",
            "Phonemes",
            "Access",
            "Contact",
            "SecondaryAddresses",
            "CrossReferences",
        ],
        declares_core: false,
        base: CORE,
        stores: true,
    },
    Priced {
        operation: "Geocode",
        beyond_core: &["TimeZone", "Access", "SecondaryAddresses", "Intersections"],
        declares_core: false,
        base: CORE,
        stores: true,
    },
    Priced {
        operation: "ReverseGeocode",
        beyond_core: &["TimeZone", "Access", "Intersections"],
        declares_core: false,
        base: CORE,
        stores: true,
    },
    Priced {
        operation: "SearchText",
        beyond_core: &["TimeZone", "Phonemes", "Access", "Contact", "CrossReferences"],
        declares_core: false,
        base: CORE,
        stores: true,
    },
    Priced {
        operation: "SearchNearby",
        beyond_core: &["TimeZone", "Phonemes", "Access", "Contact", "CrossReferences"],
        declares_core: false,
        base: CORE,
        stores: true,
    },
    Priced {
        operation: "Suggest",
        beyond_core: &["TimeZone", "Phonemes", "Access", "CrossReferences"],
        declares_core: true,
        base: LABEL,
        stores: false,
    },
    Priced {
        // `AutocompleteAdditionalFeature` declares `Core` alone, so no request of
        // this operation can ask for anything beyond the core result.
        operation: "Autocomplete",
        beyond_core: &[],
        declares_core: true,
        base: LABEL,
        stores: false,
    },
];

/// The tier one request is charged in, as the response's own header reports it.
///
/// The request forms themselves are the shared harness's
/// ([`crate::additional_feature_gating::request_as`]), so this suite adds the
/// pricing dimension to the one table of request forms rather than a second copy
/// of it; the response is read as a whole `Call` because the tier rides on a
/// header rather than in the body.
async fn charged(
    emulator: &Emulator,
    case: &str,
    priced: &Priced,
    place: &Place,
    asked: &[&str],
    stored: bool,
) -> String {
    let (path, body) = request_as(
        priced.operation,
        place,
        asked,
        stored.then_some(STORAGE_USE),
    );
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

/// A request that asks for additional features is charged in the feature tier, and
/// one that asks for nothing beyond the core result keeps its operation's own
/// tier.
///
/// Every operation that declares the member is asked in every feature set its own
/// enum admits, so the tier cannot be right for one operation's recorded request
/// and wrong for the rest.
#[tokio::test]
async fn a_request_that_asks_for_additional_features_is_charged_in_the_feature_tier() {
    let emulator = Emulator::new();
    let place = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Space Needle")
        .expect("the catalog seeds the Space Needle");

    for priced in &PRICED {
        // Nothing asked for: the operation's own tier.
        let case = format!("{}/nothing-asked", priced.operation);
        let bucket = charged(&emulator, &case, priced, &place, &[], false).await;
        assert_eq!(
            bucket, priced.base,
            "case {case}: expected the {:?} tier for a core query, got {bucket:?}",
            priced.base
        );

        // The `Core` value, where the enum declares it, asks for nothing extra —
        // and asks to be charged for the core fields, which is the core tier
        // whichever operation served the request.
        if priced.declares_core {
            let case = format!("{}/{CORE_FEATURE}", priced.operation);
            let bucket = charged(&emulator, &case, priced, &place, &[CORE_FEATURE], false).await;
            assert_eq!(
                bucket, CORE,
                "case {case}: expected the {CORE:?} tier for a request asking only for the \
                 core fields, got {bucket:?}"
            );
        }

        // Each feature beyond the core result, alone and then all at once.
        let mut sets: Vec<Vec<&str>> = priced
            .beyond_core
            .iter()
            .map(|feature| vec![*feature])
            .collect();
        if priced.beyond_core.len() > 1 {
            sets.push(priced.beyond_core.to_vec());
        }
        if priced.declares_core && !priced.beyond_core.is_empty() {
            // A set that names the core fields BESIDE a feature still asked for
            // something extra.
            sets.push(vec![CORE_FEATURE, priced.beyond_core[0]]);
        }
        for asked in sets {
            let case = format!("{}/{}", priced.operation, asked.join("+"));
            let bucket = charged(&emulator, &case, priced, &place, &asked, false).await;
            assert_eq!(
                bucket, ADVANCED,
                "case {case}: expected the {ADVANCED:?} tier for a request asking for \
                 {asked:?}, got {bucket:?}"
            );
        }
    }
}

/// A request that declares `IntendedUse: Storage` is charged in the storage tier,
/// the rate the model documents for persisting results, whatever else it asked
/// for: the tier a response announces is the one rate the request is billed at,
/// and the operations that model `SingleUse` alone have no storage variant to
/// announce.
#[tokio::test]
async fn a_stored_result_is_charged_in_the_storage_tier() {
    let emulator = Emulator::new();
    let place = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Space Needle")
        .expect("the catalog seeds the Space Needle");

    for priced in &PRICED {
        if !priced.stores {
            continue;
        }
        for asked in [Vec::new(), priced.beyond_core.to_vec()] {
            let case = format!(
                "{}/storage/{}",
                priced.operation,
                if asked.is_empty() {
                    "nothing-asked".to_string()
                } else {
                    asked.join("+")
                }
            );
            let bucket = charged(&emulator, &case, priced, &place, &asked, true).await;
            assert_eq!(
                bucket, STORED,
                "case {case}: expected the {STORED:?} tier for a request that persists \
                 its results, got {bucket:?}"
            );
            assert_ne!(
                bucket, STORAGE_USE,
                "case {case}: the tier is a pricing token, never the {STORAGE_USE:?} \
                 request value that selects it, got {bucket:?}"
            );
        }
    }
}
