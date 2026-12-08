// SPDX-License-Identifier: CC0-1.0

//! Every report whose PUBLISHED IDENTITY is known is an entry of the enumeration, served
//! with the members published for its own ARN.
//!
//! RULE: AWS Artifact has no `CreateReport`
//! (`smithy_query(query="list_operations")` binds no such operation), so the catalog is the
//! published inventory and `ListReports` is its enumeration: a report the service holds is
//! reported on exactly one page of the walk, under the ARN
//! `arn:aws:artifact:<region>::report/<reportId>:<version>` of its latest published version,
//! and every member of that entry is the metadata stored for the report that ARN identifies
//! — its published title, series, category, acceptance type, company and product names,
//! state and visibility, and the boundaries of the period that version covers, each
//! date-time written at the width the stored record is published at. Nothing about the
//! inventory follows from a request, so an inventory that holds a report makes it reachable
//! and one that does not refuses it; a report whose published identity is known therefore
//! has to be IN the inventory, or a client paging the catalog to exhaustion never sees it
//! and the single-report reads refuse the id it would have discovered.
//!
//! This suite is the rule read from the OTHER side than `catalog_published_identity.rs`:
//! that one asserts the enumeration reports nothing but published reports, this one that it
//! reports every published report the corpus has disclosed an identity for, with the
//! published members of that identity.
//!
//! The rows below are those disclosed identities, each spelled out from the recorded entry
//! that discloses it rather than from `harness::CATALOG` or the seed, so a catalog reseeded
//! without one of them — or with another row's title or period under its ARN — fails here.
//! They differ along what the rule generalises over: the publication class (an alignment
//! document, an independent assessment and the per-product accessibility-conformance
//! reports), the series and category, how many versions the report publishes (one, two,
//! three and seven), the cycle its period runs on (a mid-year window and the annual
//! November one), and the fractional-second width its boundaries are published at — two of
//! the rows state a boundary at the SAME instant and different widths, which is why the
//! expected text is compared as text and not as an instant.

use serde_json::Value;

use crate::harness::{
    emulator, get_report_metadata, list_report_versions, page_size_case, walk_reports, HOME_REGION,
};

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(3), Some(300)];

/// `PublishedState$PUBLISHED` and `PUBLIC`: the state and visibility of every report of the
/// published inventory, as the recorded entries carry them.
const PUBLISHED: &str = "PUBLISHED";
/// See [`PUBLISHED`].
const PUBLIC: &str = "PUBLIC";

/// `companyName`/`productName` of every entry: AWS publishes the catalog, under the AWS
/// product, which is what the recorded entries carry.
const AWS: &str = "AWS";

/// One report whose published identity a recording of a live `ListReports` discloses.
struct Disclosed {
    /// The `ReportId` the recorded listing keys the entry by.
    id: &'static str,
    /// The published title, spelled as published.
    name: &'static str,
    series: &'static str,
    category: &'static str,
    /// One of `AcceptanceType`'s values.
    acceptance_type: &'static str,
    /// The latest published version — the one the enumeration reports, read off the
    /// recorded key `…/report/<id>:<version>`.
    latest: i64,
    /// Every published version of the report, ascending.
    versions: &'static [i64],
    /// `periodStart` as the recording renders it for this entry: the instant AND the
    /// presence and width of the fractional-second group, both content of the record.
    period_start: &'static str,
    /// `periodEnd` as the recording renders it, where the recorded entry carries one.
    period_end: Option<&'static str>,
}

/// The disclosed published identities, keyed by the ARN the recorded listing keys them by.
///
/// Source: the recorded `ListReports` entries quoted in
/// `issues/things-that-now-work/20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md`
/// and `issues/things-that-now-work/20261124T210041Z-artifact-catalog-and-inquiry-reads-omit-recorded-records.md`
/// — one entry per report, each disclosing the id, the title, the series, the category, the
/// acceptance type, the published version and the reporting-period boundaries that entry
/// carries. A report the recording keys but discloses no published identity for is NOT a row
/// here: the catalog may hold only reports whose identity is known
/// (`catalog_published_identity.rs`), so this table grows as the published identity behind
/// one of those keys becomes known.
const DISCLOSED: &[Disclosed] = &[
    Disclosed {
        id: "report-0c1IXmudeXuTlHJJ",
        name: "Accessibility Conformance Report (VPAT) - Amazon Polly",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        latest: 3,
        versions: &[1, 2, 3],
        // No fractional group at all, for an instant on the second.
        period_start: "2025-10-01T00:00:00Z",
        period_end: None,
    },
    Disclosed {
        id: "report-5eevElBv6MyRmQsD",
        name: "United Arab Emirates (UAE) Information Assurance Regulation (IAR) \
               Compliance Assessment Report",
        series: "UAE TDRA IAR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        latest: 7,
        versions: &[1, 2, 3, 4, 5, 6, 7],
        period_start: "2024-11-01T00:00:00Z",
        period_end: Some("2025-10-31T00:00:00Z"),
    },
    Disclosed {
        id: "report-7g5j2DTVeNXWx7St",
        name: "Accessibility Conformance Report (VPAT) - AWS Transfer Family",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        latest: 1,
        versions: &[1],
        // The SAME instant the row above reports with no fractional group, published at
        // millisecond resolution.
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: None,
    },
    Disclosed {
        id: "report-CKWRe4CwVxUEA8yg",
        name: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
               Italy\u{2019}s Circular 285/2013",
        series: "Laws and Regulations",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        latest: 2,
        versions: &[1, 2],
        // A mid-year window, at millisecond resolution.
        period_start: "2023-06-01T00:00:00.000Z",
        period_end: None,
    },
    Disclosed {
        id: "report-EoPCqoQjoEEMygkU",
        name: "Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        latest: 1,
        versions: &[1],
        period_start: "2024-11-01T00:00:00.000Z",
        period_end: None,
    },
];

