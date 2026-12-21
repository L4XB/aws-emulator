// SPDX-License-Identifier: CC0-1.0

//! The rows and sentences the `dataexchange`, `datapipeline`, `devicefarm`, `discovery`,
//! `drs`, `dsql` and `ec2-ipam` catalogs publish, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers with ONE row per
//! quota AWS publishes for that service, each under the `QuotaCode` AWS mints for it and
//! carrying that code's own `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric` and — wherever AWS publishes a sentence for the quota — its
//! `Description`. A quota AWS publishes that answers no row is a limit a client cannot
//! discover at all, and a row served without the sentence AWS publishes under its code
//! makes a documented quota look undocumented.
//!
//! SOURCE: AWS's published Service Quotas data for each of these seven service codes (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) and
//! the recorded default-quota listing of each code, which states which quota a `QuotaCode`
//! publishes and the members published under it, as `src/state/quota_rows/<code>.rs` carries
//! them. A member no source available here states is published by no row at all rather than
//! guessed, which is what [`Sentence::Unpublished`] is for: a row pinned that way carries no
//! `Description` rather than a wording of the catalog's own, and its other members are
//! asserted as usual.
//!
//! The table spans the class rather than one recorded row: seven service codes; counted
//! planes beside planes measured in minutes and in prefix sizes; limits from 1 to 25 000;
//! adjustable rows beside fixed ones; a RATE row published over a five-minute window and a
//! metered row published over the window its usage series is published at, beside rows
//! published over no window; and rows metered by an `AWS/Usage` resource count beside rows
//! metered by nothing.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `resource_count`, `Metric`)
//! is the one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, default_quotas_by_code, emulator, resource_count, Client, Metric,
};

/// The seven catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "dataexchange",
    "datapipeline",
    "devicefarm",
    "discovery",
    "drs",
    "dsql",
    "ec2-ipam",
];

/// What a row publishes for `Description`.
#[derive(Debug)]
enum Sentence {
    /// AWS's own published sentence, verbatim.
    Published(&'static str),
    /// No source available here states the sentence AWS publishes under this code, so the
    /// row publishes no `Description` member rather than a wording of this catalog's own.
    Unpublished,
}

/// One published row: the code, and the facts the service publishes under it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    sentence: Sentence,
    /// `(PeriodValue, PeriodUnit)`, for a row published over a window.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series the row is metered by, where it publishes one.
    metric: Option<Metric>,
}

/// A countable, adjustable, per-Region row with no window and no usage series: the shape
/// most of these published quotas have.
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
        sentence: Sentence::Unpublished,
        period: None,
        metric: None,
    }
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The sentence AWS publishes under this code.
    const fn describe(mut self, sentence: &'static str) -> Self {
        self.sentence = Sentence::Published(sentence);
        self
    }

    /// The window AWS publishes this quota over.
    const fn period(mut self, value: i64, unit: &'static str) -> Self {
        self.period = Some((value, unit));
        self
    }

    /// The `AWS/Usage` series this quota's usage is read from, and the five-minute window
    /// those resource counts are published over.
    const fn metered(mut self, metric: Metric) -> Self {
        self.metric = Some(metric);
        self.period = Some((5, "MINUTE"));
        self
    }
}

