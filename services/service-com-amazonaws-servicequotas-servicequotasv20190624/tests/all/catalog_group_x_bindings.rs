// SPDX-License-Identifier: CC0-1.0

//! The rows the `cognito-idp`, `comprehend`, `directconnect`, `dms`, `ebs`, `ecr`,
//! `elasticfilesystem`, `elasticloadbalancing` and `glue` catalogs publish, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers with ONE row per
//! quota AWS publishes for that service, under the `QuotaCode` AWS mints for THAT quota,
//! and that row carries the `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`,
//! `Period`, `UsageMetric`, `QuotaContext` and `Description` AWS publishes under that code
//! and never another quota's. A code bound to a neighbouring quota answers a plausible but
//! wrong limit, and a quota that answers no code at all looks nonexistent.
//!
//! SOURCE: AWS's published Service Quotas data for each of these nine service codes (what
//! `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports) and
//! the recorded default-quota listing of each code, which states which quota a `QuotaCode`
//! publishes and the members published under it, as `src/state/quota_rows/<code>.rs` and
//! `src/state/quota_rows.rs` carry them. A member no source available here states is not
//! guessed: [`Sentence::CatalogWording`] marks a row whose published sentence no source
//! states — such a row carries a wording of this catalog's own, so this suite asserts only
//! that it publishes one, and pins every other member as usual.
//!
//! The table spans the class rather than one recorded row: nine service codes; counted
//! planes beside planes measured in gigabytes, megabytes, seconds and MiB; limits from 1 to
//! 50 000 000; adjustable rows beside fixed ones; rows published over a one-second rate
//! window, over the five-minute window a resource count is published at and over no window
//! at all; rows metered by an `AWS/Usage` call count, by a resource count and by nothing;
//! rows counted per RESOURCE beside rows counted for the account; and rows that publish
//! AWS's own sentence beside rows that publish a wording of this catalog's.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `call_count`,
//! `resource_count`, `Metric`) is the one `quota_workflow.rs` owns, so this suite keeps no
//! second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, resource_count, Client, Metric,
};

/// The nine catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "cognito-idp",
    "comprehend",
    "directconnect",
    "dms",
    "ebs",
    "ecr",
    "elasticfilesystem",
    "elasticloadbalancing",
    "glue",
];

/// What a row publishes for `Description`.
#[derive(Debug)]
enum Sentence {
    /// AWS's own published sentence, verbatim.
    Published(&'static str),
    /// No source available here states the sentence AWS publishes under this code, so the
    /// row carries a sentence of its own CLASS as the service words that class. That
    /// wording is a choice of the catalog rather than a published fact, so this suite
    /// asserts only that the row publishes one.
    CatalogWording,
}

/// The `QuotaContextInfo` a row published as a quota OF A RESOURCE carries.
struct Context {
    scope_type: &'static str,
    adjustable_at_level: &'static str,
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
    /// The resource context, for a row published as a quota of a resource.
    context: Option<Context>,
}

/// A countable, adjustable, per-Region row with no window, no usage series and no resource
/// context: the shape most published quotas have.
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
        sentence: Sentence::CatalogWording,
        period: None,
        metric: None,
        context: None,
    }
}

impl Row {
    /// AWS publishes this quota as NOT adjustable.
    const fn fixed(mut self) -> Self {
        self.adjustable = false;
        self
    }

    /// The `Unit` AWS measures this quota in.
    const fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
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

    /// The `AWS/Usage` series this quota's usage is read from, for a row that states its
    /// own window (a rate) or none.
    const fn metered(mut self, metric: Metric) -> Self {
        self.metric = Some(metric);
        self
    }

    /// The `AWS/Usage` resource count this quota is metered by, and the five-minute window
    /// those counts are published over.
    const fn counted(mut self, metric: Metric) -> Self {
        self.metric = Some(metric);
        self.period = Some((5, "MINUTE"));
        self
    }

