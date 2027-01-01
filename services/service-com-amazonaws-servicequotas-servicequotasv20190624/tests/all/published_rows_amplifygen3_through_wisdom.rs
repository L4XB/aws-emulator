// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `amplifygen3`, `emr-serverless`, `mediaconnect`, `medialive`,
//! `ssm-incidents` and `wisdom`, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one row per quota code
//! AWS publishes for that service, and the row carries every member AWS populates UNDER THAT
//! CODE — the `QuotaName` AWS words it with, its `Value`, `Unit`, `Adjustable` and
//! `GlobalQuota`, the `Period` it is published over, the `AWS/Usage` series its usage is read
//! from and the `Description` published for it. A code AWS publishes that resolves to no row
//! makes a limit a client cannot discover at all; a row served with a `Description` or a
//! `UsageMetric` of `null` where AWS populates one leaves the limit unexplained and its usage
//! unreadable.
//!
//! The rows below span what the rule generalises over rather than one recorded response: six
//! service codes, two of which published NO row before; counted planes beside per-API request
//! rates beside measured quotas; limits from 1 to 1000; rows published both ways round on
//! `Adjustable`; `Seconds`, `Gigabytes` and `Megabytes` beside the unitless counts; windows of
//! one second and of five minutes beside rows published over none; `ResourceCount` series taken
//! at their `Maximum` beside ones `Sum`med beside `CallCount` series beside rows metered by
//! nothing; and sentences published verbatim beside rows worded from their class.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the six
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members
//! and for the `@length 0..350` bound asserted on every served sentence, and
//! `smithy_query(query="shape", shape="PeriodUnit")` for the windows a row may be published
//! over.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`,
//! `summed_resource_count`) is the one `quota_workflow.rs` owns, so this suite keeps no second
//! copy of it. A row whose own sentence no source available here states carries the wording of
//! its CLASS, which is a choice of the catalog rather than a published fact, so this suite pins
//! every other member of such a row and asserts only that it publishes a sentence within the
//! modelled bound.

use serde_json::json;

use crate::catalog_identity::is_aws_minted_shape;
use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, summed_resource_count, PublishedRow,
    DESCRIPTION_MAX_LENGTH,
};

