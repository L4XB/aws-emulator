// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the recorded listings of `acm`, `textract`, `trustedadvisor` and
//! `verifiedpermissions` state, each served under its own `QuotaCode`.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` reports, for a `ServiceCode`, ONE row per quota AWS
//! publishes for that code, and the row served under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description` of
//! the quota published UNDER THAT CODE — so a code AWS publishes resolves, with the same
//! members, through the listing, through `GetAWSDefaultServiceQuota` and through
//! `GetServiceQuota` alike, in the wording and the measurement class of that quota's own class.
//! No Smithy model carries these rows (`ListAWSDefaultServiceQuotas` ->
//! `ServiceQuotaListDefinition` of `ServiceQuota` is the shape only), so the published set is
//! recorded behaviour.
//!
//! The rules asserted here:
//!
//! * every pinned code answers a row carrying, member for member, the quota that service
//!   publishes under it, and that quota is published under that ONE code;
//! * and, over EVERY row of the four catalogs rather than the pinned ones, the measurement block
//!   belongs to the row's own class: a row metered by an API CALL COUNT names one action in its
//!   name, its sentence and its series and is published over the one-second window, a row
//!   metered by a plane's RESOURCE COUNT over the five-minute window those counts are reported
//!   on, and a row that publishes no usage series publishes no window either.
//!
//! The pinned rows span what the rule generalises over rather than one recorded response: four
//! service codes; a counted plane of an ACME endpoint beside a rate an endpoint serves for a
//! certificate authority; the three sentence forms the document-analysis service words its
//! throttle rows in (asynchronous, synchronous, and the bare `API` form of its adapter plane),
//! two of them with the guidance sentence AWS appends and one without; hard rate limits beside
//! adjustable ones; limits from 1 to 1,500; windows of one second, of five minutes and of none;
//! and call-count series beside resource-count series beside rows with none.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each
//! service code — the same evidence `src/state/quota_rows/acm.rs`, `.../textract.rs`,
//! `.../trustedadvisor.rs` and `.../verifiedpermissions.rs` name beside each row they build.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members, the
//! `Description` bound and the `Value` range asserted below.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`,
//! `served_facts`) is the one `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, ACM_USAGE_SERVICE,
    DESCRIPTION_MAX_LENGTH, TEXTRACT_USAGE_SERVICE, TRUSTED_ADVISOR_USAGE_SERVICE,
};

/// The modelled maximum of `ServiceQuota$Value` (`@range 0..10000000000`).
const VALUE_MAX: f64 = 10_000_000_000.0;

/// The `ServiceCode`s this suite is about.
const SERVICE_CODES: &[&str] = &["acm", "textract", "trustedadvisor", "verifiedpermissions"];