    /// AWS publishes this quota as one counted on a RESOURCE of the named type.
    const fn of_resource(mut self, scope_type: &'static str) -> Self {
        self.context = Some(Context {
            scope_type,
            adjustable_at_level: "ALL",
        });
        self
    }
}

/// The `AWS/Usage` display name Amazon Cognito User Pools publishes its call counts under.
const COGNITO_USAGE_SERVICE: &str = "Cognito User Pool";

/// The sentence AWS publishes for a Cognito User Pools CATEGORY rate that cannot be
/// provisioned within the quota: fixed text whose only variable part is the category name.
///
/// SOURCE: the recorded default-quota listing of `cognito-idp`, whose fixed category rows
/// carry exactly this text around their own category.
macro_rules! shared_category_sentence {
    ($category:literal) => {
        concat!(
            "The maximum combined call rate (requests per second) for all API operations in \
             the ",
            $category,
            " category. All operations within a category share the same quota. For the list \
             of included operations, see \
             https://docs.aws.amazon.com/cognito/latest/developerguide/\
             limits.html#category_operations.",
        )
    };
}

/// The sentence Amazon Comprehend publishes for one of its per-operation throttles.
///
/// SOURCE: the recorded default-quota listing of `comprehend`, whose throttle rows carry
/// exactly this text around the operation they throttle.
macro_rules! throttle_sentence {
    ($api:literal) => {
        concat!(
            "The maximum number of ",
            $api,
            " requests allowed per account per second, in the current Region",
        )
    };
}