/// The six catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "amplifygen3",
    "emr-serverless",
    "mediaconnect",
    "medialive",
    "ssm-incidents",
    "wisdom",
];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs — never the service code, and
/// never the display name the integrated-service inventory reports for it.
const AMPLIFY_GEN3_USAGE: &str = "AmplifyGen3";
const EMR_SERVERLESS_USAGE: &str = "EMR Serverless";
const SSM_INCIDENTS_USAGE: &str = "SSM Incidents";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // amplifygen3 — the hosting-compute invocation TIMEOUT, measured in seconds and
        // published as a hard limit, and the account's source-upload STORAGE, measured in
        // gigabytes over the five-minute window those counts are published over and metered by
        // its own resource count at the largest value seen.
        published_row(
            "amplifygen3",
            "L-2C5A1F23",
            "Max timeout per hosting compute function invocation",
            60.0,
        )
        .unit("Seconds")
        .fixed()
        .describe("The maximum timeout in seconds per hosting compute function invocation."),
        published_row(
            "amplifygen3",
            "L-886D63B5",
            "Max total source upload storage per account",
            50.0,
        )
        .unit("Gigabytes")
        .period(5, "MINUTE")
        .metered(resource_count(
            AMPLIFY_GEN3_USAGE,
            "TotalSourceUploadStorageGB",
        ))
        .describe("The maximum total storage, in GB, for source uploads per account."),
        // The build duration of one app build, the per-environment authorization RATE — a
        // hard limit published over the one-second window its own name states — and the ISR
        // cache tag length.
        published_row(
            "amplifygen3",
            "L-7E47F9D1",
            "Max build duration per app build",
            60.0,
        )
        .describe("The maximum build duration in minutes per app build."),
        published_row(
            "amplifygen3",
            "L-5FEEFB67",
            "Max authorization requests per second per environment",
            200.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe("The maximum number of authorization requests per second per environment."),
        published_row("amplifygen3", "L-96137B65", "Max ISR cache tag length", 256.0)
            .fixed()
            .describe("The maximum length in characters of an ISR cache tag."),
        // The request body one SSR invocation may carry, measured in megabytes and published as
        // a hard limit.
        published_row(
            "amplifygen3",
            "L-3EB6D19F",
            "Max request size per SSR invocation",
            6.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe("The maximum request body size in MB per SSR invocation."),
        // emr-serverless — the two vCPU CONCURRENCY planes of the account, each metered by its
        // OWN resource series (the plain vCPUs, and the flex ones), SUMMED rather than taken at
        // its largest because the plane is a concurrency, and each published over no window of
        // its own.
        published_row(
            "emr-serverless",
            "L-D05C8A75",
            "Max concurrent vCPUs per account",
            16.0,
        )
        .metered(summed_resource_count(EMR_SERVERLESS_USAGE, "vCPU"))
        .describe(
            "Maximum number of vCPUs that can be concurrently run in this account in the \
             current Region.",
        ),
        published_row(
            "emr-serverless",
            "L-1F2073CE",
            "Max concurrent flex vCPUs per account",
            16.0,
        )
        .metered(summed_resource_count(EMR_SERVERLESS_USAGE, "vCPUFlex"))
        .describe(
            "Maximum number of flex vCPUs that can be concurrently run in this account in the \
             current Region.",
        ),
        // mediaconnect — the Region's flow plane, with the sentence published under its code,
        // and the four further planes of the ROUTER and ENTITLEMENT surfaces, the last of them
        // published as a hard limit.
        published_row("mediaconnect", "L-A99016A8", "Flows", 20.0)
            .describe("The maximum number of flows that you can create in each AWS Region."),
        published_row("mediaconnect", "L-6C50CD26", "RouterNetworkInterfaces", 10.0).describe(
            "The maximum number of router network interfaces that you can create in an AWS \
             region",
        ),
        published_row(
            "mediaconnect",
            "L-1D9B2049",
            "StandardTypeDestinationEndpoints",
            1000.0,
        )
        .describe(
            "The maximum number of standard type destination endpoints that you can create in \
             an AWS region",
        ),
        published_row(
            "mediaconnect",
            "L-25EA13F4",
            "MediaConnectRouterTypeMediaLiveChannelInputs",
            50.0,
        )
        .describe(
            "The maximum number of MediaLive channel inputs of type MediaConnect router that you \
             can create in an AWS region",
        ),
        published_row("mediaconnect", "L-58DF4801", "RouterOutputs", 20.0),
        published_row("mediaconnect", "L-77138741", "RouterInputs", 20.0),
        published_row(
            "mediaconnect",
            "L-FC90A5C2",
            "StandardTypeSourceEndpoints",
            1000.0,
        ),
        published_row("mediaconnect", "L-075679EF", "Bridges", 40.0)
            .fixed()
            .describe("The maximum number of bridges that a gateway can have."),
        published_row("mediaconnect", "L-F1F62F5D", "Entitlements", 50.0)
            .fixed()
            .describe("The maximum number of entitlements that you can grant on a flow."),
        published_row("mediaconnect", "L-CB77E87E", "Outputs", 50.0)
            .fixed()
            .describe("The maximum number of outputs that a flow can have."),
        // medialive — the channel plane and the two template planes whose sentences the
        // recorded listing states, beside the template, input and cluster planes it names.
        published_row("medialive", "L-D1AFAF75", "Channels", 5.0).describe(
            "The maximum number of channels that you can create in the current region.",
        ),
        published_row("medialive", "L-9E4BC4C0", "CloudWatch Alarm Templates", 200.0).describe(
            "The maximum number of cloudwatch alarm templates that you can create in the \
             current region.",
        ),
        published_row(
            "medialive",
            "L-019F695A",
            "EventBridge Rule Template Groups",
            20.0,
        )
        .describe(
            "The maximum number of eventbridge rule template groups that you can create in the \
             current region.",
        ),
        published_row("medialive", "L-A825B11C", "EventBridge Rule Templates", 200.0),
        published_row("medialive", "L-BDF24E14", "Device Inputs", 100.0).describe(
            "The maximum number of device inputs (an input from a device) that you can create in \
             the current region.",
        ),
        published_row("medialive", "L-FBCE2FC3", "MediaConnect Inputs", 100.0).describe(
            "The maximum number of MediaConnect inputs that you can create in the current region.",
        ),
        published_row("medialive", "L-4D7207DE", "Pull Inputs", 100.0),
        published_row("medialive", "L-7BC53EAF", "Clusters", 100.0).describe(
            "The maximum number of AWS MediaLive Anywhere clusters that you can create in the \
             current region.",
        ),
        published_row("medialive", "L-DDE858F0", "UHD Channels", 1.0),
        // ssm-incidents — two rows of this service's per-API rate class, each published over
        // the one-second window and metered by that operation's own call count, SUMMED under
        // the `API` usage type, beside the incident plane of ONE response plan, a monthly
        // allowance `QuotaPeriod` cannot state and a hard limit.
        published_row("ssm-incidents", "L-32C59404", "TagResource requests per second", 5.0)
            .period(1, "SECOND")
            .metered(call_count(SSM_INCIDENTS_USAGE, "TagResource"))
            .describe(
                "The maximum number of TagResource requests per second that you can send in this \
                 account in the current region.",
            ),
        published_row(
            "ssm-incidents",
            "L-5964C1A6",
            "StartIncident requests per second",
            5.0,
        )
        .period(1, "SECOND")
        .metered(call_count(SSM_INCIDENTS_USAGE, "StartIncident"))
        .describe(
            "The maximum number of StartIncident requests per second that you can send in this \
             account in the current region.",
        ),
        published_row(
            "ssm-incidents",
            "L-8635B488",
            "CreateResponsePlan requests per second",
            5.0,
        )
        .period(1, "SECOND")
        .metered(call_count(SSM_INCIDENTS_USAGE, "CreateResponsePlan"))
        .describe(
            "The maximum number of CreateResponsePlan requests per second that you can send in \
             this account in the current region.",
        ),
        published_row(
            "ssm-incidents",
            "L-65614EA3",
            "Incidents per response plan per month",
            200.0,
        )
        .fixed()
        .describe("The maximum number of incidents per response plan per month."),
        published_row(
            "ssm-incidents",
            "L-A2627BB9",
            "Related items per incident",
            50.0,
        )
        .fixed()
        .describe("The maximum number of related items per incident."),
        // wisdom — three rows of this service's own per-API rate class, each a hard limit
        // published over the one-second window its sentence names, beside the version plane of
        // one message template.
        published_row("wisdom", "L-B5D9B610", "Rate of API requests for GetContent", 10.0)
            .fixed()
            .period(1, "SECOND")
            .describe(
                "The maximum number of concurrent GetContent API requests allowed per second. \
                 When you reach this quota, Connect AI agent rejects requests for this \
                 operation for the remainder of the interval.",
            ),
        published_row(
            "wisdom",
            "L-F84C0EB2",
            "Maximum number of versions per message template",
            20.0,
        )
        .fixed()
        .describe("The maximum number of versions per message template."),
        published_row(
            "wisdom",
            "L-869A5CB8",
            "Rate of API requests for DeleteAssistantAssociation",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of concurrent DeleteAssistantAssociation API requests allowed \
             per second. When you reach this quota, Connect AI agent rejects requests for this \
             operation for the remainder of the interval.",
        ),
        published_row(
            "wisdom",
            "L-CBEEAAE4",
            "Rate of API requests for SearchSessions",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of concurrent SearchSessions API requests allowed per second. \
             When you reach this quota, Connect AI agent rejects requests for this operation \
             for the remainder of the interval.",
        ),
        published_row(
            "wisdom",
            "L-64F4F8A4",
            "Rate of API requests for StartImportJob",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of concurrent StartImportJob API requests allowed per second. \
             When you reach this quota, Connect AI agent rejects requests for this operation \
             for the remainder of the interval.",
        ),
        published_row(
            "wisdom",
            "L-FBCC7857",
            "Rate of API requests for ListMessageTemplateVersions",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of concurrent ListMessageTemplateVersions API requests allowed \
             per second. When you reach this quota, Connect AI agent rejects requests for this \
             operation for the remainder of the interval.",
        ),
        published_row(
            "wisdom",
            "L-C9B885FB",
            "Rate of API requests for GetQuickResponse",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe(
            "The maximum number of concurrent GetQuickResponse API requests allowed per second. \
             When you reach this quota, Connect AI agent rejects requests for this operation \
             for the remainder of the interval.",
        ),
    ]
}

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing, through the single default read and through
/// the applied read alike — and it is published under that one code only.
#[tokio::test]
async fn every_published_code_answers_the_quota_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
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
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );

                let served = listed["Description"].as_str().unwrap_or_default();
                match pinned_sentence(row) {
                    Some(sentence) => assert_eq!(
                        served, sentence,
                        "case {case}: expected the text published under this code {sentence:?}, \
                         got {listed}"
                    ),
                    // No source available here states this row's own text, so it carries a
                    // wording of its class and only the modelled bound is asserted of it.
                    None => assert!(
                        (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                        "case {case}: a quota the service describes publishes a sentence within \
                         the modelled bound, got {listed}"
                    ),
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );

                // And the APPLIED read resolves the same quota at the same default, because the
                // value in force for a code with no increase behind it is the published default
                // of THAT code.
                let applied = caller
                    .ok(
                        "GetServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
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
}

/// RULE: every one of these service codes publishes a default-quota set, and every row of it is
/// keyed by a code of AWS's own namespace — a service AWS publishes quotas for that answers an
/// empty `Quotas` list makes its whole catalog undiscoverable.
#[tokio::test]
async fn each_service_code_publishes_its_catalog_under_aws_minted_codes() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !catalog.is_empty(),
            "case {service_code}: a service AWS publishes quotas for publishes rows, got none"
        );
        for (code, quota) in &catalog {
            assert!(
                is_aws_minted_shape(code),
                "case {service_code}/{code}: these catalogs publish AWS's own codes, got {quota}"
            );
            assert!(
                quota["QuotaName"].as_str().is_some_and(|name| !name.is_empty()),
                "case {service_code}/{code}: a published row names its quota, got {quota}"
            );
            assert!(
                quota["Value"].as_f64().is_some(),
                "case {service_code}/{code}: a published row carries its limit, got {quota}"
            );
        }
    }
}

