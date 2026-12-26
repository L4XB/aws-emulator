// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `acm`, `agent-registry`, `aidevops`, `textract`,
//! `trustedadvisor`, `verifiedpermissions` and `voiceid` that AWS publishes and this
//! catalog had either dropped or re-worded, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports ONE row per quota
//! AWS publishes for that code, and the row served under a `QuotaCode` carries the
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and
//! `Description` published UNDER THAT CODE — the published sentence as AWS words it, not a
//! shortened restatement of it, and the `Service` dimension as `AWS/Usage` publishes the
//! series, because that dimension value is what a usage query selects on. A quota AWS
//! publishes is therefore resolvable by its code, through the listing and through the
//! single read alike.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! seven service codes; the countable `None` unit beside `Count` and `Count/Second`; values
//! from 1 to 100,000; adjustable rows beside fixed ones; rows published over a one-second
//! window beside rows published over none; metered rows beside unmetered ones; and rows
//! whose own published sentence is stated beside rows carrying a wording of their class,
//! which pin only the modelled bound on that text.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for that service code,
//! and the recorded `ListAWSDefaultServiceQuotas` response of the code for which
//! `QuotaCode` publishes which quota and for the name, value, unit, adjustability, window,
//! metric and text it states — which is where `src/state/quota_rows/<service>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `Description` length asserted below.
//!
//! The harness (`client`, `emulator`, `default_quotas`) is the one `quota_workflow.rs`
//! owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, default_quotas as defaults, emulator, Client, ACM_USAGE_SERVICE,
    AGENT_REGISTRY_USAGE_SERVICE, TEXTRACT_USAGE_SERVICE, TRUSTED_ADVISOR_USAGE_SERVICE,
};

/// The modelled maximum length of `ServiceQuota$Description` (`@length 0..350`).
const DESCRIPTION_MAX_LENGTH: usize = 350;

/// One published default-quota row, with the members AWS publishes for it.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The published sentence, where a source available here states its text; `None` pins
    /// nothing but the modelled bound, because a sentence the catalog words from its class
    /// is not a published fact.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit)` of a quota published over a window.
    period: Option<(i32, &'static str)>,
    /// `(Service, Resource)` of the `AWS/Usage` `CallCount` series the quota's usage is
    /// published in, for a metered quota.
    call_count: Option<(&'static str, &'static str)>,
}

/// A row with the shape most of these rows have: countable, adjustable, over no window and
/// metered by nothing, so only the rows that differ say so.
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
        call_count: None,
    }
}

