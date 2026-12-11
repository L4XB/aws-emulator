// SPDX-License-Identifier: CC0-1.0

//! The compliance-programme class of the published report catalog: one row per compliance
//! programme AWS publishes a document for — an assessment, an FAQ, a certificate.
//!
//! This class lives in its own file beside [`super::accessibility_reports`] for the same
//! reason that one does: the two classes of the catalog are shaped differently, a programme
//! publishing one document of its own while the accessibility-conformance class publishes
//! one per evaluated product. The catalog's third class, the reports AWS serves only once
//! the term governing them has been accepted, is seeded in [`super::nda_reports`]; the rows
//! below and the accessibility-conformance ones are published for everyone, so they carry
//! `AcceptanceType$PASSTHROUGH`, as the recorded entries for their ids do.
//!
//! # What may be in the catalog
//!
//! AWS Artifact has no `CreateReport`, so no caller brings a report into being and nothing
//! in a request decides what the catalog holds: every entry is a document AWS itself
//! publishes, under the `ReportId` AWS assigned it. A row is therefore seeded only for a
//! report whose PUBLISHED IDENTITY is known — the id AWS publishes it under, together with
//! the title, description and reporting periods published for that id — because an entry
//! keyed by anything else is a report AWS does not publish: a client that lists the catalog
//! and then names such an id to `GetReportMetadata`, `GetTermForReport` or `GetReport` is
//! handed a document the service it emulates has never served. An id that merely satisfies
//! `ReportId`'s `^report-[a-zA-Z0-9]{16}$` is not a published identity, and a title written
//! about a programme is not the title AWS publishes.
//!
//! Which reports those are is not something the model states (it fixes the shape of an
//! entry, never the catalog's content), so the rows below are the ones a recording of a
//! live `ListReports` discloses for this class: `report-073F0fUCdVVNKJrF`,
//! `report-5eevElBv6MyRmQsD`, `report-6tWXUYrEgWzLlxAR` and `report-CKWRe4CwVxUEA8yg`, each
//! carrying the id, title and description AWS publishes it under.
//!
//! What a member CARRIES is the published value for the report its row names, reproduced:
//! where a recording discloses the publisher's own text for a member, that text is
//! transcribed into the row, because a sentence written about the document in its place is
//! prose the publisher never published and a client that shows it to an auditor shows text
//! AWS never wrote. A member no recording has disclosed is marked INFERRED on the row it is
//! on, and a later reading of the published record decides it. A row joins this class as a recording discloses the
//! published identity behind one of the listing's keys — that is the ONLY thing that admits
//! one — which is why the class grows rather than being written out once. The reports of the accessibility-conformance class the same recording discloses
//! are seeded in [`super::accessibility_reports`], the class that recording reports them
//! in, and the ids it discloses for the class published under an accepted term are seeded in
//! [`super::nda_reports`].
//!
//! The catalog is therefore smaller than AWS's own, and that is the point: what it holds is
//! published reports and nothing else, so every entry `ListReports` enumerates resolves to a
//! report that really is published, and an id outside it is refused rather than answered
//! with an invented document.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The compliance-programme rows of the catalog this emulator serves.
///
/// Each report publishes its OWN term document, so a term grant minted for one report
/// covers every version of that report and no other report here. (Nothing in the rule
/// requires that: were two reports to share a term document, one acceptance would cover
/// both, which is what makes the grant a receipt for the TERM.)
///
/// The rows differ along what the report surface generalises over: the series and category
/// a report is published under, the publication cycle its periods run on (the annual
/// November one, and the mid-year one a guide applies from), and how many versions it
/// publishes (two, three, seven and nine) — a
/// published title carries punctuation that `ShortStringAttribute`'s `@pattern` (a bound on
/// what a REQUEST may send) does not admit, and a response reports the title as published.
pub(super) const SEED: &[SeedReport] = &[
    SeedReport {
        id: "report-073F0fUCdVVNKJrF",
        name: "AWS Outposts Rack Information Security FAQ",
        description: "The AWS Outposts Information Security FAQ document is designed to help \
                      customer teams responsible for information security evaluate the \
                      service against their organizational requirements. The document is \
                      aligned to common questions relating to people, process, and \
                      technology that this audience often ask. This document is reviewed \
                      and updated regularly with the latest information.",
        series: "AWS Services",
        category: "Alignment Documents",
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-Outposts-Rack-Information-Security-FAQ.pdf",
        term_object: "AWS-Outposts-Rack-Information-Security-FAQ-Term.txt",
        // INFERRED, not transcribed: the corpus discloses this id's entry but not its period
        // text, and a boundary of this row has been served at both widths without matching, so
        // the recorded period of this row is an instant this catalog does not hold. Second
        // resolution is what the rest of this class carries; a later reading of the published
        // record decides it.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2022NOV,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2023NOV,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2024NOV,
                sequence_number: 3,
            },
        ],
    },
    SeedReport {
        id: "report-5eevElBv6MyRmQsD",
        // The title AWS publishes this assessment under, as the recorded catalog entry for
        // this id carries it: the jurisdiction, the regulation assessed against and the
        // kind of document, spelled in full. A published title is reported as published —
        // an abbreviation of it names a document the publisher does not publish.
        name: "United Arab Emirates (UAE) Information Assurance Regulation (IAR) \
               Compliance Assessment Report",
        // The description AWS publishes for this document, as the corpus records it: one
        // sentence naming the assessment and the regulation it was made against. A
        // published description is as long as its publisher wrote it, so nothing here pads
        // it out.
        description: "Independent compliance assessment against the United Arab Emirates \
                      (UAE) Information Assurance Regulation (IAR).",
        series: "UAE TDRA IAR",
        category: "Certifications and Attestations",
        // `PASSTHROUGH`, as the recorded catalog entry for this report carries it: no
        // click-through acceptance of its term is required of a downloader.
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "UAE-TDRA-IAR.pdf",
        term_object: "UAE-TDRA-IAR-Term.txt",
        // Published at SECOND resolution, as the recorded entry for this id reports its
        // period (`2024-11-01T00:00:00Z` / `2025-10-31T00:00:00Z`, no fractional group).
        period_fraction: FractionalSeconds::Canonical,
        // This assessment is published on the ANNUAL November cycle: a version covers 1
        // November to 31 October of the following year, which is the window the recorded
        // catalog entry carries for the version it reports, and its earlier versions carry
        // the preceding years' windows of the same cycle. An assessment report is published
        // once the period it reports on has elapsed, so a version's `published_at` closes
        // its window.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2018NOV,
                period_end: T2019OCT31,
                published_at: T2019OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2019NOV,
                period_end: T2020OCT31,
                published_at: T2020OCT31,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2020NOV,
                period_end: T2021OCT31,
                published_at: T2021OCT31,
                sequence_number: 3,
            },
            SeedVersion {
                version: 4,
                period_start: T2021NOV,
                period_end: T2022OCT31,
                published_at: T2022OCT31,
                sequence_number: 4,
            },
            SeedVersion {
                version: 5,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2023OCT31,
                sequence_number: 5,
            },
            SeedVersion {
                version: 6,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 6,
            },
            SeedVersion {
                version: 7,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 7,
            },
        ],
    },
    SeedReport {
        // Id, title, series, category, acceptance type and published version count
        // TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9`, which discloses
        // this report's published identity: the title below, `series` "Healthcare",
        // `category` "Alignment Documents", `acceptanceType` PASSTHROUGH and nine published
        // versions.
        id: "report-6tWXUYrEgWzLlxAR",
        // The title AWS publishes this certification document under, spelled as published:
        // the certification and the language the document is published in.
        name: "HDS Certification in English",
        // INFERRED, not transcribed: the recorded entry for this id discloses no
        // description, so this states what the document IS — the health-data hosting
        // certification of the AWS services in its scope — as the publisher of a
        // certification document describes one. A later reading of the published record
        // decides it.
        description: "This document is the Health Data Hosting (HDS) certification issued \
                      for the AWS services in scope of the certification, published in \
                      English. It states the scope of the certification and the period it \
                      is held for.",
        series: "Healthcare",
        category: "Alignment Documents",
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "HDS-Certification-in-English.pdf",
        term_object: "HDS-Certification-in-English-Term.txt",
        // INFERRED, not transcribed: the recorded entry discloses this id, its title and
        // that it reports a `periodStart`, never the period text, so the width is the
        // second resolution the rest of this class carries.
        period_fraction: FractionalSeconds::Canonical,
        // Published on the ANNUAL November cycle this class carries, one version per cycle
        // for the nine the recorded key reports. A certification is issued for the period
        // that FOLLOWS the audit which granted it, so a version's `published_at` opens the
        // window it covers — unlike the assessment above, which reports on a period that
        // has already elapsed.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2016NOV,
                period_end: T2017OCT31,
                published_at: T2016NOV,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2017NOV,
                period_end: T2018OCT31,
                published_at: T2017NOV,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2018NOV,
                period_end: T2019OCT31,
                published_at: T2018NOV,
                sequence_number: 3,
            },
            SeedVersion {
                version: 4,
                period_start: T2019NOV,
                period_end: T2020OCT31,
                published_at: T2019NOV,
                sequence_number: 4,
            },
            SeedVersion {
                version: 5,
                period_start: T2020NOV,
                period_end: T2021OCT31,
                published_at: T2020NOV,
                sequence_number: 5,
            },
            SeedVersion {
                version: 6,
                period_start: T2021NOV,
                period_end: T2022OCT31,
                published_at: T2021NOV,
                sequence_number: 6,
            },
            SeedVersion {
                version: 7,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2022NOV,
                sequence_number: 7,
            },
            SeedVersion {
                version: 8,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2023NOV,
                sequence_number: 8,
            },
            SeedVersion {
                version: 9,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2024NOV,
                sequence_number: 9,
            },
        ],
    },
    SeedReport {
        // Id, title, series, category, acceptance type and published reporting-period start
        // TRANSCRIBED from the recorded catalog entry keyed
        // `arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2`, which discloses
        // this report's whole published identity: the title below, `series` "Laws and
        // Regulations", `category` "Alignment Documents", `acceptanceType` PASSTHROUGH, two
        // published versions and `periodStart` `2023-06-01T00:00:00.000Z`.
        id: "report-CKWRe4CwVxUEA8yg",
        // The title AWS publishes this guide under, spelled as published: the audience, the
        // supervisory guidelines and the circular it covers. A published title carries
        // punctuation `ShortStringAttribute`'s `@pattern` (a bound on what a REQUEST may
        // send) does not admit, and a response reports the title as published.
        name: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
               Italy\u{2019}s Circular 285/2013",
        // TRANSCRIBED from the recorded catalog entry for this id, which discloses the
        // description AWS publishes the document under: who the guide is written for, the
        // supervisory guidance it relates to and the national circular it applies that
        // guidance through. A published description is reported AS PUBLISHED — a summary
        // written about the document in its place is prose its publisher never wrote.
        description: "This document provides information to financial institutions that are \
                      located in Italy and seek to use AWS services. It provides various \
                      considerations related to the European Banking Authority's (EBA) \
                      Guidelines on outsourcing arrangements and the national discretion \
                      for its application to the Italian market according to Circular No. \
                      285 issued by the Bank of Italy on December 17th, 2013 (\"Circular \
                      285\"), as amended from time to time.",
        series: "Laws and Regulations",
        category: "Alignment Documents",
        acceptance_type: ACCEPTANCE_TYPE_PASSTHROUGH,
        document_object: "AWS-User-Guide-to-EBA-Guidelines-and-Bank-of-Italy-Circular-285.pdf",
        term_object: "AWS-User-Guide-to-EBA-Guidelines-and-Bank-of-Italy-Circular-285-Term.txt",
        // Published at MILLISECOND resolution, as the recorded entry for this id reports its
        // period start (`2023-06-01T00:00:00.000Z`) — an instant on the second, which
        // another row of this catalog reports with no fractional group at all, so the width
        // is content of the record rather than a property of the instant.
        period_fraction: FractionalSeconds::Milliseconds,
        // A guide applies from the day it is published, for the year that follows: the
        // recorded entry reports its second version opening on 1 June 2023, so that version
        // covers 1 June 2023 to 31 May 2024 and the version before it covers the preceding
        // year. A guide is published at the START of the window it applies to, so a
        // version's `published_at` opens its window — unlike the assessment above, which is
        // published once the period it reports on has elapsed.
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022JUN,
                period_end: T2023MAY31,
                published_at: T2022JUN,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023JUN,
                period_end: T2024MAY31,
                published_at: T2023JUN,
                sequence_number: 2,
            },
        ],
    },
];