/// RULE over a CLASS rather than a row: a per-API REQUEST-RATE row is published over the
/// one-second window the rate is measured on and, where the service meters it, by THAT
/// operation's `AWS/Usage` `CallCount` — added up over the window, under the `API` usage type
/// and against the operation's own name — so no rate row can quietly carry a neighbouring
/// operation's series or a counted plane's `ResourceCount`.
#[tokio::test]
async fn the_per_api_rate_class_meters_its_own_operation() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    // `(ServiceCode, QuotaCode, the operation the rate throttles)`.
    let rates: &[(&str, &str, &str)] = &[
        ("ssm-incidents", "L-32C59404", "TagResource"),
        ("ssm-incidents", "L-5964C1A6", "StartIncident"),
        ("ssm-incidents", "L-8635B488", "CreateResponsePlan"),
    ];
    for (service_code, quota_code, api) in rates {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let case = format!("{service_code}/{quota_code}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this rate"));
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Period"].clone(),
                quota["UsageMetric"]["MetricName"].clone(),
                quota["UsageMetric"]["MetricStatisticRecommendation"].clone(),
                quota["UsageMetric"]["MetricDimensions"]["Resource"].clone(),
                quota["UsageMetric"]["MetricDimensions"]["Type"].clone(),
            ),
            (
                json!(format!("{api} requests per second")),
                json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                json!("CallCount"),
                json!("Sum"),
                json!(api),
                json!("API"),
            ),
            "case {case}: expected the rate class of this operation, got {quota}"
        );
    }
}

