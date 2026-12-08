// SPDX-License-Identifier: CC0-1.0

//! WHAT one entry of the reserved-resource offering catalog reports, end to end
//! over the restJson1 wire: the specification members its kind of reserved
//! resource carries, the words it is published in, and the lease terms the
//! catalog leases it for.
//!
//! The rule under test: an offering is a published catalog entry, so it reports
//! the members that describe ITS kind of reserved resource and nothing else, and
//! the catalog holds one entry per configuration and per term it leases that
//! configuration for.
//!
//! * `ReservationResourceSpecification`
//!   (`smithy_query(query="shape", shape="ReservationResourceSpecification")`)
//!   scopes three members in prose — `MaximumFramerate` and `VideoQuality` are
//!   "(Outputs only)" and `SpecialFeature` is "(Channels only)" — and
//!   `MaximumBitrate` is the ceiling on the bitrate the reserved resource itself
//!   runs at, which a MULTIPLEX has none of: it reserves the transport for a
//!   program set whose bitrate is set per program. The recorded catalog entries
//!   of that kind report `resourceType`, `codec`, `resolution` and
//!   `channelClass` and no `maximumBitrate`.
//! * `OfferingDescription` is the prose a client shows a human ("Reserved Single
//!   Pipeline UHD AVC input at <10mbps in US West (Oregon)"), and the recorded
//!   entries read each kind out in its own words: an input, output or channel as
//!   its resolution, codec, what it is and the band of bitrates it may run at,
//!   and a multiplex as the codec and resolution of the multiplex output it
//!   carries. The single-pipeline class is named; the standard class is the
//!   unmarked default.
//! * `Duration` is "Lease duration, e.g. '12'" and `ListOfferings`'s own
//!   `Duration` filter selects between terms, so the catalog leases a
//!   configuration for more than one: the recorded entries carry a twelve-month
//!   and a thirty-six-month lease of the same kind of resource.
//!
//! The rows are TABLES over the kinds of reserved resource, the terms and the
//! readers (`ListOfferings`, `DescribeOffering` and the reservation a purchase
//! of the entry mints); the entries the reports of this catalog quote are single
//! rows of them.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests.

use std::collections::BTreeSet;

use chrono::Months;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::offering_catalog::{every_page, SPECIFICATION_MEMBERS};
use crate::reservation_purchase::{describe, instant, purchase, reservation};
use crate::wire::{call, medialive, DEFAULT_REGION};

/// The collection URI `ListOfferings` is bound to
/// (`smithy_query(query="operation", operation="ListOfferings")`: GET
/// /prod/offerings) and the item URI `DescribeOffering` is bound to (GET
/// /prod/offerings/{OfferingId}).
const OFFERINGS: &str = "/prod/offerings";

/// The lease terms the catalog leases every configuration for, in the one unit
/// `OfferingDurationUnits` declares (MONTHS).
const DURATIONS: [i64; 2] = [12, 36];
const DURATION_UNITS: &str = "MONTHS";

/// The offerings `filters` admits, read through `ListOfferings`.
async fn offerings(router: &MultiServiceRouter, case: &str, filters: &str) -> Vec<Value> {
    let uri = format!("{OFFERINGS}?{filters}");
    let (status, body) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GET {uri} to answer 200, got {status}: {body}"
    );
    body["offerings"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected an offerings list, got {body}"))
}

/// One offering, read back through `DescribeOffering`.
async fn described(router: &MultiServiceRouter, case: &str, offering_id: &str) -> Value {
    let uri = format!("{OFFERINGS}/{offering_id}");
    let (status, body) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GET {uri} to answer 200, got {status}: {body}"
    );
    body
}

/// The names of the specification members one reported offering carries.
fn carried(offering: &Value) -> BTreeSet<String> {
    SPECIFICATION_MEMBERS
        .iter()
        .filter(|member| {
            offering["resourceSpecification"]
                .get(*member)
                .is_some_and(|value| !value.is_null())
        })
        .map(|member| (*member).to_string())
        .collect()
}