/// The rows this suite pins, service by service.
const ROWS: &[Row] = &[
    // cognito-idp — two CATEGORY rates: the limit-management category, served for one user
    // pool at the lowest rate this catalog publishes, and the app-client READ category,
    // served for the whole account. Each carries the one-second window, the category's own
    // call count and the shared-quota sentence of a rate that cannot be provisioned.
    row(
        "cognito-idp",
        "L-2D4120F0",
        "Rate of LimitManagement requests",
        1.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(COGNITO_USAGE_SERVICE, "LimitManagement"))
    .describe(shared_category_sentence!("LimitManagement")),
    row(
        "cognito-idp",
        "L-A412573D",
        "Rate of UserPoolClientRead requests per account",
        15.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count(COGNITO_USAGE_SERVICE, "UserPoolClientRead"))
    .describe(shared_category_sentence!("UserPoolClientRead")),
    // comprehend — four per-operation THROTTLES, two of them published as fixed at one
    // transaction per second and one of them adjustable at twenty-five, beside the DATASET
    // creations an account may have running at once, which the service publishes as a
    // concurrency rather than a throttle and whose own sentence no source here states.
    row(
        "comprehend",
        "L-DFE056B4",
        "BatchDetectKeyPhrases throttle limit in transactions per second",
        25.0,
    )
    .describe(throttle_sentence!("BatchDetectKeyPhrases")),
    row(
        "comprehend",
        "L-A207C175",
        "CreateEntityRecognizer throttle limit in transactions per second",
        1.0,
    )
    .fixed()
    .describe(throttle_sentence!("CreateEntityRecognizer")),
    row(
        "comprehend",
        "L-10AEC0BE",
        "StopSentimentDetectionJob throttle limit in transactions per second",
        1.0,
    )
    .fixed()
    .describe(throttle_sentence!("StopSentimentDetectionJob")),
    row(
        "comprehend",
        "L-243FFDDD",
        "CreateDocumentClassifier throttle limit in transactions per second",
        1.0,
    )
    .fixed()
    .describe(throttle_sentence!("CreateDocumentClassifier")),
    row("comprehend", "L-0C094DCD", "Datasets max concurrent creates", 10.0),
    // directconnect — the gateway plane of one transit gateway, counted ON that gateway and
    // metered by its own resource count over the window those counts are published at; the
    // dedicated connections of one location, a count of the account's own resources with
    // neither; and the ROUTE plane of one BGP session, which publishes AWS's own sentence.
    row(
        "directconnect",
        "L-65FD60CB",
        "Direct Connect gateways per transit gateway",
        20.0,
    )
    .fixed()
    .counted(resource_count(
        "Direct Connect",
        "DirectConnectGatewaysPerTransitGateway",
    ))
    .of_resource("AWS::EC2::TransitGateways"),
    row(
        "directconnect",
        "L-A2659207",
        "Dedicated connections per location",
        10.0,
    )
    .fixed(),
    row(
        "directconnect",
        "L-3024BDA6",
        "Routes per BGP session on private or transit virtual interfaces",
        100.0,
    )
    .fixed()
    .of_resource("AWS::DirectConnect::PrivateAndTransitVirtualInterfaces")
    .describe(
        "The maximum Routes per Border Gateway Protocol (BGP) on a private virtual interface \
         or a transit virtual interface.",
    ),
    // dms — the replication storage the account may hold, MEASURED in gigabytes, beside two
    // counted planes that publish AWS's terse sentences, and the three FLEET ADVISOR planes,
    // published as fixed at limits three orders of magnitude apart and whose own sentences no
    // source here states.
    row("dms", "L-BBDCBDC8", "Total storage", 30_000.0)
        .unit("Gigabytes")
        .describe(
            "The maximum total storage (in GB) for all replication instances added together.",
        ),
    row("dms", "L-4182EDE9", "Subnets per subnet group", 60.0)
        .describe("The maximum number of subnets allowed per subnet group."),
    row("dms", "L-D12045C2", "Number of Instance Profiles", 60.0)
        .describe("Maximum number of instance profiles"),
    row(
        "dms",
        "L-8D962DAE",
        "Number of DMS Fleet Advisor collector instances",
        10.0,
    )
    .fixed(),
    row(
        "dms",
        "L-70AA6054",
        "Number of database objects DMS Fleet Advisor can process",
        50_000_000.0,
    )
    .fixed(),
    row(
        "dms",
        "L-49123F1B",
        "Number of monitored objects in DMS Fleet Advisor collector",
        2000.0,
    )
    .fixed(),
    // ebs — the io2 IOPS plane of the Region, the snapshot archives in progress for the
    // account, and three EBS DIRECT-API rates: the block reads of one snapshot, the block
    // writes of the account and the completion rate of the account, the one of them AWS
    // meters, whose call count is published under the direct APIs' own display name rather
    // than the control plane's.
    row(
        "ebs",
        "L-8D977E7E",
        "IOPS for Provisioned IOPS SSD (io2) volumes",
        100_000.0,
    )
    .describe(
        "The maximum aggregated number of IOPS that can be provisioned across Provisioned \
         IOPS SSD (io2) volumes in this Region.",
    ),
    row(
        "ebs",
        "L-3A0E616D",
        "In-progress snapshot archives per account",
        25.0,
    )
    .describe("The maximum number of in-progress snapshot archives per account."),
    row(
        "ebs",
        "L-028ACFB9",
        "GetSnapshotBlock requests per snapshot",
        1000.0,
    )
    .fixed()
    .period(1, "SECOND")
    .describe("The maximum number of GetSnapshotBlock requests allowed per snapshot."),
    row(
        "ebs",
        "L-AFAE1BE8",
        "PutSnapshotBlock requests per account",
        1000.0,
    )
    .period(1, "SECOND")
    .describe("The maximum number of PutSnapshotBlock requests allowed per account."),
    row(
        "ebs",
        "L-1D4D9345",
        "CompleteSnapshot requests per account",
        10.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count("EBSDirect", "CompleteSnapshot"))
    .describe("The maximum number of CompleteSnapshot requests allowed per account."),
    // ecr — the layer-PART size plane and the lifecycle-policy LENGTH plane, both counted in
    // `None` with the unit named in their own text; the basic image scans of a rolling day
    // and the image-scan rate, each with the sentence AWS publishes under its code; and the
    // layer-part upload rate, whose sentence closes on the clause stating when a push calls
    // the API.
    row("ecr", "L-343F3D94", "Maximum layer part size", 10.0)
        .fixed()
        // The recorded listing's sentence for this code OPENS with this text; the rest of it
        // is not among the data available here, so the row publishes the sourced opening.
        .describe("The maximum size (MiB) of a layer part."),
    row("ecr", "L-C0B33BA1", "Lifecycle policy length", 30_720.0)
        .fixed()
        .describe("The maximum number of characters in a lifecycle policy."),
    row("ecr", "L-0A556EFC", "Basic image scans per 24 hours", 100_000.0)
        .fixed()
        .describe(
            "The maximum number of images that can be scanned within a 24 hour period in the \
             current account and region using basic scanning. This limit includes both scan \
             on push and manual scans.",
        ),
    row("ecr", "L-CB63E564", "Rate of image scans", 1.0)
        .fixed()
        .period(1, "SECOND")
        .describe("The maximum number of image scans per image, per 24 hours."),
    row("ecr", "L-A1670B10", "Rate of UploadLayerPart requests", 500.0)
        .period(1, "SECOND")
        .metered(call_count("ECR", "UploadLayerPart"))
        .describe(
            "The maximum number of UploadLayerPart requests that you can make per second in \
             the current Region. When an image is pushed, the UploadLayerPart API is called \
             once per each new image layer part.",
        ),
    // elasticfilesystem — the BURSTING throughput of a file system's connected clients,
    // published in megabytes over the one-second window a throughput is counted in, beside
    // the VPC, TAG and provisioned-throughput-decrease planes, each with the sentence AWS
    // publishes under its own code and none of them closing on a full stop.
    row("elasticfilesystem", "L-CDCE244F", "Bursting throughput", 3072.0)
        .unit("Megabytes")
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum total bursting throughput for all connected clients on an EFS file \
             system",
        ),
    row("elasticfilesystem", "L-03A6A61D", "VPCs per file system", 1.0)
        .fixed()
        .describe("The maximum number of VPCs that you can apply to an EFS file system"),
    row("elasticfilesystem", "L-29770CF9", "Tags", 50.0)
        .fixed()
        .describe("The maximum number of tags that you can apply to an EFS file system"),
    row(
        "elasticfilesystem",
        "L-1E30FF38",
        "Minimum wait time between Provisioned Throughput decreases",
        86_400.0,
    )
    .unit("Seconds")
    .fixed()
    .describe(
        "The minimum amount of time that you have to wait after decreasing the amount of \
         Provisioned Throughput before you can decrease it again",
    ),
    // elasticloadbalancing — the target groups ONE ACTION may forward to and the listeners of
    // ONE Network Load Balancer, both published as fixed and metered by the resource count of
    // their own plane over the window those counts are published at; the TARGET-GROUP plane of
    // the Region, metered with no window at all; and the CA-certificate subject size of a
    // trust store, whose own limit and sentence no source here states.
    row(
        "elasticloadbalancing",
        "L-057ECE54",
        "Target Groups per Action per Application Load Balancer",
        5.0,
    )
    .fixed()
    .counted(resource_count(
        "Elastic Load Balancing",
        "TargetGroupsPerActionPerApplicationLoadBalancer",
    )),
    row(
        "elasticloadbalancing",
        "L-57A373D6",
        "Listeners per Network Load Balancer",
        50.0,
    )
    .fixed()
    .counted(resource_count(
        "Elastic Load Balancing",
        "ListenersPerNetworkLoadBalancer",
    )),
    row(
        "elasticloadbalancing",
        "L-B22855CB",
        "Target Groups per Region",
        3000.0,
    )
    .metered(resource_count("Elastic Load Balancing", "TargetGroupsPerRegion"))
    .describe("The maximum number of target groups per Region"),
    row(
        "elasticloadbalancing",
        "L-F31E307C",
        "CA certificates subject size per trust store",
        50.0,
    ),
    // glue — the SCHEMA-REGISTRY planes of an AWS Region and of one schema version, the
    // workflows of an account and the jobs one trigger may start: the rows whose names end on
    // a full stop as this service publishes them, beside the ones that do not.
    row("glue", "L-AD871090", "Number of Schema Versions.", 10_000.0)
        .fixed()
        .describe("The maximum number of Schema Versions per AWS Region for this account."),
    row("glue", "L-64A88F0A", "Number of Schema Registries.", 100.0)
        .fixed()
        .describe("The maximum number of Schema Registries per AWS Region for this account."),
    row(
        "glue",
        "L-CB69DFA0",
        "Number of metadata key value pairs per Schema Version.",
        10.0,
    )
    .fixed(),
    row("glue", "L-7DD7C33A", "Number of workflows", 1000.0)
        .describe("The maximum number of workflows in your account."),
    row(
        "glue",
        "L-2E9FB93F",
        "Max concurrent observations generation runs per account",
        10.0,
    )
    .describe("The maximum number of concurrent observations generation runs"),
    row("glue", "L-EEC98450", "Max jobs per trigger", 50.0)
        .describe("The maximum number of jobs that a trigger can start."),
];