/// The rows this suite pins, service by service.
const ROWS: &[Row] = &[
    // Data Exchange: the two import-job concurrency planes, published as fixed like the
    // data-grant job kind, and the revision plane of a data set of ANY kind — a different
    // plane, under its own code and with its own limit and sentence, from the revisions of an
    // Amazon S3 data access data set. The product and Lake Formation asset planes publish the
    // sentences AWS words around what each counts.
    row(
        "dataexchange",
        "L-426BE746",
        "Concurrent in progress jobs to import assets from an AWS Lake Formation tag policy",
        5.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
         to import assets from an AWS Lake Formation tag policy.",
    ),
    row(
        "dataexchange",
        "L-307F71B5",
        "Concurrent in progress jobs to import assets from Amazon S3",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
         to import assets from Amazon S3.",
    ),
    row("dataexchange", "L-375806A0", "Revisions per data set", 10_000.0)
        .describe("The maximum number of revisions that a single data set can contain."),
    row("dataexchange", "L-D05CF9CD", "Products per data set", 100.0)
        .describe("The maximum number of products that can contain a given data set."),
    row(
        "dataexchange",
        "L-D470FF0C",
        "AWS Lake Formation data permission assets per revision",
        20.0,
    )
    .describe(
        "The maximum number of AWS Lake Formation data permission assets that a single \
         revision can contain.",
    ),
    // Data Pipeline: the pipeline plane of the account, the two structural planes of one
    // object, and the one plane this service publishes as a RATE: its window is part of the
    // quota, not of its name, so a client told only the value of 1 could not tell a rate from
    // a count. The retry and scheduling floors publish the sentences that word a floor rather
    // than a count.
    row(
        "datapipeline",
        "L-F826FAFA",
        "Number of pipelines you can create",
        100.0,
    )
    .describe("The maximum number of pipelines that you can create."),
    row("datapipeline", "L-3CF04A5A", "Number of fields per object", 50.0)
        .fixed()
        .describe("The maximum number of fields per object."),
    row(
        "datapipeline",
        "L-1DC02F93",
        "Number of roll-ups into a single object",
        32.0,
    )
    .fixed()
    .describe("The maximum number of roll-ups into a single object."),
    row(
        "datapipeline",
        "L-D6EAA5E9",
        "Rate of creation of an instance from an object",
        1.0,
    )
    .fixed()
    .period(5, "MINUTE")
    .describe("The rate of creation of an instance from an object per 5 minutes."),
    row(
        "datapipeline",
        "L-FB27F190",
        "Minimum delay between retry attempts in minutes",
        2.0,
    )
    .fixed()
    .describe("The minimum delay between retry attempts in minutes."),
    row(
        "datapipeline",
        "L-6F30EEA5",
        "Retries of a pipeline activity per task",
        5.0,
    )
    .fixed()
    .describe("The maximum number of retries of a pipeline activity per task."),
    row(
        "datapipeline",
        "L-8BA2F77F",
        "Minimum scheduling interval in minutes",
        15.0,
    )
    .fixed()
    .describe("The minimum scheduling interval in minutes."),
    // Device Farm: the two per-device run lengths, whose sentences word a LENGTH in minutes,
    // beside the remote-access concurrency, whose sentence counts the devices running remote
    // access sessions — the automation-test concurrency of the same pool counts something
    // else and says so.
    row(
        "devicefarm",
        "L-4FE0AE8D",
        "Test run timeout per device in minutes",
        150.0,
    )
    .fixed()
    .describe("The maximum length of an automation test run per device in minutes."),
    row(
        "devicefarm",
        "L-BEA71E6C",
        "Remote access session length in minutes",
        150.0,
    )
    .fixed()
    .describe("The maximum length of a remote access session per device in minutes."),
    row(
        "devicefarm",
        "L-F73D98D4",
        "Concurrency for remote access on metered devices",
        2.0,
    )
    .describe("The maximum number of concurrent metered devices running remote access sessions."),
    // Application Discovery Service: the tag plane of ONE server and the two import planes of
    // the account — the records it may hold imported, and the ones it may delete in a day,
    // whose own sentence this catalog cannot cite, so that row publishes none — beside the
    // agent-fleet planes, whose published sentences tell the active fleet from the inactive
    // one.
    row("discovery", "L-EC09FB9C", "Tags per server", 30.0)
        .fixed()
        .describe("The maximum number of tags for a single server."),
    row(
        "discovery",
        "L-9031D934",
        "Imported server records per account",
        25_000.0,
    )
    .fixed()
    .describe("The maximum number of imported server records per account."),
    row(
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
    row(
        "discovery",
        "L-AD9963F2",
        "Active agents sending data to the service",
        1_000.0,
    )
    .fixed()
    .describe("The maximum number of active agents sending data to the service."),
    row(
        "discovery",
        "L-5BC4442B",
        "Inactive agents heartbeating but not collecting data",
        10_000.0,
    )
    .fixed()
    .describe("The maximum number of inactive agents heartbeating but not collecting data."),
    row("discovery", "L-B88D303A", "Servers per application", 400.0)
        .fixed()
        .describe("The maximum number of servers that can be associated with a single application."),
    // Elastic Disaster Recovery: the job planes of one source server and of one job, and the
    // launch actions of one resource. This service publishes each sentence as the quota's own
    // name again, capitalisation included, which is what it publishes.
    row("drs", "L-B827C881", "Max source servers in a single Job", 100.0)
        .fixed()
        .describe("Max source servers in a single Job"),
    row("drs", "L-DD6D028C", "Max concurrent Jobs per source server", 1.0)
        .fixed()
        .describe("Max concurrent Jobs per source server"),
    row(
        "drs",
        "L-0588D03B",
        "Max number of launch actions per resource",
        200.0,
    )
    .fixed()
    .describe("Max number of launch actions per resource"),
    // Aurora DSQL: the two cluster planes of the account, each metered by its own `AWS/Usage`
    // resource count over the window those counts are published at, and each with the
    // sentence that tells the single-Region plane from the multi-Region one.
    row("dsql", "L-B3A4E51E", "Single-Region clusters", 20.0)
        .metered(resource_count("AuroraDSQL", "SingleRegionClusterCount"))
        .describe("The maximum number of active clusters allowed per account in a given region."),
    row("dsql", "L-DCF93F11", "Multi-Region clusters", 5.0)
        .metered(resource_count("AuroraDSQL", "MultiRegionClusterCount"))
        .describe("The maximum number of multi region clusters allowed per account."),
    // IP Address Manager: the planes of ONE IPAM and of the Region it lives in — the scopes
    // it admits, the internet registries and prefix list resolvers it may hold, the
    // resource-discovery associations and the single IPAM a Region admits at all — beside
    // the pool, CIDR and block-SIZE planes, whose published sentences say which allocation
    // each bounds. The organizational-unit exclusion plane of one resource discovery is the
    // row of this catalog whose own sentence no source available here states, so it
    // publishes none.
    row("ec2-ipam", "L-F493CFD2", "Scopes per IPAM", 5.0)
        .describe("The maximum number of scopes you can have per IPAM."),
    row(
        "ec2-ipam",
        "L-BB69F419",
        "Internet Registry Associations per IPAM",
        20.0,
    )
    .describe("The maximum number of internet registry associations you can have per IPAM."),
    row(
        "ec2-ipam",
        "L-853116AC",
        "Prefix List Resolvers per IPAM",
        10.0,
    )
    .describe("The maximum number of prefix list resolvers you can have per IPAM."),
    row(
        "ec2-ipam",
        "L-037D1B6C",
        "Resource discovery associations per IPAM",
        5.0,
    )
    .describe("The maximum number of resource discoveries you can associate per IPAM."),
    row("ec2-ipam", "L-F8B4A9E6", "IPAMs per Region", 1.0)
        .fixed()
        .describe("The maximum number of IPAMs you can create per AWS Region."),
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
    row("ec2-ipam", "L-0BC051D6", "CIDRs per IPAM pool", 50.0)
        .describe("The maximum number of CIDRs you can provision to an IPAM pool."),
    row("ec2-ipam", "L-7319AFC3", "Pools per IPAM scope", 50.0)
        .describe("The maximum number of pools you can have in a scope in IPAM."),
    row("ec2-ipam", "L-9661390E", "Max IPv4 Contig Block Size", 28.0)
        .fixed()
        .describe(
            "The maximum size of IPv4 contiguous blocks that you can allocate in this region.",
        ),
    row("ec2-ipam", "L-67900804", "Max IPv6 Contig Block Size", 52.0)
        .fixed()
        .describe(
            "The maximum size of IPv6 contiguous blocks that you can allocate in this region.",
        ),
    row("ec2-ipam", "L-E9C7F47C", "Max IPv4 Contig Blocks", 2.0).describe(
        "The maximum number of IPv4 contiguous blocks that you can allocate in this region.",
    ),
    row("ec2-ipam", "L-50203861", "Max IPv6 Contig Blocks", 1.0).describe(
        "The maximum number of IPv6 contiguous blocks that you can allocate in this region.",
    ),
];

/// The modelled bound on `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaDescription` length 0..350).
const MAX_DESCRIPTION_LENGTH: usize = 350;

/// The facts a pinned row expects, in the shape [`facts`] reads off a served record.
fn expected_facts(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Description": match row.sentence {
            Sentence::Published(sentence) => json!(sentence),
            Sentence::Unpublished => Value::Null,
        },
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
    })
}

