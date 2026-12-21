// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ROSTER every per-Region answer of this front door is drawn from.
//!
//! The rule under test: a report whose rows are Regions names every Region AWS publishes, so a
//! Region of the published Region table is never missing from it. `DescribeSourceRegions` is
//! where a client reads that roster — it "returns a list of the source Amazon Web Services
//! Regions where the current Amazon Web Services Region can create a read replica, copy a DB
//! snapshot from, or replicate automated backups from" — and the same roster decides which
//! Regions the published truststore and the published address-range document carry a row for.
//!
//! The rows below are the published Regions the wire's own closed Region vocabulary does not
//! carry (`crate::state::published_regions` states where the table comes from). They differ
//! along what the rule generalises over: the partition the Region belongs to (commercial, the
//! European Sovereign Cloud, an isolated one), how many Regions that partition publishes, and
//! therefore the DNS zone its endpoint is published in. Two of the three are entries no report
//! was ever observed to miss, so the roster is tested beyond the one Region a divergence named.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so the assertions
//! read the XML the emulator itself answered with.

use serde_json::Value;
use service_com_amazonaws_rds_amazonrdsv19::state::ip_ranges_document::ip_ranges_document;
use service_com_amazonaws_rds_amazonrdsv19::state::rds_truststore::{bundle_at, region_bundle_path};

use crate::db_instances::{call_in, emulator, expect_ok, subtrees, text};

/// A call that carries no parameters beyond the `Action` and `Version` the harness adds.
const NO_PARAMS: [(&str, &str); 0] = [];

/// One published Region, as the reports that name Regions have to name it.
struct RosterCase {
    case: &'static str,
    /// The Region code the published table carries.
    region: &'static str,
    /// A Region of the SAME partition a report naming it can be asked for — the Region itself
    /// where its partition publishes no other.
    reported_to: &'static str,
    /// The endpoint its record carries in that report.
    endpoint: &'static str,
    /// A Region of ANOTHER partition, whose report must not name it: no cross-Region feature
    /// of this service crosses a partition boundary.
    withheld_from: &'static str,
}

/// The published Regions the wire's Region vocabulary does not carry.
const ROSTER_CASES: &[RosterCase] = &[
    RosterCase {
        case: "a commercial Region",
        region: "sa-west-1",
        reported_to: "us-east-1",
        endpoint: "https://rds.sa-west-1.amazonaws.com",
        withheld_from: "us-gov-west-1",
    },
    RosterCase {
        case: "the European Sovereign Cloud, whose partition publishes one Region",
        region: "eusc-de-east-1",
        reported_to: "eusc-de-east-1",
        // Reported to ITS OWN Region, so the record carries this service's Region-less
        // endpoint in that partition's zone.
        endpoint: "https://rds.amazonaws.eu",
        withheld_from: "eu-central-1",
    },
    RosterCase {
        case: "an isolated partition's western Region",
        region: "us-isob-west-1",
        reported_to: "us-isob-east-1",
        endpoint: "https://rds.us-isob-west-1.sc2s.sgov.gov",
        withheld_from: "us-iso-east-1",
    },
];

#[tokio::test]
async fn every_published_region_is_a_source_region_of_its_own_partition() {
    let router = emulator();
    for case in ROSTER_CASES {
        let body = expect_ok(
            case.case,
            call_in(
                &router,
                case.reported_to,
                "DescribeSourceRegions",
                &NO_PARAMS,
            )
            .await,
        );
        let records = subtrees(&body, "SourceRegion");
        let record = records
            .iter()
            .find(|record| text(record, "RegionName") == case.region)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected {} among the source Regions of {}, got {body}",
                    case.case, case.region, case.reported_to
                )
            });
        let endpoint = text(record, "Endpoint");
        assert_eq!(
            endpoint, case.endpoint,
            "case {:?}: expected the endpoint published for {}, got {endpoint:?}",
            case.case, case.region
        );
        let status = text(record, "Status");
        assert_eq!(
            status, "available",
            "case {:?}: expected {} reported available, got {status:?}",
            case.case, case.region
        );

        // Asked for by name, the report narrows to that one Region.
        let named = expect_ok(
            case.case,
            call_in(
                &router,
                case.reported_to,
                "DescribeSourceRegions",
                &[("RegionName", case.region)],
            )
            .await,
        );
        let narrowed: Vec<String> = subtrees(&named, "SourceRegion")
            .iter()
            .map(|record| text(record, "RegionName"))
            .collect();
        assert_eq!(
            narrowed,
            vec![case.region.to_string()],
            "case {:?}: expected the report narrowed to {}, got {narrowed:?}",
            case.case,
            case.region
        );

        // No cross-Region source crosses a partition boundary, so another partition's report
        // does not name it.
        let elsewhere = expect_ok(
            case.case,
            call_in(
                &router,
                case.withheld_from,
                "DescribeSourceRegions",
                &NO_PARAMS,
            )
            .await,
        );
        let reported: Vec<String> = subtrees(&elsewhere, "SourceRegion")
            .iter()
            .map(|record| text(record, "RegionName"))
            .collect();
        assert!(
            !reported.iter().any(|named| named == case.region),
            "case {:?}: expected {} to be no source Region of {}, got {reported:?}",
            case.case,
            case.region,
            case.withheld_from
        );
    }
}

#[tokio::test]
async fn every_published_region_carries_a_truststore_bundle_and_an_address_range() {
    let document: Value =
        serde_json::from_str(&ip_ranges_document()).expect("the published document is JSON");
    let prefixes = document["prefixes"]
        .as_array()
        .expect("the document publishes a prefix list");
    for case in ROSTER_CASES {
        let path = region_bundle_path(case.region);
        assert!(
            bundle_at(&path).is_some_and(|bundle| bundle.contains("BEGIN CERTIFICATE")),
            "case {:?}: expected a truststore bundle published at {path}, got none",
            case.case
        );
        assert!(
            prefixes
                .iter()
                .any(|entry| entry["region"].as_str() == Some(case.region)),
            "case {:?}: expected the published address ranges to carry a row for {}, got \
             {document}",
            case.case,
            case.region
        );
    }
}
