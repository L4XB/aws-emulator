// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the `dataexchange`, `datapipeline`, `discovery` and `ec2-ipam`
//! catalogs publish under the `QuotaCode`s their recorded listings bind, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota
//! code AWS publishes for that service, keyed under that service code, and the row carries
//! every member published UNDER THAT CODE — the `QuotaName` AWS words it with, the `Value`,
//! `Unit`, `Adjustable` and `GlobalQuota` it publishes, a `QuotaArn` of the form
//! `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>`, and the `Description`
//! published for it. A modelled member AWS populates is not optional output: a row that
//! omits one is a row a client can neither render nor join on. Where the sentence published
//! under a code is not stated by any source available here, the row carries the sentence of
//! its own CLASS as that service's SOURCED rows of the same shape word it, and where no
//! sourced row of its shape states one it carries none rather than a wording invented for
//! the single row.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! four service codes; limits from 1 to 25 000; rows published both ways round on
//! `Adjustable`; a row measured in gigabytes beside unitless counts; planes counted per
//! account, per pipeline object, per job, per IPAM, per resource discovery and per Region;
//! and the two CLASSES these catalogs publish per member of a family — the contiguous blocks
//! of an address family and the UTF-8 byte size of a part of a pipeline definition — which
//! are asserted family by family and part by part rather than row by row.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! of these four service codes — AWS's published default-quota data for the code (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) — for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability and
//! text it states, which is where `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`) is the one `quota_workflow.rs` owns,
//! so this suite keeps no second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The four catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["dataexchange", "datapipeline", "discovery", "ec2-ipam"];

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // dataexchange — the pending-grant plane counted between one data owner and one
        // consumer account (adjustable), rows of the job-CONCURRENCY class this service
        // publishes as fixed, the two asset planes of one import and one export JOB, and the
        // asset plane of one revision.
        published_row(
            "dataexchange",
            "L-1FA7039C",
            "Pending data grants per consumer",
            20.0,
        )
        .describe(
            "The maximum number of pending data grants from a single data owner to a single \
             consumer account.",
        ),
        published_row(
            "dataexchange",
            "L-7878C4C3",
            "Concurrent in progress jobs to create Amazon S3 data access assets from S3 buckets",
            5.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to create \
             Amazon S3 data access assets from S3 buckets.",
        ),
        published_row(
            "dataexchange",
            "L-52FCAA8A",
            "Concurrent in progress jobs to export assets to a signed URL",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to export assets to a signed URL.",
        ),
        published_row(
            "dataexchange",
            "L-694A226E",
            "Assets per import job from Amazon S3",
            100.0,
        )
        .fixed()
        .describe("The maximum number of assets you can import from Amazon S3 in a single job."),
        published_row(
            "dataexchange",
            "L-B13AFAD0",
            "Asset per export job from Amazon S3",
            100.0,
        )
        .fixed()
        .describe("The maximum number of assets you can export to Amazon S3 in a single job."),
        published_row("dataexchange", "L-92FCD39C", "Assets per revision", 10_000.0)
            .describe("The maximum number of assets that a single revision can contain."),
        published_row(
            "dataexchange",
            "L-A1C96D1F",
            "Concurrent in progress jobs to import assets from Amazon API Gateway",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from Amazon API Gateway.",
        ),
        // datapipeline — the object plane of one pipeline (adjustable, with a sentence of
        // its own wording) and the EC2-instance plane of one `Ec2Resource` object, whose
        // sentence is the counted form of this service's `Number of …` class and is what the
        // recorded listing carries under that code. The whole-object row of the UTF-8
        // byte-size class is asserted by the class test below instead, because the sentence
        // published under its code is not among the data available here.
        published_row(
            "datapipeline",
            "L-68BE1CDF",
            "Number of objects per pipeline",
            100.0,
        )
        .describe("The maximum number of objects that you can define per pipeline."),
        published_row(
            "datapipeline",
            "L-69A30F0F",
            "Number of EC2 instances per Ec2Resource object",
            1.0,
        )
        .fixed()
        .describe("The maximum number of EC2 instances per Ec2Resource object."),
        // discovery — the daily deletion plane, whose published sentence names the day its
        // deletions are counted over, which the quota's name does not state.
        published_row(
            "discovery",
            "L-D0845C33",
            "Deletions of import records per day",
            25_000.0,
        )
        .fixed()
        .describe(
            "The maximum number of deletions of import records per day. Each day starts at \
             00:00 UTC.",
        ),
        // ec2-ipam — three planes of ONE IPAM, the IPv6 half of the contiguous-block class,
        // the Region's single-IPAM plane (the one row of this catalog published as fixed)
        // and the organizational-unit exclusion plane of one resource discovery, which
        // publishes no sentence.
        published_row(
            "ec2-ipam",
            "L-BB69F419",
            "Internet Registry Associations per IPAM",
            20.0,
        )
        .describe("The maximum number of internet registry associations you can have per IPAM."),
        published_row(
            "ec2-ipam",
            "L-853116AC",
            "Prefix List Resolvers per IPAM",
            10.0,
        )
        .describe("The maximum number of prefix list resolvers you can have per IPAM."),
        published_row(
            "ec2-ipam",
            "L-037D1B6C",
            "Resource discovery associations per IPAM",
            5.0,
        )
        .describe("The maximum number of resource discoveries you can associate per IPAM."),
        published_row("ec2-ipam", "L-50203861", "Max IPv6 Contig Blocks", 1.0).describe(
            "The maximum number of IPv6 contiguous blocks that you can allocate in this region.",
        ),
        published_row("ec2-ipam", "L-F8B4A9E6", "IPAMs per Region", 1.0)
            .fixed()
            .describe("The maximum number of IPAMs you can create per AWS Region."),
        published_row(
            "ec2-ipam",
            "L-CD416D24",
            "Organizational unit exclusions per resource discovery",
            10.0,
        )
        .describe(
            "The maximum number of organizational unit exclusions you can add per resource \
             discovery.",
        ),
        // dataexchange — the two further job-CONCURRENCY planes whose own sentence the
        // recorded listing states, the SIZE of one asset (the one row of these catalogs
        // measured in gigabytes) and the grants one data owner may have active and pending.
        published_row(
            "dataexchange",
            "L-37C425C6",
            "Concurrent in progress jobs to export assets to Amazon S3",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to export assets to Amazon S3.",
        ),
        published_row(
            "dataexchange",
            "L-340ED0B2",
            "Concurrent in progress jobs to delete data grants",
            5.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
             delete data grants.",
        ),
        published_row("dataexchange", "L-514CB613", "Asset size in GB", 100.0)
            .unit("Gigabytes")
            .fixed()
            .describe("The maximum size in GB of a single asset."),
        published_row(
            "dataexchange",
            "L-4F23AFE3",
            "Active and pending data grants",
            25_000.0,
        )
        .fixed()
        .describe(
            "The maximum number of active and pending data grants from a single data owner.",
        ),
    ]
}