/// The planes a sourced binding above DISPLACED, each with the code it moved off: the
/// plane answers one code of its own or none at all, and never the code that now names
/// another quota.
///
/// SOURCE: the recorded default-quota listing of each service code, which states the quota
/// published under the code on the right; the plane on the left is the one this catalog had
/// published there.
const DISPLACED: &[(&str, &str, &str)] = &[
    ("ebs", "Storage for Cold HDD (sc1) volumes, in TiB", "L-8D977E7E"),
    ("ebs", "Rate of DescribeSnapshots requests", "L-3A0E616D"),
];

/// The planes no source available here can cite a code for at all: published under NO row,
/// rather than under a neighbouring quota's code.
///
/// SOURCE: the recorded default-quota listing of each service code, which names no code for
/// these planes while stating the quota published under every code this catalog had served
/// them from.
const UNCITED: &[(&str, &str)] = &[
    ("ebs", "Rate of AttachVolume requests"),
    ("ecr", "Maximum image layer size"),
    ("ecr", "Images per repository"),
    (
        "elasticfilesystem",
        "Rate of DescribeReplicationConfigurations requests",
    ),
    ("elasticloadbalancing", "Application Load Balancers per Region"),
    ("elasticloadbalancing", "Gateway Load Balancers per Region"),
    ("elasticloadbalancing", "Tags per load balancer"),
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
        "Period": row.period.map_or(Value::Null, |(value, unit)| json!({
            "PeriodValue": value,
            "PeriodUnit": unit,
        })),
        "UsageMetric": row
            .metric
            .as_ref()
            .map_or(Value::Null, |metric| metric.published()),
        "QuotaContext": row.context.as_ref().map_or(Value::Null, |context| json!({
            "ContextScope": "RESOURCE",
            "ContextScopeType": context.scope_type,
            "AdjustableAtLevel": context.adjustable_at_level,
        })),
    })
}