/// The one-second window a per-operation rate is published over.
const PER_SECOND: Option<(i32, &str)> = Some((1, "SECOND"));

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<Row> {
    vec![
        // acm — the ACME endpoint's external-account-binding CREATE, the write whose every
        // published member the evidence states.
        Row {
            description: Some(
                "The maximum number of CreateAcmeExternalAccountBinding API requests per \
                 second.",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "CreateAcmeExternalAccountBinding")),
            ..row(
                "acm",
                "L-E8DE0414",
                "Rate of CreateAcmeExternalAccountBinding API requests",
                20.0,
            )
        },
        // The ORDER READ the same endpoint serves for a public CA, the row of that
        // sub-class whose every published member the evidence states.
        Row {
            description: Some(
                "The maximum number of GetOrder requests per second to an ACME endpoint \
                 (Public CA).",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "GetOrder")),
            ..row(
                "acm",
                "L-E5BD64C4",
                "Rate of GetOrder requests (Public CA)",
                25.0,
            )
        },
        // The DOMAIN-VALIDATION delete, published at the figure the evidence states for its
        // own code rather than at the one the endpoint's other writes carry.
        Row {
            description: Some(
                "The maximum number of DeleteAcmeDomainValidation API requests per second.",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "DeleteAcmeDomainValidation")),
            ..row(
                "acm",
                "L-A1BB525F",
                "Rate of DeleteAcmeDomainValidation API requests",
                5.0,
            )
        },
        // The NEW-ORDER request the same endpoint serves for a public CA: the second name
        // form of that class, whose sentence names the CA kind capitalised.
        Row {
            description: Some(
                "The maximum number of NewOrder requests per second to an ACME endpoint \
                 (Public CA).",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "NewOrder")),
            ..row(
                "acm",
                "L-201D91CA",
                "Rate of NewOrder requests (Public CA)",
                20.0,
            )
        },
        // The DOMAIN-VALIDATION read, published at the rate that endpoint's reads carry.
        Row {
            description: Some(
                "The maximum number of DescribeAcmeDomainValidation API requests per second.",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "DescribeAcmeDomainValidation")),
            ..row(
                "acm",
                "L-A7EF109F",
                "Rate of DescribeAcmeDomainValidation API requests",
                30.0,
            )
        },
        // The TIMESTAMP throttle: the row of this catalog whose published sentence words
        // the per-second, per-account plane and closes with no full stop at all.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of CreateTimeStamp requests you can make per second per \
                 account, in the current region",
            ),
            period: PER_SECOND,
            call_count: Some((ACM_USAGE_SERVICE, "CreateTimeStamp")),
            ..row(
                "acm",
                "L-274E3CDD",
                "Throttle rate limit for CreateTimeStamp",
                1000.0,
            )
        },
        // agent-registry — the workload UNQUARANTINE and QUARANTINE rates, counted in
        // `Count/Second` at the one-per-second figure the evidence states for each.
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of UnquarantineRegisteredWorkload API requests per second \
                 per account per Region",
            ),
            period: PER_SECOND,
            call_count: Some((
                AGENT_REGISTRY_USAGE_SERVICE,
                "UnquarantineRegisteredWorkload",
            )),
            ..row(
                "agent-registry",
                "L-BDB6B2DC",
                "UnquarantineRegisteredWorkload requests per second",
                1.0,
            )
        },
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of QuarantineRegisteredWorkload API requests per second \
                 per account per Region",
            ),
            period: PER_SECOND,
            call_count: Some((AGENT_REGISTRY_USAGE_SERVICE, "QuarantineRegisteredWorkload")),
            ..row(
                "agent-registry",
                "L-C39ACAB3",
                "QuarantineRegisteredWorkload requests per second",
                1.0,
            )
        },
        // The RECORD update, published as a hard limit at a rate of its own.
        Row {
            unit: "Count/Second",
            adjustable: false,
            description: Some(
                "The maximum number of UpdateRegistryRecord API requests per second per \
                 account per Region",
            ),
            period: PER_SECOND,
            call_count: Some((AGENT_REGISTRY_USAGE_SERVICE, "UpdateRegistryRecord")),
            ..row(
                "agent-registry",
                "L-98282C16",
                "UpdateRegistryRecord requests per second",
                5.0,
            )
        },
        // The KEYWORD-search share of the registry's MCP invocation rate, whose published
        // sentence names the tool the counted searches are run with rather than reading the
        // class's wording off the row's own name.
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of InvokeRegistryMcp requests per second per account per \
                 Region that run a KEYWORD search with the \
                 search_discoverable_registry_records_paginated tool",
            ),
            period: PER_SECOND,
            call_count: Some((
                AGENT_REGISTRY_USAGE_SERVICE,
                "InvokeRegistryMcp KEYWORD search",
            )),
            ..row(
                "agent-registry",
                "L-7AB80D39",
                "InvokeRegistryMcp KEYWORD search requests per second",
                50.0,
            )
        },
        // The TAG-writing and REGISTRY-update rates, the two rows the registry publishes as
        // hard limits at the rate of its record operations.
        Row {
            unit: "Count/Second",
            adjustable: false,
            description: Some(
                "The maximum number of TagResource API requests per second per account per \
                 Region",
            ),
            period: PER_SECOND,
            call_count: Some((AGENT_REGISTRY_USAGE_SERVICE, "TagResource")),
            ..row(
                "agent-registry",
                "L-51701B73",
                "TagResource requests per second",
                10.0,
            )
        },
        Row {
            unit: "Count/Second",
            adjustable: false,
            description: Some(
                "The maximum number of UpdateRegistry API requests per second per account \
                 per Region",
            ),
            period: PER_SECOND,
            call_count: Some((AGENT_REGISTRY_USAGE_SERVICE, "UpdateRegistry")),
            ..row(
                "agent-registry",
                "L-FA4ADD41",
                "UpdateRegistry requests per second",
                5.0,
            )
        },
        // The KEYWORD share of the discoverable-record search rate, whose published sentence
        // states the search type the counted requests carry.
        Row {
            unit: "Count/Second",
            description: Some(
                "The maximum number of SearchDiscoverableRegistryRecords API requests with \
                 searchType KEYWORD per second per account per Region",
            ),
            period: PER_SECOND,
            call_count: Some((
                AGENT_REGISTRY_USAGE_SERVICE,
                "SearchDiscoverableRegistryRecords KEYWORD",
            )),
            ..row(
                "agent-registry",
                "L-181BC0B0",
                "SearchDiscoverableRegistryRecords KEYWORD requests per second",
                50.0,
            )
        },
        // aidevops — the two ORGANIZATION planes of an agent space, counted in this
        // service's own `Count` unit, the second with the whole counting rule its sentence
        // states.
        Row {
            unit: "Count",
            description: Some(
                "The maximum number of active AWS Organizations (sourceAwsOrg) service \
                 associations in a single agent space.",
            ),
            ..row(
                "aidevops",
                "L-0178C38B",
                "aws-orgs-associations-per-agent-space",
                20.0,
            )
        },
        Row {
            unit: "Count",
            description: Some(
                "The maximum number of secondary AWS accounts covered by the active AWS \
                 Organizations (sourceAwsOrg) service associations of a single agent space. \
                 Each association counts its member accounts separately, so an account \
                 covered by two associations counts twice. The quota is registered as \
                 adjustable, but increase requests are not yet supported.",
            ),
            ..row(
                "aidevops",
                "L-10E2D25F",
                "aws-orgs-secondary-accounts-per-agent-space",
                3000.0,
            )
        },
        // The code-change risk analyses one agent space may run at once, whose sentence
        // names the TASKS the space runs.
        Row {
            unit: "Count",
            description: Some("Concurrent code change risk analysis tasks per agent space"),
            ..row(
                "aidevops",
                "L-4C5B12AA",
                "concurrent-code-change-risk-analyses-per-agent-space",
                10.0,
            )
        },
        // textract — the two ASYNCHRONOUS APIs whose sentence and usage metric the evidence
        // states, the first with the second sentence it alone publishes.
        Row {
            description: Some(
                "The maximum number of transactions per second for the \
                 StartDocumentTextDetection asynchronous API that you can perform in this \
                 account in the current region. You can use Textract Service quota \
                 calculator (https://console.aws.amazon.com/textract/home#/quotaCalculator) \
                 to estimate the required value of this limit.",
            ),
            period: PER_SECOND,
            call_count: Some((TEXTRACT_USAGE_SERVICE, "StartDocumentTextDetection")),
            ..row(
                "textract",
                "L-AE9E2453",
                "StartDocumentTextDetection throttle limit in transactions per second",
                50.0,
            )
        },
        Row {
            description: Some(
                "The maximum number of transactions per second for the GetLendingAnalysis \
                 asynchronous API that you can perform in this account in the current \
                 region.",
            ),
            period: PER_SECOND,
            call_count: Some((TEXTRACT_USAGE_SERVICE, "GetLendingAnalysis")),
            ..row(
                "textract",
                "L-78993479",
                "GetLendingAnalysis throttle limit in transactions per second",
                25.0,
            )
        },
        // The ADAPTER-VERSION create, the one Textract row published as a hard limit and
        // the smallest limit of this table, whose published sentence names the operation
        // with no article before it.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of transactions per second for CreateAdapterVersion API \
                 that you can perform in this account in the current region.",
            ),
            period: PER_SECOND,
            call_count: Some((TEXTRACT_USAGE_SERVICE, "CreateAdapterVersion")),
            ..row(
                "textract",
                "L-F94EF855",
                "CreateAdapterVersion throttle limit in transactions per second",
                1.0,
            )
        },
        // The asynchronous DOCUMENT-ANALYSIS start, the second row of the async class — one
        // of the rows AWS publishes the quota-calculator sentence after the class's own.
        Row {
            description: Some(
                "The maximum number of transactions per second for the StartDocumentAnalysis \
                 asynchronous API that you can perform in this account in the current \
                 region. You can use Textract Service quota calculator \
                 (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate \
                 the required value of this limit.",
            ),
            period: PER_SECOND,
            call_count: Some((TEXTRACT_USAGE_SERVICE, "StartDocumentAnalysis")),
            ..row(
                "textract",
                "L-5E3A5D59",
                "StartDocumentAnalysis throttle limit in transactions per second",
                25.0,
            )
        },
        // trustedadvisor — the organization-recommendation plane: three hard rate limits,
        // each metered under the dimension value `AWS/Usage` publishes this service's call
        // counts with, beside the recommendation-resource EXCLUSION update of the same
        // class.
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of BatchUpdateRecommendationResourceExclusion API \
                 requests per second that you can perform in this account in the current \
                 Region.",
            ),
            period: PER_SECOND,
            call_count: Some((
                TRUSTED_ADVISOR_USAGE_SERVICE,
                "BatchUpdateRecommendationResourceExclusion",
            )),
            ..row(
                "trustedadvisor",
                "L-D3882A59",
                "Rate of BatchUpdateRecommendationResourceExclusion API requests",
                5.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of ListOrganizationRecommendations API requests per \
                 second that you can perform in this account in the current Region.",
            ),
            period: PER_SECOND,
            call_count: Some((
                TRUSTED_ADVISOR_USAGE_SERVICE,
                "ListOrganizationRecommendations",
            )),
            ..row(
                "trustedadvisor",
                "L-49DFB93E",
                "Rate of ListOrganizationRecommendations API requests",
                10.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of ListOrganizationRecommendationResources API requests \
                 per second that you can perform in this account in the current Region.",
            ),
            period: PER_SECOND,
            call_count: Some((
                TRUSTED_ADVISOR_USAGE_SERVICE,
                "ListOrganizationRecommendationResources",
            )),
            ..row(
                "trustedadvisor",
                "L-851C195A",
                "Rate of ListOrganizationRecommendationResources API requests",
                10.0,
            )
        },
        Row {
            adjustable: false,
            description: Some(
                "The maximum number of UpdateOrganizationRecommendationLifecycle API \
                 requests per second that you can perform in this account in the current \
                 Region.",
            ),
            period: PER_SECOND,
            call_count: Some((
                TRUSTED_ADVISOR_USAGE_SERVICE,
                "UpdateOrganizationRecommendationLifecycle",
            )),
            ..row(
                "trustedadvisor",
                "L-F3925B4D",
                "Rate of UpdateOrganizationRecommendationLifecycle API requests",
                2.0,
            )
        },
        // verifiedpermissions — the identity-source delete, whose own NAME states the Region
        // beside the policy store while its published SENTENCE names the policy store alone.
        Row {
            description: Some(
                "The maximum number of DeleteIdentitySource requests per second per policy \
                 store.",
            ),
            ..row(
                "verifiedpermissions",
                "L-38A7DE67",
                "DeleteIdentitySource requests per second per Region per policy store",
                1.0,
            )
        },
        // The POLICY-STORE create, the one row of this catalog counted for the ACCOUNT and
        // published as a hard limit: its published sentence names no plane at all.
        Row {
            adjustable: false,
            description: Some("The maximum number of CreatePolicyStore requests per second."),
            ..row(
                "verifiedpermissions",
                "L-3F1C6115",
                "CreatePolicyStore requests per second per Region per account",
                1.0,
            )
        },
        // The POLICY-TEMPLATE create and update, the two rows of that plane whose own rate
        // the evidence states.
        row(
            "verifiedpermissions",
            "L-8D5CB09F",
            "CreatePolicyTemplate requests per second per Region per policy store",
            10.0,
        ),
        row(
            "verifiedpermissions",
            "L-DC54B663",
            "UpdatePolicyTemplate requests per second per Region per policy store",
            10.0,
        ),
        // The policy-store ALIAS read, published for the same plane as the rest of this
        // catalog's policy-store rows.
        row(
            "verifiedpermissions",
            "L-B45950D5",
            "GetPolicyStoreAlias requests per second per Region per policy store",
            10.0,
        ),
        // The AUTHORIZATION decision, the largest rate this service publishes.
        Row {
            description: Some(
                "The maximum number of IsAuthorized requests per second per policy store.",
            ),
            ..row(
                "verifiedpermissions",
                "L-771544C7",
                "IsAuthorized requests per second per Region per policy store",
                200.0,
            )
        },
        // voiceid — the three per-DOMAIN planes whose own sentence the evidence states,
        // each wording what a caller may do with what the plane counts.
        Row {
            description: Some(
                "The maximum number of domains you can create in this account per region.",
            ),
            ..row("voiceid", "L-CF9F1A9B", "Domains per region", 3.0)
        },
        Row {
            description: Some("The maximum number of fraudsters you can have per watchlist."),
            ..row("voiceid", "L-6DD2993B", "Fraudsters per watchlist", 500.0)
        },
        Row {
            description: Some("The maximum number of watchlists you can have per domain."),
            ..row("voiceid", "L-3790424B", "Watchlists per domain", 3.0)
        },
        Row {
            description: Some(
                "The maximum number of active speaker enrollment jobs you can have per \
                 domain.",
            ),
            ..row(
                "voiceid",
                "L-55441DAB",
                "Active speaker enrollment jobs per domain",
                1.0,
            )
        },
        Row {
            description: Some("The maximum number of speakers you can enroll per domain."),
            ..row("voiceid", "L-65FE7850", "Speakers per domain", 100_000.0)
        },
        // The fraudster-registration jobs a domain may run at once, and the requests one
        // batch job of each kind may carry — the per-JOB plane of this catalog.
        row(
            "voiceid",
            "L-38B73369",
            "Active fraudster registration jobs per domain",
            1.0,
        ),
        row(
            "voiceid",
            "L-429DC46D",
            "Fraudster registration requests per fraudster registration job",
            500.0,
        ),
        row(
            "voiceid",
            "L-9EB99B73",
            "Speaker enrollment requests per speaker enrollment job",
            10_000.0,
        ),
    ]
}

