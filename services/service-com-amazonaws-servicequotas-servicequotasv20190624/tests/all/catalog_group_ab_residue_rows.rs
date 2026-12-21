// SPDX-License-Identifier: CC0-1.0

//! The `dataexchange` and `ec2-ipam` rows whose published facts became citable after the
//! group-AB catalog work, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota
//! code AWS publishes for that service, and the row carries the members published UNDER THAT
//! CODE — the `QuotaName` AWS words it with, its `Value`, its `Unit`, its `Adjustable` and
//! `GlobalQuota` flags, a `QuotaArn` of the form
//! `arn:aws:servicequotas:<region>::<serviceCode>/<quotaCode>` and the `Description`
//! published for it — and the quota is published under that ONE code of its service. A code
//! AWS publishes that resolves to no row makes a limit a client cannot discover; a row
//! carrying a neighbouring plane's name, limit or unit resolves the code to a quota AWS never
//! published there.
//!
//! The rows below span what the rule generalises over rather than one recorded response: two
//! service codes; limits from 1 to 550 000; rows published both ways round on `Adjustable`;
//! a row measured in `Gigabytes` beside the unitless counts; planes counted per job, per
//! asset, per data owner, per data set, per resource discovery, per pool and per Region; and
//! the per-REGION class, which is asserted resource by resource rather than row by row.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of the
//! `dataexchange` and `ec2-ipam` service codes — AWS's published default-quota data for the
//! code (what `aws service-quotas list-aws-default-service-quotas --service-code <code>`
//! reports) — for which `QuotaCode` publishes which quota and for the name, limit, unit,
//! adjustability and sentence it states, which is where `src/state/quota_rows/<code>.rs`
//! takes each row from; AWS Data Exchange's own `LimitName` enum
//! (`smithy_query(query="shape", shape="LimitName")` on that service's model) for the names
//! that service publishes a limit under. `smithy_query(query="shape", shape="ServiceQuota")`
//! for the modelled members and for the `@length 0..350` bound asserted on a served sentence.
//! A row whose own sentence no source available here states carries the wording of its CLASS,
//! which is a choice of the catalog rather than a published fact, so this suite pins every
//! other member of such a row and asserts only that it publishes a sentence within that
//! bound.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `capitalised`, `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this
//! suite keeps no second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    capitalised, client, codes_publishing, default_quotas_by_code, emulator,
    DESCRIPTION_MAX_LENGTH,
};

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence AWS publishes under this code, where a source available here states it,
    /// and `None` where the catalog words the row from its class — in which case nothing
    /// about its text is pinned beyond the modelled bound.
    sentence: Option<&'static str>,
}

/// A countable, adjustable, per-Region row: the shape most published quotas have.
const fn row(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit: "None",
        adjustable: true,
        sentence: None,
    }
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The `Unit` AWS reports for a MEASURED quota.
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }

    /// The sentence AWS publishes under this code.
    const fn describe(mut self, sentence: &'static str) -> Self {
        self.sentence = Some(sentence);
        self
    }

    /// The members this row expects, as a served record carries them.
    fn expected_facts(&self) -> Value {
        json!({
            "QuotaName": self.quota_name,
            "Value": self.value,
            "Unit": self.unit,
            "Adjustable": self.adjustable,
            "GlobalQuota": false,
            "Period": Value::Null,
            "UsageMetric": Value::Null,
        })
    }
}

/// The same members, read off a served record.
fn served_facts(record: &Value) -> Value {
    json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    })
}

/// The two catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["dataexchange", "ec2-ipam"];