/// The same facts, read off a served record. `Description` is asserted separately, because
/// a row whose published sentence no source states carries a wording of this catalog's own.
fn facts(record: &Value) -> Value {
    json!({
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
        "QuotaContext": record.get("QuotaContext").cloned().unwrap_or(Value::Null),
    })
}

/// The `Description` a served record carries, or the empty string where it carries none.
fn sentence_of(record: &Value) -> &str {
    record["Description"].as_str().unwrap_or_default()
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
/// facts published under its OWN code — through the listing and through the single default
/// read alike.
#[tokio::test]
async fn a_published_code_reports_the_facts_of_its_own_quota() {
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
        match row.sentence {
            Sentence::Published(sentence) => assert_eq!(
                sentence_of(listed),
                sentence,
                "case {case}: expected the sentence AWS publishes under this code, got {listed}"
            ),
            Sentence::CatalogWording => assert!(
                !sentence_of(listed).is_empty(),
                "case {case}: a quota AWS describes must publish a sentence, got {listed}"
            ),
        }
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
        assert_eq!(
            sentence_of(&single),
            sentence_of(listed),
            "case {case}: both reads of a code publish the same sentence, got {single}"
        );
    }
}

/// A plane whose code a sourced binding took answers ONE code of its own or none at all: it
/// never goes on answering the code it moved off, and a plane this catalog can cite no code
/// for is published under no row rather than under a neighbour's.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");
    let catalogs = catalogs(&caller).await;

    for (service_code, quota_name, vacated) in DISPLACED {
        let holders: Vec<&String> = catalogs[service_code]
            .iter()
            .filter(|(_, quota)| quota["QuotaName"].as_str() == Some(*quota_name))
            .map(|(code, _)| code)
            .collect();
        assert_eq!(
            holders.len(),
            1,
            "case {service_code} {quota_name:?}: expected the plane under exactly one code, got \
             {holders:?}"
        );
        assert!(
            holders.iter().all(|code| code.as_str() != *vacated),
            "case {service_code} {quota_name:?}: the plane must not answer {vacated}, which now \
             names another quota, got {holders:?}"
        );
    }

    for (service_code, quota_name) in UNCITED {
        let holders: Vec<&String> = catalogs[service_code]
            .iter()
            .filter(|(_, quota)| quota["QuotaName"].as_str() == Some(*quota_name))
            .map(|(code, _)| code)
            .collect();
        assert!(
            holders.is_empty(),
            "case {service_code} {quota_name:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }
}

/// A sentence a row publishes belongs to the row that carries it: it fits the modelled
/// bound, and no two rows of one catalog share one — so a code bound to its own quota
/// cannot be told apart from a neighbour's by its code alone.
#[tokio::test]
async fn a_published_sentence_belongs_to_the_row_that_carries_it() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");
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
        published >= 100,
        "case catalog: the rule must be asserted over the sentences these catalogs publish, got \
         {published}"
    );
}