/// The service codes these rows belong to, each listed once.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, Vec<Value>> {
    let mut catalogs = BTreeMap::new();
    for row in rows() {
        if !catalogs.contains_key(row.service_code) {
            let listed = defaults(caller, row.service_code).await;
            assert!(
                !listed.is_empty(),
                "case {}: the service publishes a default-quota catalog, got none",
                row.service_code
            );
            catalogs.insert(row.service_code, listed);
        }
    }
    catalogs
}

/// The table spans the classes the rule generalises over, so a row cannot be dropped from
/// it without the suite saying so.
#[test]
fn the_table_spans_the_published_row_classes() {
    let table = rows();
    let services: Vec<&str> = {
        let mut seen: Vec<&str> = table.iter().map(|row| row.service_code).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    let units: Vec<&str> = {
        let mut seen: Vec<&str> = table.iter().map(|row| row.unit).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };

    assert!(
        services.len() >= 7
            && units.len() >= 3
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| row.description.is_some())
            && table.iter().any(|row| row.description.is_none())
            && table.iter().any(|row| row.period == PER_SECOND)
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.call_count.is_some())
            && table.iter().any(|row| row.call_count.is_none())
            && table.iter().any(|row| row.value >= 100_000.0)
            && table.iter().any(|row| row.value <= 1.0),
        "case table: expected the table to span the row classes, got {} services and {} units \
         over {} rows",
        services.len(),
        units.len(),
        table.len()
    );
}