/// The same facts, read off a served record.
fn facts(record: &Value) -> Value {
    json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Description": record.get("Description").cloned().unwrap_or(Value::Null),
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
    })
}

/// Every catalog this suite covers, each indexed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// A quota AWS publishes answers a row of its service's catalog, and that row carries the
/// facts published under its own code — through the listing and through the single default
/// read alike.
#[tokio::test]
async fn every_published_quota_answers_a_row_carrying_its_own_facts() {
    let engine = emulator();
    let region = "us-west-2";
    let caller = client(&engine, region);
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let wanted = expected_facts(row);

        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the quota published under this code, got the codes \
                     {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
        assert_eq!(
            facts(listed),
            wanted,
            "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
        );
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        let single = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            facts(&single),
            wanted,
            "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
        );
    }
}

/// A sentence a row publishes is the one AWS publishes under ITS code: it fits the modelled
/// bound and no two rows of one catalog share one — so the two agent-fleet planes, the
/// automation and remote-access planes and the single- and multi-Region cluster planes are
/// told apart by their text as well as by their code — while a row whose sentence this
/// catalog cannot cite publishes none.
#[tokio::test]
async fn a_published_sentence_belongs_to_the_row_that_carries_it() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");
    let catalogs = catalogs(&caller).await;

    let mut published = 0_usize;
    for service_code in SERVICE_CODES {
        let mut by_sentence: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &catalogs[service_code] {
            let Some(sentence) = quota["Description"].as_str() else {
                continue;
            };
            published += 1;
            assert!(
                (1..=MAX_DESCRIPTION_LENGTH).contains(&sentence.chars().count()),
                "case {service_code}/{code}: a published sentence must fit the modelled bound, \
                 got {} characters",
                sentence.chars().count()
            );
            if let Some(held) = by_sentence.insert(sentence, code) {
                panic!(
                    "case {service_code}/{code}: a sentence describes one quota, got it on both \
                     {held} and {code}: {sentence:?}"
                );
            }
        }
    }

    assert!(
        published >= 40,
        "case catalog: the rule must be asserted over the sentences these catalogs publish, got \
         {published}"
    );
}

