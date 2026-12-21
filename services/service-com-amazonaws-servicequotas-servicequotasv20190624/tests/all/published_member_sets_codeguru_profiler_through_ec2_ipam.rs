// SPDX-License-Identifier: CC0-1.0

//! The WHOLE MEMBER SET a published default-quota row carries, for the ten service codes
//! between `codeguru-profiler` and `ec2-ipam`, over the wire.
//!
//! THE RULE: for a given `ServiceCode`, `ListAWSDefaultServiceQuotas` reports every
//! published `(ServiceCode, QuotaCode)` row, and each row carries the FULL member set the
//! service publishes under that code — the `Description` wherever AWS publishes a sentence
//! for the quota, and the `Period`, `UsageMetric` and `QuotaContext` wherever the quota is
//! rate-, usage- or resource-scoped — never a row stripped to its name and value. A client
//! that renders a catalog, resolves a quota to its CloudWatch usage series or reads the
//! resource scope a quota applies at has to find those members on the row; a row that
//! drops one makes a published fact look nonexistent.
//!
//! The table below spans the class rather than one recorded row: rows differ in
//! `ServiceCode` (ten of them), in `Unit` (`Gigabits`, `Gigabytes` and the unitless
//! `None`), in the magnitude of the published value (from 1 to 25 000 000), in
//! adjustability, in whether the sentence published for the quota is stated by a source
//! available here or worded from the row's class, in whether the
//! quota publishes a RATE window or the window of a usage metric, in whether it is metered
//! by an `AWS/Usage` series, and in whether it is counted on a RESOURCE plane or
//! account-wide.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of
//! each of these service codes — AWS's published default-quota data for the code (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports), the
//! same source `src/state/quota_rows/` carries. A row whose own sentence that data does not
//! state carries the wording of its CLASS, which is what `catalog_worded` marks: for such a
//! row this suite pins every other member and asserts only that a sentence within the
//! modelled bound is published.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `resource_count`, `Metric`)
//! is the one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, default_quotas_by_code, emulator, resource_count, Client, Metric,
    DESCRIPTION_MAX_LENGTH,
};

/// One published row and the whole member set it carries.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence AWS publishes for the quota, or `None` for a quota whose own published
    /// sentence this catalog cannot cite.
    description: Option<&'static str>,
    /// The window AWS publishes the quota over — `(PeriodValue, PeriodUnit)`.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series the quota's usage is read from.
    metric: Option<Metric>,
    /// The resource type the quota's per-resource plane applies to, for a quota AWS
    /// publishes as a quota OF A RESOURCE.
    context_scope_type: Option<&'static str>,
    /// Whether the sentence this row publishes is the wording of its CLASS rather than the
    /// sentence AWS publishes under this code.
    ///
    /// Such a sentence is a choice of the catalog rather than a published fact
    /// (`src/state/quota_rows.rs`'s header states the rule), so this suite pins every other
    /// member of such a row and asserts only that it publishes a sentence within the
    /// modelled bound.
    catalog_worded: bool,
}

/// A countable, adjustable, per-region row with no window, no usage metric and no resource
/// plane: the shape most of these published quotas have.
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
        description: None,
        period: None,
        metric: None,
        context_scope_type: None,
        catalog_worded: false,
    }
}

/// A row whose own published sentence no source available here states, so the catalog words
/// it from the row's CLASS and this suite asserts nothing about its text.
const fn catalog_worded(mut row: Row) -> Row {
    row.catalog_worded = true;
    row
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The `Unit` AWS reports for a measured quota.
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }

    /// The sentence AWS publishes for this quota.
    const fn describe(mut self, description: &'static str) -> Self {
        self.description = Some(description);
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

    /// The resource type this quota's per-resource plane applies to.
    const fn on_resource(mut self, context_scope_type: &'static str) -> Self {
        self.context_scope_type = Some(context_scope_type);
        self
    }
}

/// The resource type Aurora DSQL's per-cluster quotas are counted on.
const DSQL_CLUSTER: &str = "AWS::DSQL::Cluster";