/// The rows pinned member for member: one per member class a published row can get wrong.
fn rows() -> Vec<PublishedRow> {
    vec![
        // acm — the DOMAIN VALIDATIONS of one ACME endpoint: a counted plane, so it is metered
        // by that plane's resource count over the five-minute window those counts are published
        // on rather than by an operation's call count, and its sentence names the plane alone.
        // The `Resource` dimension is the series this catalog publishes the plane's count
        // under: the recorded listing states the metric's namespace, name, statistic, class and
        // usage type, which is what this row is pinned for, while the series name itself is the
        // catalog's own and is replaced the moment it can be sourced.
        published_row(
            "acm",
            "L-69D109B1",
            "ACME domain validations per ACME endpoint",
            1500.0,
        )
        .describe("The maximum number of ACME domain validations per ACME endpoint.")
        .period(5, "MINUTE")
        .metered(resource_count(ACM_USAGE_SERVICE, "AcmeDomainValidation")),
        // The NONCE request an ACME endpoint serves for a public CA: a rate, so the one-second
        // window and that operation's call count, with the certificate authority named in the
        // row's own name and in its sentence.
        published_row(
            "acm",
            "L-24E5E876",
            "Rate of NewNonce requests (Public CA)",
            25.0,
        )
        .describe(
            "The maximum number of NewNonce requests per second to an ACME endpoint (Public CA).",
        )
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "NewNonce")),
        // textract — the ADAPTER update, a hard limit of the plane this service words with the
        // bare `API` sentence and publishes no guidance sentence after.
        published_row(
            "textract",
            "L-7FCF1C0F",
            "UpdateAdapter throttle limit in transactions per second",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of transactions per second for UpdateAdapter API that you can \
             perform in this account in the current region.",
        )
        .period(1, "SECOND")
        .metered(call_count(TEXTRACT_USAGE_SERVICE, "UpdateAdapter")),
        // The EXPENSE analysis: one of this service's SYNCHRONOUS APIs, published at a limit of
        // its own and with the quota-calculator sentence after the class's.
        published_row(
            "textract",
            "L-80A81B07",
            "AnalyzeExpense throttle limit in transactions per second",
            5.0,
        )
        .describe(
            "The maximum number of transactions per second for the AnalyzeExpense synchronous \
             API that you can perform in this account in the current region. You can use \
             Textract Service quota calculator \
             (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
             required value of this limit.",
        )
        .period(1, "SECOND")
        .metered(call_count(TEXTRACT_USAGE_SERVICE, "AnalyzeExpense")),
        // The asynchronous DOCUMENT-ANALYSIS start: the ASYNCHRONOUS wording of the same
        // sentence, with the same guidance after it.
        published_row(
            "textract",
            "L-5E3A5D59",
            "StartDocumentAnalysis throttle limit in transactions per second",
            25.0,
        )
        .describe(
            "The maximum number of transactions per second for the StartDocumentAnalysis \
             asynchronous API that you can perform in this account in the current region. You \
             can use Textract Service quota calculator \
             (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
             required value of this limit.",
        )
        .period(1, "SECOND")
        .metered(call_count(TEXTRACT_USAGE_SERVICE, "StartDocumentAnalysis")),
        // The LENDING-ANALYSIS read: the same asynchronous wording WITHOUT that guidance, which
        // the recorded listing states for this code and not for that one.
        published_row(
            "textract",
            "L-78993479",
            "GetLendingAnalysis throttle limit in transactions per second",
            25.0,
        )
        .describe(
            "The maximum number of transactions per second for the GetLendingAnalysis \
             asynchronous API that you can perform in this account in the current region.",
        )
        .period(1, "SECOND")
        .metered(call_count(TEXTRACT_USAGE_SERVICE, "GetLendingAnalysis")),
        // trustedadvisor — the recommendation-resource listing, the organization-recommendation
        // read and the ACCOUNTS of one organization recommendation: hard rate limits metered
        // under the dimension value `AWS/Usage` publishes this service's call counts with.
        published_row(
            "trustedadvisor",
            "L-1F974317",
            "Rate of ListRecommendationResources API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of ListRecommendationResources API requests per second that you \
             can perform in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            TRUSTED_ADVISOR_USAGE_SERVICE,
            "ListRecommendationResources",
        )),
        published_row(
            "trustedadvisor",
            "L-9421C87F",
            "Rate of GetOrganizationRecommendation API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of GetOrganizationRecommendation API requests per second that \
             you can perform in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            TRUSTED_ADVISOR_USAGE_SERVICE,
            "GetOrganizationRecommendation",
        )),
        published_row(
            "trustedadvisor",
            "L-BB6B7E8A",
            "Rate of ListOrganizationRecommendationAccounts API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of ListOrganizationRecommendationAccounts API requests per \
             second that you can perform in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            TRUSTED_ADVISOR_USAGE_SERVICE,
            "ListOrganizationRecommendationAccounts",
        )),
        // The recommendation LIFECYCLE update, the row of this catalog published at the rate of
        // its own plane rather than at the figure the rest of the service's rows carry.
        published_row(
            "trustedadvisor",
            "L-5E4F09B0",
            "Rate of UpdateRecommendationLifecycle API requests",
            2.0,
        )
        .fixed()
        .describe(
            "The maximum number of UpdateRecommendationLifecycle API requests per second that \
             you can perform in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            TRUSTED_ADVISOR_USAGE_SERVICE,
            "UpdateRecommendationLifecycle",
        )),
        published_row(
            "trustedadvisor",
            "L-220FC39B",
            "Rate of ListRecommendations API requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of ListRecommendations API requests per second that you can \
             perform in this account in the current Region.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            TRUSTED_ADVISOR_USAGE_SERVICE,
            "ListRecommendations",
        )),
        // verifiedpermissions — the single POLICY read: a rate named for the plane it is
        // counted on, published over no window and with no usage series at all, whose sentence
        // names the policy store its name states beside the Region.
        published_row(
            "verifiedpermissions",
            "L-C9736881",
            "GetPolicy requests per second per Region per policy store",
            10.0,
        )
        .describe("The maximum number of GetPolicy requests per second per policy store."),
        // The POLICY TEMPLATES of one policy store: a counted plane of the same service,
        // published with neither window nor series.
        published_row(
            "verifiedpermissions",
            "L-97BDA0CF",
            "Policy templates per policy store",
            40.0,
        )
        .describe("The maximum number of policy templates per policy store."),
    ]
}

/// The `AWS/Usage` display name each of these services publishes its usage under, which is the
/// `Service` dimension of every metered row of its catalog — the authorization service meters
/// no row at all.
fn usage_service(service_code: &str) -> &'static str {
    match service_code {
        "acm" => ACM_USAGE_SERVICE,
        "textract" => TEXTRACT_USAGE_SERVICE,
        "trustedadvisor" => TRUSTED_ADVISOR_USAGE_SERVICE,
        other => panic!("case {other}: this service meters no row of its catalog"),
    }
}