/// The members named, as a set to compare one offering's against.
fn members(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// Rule: every offering of a kind of reserved resource carries exactly the
/// specification members that describe that kind.
///
/// The rows are every `ReservationResourceType` the model declares, each
/// asserted over EVERY offering of that type rather than over one entry, so a
/// member that is right for the kind the report quotes and wrong for another is
/// caught.
#[tokio::test]
async fn an_offering_carries_the_specification_members_its_kind_describes() {
    let router = medialive();

    // (the kind of reserved resource, the members every offering of it carries,
    //  the members only some of them carry)
    let table: [(&str, &[&str], &[&str]); 4] = [
        (
            "INPUT",
            &["resourceType", "channelClass", "codec", "resolution", "maximumBitrate"],
            &[],
        ),
        (
            "OUTPUT",
            &[
                "resourceType",
                "channelClass",
                "codec",
                "resolution",
                "maximumBitrate",
                "maximumFramerate",
                "videoQuality",
            ],
            &[],
        ),
        (
            // A reserved channel either carries one of the special features or
            // carries none at all.
            "CHANNEL",
            &["resourceType", "channelClass", "codec", "resolution", "maximumBitrate"],
            &["specialFeature"],
        ),
        (
            // No bitrate ceiling of its own: see this suite's docs.
            "MULTIPLEX",
            &["resourceType", "channelClass", "codec", "resolution"],
            &[],
        ),
    ];

    for (resource_type, always, sometimes) in table {
        let case = format!("every {resource_type} offering");
        let filters = format!("resourceType={resource_type}");
        let admitted = every_page(&router, &case, DEFAULT_REGION, &filters, None).await;
        assert!(
            !admitted.is_empty(),
            "case {case:?}: expected the catalog to hold offerings of that kind"
        );
        let required = members(always);
        let optional = members(sometimes);
        for offering in &admitted {
            let id = offering["offeringId"].as_str().unwrap_or_default();
            let carried = carried(offering);
            assert!(
                required.is_subset(&carried),
                "case {case:?}/{id}: expected the members {required:?} the kind describes, got \
                 {carried:?}"
            );
            let unexpected: Vec<&String> = carried
                .difference(&required)
                .filter(|member| !optional.contains(*member))
                .collect();
            assert!(
                unexpected.is_empty(),
                "case {case:?}/{id}: expected no member another kind of reserved resource \
                 describes, got {unexpected:?}"
            );
        }
    }

    // The filters say the same thing: a member an offering of a kind does not
    // carry is admitted by no value of it.
    for case in [
        "resourceType=MULTIPLEX&maximumBitrate=MAX_10_MBPS",
        "resourceType=MULTIPLEX&maximumBitrate=MAX_500_MBPS",
        "resourceType=MULTIPLEX&videoQuality=STANDARD",
        "resourceType=INPUT&specialFeature=ADVANCED_AUDIO",
    ] {
        let admitted = offerings(&router, case, case).await;
        assert!(
            admitted.is_empty(),
            "case {case:?}: expected no offering to carry a member its kind does not describe, \
             got {:?}",
            admitted.first()
        );
    }
}

/// Rule: a published entry reads out in the words its own kind is published in,
/// and the structured specification beside the prose carries the same
/// configuration — through `ListOfferings` and `DescribeOffering` alike.
///
/// The rows are one configuration of each kind of reserved resource, two of them
/// the kinds the reports of this catalog quote (a single-pipeline input and a
/// standard multiplex).
#[tokio::test]
async fn a_published_entry_reads_out_in_the_words_its_kind_is_published_in() {
    let router = medialive();

    // (case, the filters pinning one configuration, the prose it reads as, the
    //  specification it reports)
    let table: [(&str, &str, &str, Value); 4] = [
        (
            "a single pipeline UHD AVC input at the lowest band",
            "resourceType=INPUT&codec=AVC&resolution=UHD&maximumBitrate=MAX_10_MBPS\
             &channelClass=SINGLE_PIPELINE",
            "Reserved Single Pipeline UHD AVC input at <10mbps in US West (Oregon)",
            json!({
                "resourceType": "INPUT",
                "channelClass": "SINGLE_PIPELINE",
                "codec": "AVC",
                "resolution": "UHD",
                "maximumBitrate": "MAX_10_MBPS",
            }),
        ),
        (
            "a standard AVC FHD multiplex",
            "resourceType=MULTIPLEX&codec=AVC&resolution=FHD&channelClass=STANDARD",
            "Reserved AVC FHD multiplex output in US West (Oregon)",
            json!({
                "resourceType": "MULTIPLEX",
                "channelClass": "STANDARD",
                "codec": "AVC",
                "resolution": "FHD",
            }),
        ),
        (
            "a standard HD AVC multiplex",
            "resourceType=MULTIPLEX&codec=AVC&resolution=HD&channelClass=STANDARD",
            "Reserved AVC HD multiplex output in US West (Oregon)",
            json!({
                "resourceType": "MULTIPLEX",
                "channelClass": "STANDARD",
                "codec": "AVC",
                "resolution": "HD",
            }),
        ),
        (
            "a standard HD HEVC output at 60 fps and enhanced VQ",
            "resourceType=OUTPUT&codec=HEVC&resolution=HD&maximumBitrate=MAX_20_MBPS\
             &channelClass=STANDARD&maximumFramerate=MAX_60_FPS&videoQuality=ENHANCED",
            "Reserved HD HEVC output at 10-20mbps, 60 fps, and enhanced VQ in US West (Oregon)",
            json!({
                "resourceType": "OUTPUT",
                "channelClass": "STANDARD",
                "codec": "HEVC",
                "resolution": "HD",
                "maximumBitrate": "MAX_20_MBPS",
                "maximumFramerate": "MAX_60_FPS",
                "videoQuality": "ENHANCED",
            }),
        ),
    ];

    for (case, filters, prose, specification) in table {
        let admitted = offerings(&router, case, filters).await;
        assert_eq!(
            admitted.len(),
            DURATIONS.len(),
            "case {case:?}: expected one entry per published term, got {}",
            admitted.len()
        );
        for offering in &admitted {
            let id = offering["offeringId"].as_str().unwrap_or_default().to_string();
            assert_eq!(
                offering["offeringDescription"],
                json!(prose),
                "case {case:?}/{id}: expected the published wording, got {:?}",
                offering["offeringDescription"]
            );
            assert_eq!(
                offering["resourceSpecification"], specification,
                "case {case:?}/{id}: expected the configuration its kind describes, got {:?}",
                offering["resourceSpecification"]
            );
            // The item reader answers from the same entry.
            let read = described(&router, case, &id).await;
            for member in ["offeringDescription", "resourceSpecification", "duration"] {
                assert_eq!(
                    read.get(member),
                    offering.get(member),
                    "case {case:?}/{id}: expected DescribeOffering to report the listed \
                     {member}, got {:?} against {:?}",
                    read.get(member),
                    offering.get(member)
                );
            }
        }
    }
}

/// Rule: the catalog leases a configuration for each term it publishes — the
/// same configuration under its own id per term, each reporting that term in the
/// one modelled unit, and the `Duration` filter selects between them.
///
/// The rows are one configuration of each kind of reserved resource, so the rule
/// is asserted over the kinds and not over the one the report quotes.
#[tokio::test]
async fn every_published_term_leases_every_configuration() {
    let router = medialive();

    for (case, filters) in [
        (
            "a single pipeline UHD AVC input",
            "resourceType=INPUT&codec=AVC&resolution=UHD&maximumBitrate=MAX_10_MBPS\
             &channelClass=SINGLE_PIPELINE",
        ),
        (
            "a standard AVC FHD multiplex",
            "resourceType=MULTIPLEX&codec=AVC&resolution=FHD&channelClass=STANDARD",
        ),
        (
            "a standard SD MPEG2 channel carrying a special feature",
            "resourceType=CHANNEL&codec=MPEG2&resolution=SD&maximumBitrate=MAX_10_MBPS\
             &channelClass=STANDARD&specialFeature=ADVANCED_AUDIO",
        ),
    ] {
        let admitted = offerings(&router, case, filters).await;
        let terms: Vec<i64> = admitted
            .iter()
            .map(|offering| offering["duration"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(
            terms,
            DURATIONS.to_vec(),
            "case {case:?}: expected one entry per published term {DURATIONS:?}, got {terms:?}"
        );

        let ids: BTreeSet<String> = admitted
            .iter()
            .map(|offering| offering["offeringId"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            ids.len(),
            admitted.len(),
            "case {case:?}: expected each term its own offering id, got {ids:?}"
        );

        for offering in &admitted {
            let term = offering["duration"].as_i64().unwrap_or_default();
            assert_eq!(
                offering["durationUnits"],
                json!(DURATION_UNITS),
                "case {case:?}/{term}: expected the one modelled duration unit, got {:?}",
                offering["durationUnits"]
            );
            let price = offering["usagePrice"].as_f64().unwrap_or_default();
            assert!(
                price > 0.0,
                "case {case:?}/{term}: expected a recurring charge, got {:?}",
                offering["usagePrice"]
            );
        }

        // The filter selects between the terms: each one admits the entry of
        // that term alone.
        for term in DURATIONS {
            let filtered = format!("{filters}&duration={term}");
            let of_term = offerings(&router, case, &filtered).await;
            assert_eq!(
                of_term.len(),
                1,
                "case {case:?}: expected the {term}-{DURATION_UNITS} entry alone, got {}",
                of_term.len()
            );
            assert_eq!(
                of_term[0]["duration"],
                json!(term),
                "case {case:?}: expected the entry leased for {term} {DURATION_UNITS}, got {:?}",
                of_term[0]["duration"]
            );
        }
    }
}

/// Rule: a reservation runs for the term of the offering it was bought from — so
/// the term the catalog publishes reaches the account's own state, and a lease of
/// each published term ends that many months after it starts.
///
/// The rows are the published terms, each purchased and then read back through
/// `DescribeReservation`.
#[tokio::test]
async fn a_lease_runs_for_the_term_of_the_offering_it_was_bought_from() {
    let router = medialive();
    let filters = "resourceType=INPUT&codec=AVC&resolution=HD&maximumBitrate=MAX_10_MBPS\
                   &channelClass=STANDARD";

    for term in DURATIONS {
        let case = format!("a {term}-{DURATION_UNITS} lease");
        let admitted = offerings(&router, &case, &format!("{filters}&duration={term}")).await;
        let offering_id = admitted
            .first()
            .and_then(|offering| offering["offeringId"].as_str())
            .unwrap_or_else(|| panic!("case {case:?}: expected an offering of that term"))
            .to_string();

        let (status, answered) =
            purchase(&router, DEFAULT_REGION, &offering_id, json!({ "count": 1 })).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected PurchaseOffering to answer 201, got {status}: {answered}"
        );
        let purchased = reservation(&case, &answered);
        assert_eq!(
            purchased["duration"],
            json!(term),
            "case {case:?}: expected the term of the offering bought, got {:?}",
            purchased["duration"]
        );

        let id = purchased["reservationId"].as_str().unwrap_or_default();
        let (status, read) = describe(&router, DEFAULT_REGION, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeReservation {id} to answer 200, got {status}: {read}"
        );
        let reservation = read.get("reservation").cloned().unwrap_or(read);
        assert_eq!(
            reservation["duration"],
            json!(term),
            "case {case:?}: expected the read to report that term, got {:?}",
            reservation["duration"]
        );
        let start = instant(&case, &reservation["start"]);
        let end = instant(&case, &reservation["end"]);
        let months = u32::try_from(term).unwrap_or_default();
        let expected = start
            .checked_add_months(Months::new(months))
            .unwrap_or_else(|| panic!("case {case:?}: expected a date {months} months on"));
        assert_eq!(
            end, expected,
            "case {case:?}: expected the lease to end {term} {DURATION_UNITS} after it starts, \
             got {end} against {expected}"
        );
    }
}