/// A code one of these services publishes resolves its own row THERE and nothing at all
/// under the next service: the quota a client reads a limit by is identified by the pair.
#[tokio::test]
async fn a_pinned_code_resolves_under_its_own_service_only() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        assert!(
            catalogs[row.service_code].contains_key(row.quota_code),
            "case {case}: expected the service to publish this code"
        );
        for other in SERVICE_CODES.iter().filter(|code| **code != row.service_code) {
            assert!(
                !catalogs[*other].contains_key(row.quota_code),
                "case {other}/{}: a quota belongs to one service, got it published here too",
                row.quota_code
            );
        }
    }
}

/// The table spans the class it asserts: all nine catalogs, both adjustabilities, the units
/// a measured row is published in, the windows a row is published over, metered and
/// unmetered rows, rows counted per resource, limits three orders of magnitude apart, and
/// rows that publish AWS's own sentence beside rows that publish a wording of this
/// catalog's — so the rule cannot pass by matching one row's shape.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 4 && units.contains("None"),
        "expected the table to span the units these catalogs publish, got {units:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = ROWS.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 3 && windows.contains(&None),
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    let metrics: BTreeSet<&str> = ROWS
        .iter()
        .filter_map(|row| row.metric.as_ref())
        .map(|metric| metric.metric_name)
        .collect();
    assert!(
        metrics.len() == 2 && ROWS.iter().any(|row| row.metric.is_none()),
        "expected the table to span the metric shapes a row publishes, got {metrics:?}"
    );
    assert!(
        ROWS.iter().any(|row| row.context.is_some()),
        "expected the table to carry a row counted on a resource"
    );

    let cited = ROWS
        .iter()
        .filter(|row| matches!(row.sentence, Sentence::Published(_)))
        .count();
    assert!(
        cited >= 25 && cited < ROWS.len(),
        "expected rows that publish AWS's sentence beside rows that publish a wording of this \
         catalog's, got {cited} of {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 12 && limits.contains(&1) && limits.contains(&50_000_000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