/// The quotas a client reads a limit by are reachable under the code AWS publishes them
/// under, and under no other: each pinned code resolves its own row, and a code of one of
/// these services resolves nothing under the next one.
#[tokio::test]
async fn a_pinned_code_resolves_under_its_own_service_only() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        // The code belongs to its own service's catalog...
        let case = format!("{}/{}", row.service_code, row.quota_code);
        assert!(
            catalogs[row.service_code].contains_key(row.quota_code),
            "case {case}: expected the service to publish this code"
        );
        // ...and to no other of these seven.
        for other in SERVICE_CODES.iter().filter(|code| **code != row.service_code) {
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {other}/{}: a quota belongs to one service, got it published here too",
                row.quota_code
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
                "case {other}/{}: another service's code must resolve nothing here",
                row.quota_code
            );
        }
    }
}

/// The table spans the class it asserts: all seven catalogs, both adjustabilities, the
/// window shapes a row is published over, metered and unmetered rows, and the sentence AWS
/// publishes under every pinned code — so the rule cannot pass by matching one row's shape.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = ROWS.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 2 && windows.contains(&None),
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        ROWS.iter().any(|row| row.metric.is_some())
            && ROWS.iter().any(|row| row.metric.is_none()),
        "expected the table to span the metric shapes a row publishes"
    );

    let cited = ROWS
        .iter()
        .filter(|row| matches!(row.sentence, Sentence::Published(_)))
        .count();
    assert_eq!(
        cited,
        ROWS.len(),
        "expected every pinned row to publish the sentence AWS words it with, got {cited} of \
         {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 10 && limits.contains(&1) && limits.contains(&25_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
