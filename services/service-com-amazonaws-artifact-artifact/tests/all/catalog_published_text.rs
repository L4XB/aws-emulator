// SPDX-License-Identifier: CC0-1.0

//! What a catalog entry's catalog-owned members CARRY, end to end over HTTP.
//!
//! RULE: a report's title, series, category, acceptance type, published description and
//! coverage-period boundaries are owned by the PUBLISHER of the document, so for a given
//! report id and version every one of them is the value published for that report,
//! reproduced as published — never a sentence written about the document in its place —
//! and the same stored record answers every operation that projects it (`ListReports`,
//! `ListReportVersions` and `GetReportMetadata`). A report whose published identity is
//! known is therefore IN the inventory, carrying those values, or a client paging the
//! catalog to the end never discovers it and one that shows a description to an auditor
//! shows text its publisher never wrote.
//!
//! This suite is the TEXT side of that rule, and its table rows are the published
//! identities a recording of a live `ListReports` discloses, each spelled out from the
//! recorded entry that discloses it rather than from the seed in `src/state.rs` or from
//! `harness::CATALOG`, so a row reseeded with re-authored prose fails here. They differ
//! along what the rule generalises over: the publication class (an alignment document, a
//! certification, an independent assessment and a per-product accessibility-conformance
//! report), the series and category, how many versions the report publishes (one, two,
//! three, seven and nine), whether the publisher's own description text is disclosed, and
//! the shape of that text — one sentence, a paragraph, and a paragraph carrying the
//! punctuation (an apostrophe, quotation marks, an abbreviation's full stops and a date)
//! that a paraphrase of it drops.
//!
//! WHICH reports may be in the catalog at all is `catalog_published_identity.rs`; that
//! every disclosed entry is enumerated with its published non-text members is
//! `catalog_disclosed_entries.rs`. This one is about the published TEXT and about the one
//! record every projection of it reads.

use serde_json::Value;

use crate::harness::{
    assert_rendered_date_time, emulator, get_report_metadata, list_report_versions,
    page_size_case, walk_reports, HOME_REGION,
};

/// `LongStringAttribute`'s bounds, which `ReportSummary$description` and
/// `ReportDetail$description` both target: `@length(min: 1, max: 2048)`, `@pattern
/// ^[^<>]*$` (`smithy_query(query="shape",shape="ReportSummary")`).
const DESCRIPTION_MAX: usize = 2048;

/// The page sizes the enumeration is walked at: the unpaged call, the floor of
/// `MaxResultsAttribute`'s `@range(min: 1, max: 300)`, a size that cuts the catalog
/// mid-page, and its ceiling.
const PAGE_SIZES: &[Option<i32>] = &[None, Some(1), Some(4), Some(300)];

/// One report whose published identity a recording of a live `ListReports` discloses.
struct Published {
    /// The `ReportId` the recorded listing keys the entry by.
    id: &'static str,
    /// The published title, spelled as published.
    name: &'static str,
    series: &'static str,
    category: &'static str,
    /// One of `AcceptanceType`'s values.
    acceptance_type: &'static str,
    /// Every published version of the report, ascending; the last is the one the
    /// enumeration reports.
    versions: &'static [i64],
    /// The publisher's own description text, where a recording discloses it. `None` where
    /// it does not: the member is then still held to the rule's other half — one text,
    /// within the member's constraints, served by every projection of the record.
    description: Option<&'static str>,
}

