// SPDX-License-Identifier: CC0-1.0

//! Which quota the `apigateway`, `appconfig` and `athena` default-quota catalogs publish
//! under which `QuotaCode`, and how whole the sentence each row publishes is.
//!
//! THE RULE: `QuotaCode` is the identifier a client resolves a limit by, so the row served
//! under a code carries the `QuotaName`, `Value`, `Unit`, `Adjustable`, `Period`,
//! `UsageMetric` and `Description` of the quota that service publishes UNDER THAT CODE —
//! never a neighbouring quota's — and a `Description` reaches the client WHOLE, with every
//! clause the service publishes it with (the remediation, and the threshold under which an
//! increase is approved without review). A quota a service publishes under a `Period` or a
//! `UsageMetric` carries both, because a rate a client cannot tell from a count, or cannot
//! find a series for, is a limit it cannot track.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for these three service
//! codes (what `aws service-quotas list-aws-default-service-quotas --service-code <code>`
//! reports) and the recorded default-quota listing of each code, which states which quota a
//! `QuotaCode` publishes and the members, text, window and series published under it, as
//! `src/state/quota_rows/{apigateway,appconfig,athena}.rs` carries them. A row whose own
//! published sentence no source available here states carries the sentence of its own class
//! as the service words that class, which the row tables mark as a choice of the catalog, so
//! this table pins [`RowSentence::Unpublished`] for such a row and asserts its other
//! members as
//! usual.
//!
//! The table spans what the rule generalises over rather than repeating one response: three
//! service codes; counted planes beside per-API rates, a burst multiplier, sizes and a
//! length; `Unit` `None` beside bytes and kilobytes; adjustable rows beside fixed ones;
//! limits from 4 to 32,768; rows published over no window beside rows published over one
//! second and over an hour; no series beside an `AWS/Usage` `CallCount` of one API and
//! `ResourceCount` series of three different resources; and sentences in each voice these
//! services publish — the counted-plane phrase, a phrase of the quota's own, the per-API
//! token-bucket and multiplier forms, and a resource sentence closed with the clauses AWS
//! appends to it.
//!
//! The tests after the table assert the class rules past the rows that motivated them: over
//! the WHOLE catalog of each service, a quota name belongs to one code, every AppConfig
//! sentence is served whole, and every Athena per-API row carries the window and the series
//! of its own API — or, for the multiplier class, neither.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `call_count`,
//! `resource_count`, `Metric`, and the `PublishedRow` row-table shape with its
//! `expected_facts`/`served_facts` readers, which read a row's members apart from its
//! `Description` because a row whose own sentence no source states pins nothing about its
//! text) is the one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, published_row, resource_count,
    served_facts, Client, Metric, PublishedRow, RowSentence,
};

/// The three catalogs this suite covers.
const SERVICE_CODES: &[&str] = &["apigateway", "appconfig", "athena"];

/// The sentence Amazon Athena publishes for a per-API REPLENISHMENT-RATE row, which names
/// the ONE API whose token bucket that row's rate fills.
macro_rules! replenishment_rate_sentence {
    ($api:literal) => {
        concat!(
            "Maximum call rate per second for ",
            $api,
            " API in this account in the current Region. For this API, the service adds \
             tokens to your account at a fixed rate. One token allows you to make one API \
             call. You accumulate tokens for an API up to a maximum of (Replenishment rate \
             quota of the API * Burst multiplier quota of the API)"
        )
    };
}

/// The sentence Amazon Athena publishes for a per-API BURST-MULTIPLIER row, which names that
/// row's own API in each of its three places.
macro_rules! burst_multiplier_sentence {
    ($api:literal) => {
        concat!(
            "Multiplier factor to scale burst capacity for ",
            $api,
            " API based on the rate quota (Burst = Rate * BurstMultiplierQuota). ",
            $api,
            " Burst is the maximum number of ",
            $api,
            " API tokens you can accumulate in the account in the region"
        )
    };
}

/// The `AWS/Usage` series Amazon Athena publishes an ACTIVE-QUERY count under: a resource
/// count SUMMED over the window, dimensioned by the class of query it counts.
const fn active_query_count(class: &'static str) -> Metric {
    Metric {
        metric_name: "ResourceCount",
        statistic: "Sum",
        usage_service: "Athena",
        class,
        resource: "ActiveQueryCount",
        usage_type: "Resource",
    }
}

