// SPDX-License-Identifier: CC0-1.0

//! What the default-quota catalog publishes for the `dataexchange`, `datapipeline`,
//! `datasync`, `devicefarm`, `discovery`, `drs` and `dsql` service codes, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports one row per quota
//! AWS publishes for that service, each under the `QuotaCode` AWS mints for the quota and
//! carrying every fact published UNDER THAT CODE — the name as AWS words it, the default
//! value, the unit, the adjustability, whether the quota is counted account-wide, the
//! window it is measured over, the usage series it is metered through, the resource plane
//! it is counted on and the sentence AWS publishes for it. A member AWS publishes is not
//! optional output: a row that omits one is a row a client cannot render or meter from.
//! A quota whose code or published facts this catalog cannot cite is published under no
//! row at all, so a code the catalog publishes nothing under resolves nothing.
//!
//! The table spans the class rather than one recorded row: seven `ServiceCode` values;
//! units `Gigabits`, `Gigabytes` and the unitless `None`; values from 1 to 25 000 000;
//! rows published both ways round on `Adjustable`; rows whose sentence is a full
//! paragraph, rows whose sentence is the quota's own name again, and rows whose own
//! sentence no source available here states, which carry their class's wording; rows with no window beside rows measured over a one-second
//! rate window, over the five-minute window a rate of instantiation is published over and
//! over the window a resource count is published at; rows metered through three different
//! `AWS/Usage` series and rows metered through none; and rows counted on a RESOURCE plane
//! beside rows counted for the account.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of
//! each of these service codes — AWS's published default-quota data for the code (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports),
//! the same source `src/state/quota_rows/` carries.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `resource_count`) is the
//! one `quota_workflow.rs` owns, and the minted-code shape is `catalog_identity.rs`'s, so
//! this suite keeps no second copy of either.

use serde_json::{json, Value};

use crate::catalog_identity::is_aws_minted_shape;
use crate::quota_workflow::{
    client, default_quotas_by_code, emulator, resource_count, Metric,
};

/// One published row: the quota as AWS publishes it under its own code.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence AWS publishes for the quota, or `None` where no source available
    /// states one — such a row publishes no description rather than wording of the
    /// catalog's own.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)` where AWS publishes a window for the quota.
    period: Option<(i64, &'static str)>,
    /// The `AWS/Usage` series AWS publishes the quota's usage in, where it publishes one.
    metric: Option<Metric>,
    /// The resource type the quota's per-resource plane applies to, for a quota AWS
    /// publishes as a quota OF A RESOURCE; `None` for one counted for the account.
    context_scope_type: Option<&'static str>,
    /// Whether the sentence this row publishes is a wording of its CLASS rather than the
    /// sentence AWS publishes under this code.
    ///
    /// Such a sentence is a choice of the catalog rather than a published fact
    /// (`src/state/quota_rows.rs`'s header states the rule), so this suite pins every other
    /// member of such a row and asserts only that it publishes a sentence within the
    /// modelled bound.
    catalog_worded: bool,
}

/// A row published with no window, no usage series and no resource plane, which is the
/// shape most of these services' rows have.
const fn row(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    description: Option<&'static str>,
) -> Row {
    Row {
        service_code,
        quota_code,
        quota_name,
        value,
        unit,
        adjustable,
        description,
        period: None,
        metric: None,
        context_scope_type: None,
        catalog_worded: false,
    }
}

/// The resource type the Aurora DSQL per-cluster rows are counted on, as their published
/// `QuotaContextInfo$ContextScopeType` names it.
const DSQL_CLUSTER: &str = "AWS::DSQL::Cluster";