/// The table this suite pins: every row these ten service codes publish, with the member
/// set published under each code.
const ROWS: &[Row] = &[
    // CodeGuru Profiler: one plane, whose published name carries its own closing full stop
    // while its sentence words the same plane with a comma.
    row(
        "codeguru-profiler",
        "L-DA8D4E8D",
        "Number of profiling groups per account and region.",
        500.0,
    )
    .describe("The maximum number of profiling groups per account, per region."),
    // Data Exchange: three described rows — one of them a job concurrency published as NOT
    // adjustable — beside two whose own sentences this catalog cannot cite.
    row(
        "dataexchange",
        "L-F1756D86",
        "Concurrent in progress jobs to create data grants",
        5.0,
    )
    .fixed()
    .describe(
        "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to create \
         data grants.",
    ),
    row(
        "dataexchange",
        "L-70B0F91E",
        "Revisions per Amazon S3 data access data set",
        5.0,
    )
    .describe(
        "The maximum number of revisions that a single Amazon S3 data access data set can \
         contain.",
    ),
    row(
        "dataexchange",
        "L-916D9CEE",
        "Revisions per addRevisions change set",
        5.0,
    )
    .fixed()
    .describe(
        "The maximum number of revisions that can be published to a product in a single \
         AWS Marketplace Catalog API ChangeSet of type addRevisions.",
    ),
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
    // Data Pipeline: the two UTF-8 byte-size planes of one class, each worded with that
    // class's sentence around its own part of a definition, and the retry and scheduling
    // floors whose own sentences this catalog cannot cite.
    row(
        "datapipeline",
        "L-F1DEF7D4",
        "Number of UTF8 bytes per field",
        10_240.0,
    )
    .fixed()
    .describe("The maximum number of UTF8 bytes per field."),
    row(
        "datapipeline",
        "L-064F8D6F",
        "Number of UTF8 bytes per field name or identifier",
        256.0,
    )
    .fixed()
    .describe("The maximum number of UTF8 bytes per field name or identifier."),
    row(
        "datapipeline",
        "L-38666D85",
        "Number of active instances per object",
        5.0,
    )
    .describe("The maximum number of active instances per object."),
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
    // DataSync: a RATE measured in gigabits over a one-second window, beside two plain
    // counts — one of them the largest value in this table.
    row("datasync", "L-1FEC79AD", "Throughput per task", 10.0)
        .unit("Gigabits")
        .period(1, "SECOND")
        .describe("The maximum throughput per task."),
    row("datasync", "L-74E04279", "Tasks", 100.0).describe(
        "The maximum number of tasks that you can create in this account in the current \
         Region.",
    ),
    row("datasync", "L-DF42D66D", "Files per task", 25_000_000.0)
        .describe("The maximum number of files per task."),
    // Device Farm: a size measured in gigabytes, a described concurrency plane, and the
    // remote-access planes whose own sentences this catalog cannot cite.
    row("devicefarm", "L-89F640E1", "Uploaded file size", 4.0)
        .unit("Gigabytes")
        .fixed()
        .describe("The maximum size of a file to be uploaded."),
    row(
        "devicefarm",
        "L-681D859E",
        "Concurrency for automation tests on metered devices",
        5.0,
    )
    .describe("The maximum number of concurrent metered devices running automation tests."),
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
    .describe(
        "The maximum number of concurrent metered devices running remote access sessions.",
    ),
    // Application Discovery Service: the longest published sentence in this table, which
    // states what a client can do on reaching the quota, beside the agent-fleet planes.
    row("discovery", "L-E92F1B88", "Imported servers per account", 10_000.0)
        .describe("The maximum number of imported servers per account."),
    row("discovery", "L-F2981287", "Applications per account", 1_000.0)
        .fixed()
        .describe(
            "The maximum number of applications per account. If you reach this quota, and \
             want to import new applications, you can delete existing applications in the \
             Migration Hub console or by using the DeleteApplications API action.",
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
        .describe(
            "The maximum number of servers that can be associated with a single \
             application.",
        ),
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
    // Data Lifecycle Manager: two counted planes, each worded with its own sentence.
    row("dlm", "L-5407D8DA", "Policies per Region", 100.0)
        .describe("The maximum number of policies per Region."),
    row("dlm", "L-DCA05F2F", "Target accounts per sharing rule", 50.0)
        .describe("The maximum number of target accounts per sharing rule."),
    // Elastic Disaster Recovery, the one service here that publishes each quota's sentence
    // as the quota's NAME, verbatim — capitalisation included.
    row("drs", "L-D88FAC3A", "Concurrent jobs in progress", 20.0)
        .fixed()
        .describe("Concurrent jobs in progress"),
    row(
        "drs",
        "L-E28BE5E0",
        "Max Total source servers Per AWS Account",
        4_000.0,
    )
    .describe("Max Total source servers Per AWS Account"),
    row(
        "drs",
        "L-C1D14A2B",
        "Max Total replicating source servers Per AWS Account",
        300.0,
    )
    .fixed()
    .describe("Max Total replicating source servers Per AWS Account"),
    row("drs", "L-05AFA8C6", "Max source servers in all Jobs", 500.0)
        .fixed()
        .describe("Max source servers in all Jobs"),
    row(
        "drs",
        "L-4B0323BD",
        "Max number of source networks per AWS account",
        100.0,
    )
    .describe("Max number of source networks per AWS account"),
    row(
        "drs",
        "L-1F3FAE4D",
        "Max number of launch configuration templates per AWS account",
        1.0,
    )
    .fixed()
    .describe("Max number of launch configuration templates per AWS account"),
    row("drs", "L-B827C881", "Max source servers in a single Job", 100.0)
        .fixed()
        .describe("Max source servers in a single Job"),
    row(
        "drs",
        "L-DD6D028C",
        "Max concurrent Jobs per source server",
        1.0,
    )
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
    // Aurora DSQL: the metered rows of this table — two counted on ONE cluster, each with
    // its own `AWS/Usage` series and the resource plane it applies at, and the
    // multi-Region cluster count of the account, metered but counted account-wide.
    row("dsql", "L-AA07A0EE", "Connections per cluster", 10_000.0)
        .metered(resource_count("AuroraDSQL", "ClusterConnectionCount"))
        .on_resource(DSQL_CLUSTER)
        .describe(
            "The maximum number of active connections per cluster that you can have in \
             this account in the current Region.",
        ),
    row("dsql", "L-9A50E9F1", "Cluster size", 10_000.0)
        .unit("Gigabytes")
        .metered(resource_count("AuroraDSQL", "ClusterStorageSize"))
        .on_resource(DSQL_CLUSTER)
        .describe(
            "The maximum capacity (in GB) for an Aurora DSQL cluster. This quota applies \
             to both single-Region and multi-Region clusters.",
        ),
    row("dsql", "L-DCF93F11", "Multi-Region clusters", 5.0)
        .metered(resource_count("AuroraDSQL", "MultiRegionClusterCount"))
        .describe("The maximum number of multi region clusters allowed per account."),
    row("dsql", "L-B3A4E51E", "Single-Region clusters", 20.0)
        .metered(resource_count("AuroraDSQL", "SingleRegionClusterCount"))
        .describe(
            "The maximum number of active clusters allowed per account in a given region.",
        ),
    // IP Address Manager: the two described planes of the IPv4 space and the pool nesting
    // depth, beside the CIDR, pool and block-size planes a client sizing IPAM reads.
    row("ec2-ipam", "L-E9C7F47C", "Max IPv4 Contig Blocks", 2.0).describe(
        "The maximum number of IPv4 contiguous blocks that you can allocate in this \
         region.",
    ),
    row("ec2-ipam", "L-047C0565", "IPAM pool depth", 10.0)
        .describe("The maximum depth of pools in IPAM."),
    row("ec2-ipam", "L-0BC051D6", "CIDRs per IPAM pool", 50.0)
        .describe("The maximum number of CIDRs you can provision to an IPAM pool."),
    row("ec2-ipam", "L-7319AFC3", "Pools per IPAM scope", 50.0)
        .describe("The maximum number of pools you can have in a scope in IPAM."),
    row("ec2-ipam", "L-9661390E", "Max IPv4 Contig Block Size", 28.0)
        .fixed()
        .describe(
            "The maximum size of IPv4 contiguous blocks that you can allocate in this \
             region.",
        ),
    row("ec2-ipam", "L-67900804", "Max IPv6 Contig Block Size", 52.0)
        .fixed()
        .describe(
            "The maximum size of IPv6 contiguous blocks that you can allocate in this \
             region.",
        ),
    row("ec2-ipam", "L-F493CFD2", "Scopes per IPAM", 5.0)
        .describe("The maximum number of scopes you can have per IPAM."),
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
    // The IPv6 half of the contiguous-block plane, the two further planes of ONE IPAM —
    // the internet registries and the prefix list resolvers it may hold — and the
    // organizational-unit exclusion plane of one resource discovery, each published under
    // its own code with the sentence AWS publishes for it.
    row("ec2-ipam", "L-50203861", "Max IPv6 Contig Blocks", 1.0).describe(
        "The maximum number of IPv6 contiguous blocks that you can allocate in this \
         region.",
    ),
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
        "L-CD416D24",
        "Organizational unit exclusions per resource discovery",
        10.0,
    )
    .describe(
        "The maximum number of organizational unit exclusions you can add per resource \
         discovery.",
    ),
    // The second plane of the Region itself — the resource discoveries it admits, published
    // as fixed like the IPAMs it admits — and the allocation plane of ONE pool, the largest
    // limit this catalog publishes. Neither code's own sentence is among the data available
    // here, so each carries the wording of its class and only the fact that it publishes a
    // sentence within the modelled bound is asserted of it.
    catalog_worded(row(
        "ec2-ipam",
        "L-F0D8E837",
        "Resource discoveries per Region",
        1.0,
    ))
    .fixed(),
    catalog_worded(row("ec2-ipam", "L-BE3D23C2", "Allocations per IPAM pool", 550_000.0)),
];