/// The rows this suite pins, service by service.
const ROWS: &[PublishedRow] = &[
    // apigateway — the four planes the recorded listing binds to a code of their own: the
    // KEY length of a stage variable (with the sentence its value-length half is published
    // with), the WebSocket burst rate (published over no window of its own), the body size
    // of ONE ProductPage (in bytes) and the rest-endpoint pages of one PortalProduct.
    published_row("apigateway", "L-3A613F94", "Stage Variable Key Length", 64.0)
        .fixed()
        .describe("Length, in characters, of the key in a stage variable"),
    published_row(
        "apigateway",
        "L-E1465507",
        "WebSocket new connections burst rate",
        500.0,
    )
    .fixed()
    .describe("New connections in burst capacity per account (across all WebSocket APIs) per region"),
    published_row(
        "apigateway",
        "L-CAEF46D2",
        "Maximum Size per ProductPage body",
        32_768.0,
    )
    .unit("Bytes")
    .fixed()
    .describe("The maximum size per ProductPage body"),
    published_row(
        "apigateway",
        "L-05295E0B",
        "ProductRestEndpointPages per PortalProduct",
        40.0,
    )
    .describe("The maximum number of ProductRestEndpointPages per PortalProduct"),
    // The four planes whose published sentence that listing states beside the plane it names
    // for the code: three counted phrases of this service's voice and one size.
    published_row("apigateway", "L-A93447B8", "Custom Domain Names", 120.0).describe(
        "The maximum number of Custom domain names that you can create in this account in \
         the current region",
    ),
    published_row("apigateway", "L-985EB478", "Usage plans per API key", 10.0)
        .describe("The maximum number of usage plans that you can associate with an API key"),
    published_row("apigateway", "L-379E48B0", "Stages per API", 10.0)
        .describe("The maximum number of stages that you can create for an API"),
    published_row(
        "apigateway",
        "L-20859C74",
        "AWS Lambda authorizer result size",
        8.0,
    )
    .unit("Kilobytes")
    .fixed()
    .describe("The maximum size of AWS Lambda authorizer result."),
    // The plane the stage-variable-key binding displaced, under the code it vacated: pinned
    // so the displaced quota stays reachable under ONE code rather than vanishing or
    // appearing twice. Its sentence is the catalog's class form, so nothing is pinned about
    // the text.
    published_row("apigateway", "L-65B5C802", "Routes per HTTP API", 300.0),
    // appconfig — every plane whose sentence closes with the clauses AWS appends to it: the
    // remediation, and the threshold under which an increase needs no review. Two are
    // counted planes metered over the hour this service publishes its resource counts over,
    // one is a size in kilobytes, and all five carry their text whole.
    published_row(
        "appconfig",
        "L-B858C085",
        "Maximum number of experiment definitions per application",
        50.0,
    )
    .describe(
        "An experiment definition configures A/B testing for a feature flag within an \
         application. To reduce the number of experiment definitions required per \
         application, archive unused experiment definitions. Limit increase requests will be \
         automatically approved for values less than or equal to 500.",
    ),
    published_row(
        "appconfig",
        "L-F59D302B",
        "Maximum number of deployment strategies",
        20.0,
    )
    .period(1, "HOUR")
    .metered(resource_count("AWS AppConfig", "DeploymentStrategy"))
    .describe(
        "A deployment strategy defines how configuration deploys, or rolls out, across a \
         collection of instances within a specific application environment. Limit increase \
         requests will be automatically approved for values less than or equal to 100.",
    ),
    published_row(
        "appconfig",
        "L-A52E46BE",
        "Maximum number of environments per application",
        20.0,
    )
    .period(1, "HOUR")
    .metered(resource_count("AWS AppConfig", "EnvironmentsPerApplication"))
    .describe(
        "An environment corresponds to a grouping of instances associated with an \
         application. Environments examples include stages, such as beta and prod, or \
         application subcomponents, such as web, mobile, and service. Limit increase \
         requests will be automatically approved for values less than or equal to 100.",
    ),
    published_row("appconfig", "L-A5FC0339", "Deployment size limit", 2048.0)
        .unit("Kilobytes")
        .describe(
            "The current maximum approval limit of an AWS AppConfig deployment is 4,000 \
             Kilobytes per deployment. To reduce configuration size, remove unnecessary \
             configuration data, or segment configuration data across multiple configuration \
             profiles.",
        ),
    published_row(
        "appconfig",
        "L-EEB0151E",
        "Maximum number of applications",
        100.0,
    )
    .period(1, "HOUR")
    .metered(resource_count("AWS AppConfig", "Application")),
    // athena — the three rows the recorded listing binds to a code of their own: the
    // `DeleteNamedQuery` replenishment rate (over the class's one-second window and metered
    // by that API's own call count), the `GetQueryExecution` burst multiplier (over no window
    // and under no series, as the whole multiplier class is) and the account's on-demand
    // DPUs.
    published_row(
        "athena",
        "L-41075247",
        "Replenishment rate of DeleteNamedQuery API calls",
        5.0,
    )
    .period(1, "SECOND")
    .metered(call_count("Athena", "DeleteNamedQuery"))
    .describe(replenishment_rate_sentence!("DeleteNamedQuery")),
    published_row(
        "athena",
        "L-C60BEAE0",
        "Burst multiplier quota for GetQueryExecution API",
        2.0,
    )
    .fixed()
    .describe(burst_multiplier_sentence!("GetQueryExecution")),
    published_row("athena", "L-E20AD6B8", "On-demand DPUs per account", 4.0).describe(
        "The maximum number of DPUs (Data Processing Units) that can be active across all \
         Spark workloads in this account. This limit applies only to Athena Spark Version \
         3.5 and does not affect Athena Engine Version 3.",
    ),
    // The active-DML-query plane, under the code the listing states a one-second window and
    // an `AWS/Usage` resource series for, metered by the DML class of the service's
    // active-query count as the DDL plane beside it is metered by the DDL class.
    published_row("athena", "L-FC5F6546", "Active DML queries", 20.0)
        .period(1, "SECOND")
        .metered(active_query_count("DML")),
    published_row("athena", "L-3CE0BBA0", "Active DDL queries", 20.0)
        .period(1, "SECOND")
        .metered(active_query_count("DDL"))
        .describe(
            "The number of active DDL queries. DDL queries include CREATE TABLE and ALTER \
             TABLE ADD PARTITION queries.",
        ),
    // The two planes those bindings displaced, under the codes they vacated: a rate keeps
    // the window and series its class is published over, and a counted plane keeps neither.
    published_row(
        "athena",
        "L-9D86AA19",
        "Replenishment rate of StopQueryExecution API calls",
        20.0,
    )
    .period(1, "SECOND")
    .metered(call_count("Athena", "StopQueryExecution")),
    published_row(
        "athena",
        "L-56A94400",
        "Prepared statements per workgroup",
        1000.0,
    )
    .fixed(),
];