/// RULE: the row served under a code carries the facts AWS publishes under THAT code — the
/// published sentence and the usage series included — identically through the single read
/// and through the listing.
#[tokio::test]
async fn a_published_code_is_served_with_its_own_facts() {
    let engine = emulator();
    let region = "us-west-2";
    let caller = client(&engine, region);
    let catalogs = catalogs(&caller).await;

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let quota = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();

        assert_eq!(
            (
                quota["ServiceCode"].as_str(),
                quota["QuotaCode"].as_str(),
                quota["QuotaName"].as_str(),
                quota["Value"].as_f64(),
                quota["Unit"].as_str(),
                quota["Adjustable"].as_bool(),
                quota["GlobalQuota"].as_bool(),
            ),
            (
                Some(row.service_code),
                Some(row.quota_code),
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
            ),
            "case {case}: expected the facts published under this code, got {quota}"
        );
        match row.description {
            Some(description) => assert_eq!(
                quota["Description"],
                json!(description),
                "case {case}: a description is the quota's own published text, expected \
                 {description:?}, got {quota}"
            ),
            None => {
                // No source available here states this row's own sentence, so it carries a
                // wording of its own class: only the modelled bound is asserted about it.
                let served = quota["Description"].as_str().unwrap_or_default();
                assert!(
                    (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                    "case {case}: a quota the service describes publishes a sentence within \
                     the modelled bound, got {quota}"
                );
            }
        }
        match row.period {
            Some((value, unit)) => assert_eq!(
                quota["Period"],
                json!({"PeriodValue": value, "PeriodUnit": unit}),
                "case {case}: expected the window AWS publishes the quota over, got {quota}"
            ),
            None => assert!(
                quota.get("Period").is_none_or(Value::is_null),
                "case {case}: a quota AWS publishes no window for reports none, got {quota}"
            ),
        }
        match row.call_count {
            Some((usage_service, resource)) => assert_eq!(
                (
                    quota["UsageMetric"]["MetricNamespace"].as_str(),
                    quota["UsageMetric"]["MetricName"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Service"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Resource"].as_str(),
                    quota["UsageMetric"]["MetricDimensions"]["Type"].as_str(),
                    quota["UsageMetric"]["MetricStatisticRecommendation"].as_str(),
                ),
                (
                    Some("AWS/Usage"),
                    Some("CallCount"),
                    Some(usage_service),
                    Some(resource),
                    Some("API"),
                    Some("Sum"),
                ),
                "case {case}: expected the series the quota's usage is published in, got {quota}"
            ),
            None => assert!(
                quota.get("UsageMetric").is_none_or(Value::is_null),
                "case {case}: a quota CloudWatch publishes no usage for reports no metric, got \
                 {quota}"
            ),
        }

        // The listing carries exactly the record the single read returned.
        let listed = &catalogs[row.service_code];
        assert!(
            listed.contains(&quota),
            "case {case}: the listing must carry the record the single read returned, got \
             {listed:?}"
        );
    }
}