/// The published identities this suite holds the catalog to.
///
/// Source: the recorded `ListReports` entries quoted in the issue reports under `issues/`
/// that name each id — the entry keyed `…/report/report-CKWRe4CwVxUEA8yg:2` discloses the
/// description below word for word, the entry keyed `…/report/report-6tWXUYrEgWzLlxAR:9`
/// discloses that report's title, series, category, acceptance type and version count, and
/// the other rows' titles and texts are the ones earlier recordings of the same listing
/// disclose. A report a recording keys but discloses no published identity for is NOT a row
/// here, and is not in the catalog either: the inventory may hold only reports whose
/// identity is known (`catalog_published_identity.rs`), so this table grows as the identity
/// behind one of those keys becomes known.
const PUBLISHED: &[Published] = &[
    Published {
        id: "report-073F0fUCdVVNKJrF",
        name: "AWS Outposts Rack Information Security FAQ",
        series: "AWS Services",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        versions: &[1, 2, 3],
        // A paragraph of several sentences, as its publisher wrote it.
        description: Some(
            "The AWS Outposts Information Security FAQ document is designed to help \
             customer teams responsible for information security evaluate the service \
             against their organizational requirements. The document is aligned to common \
             questions relating to people, process, and technology that this audience often \
             ask. This document is reviewed and updated regularly with the latest \
             information.",
        ),
    },
    Published {
        id: "report-5eevElBv6MyRmQsD",
        name: "United Arab Emirates (UAE) Information Assurance Regulation (IAR) \
               Compliance Assessment Report",
        series: "UAE TDRA IAR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        versions: &[1, 2, 3, 4, 5, 6, 7],
        // One sentence: a published description is as long as its publisher wrote it.
        description: Some(
            "Independent compliance assessment against the United Arab Emirates (UAE) \
             Information Assurance Regulation (IAR).",
        ),
    },
    Published {
        // Title, series, category, acceptance type and nine published versions disclosed;
        // the publisher's description text is not, so this row holds the catalog to the
        // rule's other half.
        id: "report-6tWXUYrEgWzLlxAR",
        name: "HDS Certification in English",
        series: "Healthcare",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9],
        description: None,
    },
    Published {
        id: "report-CKWRe4CwVxUEA8yg",
        name: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
               Italy\u{2019}s Circular 285/2013",
        series: "Laws and Regulations",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        versions: &[1, 2],
        // The published text, punctuation included: an apostrophe, quotation marks around
        // the short name of the circular, an abbreviation's full stops and a date. A
        // paraphrase of this document's description is what this row rejects.
        description: Some(
            "This document provides information to financial institutions that are located \
             in Italy and seek to use AWS services. It provides various considerations \
             related to the European Banking Authority's (EBA) Guidelines on outsourcing \
             arrangements and the national discretion for its application to the Italian \
             market according to Circular No. 285 issued by the Bank of Italy on December \
             17th, 2013 (\"Circular 285\"), as amended from time to time.",
        ),
    },
    Published {
        // The per-product class: its published description is written about the template
        // the class reports on, so every report of the class carries that one text.
        id: "report-EoPCqoQjoEEMygkU",
        name: "Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        versions: &[1],
        description: Some(
            "This document is an Accessibility Conformance Report (ACR) based on the ITI \
             VPAT\u{00ae} and is intended to provide information on the accessibility of \
             the relevant AWS product or service. The VPAT references accessibility \
             standards for information and communications technology including: Section 508 \
             (U.S.), EN 301 549 (EU), and W3C/WAI WCAG.",
        ),
    },
];

/// The newest version `row` publishes — the one the enumeration reports.
fn latest(row: &Published) -> i64 {
    *row.versions
        .last()
        .expect("a published report publishes a version")
}

/// The entry the walk reported for `row`, or a failure naming the walk.
fn enumerated<'a>(case: &str, entries: &'a [(usize, Value)], row: &Published) -> &'a Value {
    let found: Vec<&Value> = entries
        .iter()
        .map(|(_, summary)| summary)
        .filter(|summary| summary["id"].as_str() == Some(row.id))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: a published report is enumerated exactly once across the walk, got \
         {} entries out of {}",
        found.len(),
        entries.len()
    );
    found[0]
}