/// The modelled bound on `ServiceQuota$Description`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaDescription` length 0..350).
const MAX_DESCRIPTION_LENGTH: usize = 350;

/// The clause AWS AppConfig closes the sentence of a plane whose increases are approved
/// without review with, which is the part a shortened paraphrase drops.
const AUTO_APPROVAL_CLAUSE: &str =
    "Limit increase requests will be automatically approved for values less than or equal to";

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

/// Each pinned code publishes the quota of its own code — name, limit, unit, adjustability,
/// window, series and sentence — through the listing and through the single default read
/// alike.
#[tokio::test]
async fn a_code_publishes_the_quota_of_its_own_code() {
    let engine = emulator();
    let region = "us-west-2";
    let caller = client(&engine, region);
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let wanted = row.expected_facts();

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
            served_facts(&single),
            wanted,
            "case {case} in GetAWSDefaultServiceQuota: expected {wanted}, got {single}"
        );

        if let RowSentence::Published(sentence) = row.sentence {
            assert_eq!(
                listed["Description"],
                json!(sentence),
                "case {case}: expected the sentence published under this code, got {listed}"
            );
            assert_eq!(
                single["Description"],
                json!(sentence),
                "case {case}: the single read publishes the same sentence, got {single}"
            );
        }
    }
}