/// The table this suite pins: every row these seven service codes publish.
const ROWS: &[Row] = &[
    // Data Exchange publishes two revision planes under two codes — the revisions one
    // data set holds, and the revisions one catalog change set may publish — so a client
    // reading one never reads the other's limit.
    row(
        "dataexchange",
        "L-70B0F91E",
        "Revisions per Amazon S3 data access data set",
        5.0,
        "None",
        true,
        Some(
            "The maximum number of revisions that a single Amazon S3 data access data set \
             can contain.",
        ),
    ),
    row(
        "dataexchange",
        "L-916D9CEE",
        "Revisions per addRevisions change set",
        5.0,
        "None",
        false,
        Some(
            "The maximum number of revisions that can be published to a product in a \
             single AWS Marketplace Catalog API ChangeSet of type addRevisions.",
        ),
    ),
    row(
        "dataexchange",
        "L-D05CF9CD",
        "Products per data set",
        100.0,
        "None",
        true,
        Some("The maximum number of products that can contain a given data set."),
    ),
    row(
        "dataexchange",
        "L-D470FF0C",
        "AWS Lake Formation data permission assets per revision",
        20.0,
        "None",
        true,
        Some(
            "The maximum number of AWS Lake Formation data permission assets that a single \
             revision can contain.",
        ),
    ),
    // The two import-job concurrency planes, published as fixed like the data-grant job
    // kind, and the revision plane of a data set of ANY kind — a different plane, and a
    // different limit, from the Amazon S3 data access data set's revisions above.
    row(
        "dataexchange",
        "L-426BE746",
        "Concurrent in progress jobs to import assets from an AWS Lake Formation tag policy",
        5.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from an AWS Lake Formation tag policy.",
        ),
    ),
    row(
        "dataexchange",
        "L-307F71B5",
        "Concurrent in progress jobs to import assets from Amazon S3",
        10.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from Amazon S3.",
        ),
    ),
    row(
        "dataexchange",
        "L-375806A0",
        "Revisions per data set",
        10_000.0,
        "None",
        true,
        Some("The maximum number of revisions that a single data set can contain."),
    ),
    row(
        "dataexchange",
        "L-F1756D86",
        "Concurrent in progress jobs to create data grants",
        5.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
             create data grants.",
        ),
    ),
    // The pending-grant plane counted between ONE data owner and ONE consumer account,
    // which AWS publishes as adjustable, beside two more rows of the job-concurrency class
    // and the asset plane of one import JOB — a plane of the job rather than of the revision
    // or data set the assets land in, and the one row of these services whose published
    // sentence no source available here states, so it publishes none.
    row(
        "dataexchange",
        "L-1FA7039C",
        "Pending data grants per consumer",
        20.0,
        "None",
        true,
        Some(
            "The maximum number of pending data grants from a single data owner to a single \
             consumer account.",
        ),
    ),
    row(
        "dataexchange",
        "L-7878C4C3",
        "Concurrent in progress jobs to create Amazon S3 data access assets from S3 buckets",
        5.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
             create Amazon S3 data access assets from S3 buckets.",
        ),
    ),
    row(
        "dataexchange",
        "L-52FCAA8A",
        "Concurrent in progress jobs to export assets to a signed URL",
        10.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to export assets to a signed URL.",
        ),
    ),
    row(
        "dataexchange",
        "L-A1C96D1F",
        "Concurrent in progress jobs to import assets from Amazon API Gateway",
        10.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from Amazon API Gateway.",
        ),
    ),
    // The asset plane of ONE JOB, published in both directions — the assets one import job
    // takes from Amazon S3 and the assets one export job puts there — beside the asset plane
    // of ONE REVISION, a plane of the container rather than of the job.
    row(
        "dataexchange",
        "L-694A226E",
        "Assets per import job from Amazon S3",
        100.0,
        "None",
        false,
        Some("The maximum number of assets you can import from Amazon S3 in a single job."),
    ),
    row(
        "dataexchange",
        "L-B13AFAD0",
        "Asset per export job from Amazon S3",
        100.0,
        "None",
        false,
        Some("The maximum number of assets you can export to Amazon S3 in a single job."),
    ),
    row(
        "dataexchange",
        "L-92FCD39C",
        "Assets per revision",
        10_000.0,
        "None",
        true,
        Some("The maximum number of assets that a single revision can contain."),
    ),
    // The revision plane of the AWS Lake Formation data permission data-set kind: only this
    // row's adjustability, its limit and the opening of its sentence are among the data
    // available here, so it carries the rest from the revisions-per-data-set-kind class its
    // sourced sibling publishes, and only the bound is asserted on its sentence.
    Row {
        catalog_worded: true,
        ..row(
            "dataexchange",
            "L-A15CB065",
            "Revisions per AWS Lake Formation data permission data set",
            20.0,
            "None",
            true,
            None,
        )
    },
    // Two more planes of the job-CONCURRENCY class, published as fixed like the rest of it:
    // the jobs that export assets to Amazon S3, whose sentence spells the counted job status
    // out in full, and the jobs that delete data grants, whose sentence abbreviates it — each
    // row in the form published under its own code.
    row(
        "dataexchange",
        "L-37C425C6",
        "Concurrent in progress jobs to export assets to Amazon S3",
        10.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to export assets to Amazon S3.",
        ),
    ),
    row(
        "dataexchange",
        "L-340ED0B2",
        "Concurrent in progress jobs to delete data grants",
        5.0,
        "None",
        false,
        Some(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
             delete data grants.",
        ),
    ),
    // The SIZE of one asset — the one row of this catalog published in gigabytes rather than
    // as a plain count — and the grants one data owner may have active and pending at once,
    // the largest limit this service publishes.
    row(
        "dataexchange",
        "L-514CB613",
        "Asset size in GB",
        100.0,
        "Gigabytes",
        false,
        Some("The maximum size in GB of a single asset."),
    ),
    row(
        "dataexchange",
        "L-4F23AFE3",
        "Active and pending data grants",
        25_000.0,
        "None",
        false,
        Some("The maximum number of active and pending data grants from a single data owner."),
    ),
    // Data Pipeline publishes the same measure — UTF-8 bytes — on a field's VALUE and on
    // its NAME, each under its own code with its own limit, beside the retry and
    // scheduling floors of a pipeline activity. All of them are published as fixed; only
    // the active-instance plane of an object is adjustable.
    row(
        "datapipeline",
        "L-064F8D6F",
        "Number of UTF8 bytes per field name or identifier",
        256.0,
        "None",
        false,
        Some("The maximum number of UTF8 bytes per field name or identifier."),
    ),
    row(
        "datapipeline",
        "L-38666D85",
        "Number of active instances per object",
        5.0,
        "None",
        true,
        Some("The maximum number of active instances per object."),
    ),
    row(
        "datapipeline",
        "L-6F30EEA5",
        "Retries of a pipeline activity per task",
        5.0,
        "None",
        false,
        Some("The maximum number of retries of a pipeline activity per task."),
    ),
    row(
        "datapipeline",
        "L-8BA2F77F",
        "Minimum scheduling interval in minutes",
        15.0,
        "None",
        false,
        Some("The minimum scheduling interval in minutes."),
    ),
    row(
        "datapipeline",
        "L-F1DEF7D4",
        "Number of UTF8 bytes per field",
        10_240.0,
        "None",
        false,
        Some("The maximum number of UTF8 bytes per field."),
    ),
    row(
        "datapipeline",
        "L-FB27F190",
        "Minimum delay between retry attempts in minutes",
        2.0,
        "None",
        false,
        Some("The minimum delay between retry attempts in minutes."),
    ),
    // The pipeline plane of the account — the one Data Pipeline plane AWS publishes as
    // adjustable beside the active-instance plane — the two structural planes of one
    // object, and the one plane this service publishes as a RATE, whose window is part of
    // the quota rather than of its name.
    row(
        "datapipeline",
        "L-F826FAFA",
        "Number of pipelines you can create",
        100.0,
        "None",
        true,
        Some("The maximum number of pipelines that you can create."),
    ),
    row(
        "datapipeline",
        "L-3CF04A5A",
        "Number of fields per object",
        50.0,
        "None",
        false,
        Some("The maximum number of fields per object."),
    ),
    row(
        "datapipeline",
        "L-1DC02F93",
        "Number of roll-ups into a single object",
        32.0,
        "None",
        false,
        Some("The maximum number of roll-ups into a single object."),
    ),
    Row {
        period: Some((5, "MINUTE")),
        ..row(
            "datapipeline",
            "L-D6EAA5E9",
            "Rate of creation of an instance from an object",
            1.0,
            "None",
            false,
            Some("The rate of creation of an instance from an object per 5 minutes."),
        )
    },
    // The object plane of one pipeline, published as adjustable with a sentence of its own
    // wording, the third row of the UTF-8 byte-size class — the whole object this time — and
    // the EC2-instance plane of one `Ec2Resource` object, which carries the counted sentence
    // of this service's `Number of …` class.
    row(
        "datapipeline",
        "L-68BE1CDF",
        "Number of objects per pipeline",
        100.0,
        "None",
        true,
        Some("The maximum number of objects that you can define per pipeline."),
    ),
    // The whole-object row of the UTF-8 byte-size class carries the sentence of that class
    // — the form its two field rows are published in — because the sentence published under
    // its own code is not among the data available here, so only the bound is asserted on it.
    Row {
        catalog_worded: true,
        ..row(
            "datapipeline",
            "L-A7452F9F",
            "Number of UTF8 bytes per object",
            15_360.0,
            "None",
            false,
            None,
        )
    },
    row(
        "datapipeline",
        "L-69A30F0F",
        "Number of EC2 instances per Ec2Resource object",
        1.0,
        "None",
        false,
        Some("The maximum number of EC2 instances per Ec2Resource object."),
    ),
    // DataSync's throughput plane is a RATE: gigabits over a one-second window, so the row
    // publishes the window its own name does not state. Its two counts publish none.
    Row {
        period: Some((1, "SECOND")),
        ..row(
            "datasync",
            "L-1FEC79AD",
            "Throughput per task",
            10.0,
            "Gigabits",
            true,
            Some("The maximum throughput per task."),
        )
    },
    row(
        "datasync",
        "L-74E04279",
        "Tasks",
        100.0,
        "None",
        true,
        Some(
            "The maximum number of tasks that you can create in this account in the \
             current Region.",
        ),
    ),
    row(
        "datasync",
        "L-DF42D66D",
        "Files per task",
        25_000_000.0,
        "None",
        true,
        Some("The maximum number of files per task."),
    ),
    // Device Farm publishes two concurrency planes of its metered device pool and two
    // run-length ceilings, the ceilings as fixed, beside a size measured in gigabytes.
    row(
        "devicefarm",
        "L-4FE0AE8D",
        "Test run timeout per device in minutes",
        150.0,
        "None",
        false,
        Some("The maximum length of an automation test run per device in minutes."),
    ),
    row(
        "devicefarm",
        "L-681D859E",
        "Concurrency for automation tests on metered devices",
        5.0,
        "None",
        true,
        Some("The maximum number of concurrent metered devices running automation tests."),
    ),
    row(
        "devicefarm",
        "L-89F640E1",
        "Uploaded file size",
        4.0,
        "Gigabytes",
        false,
        Some("The maximum size of a file to be uploaded."),
    ),
    row(
        "devicefarm",
        "L-BEA71E6C",
        "Remote access session length in minutes",
        150.0,
        "None",
        false,
        Some("The maximum length of a remote access session per device in minutes."),
    ),
    row(
        "devicefarm",
        "L-F73D98D4",
        "Concurrency for remote access on metered devices",
        2.0,
        "None",
        true,
        Some(
            "The maximum number of concurrent metered devices running remote access \
             sessions.",
        ),
    ),
    // Application Discovery Service publishes the two agent planes of an account under
    // two codes, and words its application-plane sentence as a whole paragraph — the
    // longest published sentence in this table.
    row(
        "discovery",
        "L-5BC4442B",
        "Inactive agents heartbeating but not collecting data",
        10_000.0,
        "None",
        false,
        Some("The maximum number of inactive agents heartbeating but not collecting data."),
    ),
    row(
        "discovery",
        "L-AD9963F2",
        "Active agents sending data to the service",
        1_000.0,
        "None",
        false,
        Some("The maximum number of active agents sending data to the service."),
    ),
    row(
        "discovery",
        "L-B88D303A",
        "Servers per application",
        400.0,
        "None",
        false,
        Some(
            "The maximum number of servers that can be associated with a single \
             application.",
        ),
    ),
    // The tag plane of ONE server, and the import planes of the account: the server records
    // it may hold imported and the import records it may delete in a day.
    row(
        "discovery",
        "L-EC09FB9C",
        "Tags per server",
        30.0,
        "None",
        false,
        Some("The maximum number of tags for a single server."),
    ),
    row(
        "discovery",
        "L-9031D934",
        "Imported server records per account",
        25_000.0,
        "None",
        false,
        Some("The maximum number of imported server records per account."),
    ),
    row(
        "discovery",
        "L-D0845C33",
        "Deletions of import records per day",
        25_000.0,
        "None",
        false,
        Some(
            "The maximum number of deletions of import records per day. Each day starts at \
             00:00 UTC.",
        ),
    ),
    row(
        "discovery",
        "L-E92F1B88",
        "Imported servers per account",
        10_000.0,
        "None",
        true,
        Some("The maximum number of imported servers per account."),
    ),
    row(
        "discovery",
        "L-F2981287",
        "Applications per account",
        1_000.0,
        "None",
        false,
        Some(
            "The maximum number of applications per account. If you reach this quota, and \
             want to import new applications, you can delete existing applications in the \
             Migration Hub console or by using the DeleteApplications API action.",
        ),
    ),
    // Elastic Disaster Recovery publishes every sentence of its catalog as the quota's own
    // name again, which is what it publishes: a sentence is reproduced as AWS words it, not
    // rewritten here because it reads like a label. Two of its planes are published as
    // adjustable and the rest as fixed.
    row(
        "drs",
        "L-05AFA8C6",
        "Max source servers in all Jobs",
        500.0,
        "None",
        false,
        Some("Max source servers in all Jobs"),
    ),
    row(
        "drs",
        "L-1F3FAE4D",
        "Max number of launch configuration templates per AWS account",
        1.0,
        "None",
        false,
        Some("Max number of launch configuration templates per AWS account"),
    ),
    row(
        "drs",
        "L-4B0323BD",
        "Max number of source networks per AWS account",
        100.0,
        "None",
        true,
        Some("Max number of source networks per AWS account"),
    ),
    row(
        "drs",
        "L-C1D14A2B",
        "Max Total replicating source servers Per AWS Account",
        300.0,
        "None",
        false,
        Some("Max Total replicating source servers Per AWS Account"),
    ),
    row(
        "drs",
        "L-D88FAC3A",
        "Concurrent jobs in progress",
        20.0,
        "None",
        false,
        Some("Concurrent jobs in progress"),
    ),
    row(
        "drs",
        "L-E28BE5E0",
        "Max Total source servers Per AWS Account",
        4_000.0,
        "None",
        true,
        Some("Max Total source servers Per AWS Account"),
    ),
    // The job planes of one source server and of one job, and the launch actions of one
    // resource: the fan-out an orchestrator batches source servers against.
    row(
        "drs",
        "L-B827C881",
        "Max source servers in a single Job",
        100.0,
        "None",
        false,
        Some("Max source servers in a single Job"),
    ),
    row(
        "drs",
        "L-DD6D028C",
        "Max concurrent Jobs per source server",
        1.0,
        "None",
        false,
        Some("Max concurrent Jobs per source server"),
    ),
    row(
        "drs",
        "L-0588D03B",
        "Max number of launch actions per resource",
        200.0,
        "None",
        false,
        Some("Max number of launch actions per resource"),
    ),
    // Aurora DSQL is the metered service of this table: each of its rows publishes the
    // `AWS/Usage` resource count its usage is read from, over the five-minute window those
    // counts are published at. The two per-cluster planes also publish the cluster
    // resource type they are counted on; the account's count of multi-Region clusters is
    // counted for the account, so it publishes no resource plane.
    Row {
        period: Some((5, "MINUTE")),
        metric: Some(resource_count("AuroraDSQL", "ClusterConnectionCount")),
        context_scope_type: Some(DSQL_CLUSTER),
        ..row(
            "dsql",
            "L-AA07A0EE",
            "Connections per cluster",
            10_000.0,
            "None",
            true,
            Some(
                "The maximum number of active connections per cluster that you can have \
                 in this account in the current Region.",
            ),
        )
    },
    Row {
        period: Some((5, "MINUTE")),
        metric: Some(resource_count("AuroraDSQL", "ClusterStorageSize")),
        context_scope_type: Some(DSQL_CLUSTER),
        ..row(
            "dsql",
            "L-9A50E9F1",
            "Cluster size",
            10_000.0,
            "Gigabytes",
            true,
            Some(
                "The maximum capacity (in GB) for an Aurora DSQL cluster. This quota \
                 applies to both single-Region and multi-Region clusters.",
            ),
        )
    },
    Row {
        period: Some((5, "MINUTE")),
        metric: Some(resource_count("AuroraDSQL", "MultiRegionClusterCount")),
        ..row(
            "dsql",
            "L-DCF93F11",
            "Multi-Region clusters",
            5.0,
            "None",
            true,
            Some("The maximum number of multi region clusters allowed per account."),
        )
    },
    Row {
        period: Some((5, "MINUTE")),
        metric: Some(resource_count("AuroraDSQL", "SingleRegionClusterCount")),
        ..row(
            "dsql",
            "L-B3A4E51E",
            "Single-Region clusters",
            20.0,
            "None",
            true,
            Some(
                "The maximum number of active clusters allowed per account in a given \
                 region.",
            ),
        )
    },
];