/// The table this suite pins.
const ROWS: &[Row] = &[
    // dataexchange — two planes of the job-CONCURRENCY class, each published as fixed and
    // each in the form stated under its own code: this service spells the counted job status
    // out in full under one code and abbreviates it under the other.
    row(
        "dataexchange",
        "L-37C425C6",
        "Concurrent in progress jobs to export assets to Amazon S3",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
         to export assets to Amazon S3.",
    ),
    row(
        "dataexchange",
        "L-340ED0B2",
        "Concurrent in progress jobs to delete data grants",
        5.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to delete \
         data grants.",
    ),
    // The SIZE of one asset — measured in gigabytes rather than counted — and the grants one
    // data owner may hold active and pending at once, the largest limit this service
    // publishes.
    row("dataexchange", "L-514CB613", "Asset size in GB", 100.0)
        .unit("Gigabytes")
        .fixed()
        .describe("The maximum size in GB of a single asset."),
    row(
        "dataexchange",
        "L-4F23AFE3",
        "Active and pending data grants",
        25_000.0,
    )
    .fixed()
    .describe("The maximum number of active and pending data grants from a single data owner."),
    // The REVISION plane of the AWS Lake Formation data permission data-set kind, published
    // at its own limit rather than at the one its sibling data-set kind carries.
    row(
        "dataexchange",
        "L-A15CB065",
        "Revisions per AWS Lake Formation data permission data set",
        20.0,
    )
    .describe(
        "The maximum number of revisions that a single AWS Lake Formation data permission \
         data set can contain.",
    ),
    // ec2-ipam — the organizational-unit exclusion plane of ONE resource discovery, with the
    // sentence AWS publishes under its code, and the resource-discovery plane of the Region,
    // published as fixed like the Region's IPAM plane (the per-Region class below).
    row(
        "ec2-ipam",
        "L-CD416D24",
        "Organizational unit exclusions per resource discovery",
        10.0,
    )
    .describe(
        "The maximum number of organizational unit exclusions you can add per resource \
         discovery.",
    ),
    row(
        "ec2-ipam",
        "L-F0D8E837",
        "Resource discoveries per Region",
        1.0,
    )
    .fixed(),
    // The ALLOCATION plane of ONE pool: a code this report did not cite, published with the
    // name and limit the recorded listing states for it, and the wording of its class for a
    // sentence no source available here states.
    row("ec2-ipam", "L-BE3D23C2", "Allocations per IPAM pool", 550_000.0),
];

/// The per-REGION class, resource by resource: `(QuotaCode, the resource counted, limit)`.
///
/// The class is ONE rule with the resource swapped — a quota named
/// `<Resource> per Region`, published as NOT adjustable, described as the resources that may
/// be created per AWS Region — so the resource-discovery plane of a Region is published
/// exactly as the IPAM plane of a Region is, and neither row can quietly carry the other's
/// name, limit or sentence. `L-F8B4A9E6` is the sourced row the class's form comes from and
/// is not a code this report cites.
const PER_REGION_RESOURCES: &[(&str, &str, f64)] = &[
    ("L-F8B4A9E6", "IPAMs", 1.0),
    ("L-F0D8E837", "resource discoveries", 1.0),
];

/// RULE: each of these codes answers the quota published UNDER IT, with every member AWS
/// publishes for it, through the listing and through the single default read alike, and under
/// one code of its service only.
#[tokio::test]
async fn each_code_answers_the_quota_published_under_it() {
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

        for row in ROWS {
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
                "case {case}: expected {wanted}, got {listed}"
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

            // A sentence a source available here states is pinned verbatim; one the catalog
            // words from the row's class is pinned only as a sentence within the modelled
            // bound, because its text is a choice of the catalog rather than a published fact.
            let served = listed["Description"].as_str().unwrap_or_default();
            if let Some(sentence) = row.sentence {
                assert_eq!(
                    served, sentence,
                    "case {case}: expected the text published under this code, got {listed}"
                );
            }
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                "case {case}: a published sentence fits the modelled bound, got {} characters",
                served.chars().count()
            );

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
        }
    }
}

/// RULE: a code belongs to ONE service code, so a quota code of one of these services
/// resolves nothing under the other — a row keyed under the wrong service would answer a
/// limit for a service that does not publish it.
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

    for row in ROWS {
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

/// RULE over a CLASS rather than a row: the per-Region planes of this service are one rule
/// with the counted resource swapped — each named for its own resource, published as fixed
/// and described as the resources that may be created per AWS Region.
#[tokio::test]
async fn the_per_region_class_is_published_once_per_resource() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "ec2-ipam").await;

    for (quota_code, counted, limit) in PER_REGION_RESOURCES {
        let case = format!("ec2-ipam/{quota_code} {counted}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(format!("{} per Region", capitalised(counted))),
                json!(format!(
                    "The maximum number of {counted} you can create per AWS Region."
                )),
                json!(limit),
                json!(false),
            ),
            "case {case}: expected the class published for this resource, got {quota}"
        );
    }
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: std::collections::BTreeSet<&str> =
        ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let units: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() == 2 && units.contains("Gigabytes"),
        "expected a measured row beside the unitless counts, got {units:?}"
    );

    let limits: std::collections::BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 6 && limits.contains(&1) && limits.contains(&550_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let cited = ROWS.iter().filter(|row| row.sentence.is_some()).count();
    assert!(
        cited >= 6 && cited < ROWS.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        ROWS.len()
    );
}