/// The pinned table spans what the rule generalises over rather than one recorded row.
#[test]
fn the_pinned_table_spans_the_class() {
    let pinned = rows();

    let services: std::collections::BTreeSet<&str> =
        pinned.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    assert!(
        pinned.iter().any(|row| row.adjustable) && pinned.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );

    let units: std::collections::BTreeSet<&str> = pinned.iter().map(|row| row.unit).collect();
    assert!(
        units.contains("Seconds")
            && units.contains("Gigabytes")
            && units.contains("Megabytes")
            && units.contains("None"),
        "expected measured rows beside the unitless counts, got {units:?}"
    );

    let windows: std::collections::BTreeSet<Option<(i64, &str)>> =
        pinned.iter().map(|row| row.period).collect();
    assert!(
        windows.len() == 3 && windows.contains(&None),
        "expected rows published over a window beside rows published over none, got {windows:?}"
    );

    let metered = pinned.iter().filter(|row| row.metric.is_some()).count();
    assert!(
        metered >= 5 && metered < pinned.len(),
        "expected metered rows beside rows metered by nothing, got {metered} of {}",
        pinned.len()
    );

    let limits: std::collections::BTreeSet<u64> = pinned.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 7 && limits.contains(&1) && limits.contains(&1000),
        "expected the table to span the limits these catalogs publish, got {limits:?}"
    );

    let cited = pinned
        .iter()
        .filter(|row| pinned_sentence(row).is_some())
        .count();
    assert!(
        cited >= 20 && cited < pinned.len(),
        "expected rows whose own sentence is sourced beside rows worded from their class, got \
         {cited} of {}",
        pinned.len()
    );
}