/// The contiguous-BLOCK class of `ec2-ipam`, family by family: `(QuotaCode, family, blocks)`.
///
/// The class is one rule — `Max <family> Contig Blocks`, allocated in the Region, published
/// as adjustable — so it is asserted over both address families rather than over one row.
const CONTIGUOUS_BLOCK_FAMILIES: &[(&str, &str, f64)] =
    &[("L-E9C7F47C", "IPv4", 2.0), ("L-50203861", "IPv6", 1.0)];

/// The UTF-8 BYTE-SIZE class of `datapipeline`, part by part: `(QuotaCode, part, bytes)`.
///
/// The class is one rule too — `Number of UTF8 bytes per <part>`, published as NOT
/// adjustable and unitless, with the class's sentence around that same part — so the row
/// for the whole object is published exactly as the two field rows are, with only the part
/// of the pipeline definition differing.
const UTF8_BYTE_SIZE_PARTS: &[(&str, &str, f64)] = &[
    ("L-F1DEF7D4", "field", 10_240.0),
    ("L-064F8D6F", "field name or identifier", 256.0),
    ("L-A7452F9F", "object", 15_360.0),
];

/// RULE: a quota code one of these services publishes answers a row of THAT service's
/// catalog, carrying the members published under it — through the listing, through the
/// single default read and through the applied read alike — and under no other service code
/// of the four.
#[tokio::test]
async fn every_completed_row_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let mut catalogs = std::collections::BTreeMap::new();
        for service_code in SERVICE_CODES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = &catalogs[row.service_code];
            let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none \
                     among {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            let wanted = row.expected_facts();
            assert_eq!(
                served_facts(listed),
                wanted,
                "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{}/{}",
                    row.service_code, row.quota_code
                )),
                "case {case}: an AWS-default quota's ARN names the Region, the service code \
                 and the quota code, got {listed}"
            );

            match pinned_sentence(&row) {
                Some(sentence) => {
                    assert_eq!(
                        listed["Description"],
                        json!(sentence),
                        "case {case}: expected the text published under this code {sentence:?}, \
                         got {listed}"
                    );
                    let served = listed["Description"].as_str().unwrap_or_default();
                    assert!(
                        (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                        "case {case}: a published text fits the modelled bound, got {} \
                         characters",
                        served.chars().count()
                    );
                }
                // No source available here states this row's own sentence, and no sourced row
                // of its shape states the class's: it publishes none rather than a wording
                // invented for it.
                None => assert_eq!(
                    listed["Description"],
                    Value::Null,
                    "case {case}: a row whose published sentence is not citable carries none, \
                     got {listed}"
                ),
            }

            // The quota is published under this one code of its service...
            let carriers = codes_publishing(catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );

            // ...and the single default read answers the record the listing carries.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );

            // And the APPLIED read resolves the same quota at the same default, because the
            // value in force for a code with no increase behind it is that code's published
            // default.
            let applied = caller
                .ok(
                    "GetServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                (
                    applied["QuotaCode"].clone(),
                    applied["QuotaName"].clone(),
                    applied["Value"].clone(),
                    applied["Unit"].clone(),
                ),
                (
                    json!(row.quota_code),
                    json!(row.quota_name),
                    json!(row.value),
                    json!(row.unit),
                ),
                "case {case}: the applied read resolves the same quota at its published \
                 default, got {applied}"
            );
        }
    }
}