/// RULE: the row published under a code carries every member of the quota the service publishes
/// UNDER THAT CODE, read through the listing and through both single reads — the same facts in
/// every Region, because a published catalog is the service's rather than one Region's view of
/// it, and the quota is published under that one code only.
#[tokio::test]
async fn a_published_code_carries_the_members_of_its_own_quota() {
    let engine = emulator();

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
                    "case {case}: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["Description"],
                    json!(pinned_sentence(row)),
                    "case {case}: expected the text published under this code, got {listed}"
                );
                assert!(
                    pinned_sentence(row)
                        .is_some_and(|text| text.chars().count() <= DESCRIPTION_MAX_LENGTH),
                    "case {case}: a published sentence fits the modelled bound"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: a default quota's ARN names the Region, the service code and \
                     the quota code, got {listed}"
                );

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let pair = json!({"ServiceCode": service_code, "QuotaCode": row.quota_code});
                let single = caller
                    .ok("GetAWSDefaultServiceQuota", pair.clone())
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
                let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
                assert_eq!(
                    (
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Description"].clone(),
                    ),
                    (
                        json!(row.quota_name),
                        json!(row.value),
                        listed["Description"].clone(),
                    ),
                    "case {case}: the applied read resolves the same quota at its default, got \
                     {applied}"
                );
            }
        }
    }
}

/// RULE, over EVERY row of these catalogs rather than the pinned ones: a row's measurement
/// block belongs to its own class — an API call count names the action the row's name and
/// sentence name and is published over the one-second window, a plane's resource count over the
/// five-minute window those counts are reported on, and a row with no series publishes no
/// window — and every row carries each modelled member within its modelled bound.
#[tokio::test]
async fn every_row_carries_the_measurement_block_of_its_own_class() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    let mut call_counts = 0_usize;
    let mut resource_counts = 0_usize;
    let mut unmetered = 0_usize;
    for service_code in SERVICE_CODES {
        for (code, row) in &default_quotas_by_code(&caller, service_code).await {
            let case = format!("{service_code}/{code}");
            let name = row["QuotaName"].as_str().unwrap_or_default();
            let sentence = row["Description"].as_str().unwrap_or_default();
            let value = row["Value"].as_f64().unwrap_or(-1.0);
            assert!(
                !name.is_empty()
                    && (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count())
                    && (0.0..=VALUE_MAX).contains(&value)
                    && row["Unit"] == json!("None")
                    && row["GlobalQuota"] == json!(false),
                "case {case}: a published code answers a fully populated row of its service, got \
                 {row}"
            );

            let Some(metric) = row.get("UsageMetric").filter(|metric| !metric.is_null()) else {
                unmetered += 1;
                assert!(
                    row.get("Period").is_none_or(Value::is_null),
                    "case {case}: a row with no usage series publishes no window, got {row}"
                );
                continue;
            };
            let dimensions = &metric["MetricDimensions"];
            assert_eq!(
                (
                    metric["MetricNamespace"].clone(),
                    dimensions["Service"].clone(),
                    dimensions["Class"].clone(),
                ),
                (
                    json!("AWS/Usage"),
                    json!(usage_service(service_code)),
                    json!("None"),
                ),
                "case {case}: a metered row names this service's own `AWS/Usage` series, got {row}"
            );

            match metric["MetricName"].as_str() {
                Some("CallCount") => {
                    call_counts += 1;
                    let action = dimensions["Resource"].as_str().unwrap_or_default();
                    assert!(
                        !action.is_empty() && name.contains(action) && sentence.contains(action),
                        "case {case}: a call-count row names one action in its name, its sentence \
                         and its series, got {row}"
                    );
                    assert_eq!(
                        (
                            metric["MetricStatisticRecommendation"].clone(),
                            dimensions["Type"].clone(),
                            row["Period"].clone(),
                        ),
                        (
                            json!("Sum"),
                            json!("API"),
                            json!({"PeriodValue": 1, "PeriodUnit": "SECOND"}),
                        ),
                        "case {case}: a call-count row is the calls added up over the one-second \
                         window, got {row}"
                    );
                }
                Some("ResourceCount") => {
                    resource_counts += 1;
                    assert_eq!(
                        (
                            metric["MetricStatisticRecommendation"].clone(),
                            dimensions["Type"].clone(),
                            row["Period"].clone(),
                        ),
                        (
                            json!("Maximum"),
                            json!("Resource"),
                            json!({"PeriodValue": 5, "PeriodUnit": "MINUTE"}),
                        ),
                        "case {case}: a counted plane is the largest count seen over the \
                         five-minute window, got {row}"
                    );
                }
                _ => panic!(
                    "case {case}: a metered row is a call count or a resource count, got {row}"
                ),
            }
        }
    }

    assert!(
        call_counts >= 20 && resource_counts == 2 && unmetered >= 8,
        "expected the rule asserted over all three measurement classes, got {call_counts} \
         call-count rows, {resource_counts} counted planes and {unmetered} rows with no series"
    );
}