/// The member set `row` publishes, as the wire renders it.
fn published(row: &Row) -> Value {
    json!({
        "QuotaCode": row.quota_code,
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
        "Description": match row.description {
            Some(text) => json!(text),
            None => Value::Null,
        },
        "Period": match row.period {
            Some((value, unit)) => json!({"PeriodValue": value, "PeriodUnit": unit}),
            None => Value::Null,
        },
        "UsageMetric": match &row.metric {
            Some(metric) => metric.published(),
            None => Value::Null,
        },
        "QuotaContext": match row.context_scope_type {
            // A quota AWS publishes as a quota OF A RESOURCE reports the resource plane it
            // is counted on even on the record that names no resource, and an increase may
            // be asked for at either level.
            Some(scope_type) => json!({
                "ContextScope": "RESOURCE",
                "ContextScopeType": scope_type,
                "AdjustableAtLevel": "ALL",
            }),
            None => Value::Null,
        },
    })
}

/// The same member set, read off a served row.
fn served(quota: &Value) -> Value {
    json!({
        "QuotaCode": quota["QuotaCode"],
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "GlobalQuota": quota["GlobalQuota"],
        "Description": quota["Description"],
        "Period": quota["Period"],
        "UsageMetric": quota["UsageMetric"],
        "QuotaContext": quota["QuotaContext"],
    })
}