/// The service codes whose whole published set this suite walks.
const SERVICE_CODES: &[&str] = &[
    "dataexchange",
    "datapipeline",
    "datasync",
    "devicefarm",
    "discovery",
    "drs",
    "dsql",
];

/// The modelled bound on `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaDescription` length
/// 0..350).
const MAX_DESCRIPTION_LENGTH: usize = 350;

/// RULE: every row these services publish carries the facts AWS publishes under its own
/// code — the sentence, the window, the usage series and the resource plane among them —
/// and the single read of the pair returns exactly the record the listing carries.
#[tokio::test]
async fn a_published_row_carries_every_fact_aws_publishes_under_its_code() {
    let engine = emulator();
    let region = "eu-west-2";
    let caller = client(&engine, region);

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for expected in ROWS.iter().filter(|row| row.service_code == *service_code) {
            let case = format!("{service_code}/{}", expected.quota_code);
            let quota = catalog.get(expected.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the quota published under this code, got the codes \
                     {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            assert_eq!(
                (
                    quota["QuotaName"].as_str(),
                    quota["Value"].as_f64(),
                    quota["Unit"].as_str(),
                    quota["Adjustable"].as_bool(),
                    quota["GlobalQuota"].as_bool(),
                ),
                (
                    Some(expected.quota_name),
                    Some(expected.value),
                    Some(expected.unit),
                    Some(expected.adjustable),
                    // None of these quotas is counted account-wide: every one of these
                    // planes is counted per Region.
                    Some(false),
                ),
                "case {case}: expected the facts AWS publishes under this code, got {quota}"
            );
            assert_eq!(
                quota["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{service_code}/{}",
                    expected.quota_code
                )),
                "case {case}: a default quota's ARN names the Region and no account, got {quota}"
            );

            match expected.description {
                _ if expected.catalog_worded => {
                    // The row publishes its class's wording rather than a sentence any source
                    // available here states under this code, so what is asserted is that it
                    // publishes one at all, within the modelled bound.
                    let served = quota["Description"].as_str().unwrap_or_default();
                    assert!(
                        (1..=MAX_DESCRIPTION_LENGTH).contains(&served.chars().count()),
                        "case {case}: a row carrying its class's wording still publishes a \
                         sentence within the modelled bound, got {quota}"
                    );
                }
                Some(description) => {
                    assert_eq!(
                        quota["Description"],
                        json!(description),
                        "case {case}: expected the sentence AWS publishes for the quota, got \
                         {quota}"
                    );
                    // The sentence the CATALOG serves has to fit the modelled bound, so the
                    // length is read off the response rather than off the table above.
                    let served = quota["Description"].as_str().unwrap_or_default();
                    assert!(
                        (1..=MAX_DESCRIPTION_LENGTH).contains(&served.chars().count()),
                        "case {case}: a published sentence must fit the modelled bound, got {} \
                         characters",
                        served.chars().count()
                    );
                }
                None => assert_eq!(
                    quota["Description"],
                    Value::Null,
                    "case {case}: a row whose published sentence is not citable carries none, \
                     got {quota}"
                ),
            }
            match expected.period {
                Some((value, unit)) => assert_eq!(
                    quota["Period"],
                    json!({"PeriodValue": value, "PeriodUnit": unit}),
                    "case {case}: expected the window AWS publishes the quota over, got {quota}"
                ),
                None => assert_eq!(
                    quota["Period"],
                    Value::Null,
                    "case {case}: a quota AWS publishes no window for reports none, got {quota}"
                ),
            }
            match expected.metric.as_ref() {
                Some(metric) => assert_eq!(
                    quota["UsageMetric"],
                    metric.published(),
                    "case {case}: expected the series the quota's usage is published in, got \
                     {quota}"
                ),
                None => assert_eq!(
                    quota["UsageMetric"],
                    Value::Null,
                    "case {case}: a quota whose usage series this catalog cannot cite reports \
                     no metric, got {quota}"
                ),
            }
            match expected.context_scope_type {
                // A quota AWS publishes as a quota OF A RESOURCE reports the resource plane
                // it is counted on even on the record that names no resource.
                Some(scope_type) => assert_eq!(
                    (
                        quota["QuotaContext"]["ContextScope"].as_str(),
                        quota["QuotaContext"]["ContextScopeType"].as_str(),
                    ),
                    (Some("RESOURCE"), Some(scope_type)),
                    "case {case}: expected the resource plane the quota is counted on, got \
                     {quota}"
                ),
                None => assert_eq!(
                    quota["QuotaContext"],
                    Value::Null,
                    "case {case}: a quota counted for the account publishes no context, got \
                     {quota}"
                ),
            }

            // The single read of the pair and the listing are one record, so a client that
            // resolves the code and one that enumerates the service read the same quota.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": service_code, "QuotaCode": expected.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, quota,
                "case {case}: the single read must return the record the listing carries, got \
                 {single}"
            );
        }
    }
}

/// RULE: the rows a service publishes are exactly the quotas whose published facts this
/// catalog can cite — each under a code AWS minted, none under a code of this emulator's
/// own, and no row the table above does not account for.
#[tokio::test]
async fn these_services_publish_exactly_their_sourced_rows_under_aws_minted_codes() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let expected: std::collections::BTreeSet<&str> = ROWS
            .iter()
            .filter(|row| row.service_code == *service_code)
            .map(|row| row.quota_code)
            .collect();
        let published: std::collections::BTreeSet<&str> =
            catalog.keys().map(String::as_str).collect();
        assert_eq!(
            published, expected,
            "case {service_code}: expected exactly the rows this catalog can cite"
        );
        for code in &published {
            assert!(
                is_aws_minted_shape(code),
                "case {service_code}/{code}: every row of this service is published under the \
                 code AWS mints for the quota"
            );
        }
    }
}