/// Over the WHOLE AppConfig catalog: every row publishes a sentence, each fits the modelled
/// bound, and a sentence that states a threshold states it to the end — so a client reading
/// the text can tell an increase that needs review from one that does not.
#[tokio::test]
async fn an_appconfig_sentence_is_published_whole() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-2");

    let catalog = default_quotas_by_code(&caller, "appconfig").await;
    let mut with_threshold = 0_usize;
    for (code, quota) in &catalog {
        let case = format!("appconfig/{code}");
        let sentence = quota["Description"].as_str().unwrap_or_else(|| {
            panic!("case {case}: this service publishes a sentence for every row: {quota}")
        });
        assert!(
            (1..=MAX_DESCRIPTION_LENGTH).contains(&sentence.chars().count()),
            "case {case}: a published sentence fits the modelled bound, got {} characters",
            sentence.chars().count()
        );
        if let Some(tail) = sentence.split_once(AUTO_APPROVAL_CLAUSE).map(|(_, tail)| tail) {
            with_threshold += 1;
            let threshold = tail.trim().trim_end_matches('.');
            assert!(
                threshold.parse::<u64>().is_ok(),
                "case {case}: the approval clause states the threshold it approves up to, got \
                 {tail:?}"
            );
        }
    }
    assert!(
        with_threshold >= 6,
        "case appconfig: the whole-sentence rule holds across the planes this service states \
         a threshold for, got {with_threshold} of {}",
        catalog.len()
    );
}

/// Over the WHOLE Athena catalog: a per-API REPLENISHMENT row carries the one-second window
/// and the call-count series of its OWN API, and a per-API MULTIPLIER row carries neither —
/// so a client can tell a rate from a multiplier and knows which series to watch.
#[tokio::test]
async fn an_athena_per_api_row_carries_the_members_of_its_own_class() {
    let engine = emulator();
    let caller = client(&engine, "sa-east-1");

    let catalog = default_quotas_by_code(&caller, "athena").await;
    let mut rates = 0_usize;
    let mut multipliers = 0_usize;
    for (code, quota) in &catalog {
        let case = format!("athena/{code}");
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        if let Some(api) = name
            .strip_prefix("Replenishment rate of ")
            .and_then(|rest| rest.strip_suffix(" API calls"))
        {
            rates += 1;
            assert_eq!(
                (
                    quota["Period"].clone(),
                    quota["UsageMetric"].clone(),
                ),
                (
                    json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                    json!({
                        "MetricNamespace": "AWS/Usage",
                        "MetricName": "CallCount",
                        "MetricStatisticRecommendation": "Sum",
                        "MetricDimensions": {
                            "Service": "Athena",
                            "Class": "None",
                            "Resource": api,
                            "Type": "API",
                        },
                    }),
                ),
                "case {case}: expected the window and the call-count series of {api}, got {quota}"
            );
        } else if let Some(api) = name
            .strip_prefix("Burst multiplier quota for ")
            .and_then(|rest| rest.strip_suffix(" API"))
        {
            multipliers += 1;
            assert!(
                quota.get("Period").is_none_or(Value::is_null)
                    && quota.get("UsageMetric").is_none_or(Value::is_null),
                "case {case}: a multiplier of {api} is published over no window and under no \
                 series, got {quota}"
            );
        }
    }
    assert!(
        rates >= 10 && multipliers >= 9,
        "case athena: both per-API classes are asserted over the catalog, got {rates} rates and \
         {multipliers} multipliers"
    );
}

/// A quota name belongs to ONE code in its service's catalog: a plane that answered two
/// codes would let a client resolve the same limit twice over and hide the quota whose code
/// it borrowed.
#[tokio::test]
async fn a_quota_name_belongs_to_one_code_of_its_catalog() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalogs = catalogs(&caller).await;

    for service_code in SERVICE_CODES {
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &catalogs[*service_code] {
            let name = quota["QuotaName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {service_code}/{code}: expected a name: {quota}"));
            if let Some(held) = by_name.insert(name, code) {
                panic!(
                    "case {service_code}/{code}: a quota name belongs to one code, got {name:?} \
                     under both {held} and {code}"
                );
            }
        }
        assert!(
            by_name.len() >= 8,
            "case {service_code}: the rule is asserted over the whole catalog, got {} rows",
            by_name.len()
        );
    }
}

/// The table spans the class it asserts: all three catalogs, both adjustabilities, the window
/// shapes a row is published over, metered and unmetered rows, units beside the countable
/// `None`, and sentences in each voice these services publish — so the rule cannot pass by
/// matching one row's shape.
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
        windows.len() >= 3 && windows.contains(&None),
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 3 && units.contains("None"),
        "expected the table to span the units these catalogs publish, got {units:?}"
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
        .filter(|row| matches!(row.sentence, RowSentence::Published(_)))
        .count();
    assert!(
        cited >= 14 && cited < ROWS.len(),
        "expected rows that publish the service's sentence beside rows whose sentence no \
         source states, got {cited} of {}",
        ROWS.len()
    );

    let limits: BTreeSet<u64> = ROWS.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 8 && limits.contains(&4) && limits.contains(&32_768),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );
}