/// Assert `entry` carries the published values of `row`'s catalog-owned text members.
fn assert_published_text(case: &str, entry: &Value, row: &Published) {
    for (member, published) in [
        ("name", row.name),
        ("series", row.series),
        ("category", row.category),
        ("acceptanceType", row.acceptance_type),
    ] {
        let reported = entry[member].as_str().unwrap_or_default();
        assert_eq!(
            reported, published,
            "case {case:?}: {member} is the value published for this report, expected \
             {published:?}, got {reported:?}"
        );
    }

    let served = entry["description"].as_str().unwrap_or_default();
    // Whether or not the publisher's text is disclosed, the member's own constraints hold.
    assert!(
        (1..=DESCRIPTION_MAX).contains(&served.chars().count())
            && !served.contains('<')
            && !served.contains('>'),
        "case {case:?}: a description must match ^[^<>]*$ within 1..=2048 characters, got \
         {served:?}"
    );
    if let Some(published) = row.description {
        assert_eq!(
            served, published,
            "case {case:?}: description is the publisher's own text for this report, \
             reproduced as published, expected {published:?}, got {served:?}"
        );
    } else {
        // Nothing to compare against, so what is asserted is that the entry describes the
        // document rather than restating its identity.
        assert!(
            served != row.name && served != row.series && served != row.category,
            "case {case:?}: a description describes the document rather than restating its \
             name, series or category, got {served:?}"
        );
    }
}

/// RULE: every published identity is enumerated with the publisher's values for its text
/// members, on whichever page and at whichever page size.
#[tokio::test]
async fn every_published_report_is_enumerated_with_its_published_text() {
    let router = emulator();

    for size in PAGE_SIZES {
        let walked = page_size_case(*size);
        let entries = walk_reports(&router, &walked, *size).await;

        for row in PUBLISHED {
            let case = format!("{walked} {}", row.id);
            let entry = enumerated(&case, &entries, row);
            assert_published_text(&case, entry, row);
            assert_eq!(
                entry["version"].as_i64(),
                Some(latest(row)),
                "case {case:?}: the entry names the report's latest published version, got \
                 {entry:?}"
            );
            assert_eq!(
                entry["arn"].as_str().unwrap_or_default(),
                format!(
                    "arn:aws:artifact:{HOME_REGION}::report/{}:{}",
                    row.id,
                    latest(row)
                ),
                "case {case:?}: the entry is keyed by the ARN of the version it names, got \
                 {entry:?}"
            );
            // The coverage period of the version the entry names, in the modelled form:
            // `periodStart`/`periodEnd` target `TimestampAttribute`
            // (`@timestampFormat date-time`), so each is an RFC 3339 string naming the
            // instant, never an epoch-seconds number.
            let start = assert_rendered_date_time(&case, "periodStart", &entry["periodStart"]);
            let end = assert_rendered_date_time(&case, "periodEnd", &entry["periodEnd"]);
            assert!(
                start.secs() < end.secs(),
                "case {case:?}: a coverage period opens before it closes, got {entry:?}"
            );
        }
    }
}

/// RULE, the one-record half: every operation that projects a report's text reports the
/// same published values, at every version the report publishes.
#[tokio::test]
async fn every_projection_of_a_report_reports_the_published_text() {
    let router = emulator();
    let entries = walk_reports(&router, "one record", Some(3)).await;

    for row in PUBLISHED {
        // Every published version of the report, as the report's own listing reports them.
        let listed = list_report_versions(&router, &format!("?reportId={}", row.id)).await;
        assert_eq!(
            listed.status, 200,
            "case {:?}: the version listing must be served, got {} with {:?}",
            row.id, listed.status, listed.body
        );
        let published: Vec<i64> = listed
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

        for summary in listed.reports() {
            let case = format!(
                "{} v{} listed",
                row.id,
                summary["version"].as_i64().unwrap_or_default()
            );
            assert_published_text(&case, summary, row);
        }

        for version in row.versions {
            let case = format!("{} v{version} metadata", row.id);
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
            assert_published_text(&case, &metadata.body["reportDetails"], row);
        }

        // And the entry the enumeration reported carries that same text, so a client that
        // discovered the report there and then read it sees one record.
        let case = format!("{} enumerated", row.id);
        assert_published_text(&case, enumerated(&case, &entries, row), row);
    }
}