/// The ARN the recorded listing keys `row`'s entry by.
fn arn_of(row: &Disclosed) -> String {
    format!(
        "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
        row.id, row.latest
    )
}

/// Assert one reported entry carries the members published for `row`'s ARN.
fn assert_published_members(case: &str, entry: &Value, row: &Disclosed) {
    for (member, published) in [
        ("id", row.id.to_string()),
        ("arn", arn_of(row)),
        ("name", row.name.to_string()),
        ("series", row.series.to_string()),
        ("category", row.category.to_string()),
        ("acceptanceType", row.acceptance_type.to_string()),
        ("companyName", AWS.to_string()),
        ("productName", AWS.to_string()),
        ("state", PUBLISHED.to_string()),
        ("visibility", PUBLIC.to_string()),
        ("periodStart", row.period_start.to_string()),
    ] {
        let reported = entry[member].as_str().unwrap_or_default();
        assert_eq!(
            reported, published,
            "case {case:?}: {member} is the value published for {}, expected {published:?}, \
             got {reported:?}",
            arn_of(row)
        );
    }
    if let Some(published) = row.period_end {
        let reported = entry["periodEnd"].as_str().unwrap_or_default();
        assert_eq!(
            reported, published,
            "case {case:?}: periodEnd is the value published for {}, expected {published:?}, \
             got {reported:?}",
            arn_of(row)
        );
    }
    assert_eq!(
        entry["version"].as_i64(),
        Some(row.latest),
        "case {case:?}: the entry names the report's latest published version, got {entry:?}"
    );
}

/// RULE: every disclosed published identity is reported by the enumeration, once, with its
/// published members — at every page size, so an identity reached on a later page is served
/// exactly as one on the first.
#[tokio::test]
async fn every_disclosed_report_is_enumerated_with_its_published_members() {
    let router = emulator();

    for size in PAGE_SIZES {
        let case = page_size_case(*size);
        let entries = walk_reports(&router, &case, *size).await;

        for row in DISCLOSED {
            let case = format!("{case} {}", row.id);
            let found: Vec<&Value> = entries
                .iter()
                .map(|(_, summary)| summary)
                .filter(|summary| summary["id"].as_str() == Some(row.id))
                .collect();
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: a published report is enumerated exactly once across the \
                 walk, got {} entries out of {}",
                found.len(),
                entries.len()
            );
            assert_published_members(&case, found[0], row);
        }
    }
}

/// RULE, through the single-report reads a client drives after discovering an entry: the
/// enumerated identity resolves, at every version the report publishes, and the record those
/// reads serve is the one the entry projected.
#[tokio::test]
async fn a_disclosed_report_resolves_through_the_single_report_reads() {
    let router = emulator();

    for row in DISCLOSED {
        let versions = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            versions.status, 200,
            "case {:?}: the version listing must be served, got {} with {:?}",
            row.id, versions.status, versions.body
        );
        let published: Vec<i64> = versions
            .reports()
            .iter()
            .map(|summary| summary["version"].as_i64().unwrap_or_default())
            .collect();
        assert_eq!(
            published,
            row.versions.to_vec(),
            "case {:?}: every published version must be listed, got {published:?}",
            row.id
        );

        for version in row.versions {
            let case = format!("{} v{version}", row.id);
            let metadata = get_report_metadata(
                &router,
                &format!("?reportId={}&reportVersion={version}", row.id),
            )
            .await;
            assert_eq!(
                metadata.status, 200,
                "case {case:?}: the metadata read must be served, got {} with {:?}",
                metadata.status, metadata.body
            );
            let detail = &metadata.body["reportDetails"];
            for (member, published) in [
                ("name", row.name),
                ("series", row.series),
                ("category", row.category),
                ("acceptanceType", row.acceptance_type),
            ] {
                let reported = detail[member].as_str().unwrap_or_default();
                assert_eq!(
                    reported, published,
                    "case {case:?}: {member} is the value published for this report, \
                     expected {published:?}, got {reported:?}"
                );
            }
            assert_eq!(
                detail["arn"].as_str().unwrap_or_default(),
                format!(
                    "arn:aws:artifact:{HOME_REGION}::report/{}:{version}",
                    row.id
                ),
                "case {case:?}: the read names the ARN of the version asked for, got {detail:?}"
            );
        }

        // And the version the enumeration reports is the newest one the listing holds, which
        // is the version its ARN names.
        assert_eq!(
            published.iter().copied().next_back(),
            Some(row.latest),
            "case {:?}: the enumeration reports the newest published version, got \
             {published:?}",
            row.id
        );
    }
}
