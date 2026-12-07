// SPDX-License-Identifier: CC0-1.0

//! The nondisclosure class of the published report catalog: the reports AWS serves only
//! after the term governing them has been accepted by a click-through, which is what
//! `AcceptanceType$EXPLICIT` marks ("Require explicit click-through acceptance of the Term
//! associated with this Report.", `smithy_query(query="shape",shape="AcceptanceType")`).
//!
//! This class lives in its own file for the same reason [`super::accessibility_reports`]
//! does: it is a class of the published inventory in its own right. What distinguishes it is
//! not the SHAPE of a row but the acceptance its documents are published under — an audit
//! report of a certification programme is released under a nondisclosure term, so a
//! downloader is shown that term and accepts it before the document is served, while an
//! alignment document or a conformance report of [`super::SEED`] and
//! [`super::accessibility_reports`] is published for everyone and carries
//! `AcceptanceType$PASSTHROUGH`.
//!
//! # Why the catalog has to hold this class
//!
//! `AcceptanceType` is an enum of two values and a catalog entry carries one of them, so a
//! client decides whether to put a term document in front of a person by reading that
//! member: a published inventory that carries one value only makes the other class
//! unreachable — nothing to list, no term to accept and no download to gate — however
//! correctly the operations behave. The recorded `ListReports` body the catalog's classes
//! are read from enumerates a published inventory in which BOTH values occur, so the
//! inventory this emulator publishes holds reports of both: the rows below are its
//! `EXPLICIT` ones, each publishing its OWN term document, so a grant minted by accepting
//! one row's term is a receipt for that term and for no other row
//! ([`super::ComAmazonawsArtifactArtifactState::grant_covers`]).
//!
//! # What is transcribed and what is inferred
//!
//! Catalog membership is not something the model bounds — AWS Artifact has no
//! `CreateReport` — so a row is seeded only for a report whose published identity a
//! recording discloses, as [`super::programme_reports`] states the rule for the catalog as a
//! whole. TRANSCRIBED here is each row's `ReportId` and the NUMBER of versions it publishes:
//! the recorded catalog listing keys every entry by an ARN of the form
//! `arn:aws:artifact:<region>::report/<reportId>:<version>`, and the ids and latest versions
//! below are read off three of those keys (`report-ACMviMe3x6fbaA9b:3`,
//! `report-Cd8YrsCXl2dESBcz:2` and `report-Ci1od57vfDdFobb2:1`, quoted in
//! `issues/things-that-do-not-work/20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md`),
//! so the whole listing those ids come from is the inventory this catalog grows towards.
//! INFERRED, and marked as such on every row, is what that recording does not disclose for
//! those ids: the published title, series, category and description, and the instants the
//! versions cover. They are stated as the class publishes them — the examination and
//! attestation documents of a certification programme, one document per programme, on the
//! annual reporting cycle the catalog's other programme reports carry — and a later reading
//! of the published record decides them. The same inference is what
//! [`super::accessibility_reports`] records for a row whose published title the corpus never
//! showed.

use super::*;

/// The width a row states its published reporting period at; see
/// [`super::Report::period_fraction`].
use ::service_common::date_time_json::FractionalSeconds;

/// The category the examination and attestation documents of a certification programme are
/// published in — the same one the catalog's other audit documents carry.
const NDA_CATEGORY: &str = "Certifications and Attestations";

/// The reports this catalog publishes under a term that has to be accepted first.
///
/// The rows differ along what the report surface generalises over: the programme a document
/// is published for, the kind of document (two examination reports and an attestation), and
/// how many versions it publishes (three, two and one) — so the class is a SET of reports
/// governed by DISTINCT terms rather than one row standing for it, which is what makes a
/// grant minted under one of them a cross-term token for the others.
///
/// Every row is published on the ANNUAL reporting cycle the catalog's other programme
/// reports carry (1 November to 31 October of the following year), and an examination or
/// attestation document is published once the period it reports on has elapsed, so a
/// version's `published_at` closes the window it covers.
pub(super) const NDA_SEED: &[SeedReport] = &[
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-ACMviMe3x6fbaA9b:3`; every other member of this row is INFERRED, as this
        // file's header states, because the recording discloses no member of this entry.
        id: "report-ACMviMe3x6fbaA9b",
        name: "AWS SOC 1 Type 2 Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment relevant to a customer's internal control over financial \
                      reporting, covering the suitability of the design and the operating \
                      effectiveness of those controls over the reporting period.",
        series: "SOC 1",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-SOC-1-Type-2-Report.pdf",
        term_object: "AWS-SOC-1-Type-2-Report-Term.txt",
        // INFERRED, not transcribed: the recording discloses this id and the number of
        // versions it publishes, never its period text, so the width is the second
        // resolution the catalog's other programme reports carry.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2022NOV,
                period_end: T2023OCT31,
                published_at: T2023OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 2,
            },
            SeedVersion {
                version: 3,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 3,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Cd8YrsCXl2dESBcz:2`; the rest of the row is INFERRED.
        id: "report-Cd8YrsCXl2dESBcz",
        name: "AWS SOC 2 Type 2 Security, Availability, and Confidentiality Report",
        description: "Independent service auditor's examination report on the AWS control \
                      environment against the Trust Services criteria for security, \
                      availability and confidentiality, covering the suitability of the \
                      design and the operating effectiveness of those controls over the \
                      reporting period.",
        series: "SOC 2",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-SOC-2-Type-2-Report.pdf",
        term_object: "AWS-SOC-2-Type-2-Report-Term.txt",
        // INFERRED, as above.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[
            SeedVersion {
                version: 1,
                period_start: T2023NOV,
                period_end: T2024OCT31,
                published_at: T2024OCT31,
                sequence_number: 1,
            },
            SeedVersion {
                version: 2,
                period_start: T2024NOV,
                period_end: T2025OCT31,
                published_at: T2025OCT31,
                sequence_number: 2,
            },
        ],
    },
    SeedReport {
        // Id and published version count TRANSCRIBED from the recorded catalog key
        // `report-Ci1od57vfDdFobb2:1`; the rest of the row is INFERRED.
        id: "report-Ci1od57vfDdFobb2",
        name: "AWS PCI DSS Attestation of Compliance (AOC) and Responsibility Summary",
        description: "Attestation of Compliance issued by a qualified security assessor for \
                      the AWS services in scope of the Payment Card Industry Data Security \
                      Standard, with the summary of which requirements are the \
                      responsibility of AWS and which remain the customer's.",
        series: "PCI DSS",
        category: NDA_CATEGORY,
        acceptance_type: ACCEPTANCE_TYPE_EXPLICIT,
        document_object: "AWS-PCI-DSS-Attestation-of-Compliance.pdf",
        term_object: "AWS-PCI-DSS-Attestation-of-Compliance-Term.txt",
        // INFERRED, as above.
        period_fraction: FractionalSeconds::Canonical,
        versions: &[SeedVersion {
            version: 1,
            period_start: T2024NOV,
            period_end: T2025OCT31,
            published_at: T2025OCT31,
            sequence_number: 1,
        }],
    },
];