/// RULE: a row is keyed under its OWN `ServiceCode`, so a quota code of one of these
/// services resolves nothing under another — a catalog keyed under the wrong service code
/// would answer a limit for a service that does not publish it.
#[tokio::test]
async fn a_code_resolves_under_its_own_service_code_only() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    let mut catalogs = std::collections::BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(&caller, service_code).await,
        );
    }

    for row in rows() {
        for other in SERVICE_CODES
            .iter()
            .filter(|code| **code != row.service_code)
        {
            let case = format!("{other}/{}", row.quota_code);
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {case}: a quota belongs to one service code, got it published here too"
            );
            let (status, error) = caller
                .refused(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": other, "QuotaCode": row.quota_code}),
                )
                .await;
            assert_eq!(
                (status, error.as_str()),
                (400, "NoSuchResourceException"),
                "case {case}: another service's code must resolve nothing here"
            );
        }
    }
}

/// RULE over a CLASS rather than a row: the contiguous-block planes of the two address
/// families are one rule with the family swapped — each is named for its own family and
/// described as the blocks of that family allocated in the Region — so neither family's row
/// can quietly carry the other's name or sentence.
#[tokio::test]
async fn the_contiguous_block_class_is_published_once_per_address_family() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "ec2-ipam").await;

    for (quota_code, family, blocks) in CONTIGUOUS_BLOCK_FAMILIES {
        let case = format!("ec2-ipam/{quota_code} {family}");
        let quota = catalog.get(*quota_code).unwrap_or_else(|| {
            panic!("case {case}: the catalog publishes a row for this address family")
        });
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(format!("Max {family} Contig Blocks")),
                json!(format!(
                    "The maximum number of {family} contiguous blocks that you can allocate in \
                     this region."
                )),
                json!(blocks),
                json!(true),
            ),
            "case {case}: expected the class published for this family, got {quota}"
        );
    }
}

/// RULE over a CLASS rather than a row: the UTF-8 byte-size planes of a pipeline definition
/// are one rule with the part swapped — each is named for the part it bounds and described
/// as the bytes that part may hold — so the plane of a whole object is published exactly as
/// the plane of a field is.
#[tokio::test]
async fn the_utf8_byte_size_class_is_published_once_per_part() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, "datapipeline").await;

    for (quota_code, part, bytes) in UTF8_BYTE_SIZE_PARTS {
        let case = format!("datapipeline/{quota_code} {part}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this part"));
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Unit"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(format!("Number of UTF8 bytes per {part}")),
                json!(format!("The maximum number of UTF8 bytes per {part}.")),
                json!(bytes),
                json!("None"),
                json!(false),
            ),
            "case {case}: expected the class published for this part, got {quota}"
        );
    }
}

/// The pinned table spans the class it asserts rather than one recorded row: all four
/// service codes, both adjustabilities, limits across four orders of magnitude, and a row
/// measured in gigabytes beside the unitless counts.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    let services: std::collections::BTreeSet<&str> =
        rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let described = rows
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert_eq!(
        described,
        rows.len(),
        "expected every pinned row to publish the sentence AWS words it with, got {described} \
         of {}",
        rows.len()
    );

    let units: std::collections::BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 2 && units.contains("Gigabytes"),
        "expected the table to span the units these catalogs publish, got {units:?}"
    );

    let limits: std::collections::BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 6 && limits.contains(&1) && limits.contains(&25_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