/// The row `quota_code` is published under, from the catalog of its service.
async fn published_row(caller: &Client, row: &Row) -> Value {
    let catalog = default_quotas_by_code(caller, row.service_code).await;
    catalog
        .get(row.quota_code)
        .unwrap_or_else(|| {
            panic!(
                "case {}/{}: expected the service to publish this quota, got the codes {:?}",
                row.service_code,
                row.quota_code,
                catalog.keys().collect::<Vec<_>>()
            )
        })
        .clone()
}

/// Every row of the table is published by its service, carrying the whole member set
/// published under its code — the sentence, the window, the usage series and the resource
/// plane included.
#[tokio::test]
async fn a_published_row_carries_the_whole_member_set_of_its_code() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let quota = published_row(&caller, row).await;
        let mut expected = published(row);
        if row.catalog_worded {
            // The text of such a row is the catalog's wording of the row's class rather than
            // a published fact, so only the published-ness of a sentence within the modelled
            // bound is asserted, and every other member is pinned as for any other row.
            let sentence = quota["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count()),
                "case {case}: a row worded from its class publishes a sentence within the \
                 modelled bound, got {} characters",
                sentence.chars().count()
            );
            expected["Description"] = quota["Description"].clone();
        }
        assert_eq!(
            served(&quota),
            expected,
            "case {case}: expected the whole member set AWS publishes under this code, got \
             {quota}"
        );
    }
}

/// The single default read reports exactly the listed row, and the applied read reports the
/// same catalog members over it: a client that resolves one code sees what the enumeration
/// showed it.
#[tokio::test]
async fn the_single_reads_report_the_members_the_listing_published() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let listed = published_row(&caller, row).await;

        let default = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            default, listed,
            "case {case}: the single default read must report the listed row, got {default}"
        );

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        for member in [
            "QuotaName",
            "Unit",
            "Adjustable",
            "Description",
            "Period",
            "UsageMetric",
        ] {
            assert_eq!(
                applied[member], listed[member],
                "case {case}: the applied read must report the catalog's {member}, got {applied}"
            );
        }
    }
}

/// Both halves of the rule are exercised by the table, and the described rows are a real
/// majority of it: a table that happened to pin only undescribed rows would make the
/// `Description` half of this suite vacuous.
#[test]
fn the_table_spans_the_member_sets_the_rule_is_about() {
    let described = ROWS.iter().filter(|row| row.description.is_some()).count();
    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    let windowed = ROWS.iter().filter(|row| row.period.is_some()).count();
    let on_resource = ROWS
        .iter()
        .filter(|row| row.context_scope_type.is_some())
        .count();
    let fixed = ROWS.iter().filter(|row| !row.adjustable).count();
    let measured = ROWS.iter().filter(|row| row.unit != "None").count();

    assert!(
        described >= 25 && described < ROWS.len(),
        "case table: expected described rows beside undescribed ones, got {described} of {}",
        ROWS.len()
    );
    assert!(
        metered >= 3 && windowed > metered && on_resource >= 2,
        "case table: expected metered rows, a rate window beside them and rows counted per \
         resource, got {metered}, {windowed} and {on_resource}"
    );
    assert!(
        fixed > 5 && measured >= 3,
        "case table: expected fixed and measured rows in the table, got {fixed} and {measured}"
    );
}
