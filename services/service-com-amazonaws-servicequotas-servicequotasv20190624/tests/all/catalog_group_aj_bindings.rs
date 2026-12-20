// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows ten service codes publish under the codes a recorded listing of
//! each names a quota, a member or a sentence for.
//!
//! THE RULE: a default-quota row published under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`, `QuotaContext`
//! and `Description` of the quota the service publishes UNDER THAT CODE — worded as the
//! service words it, never a paraphrase and never a neighbouring quota's — and a code the
//! service publishes answers a row rather than nothing, because the code is the only stable
//! identity a client resolves a limit by.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! ten service codes; all three shapes of the fault (a code that answered NOTHING, a code
//! that answered another quota's name, limit, unit or window, and a code whose sentence was
//! a paraphrase of fixed text); five wordings of the per-operation rate class (`Rate of
//! <api> API requests`, `Rate of <api> requests`, `Throttle rate limit for <api>`, `<api>
//! requests per second`, `Replenishment rate of <api> API calls`) beside counted planes,
//! measured sizes and a per-category rate; `Unit` `None` beside `Count/Second`, `Bytes` and
//! `Kilobits`; rows published over no window, over one second and over five minutes; no
//! usage series beside an `AWS/Usage` `CallCount` and two `ResourceCount` series; adjustable
//! rows beside hard limits; limits from 1 to 1 000 000; a sentence that quotes a sibling
//! row's own `QuotaName`; and rows whose own published sentence no source available here
//! states, which pin nothing about their text beyond the modelled bound.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each service code
//! (what `aws service-quotas list-aws-default-service-quotas --service-code <code>` reports)
//! and the recorded `ListAWSDefaultServiceQuotas` response of that code for which
//! `QuotaCode` publishes which quota and for the name, limit, unit, adjustability, window,
//! series, resource context and text it states — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from. `smithy_query(query="shape",
//! shape="ServiceQuota")` for the modelled members and for the `@length 0..350` bound
//! asserted on every served sentence. A member no source available here states is pinned
//! nowhere.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is
//! the one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Metric, PublishedRow, ACM_USAGE_SERVICE,
    AGENT_REGISTRY_USAGE_SERVICE, DESCRIPTION_MAX_LENGTH,
};

/// The ten catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "acm",
    "acm-pca",
    "aco-automation",
    "agent-registry",
    "apigateway",
    "athena",
    "codecatalyst",
    "cognito-idp",
    "comprehend",
    "directconnect",
];

/// The `AWS/Usage` display name Amazon Athena publishes its usage under.
const ATHENA_USAGE_SERVICE: &str = "Athena";

/// The `AWS/Usage` display name Amazon Cognito User Pools publishes its call counts under.
const COGNITO_USAGE_SERVICE: &str = "Cognito User Pool";

/// The `AWS/Usage` display name AWS Direct Connect publishes its resource counts under.
const DIRECT_CONNECT_USAGE_SERVICE: &str = "Direct Connect";

/// The `AWS/Usage` series Athena publishes its ACTIVE-QUERY count under for one query
/// class: a count SUMMED over the quota's own window rather than the largest seen in it.
const fn active_query_count(class: &'static str) -> Metric {
    Metric {
        metric_name: "ResourceCount",
        statistic: "Sum",
        usage_service: ATHENA_USAGE_SERVICE,
        class,
        resource: "ActiveQueryCount",
        usage_type: "Resource",
    }
}

/// The rows this suite pins, one block per service code.
const ROWS: &[PublishedRow] = &[
    // acm — three ACME-endpoint rates that answered no code at all, each over the one-second
    // window its rate is measured on, metered by its own API's call count and with the
    // sentence this service words its per-API rate class with.
    published_row(
        "acm",
        "L-08DCE28B",
        "Rate of DescribeAcmeEndpoint API requests",
        30.0,
    )
    .describe("The maximum number of DescribeAcmeEndpoint API requests per second.")
    .period(1, "SECOND")
    .metered(call_count(ACM_USAGE_SERVICE, "DescribeAcmeEndpoint")),
    published_row(
        "acm",
        "L-62A479C6",
        "Rate of DeleteAcmeEndpoint API requests",
        20.0,
    )
    .describe("The maximum number of DeleteAcmeEndpoint API requests per second.")
    .period(1, "SECOND")
    .metered(call_count(ACM_USAGE_SERVICE, "DeleteAcmeEndpoint")),
    published_row(
        "acm",
        "L-E9F88106",
        "Rate of ListAcmeExternalAccountBindings API requests",
        30.0,
    )
    .describe("The maximum number of ListAcmeExternalAccountBindings API requests per second.")
    .period(1, "SECOND")
    .metered(call_count(
        ACM_USAGE_SERVICE,
        "ListAcmeExternalAccountBindings",
    )),
    // acm-pca — two rates of this service's own class, worded as requests performed in an
    // account in a Region each second and published as hard limits, beside the
    // private-certificate plane of a CA with complete CRLs enabled, whose sentence is the
    // plane's own opening sentence closed with the clause for that revocation configuration.
    published_row(
        "acm-pca",
        "L-7D3D103D",
        "Rate of GetCertificateAuthorityCsr requests",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of GetCertificateAuthorityCsr requests that can be performed in an \
         account in the current Region each second.",
    )
    .period(1, "SECOND"),
    published_row(
        "acm-pca",
        "L-6C9448CC",
        "Rate of DescribeCertificateAuthorityAuditReport requests",
        20.0,
    )
    .fixed()
    .describe(
        "The maximum number of DescribeCertificateAuthorityAuditReport requests that can be \
         performed in an account in the current Region each second.",
    )
    .period(1, "SECOND"),
    published_row(
        "acm-pca",
        "L-F99AB81B",
        "Number of private certificates for each CA using complete CRLs",
        1_000_000.0,
    )
    .fixed()
    .describe(
        "The maximum number of private certificates that a certificate authority (CA) can issue \
         in an account in the current Region. This quota applies to CAs using complete CRLs.",
    ),
    // aco-automation — four throttle rows that answered no code at all, published as hard
    // limits over the one-second window with no usage series: the account association, the
    // rule creation (the one row of the class published below the class's own rate) and the
    // two tag operations.
    published_row(
        "aco-automation",
        "L-3544C985",
        "Throttle rate limit for AssociateAccounts",
        5.0,
    )
    .fixed()
    .describe(
        "Maximum number of AssociateAccounts requests you can make per second per account in the \
         current region.",
    )
    .period(1, "SECOND"),
    published_row(
        "aco-automation",
        "L-7989C91D",
        "Throttle rate limit for CreateAutomationRule",
        1.0,
    )
    .fixed()
    .describe(
        "Maximum number of CreateAutomationRule requests you can make per second per account in \
         the current region.",
    )
    .period(1, "SECOND"),
    published_row(
        "aco-automation",
        "L-E01808BF",
        "Throttle rate limit for TagResource",
        5.0,
    )
    .fixed()
    .describe(
        "Maximum number of TagResource requests you can make per second per account in the \
         current region.",
    )
    .period(1, "SECOND"),
    published_row(
        "aco-automation",
        "L-EE46E8BA",
        "Throttle rate limit for ListTagsForResource",
        5.0,
    )
    .fixed()
    .describe(
        "Maximum number of ListTagsForResource requests you can make per second per account in \
         the current region.",
    )
    .period(1, "SECOND"),
    // agent-registry — three rate rows that answered no code at all, counted in
    // `Count/Second` and metered by their own API's call count: the one this registry
    // publishes as ADJUSTABLE beside two it publishes as hard limits, at the rate it
    // publishes the registry's own operations at.
    published_row(
        "agent-registry",
        "L-1538F37F",
        "ListDiscoverableRegistryRecords requests per second",
        10.0,
    )
    .unit("Count/Second")
    .describe(
        "The maximum number of ListDiscoverableRegistryRecords API requests per second per \
         account per Region",
    )
    .period(1, "SECOND")
    .metered(call_count(
        AGENT_REGISTRY_USAGE_SERVICE,
        "ListDiscoverableRegistryRecords",
    )),
    published_row(
        "agent-registry",
        "L-46414A87",
        "DeleteRegistry requests per second",
        5.0,
    )
    .fixed()
    .unit("Count/Second")
    .describe("The maximum number of DeleteRegistry API requests per second per account per Region")
    .period(1, "SECOND")
    .metered(call_count(AGENT_REGISTRY_USAGE_SERVICE, "DeleteRegistry")),
    published_row(
        "agent-registry",
        "L-85B05706",
        "CreateRegistryRecord requests per second",
        5.0,
    )
    .fixed()
    .unit("Count/Second")
    .describe(
        "The maximum number of CreateRegistryRecord API requests per second per account per Region",
    )
    .period(1, "SECOND")
    .metered(call_count(
        AGENT_REGISTRY_USAGE_SERVICE,
        "CreateRegistryRecord",
    )),
    // apigateway — five codes that answered ANOTHER quota's name, limit, unit or window: the
    // account's V2 VPC links by the name the listing states, the tags of one stage, the
    // resources or routes of one REST or WebSocket API, and two SIZES published in bytes
    // rather than as counts or rates.
    published_row("apigateway", "L-608BDCD4", "VPC links(V2)", 10.0).describe(
        "The maximum number of V2 VPC links that you can create in this account in the current \
         Region",
    ),
    published_row("apigateway", "L-FB4F0270", "Tags Per Stage", 50.0)
        .fixed()
        .describe("Maximum tags per stage."),
    published_row(
        "apigateway",
        "L-01C8A9E0",
        "Resources/Routes per REST/WebSocket API",
        300.0,
    )
    .describe(
        "The maximum number of resources/routes that you can include in a REST or WebSocket API",
    ),
    published_row(
        "apigateway",
        "L-45CC0E8B",
        "Maximum Documentation Size per ProductRestEndpointPage",
        32_768.0,
    )
    .unit("Bytes")
    .fixed(),
    published_row(
        "apigateway",
        "L-E9EEB922",
        "Maximum Combined Header Size",
        10_240.0,
    )
    .unit("Bytes")
    .fixed()
    .describe("Maximum combined size of all header values"),
    // athena — two codes that answered another API's quota and one whose limit and sentence
    // were another plane's: the `StopQueryExecution` and `GetNamedQuery` replenishment rates,
    // and the active-DML-query plane with the limit and the sentence the listing states for
    // its code.
    published_row(
        "athena",
        "L-EFB619E3",
        "Replenishment rate of StopQueryExecution API calls",
        50.0,
    )
    .describe(
        "Maximum call rate per second for StopQueryExecution API in this account in the current \
         Region. For this API, the service adds tokens to your account at a fixed rate. One \
         token allows you to make one API call. You accumulate tokens for an API up to a \
         maximum of (Replenishment rate quota of the API * Burst multiplier quota of the API)",
    )
    .period(1, "SECOND")
    .metered(call_count(ATHENA_USAGE_SERVICE, "StopQueryExecution")),
    published_row(
        "athena",
        "L-D0D8C912",
        "Replenishment rate of GetNamedQuery API calls",
        5.0,
    )
    .describe(
        "Maximum call rate per second for GetNamedQuery API in this account in the current \
         Region. For this API, the service adds tokens to your account at a fixed rate. One \
         token allows you to make one API call. You accumulate tokens for an API up to a \
         maximum of (Replenishment rate quota of the API * Burst multiplier quota of the API)",
    )
    .period(1, "SECOND")
    .metered(call_count(ATHENA_USAGE_SERVICE, "GetNamedQuery")),
    published_row("athena", "L-FC5F6546", "Active DML queries", 150.0)
        .describe(
            "The number of active DML queries. DML queries include SELECT, CREATE TABLE AS \
             (CTAS), and INSERT INTO queries. The specific quotas vary by AWS Region.",
        )
        .period(1, "SECOND")
        .metered(active_query_count("DML")),
    // codecatalyst — four codes that answered no row at all and one that answered a row with
    // no sentence: a counted plane with its own sentence, a MEASURED plane in kilobits, two
    // space planes this service publishes as adjustable (one of them a six-figure count), and
    // the project-member plane whose sentence the listing states.
    published_row("codecatalyst", "L-A3E5B517", "Quality reports per action", 50.0)
        .fixed()
        .describe("The maximum number of software quality reports per action"),
    published_row(
        "codecatalyst",
        "L-3A718BEC",
        "Workflow definition file size",
        256.0,
    )
    .unit("Kilobits")
    .fixed(),
    published_row(
        "codecatalyst",
        "L-401675F7",
        "Total pull requests per space",
        10_000.0,
    ),
    // The recorded listing states this row as ADJUSTABLE, which is what it is pinned as here;
    // the adjustability this suite pinned before was the one this service's counted rows are
    // published with rather than the row's own.
    published_row("codecatalyst", "L-54710612", "Secrets per space", 500_000.0),
    published_row("codecatalyst", "L-13707A17", "Project members", 10_000.0)
        .describe("The maximum number of members that can belong to a project."),
    // cognito-idp — a category RATE that answered no code at all, one of the categories an
    // account may provision a rate limit within, metered by the category's own call count,
    // beside a COUNT of one pool's import jobs, which carries neither the
    // category window nor a call count.
    published_row(
        "cognito-idp",
        "L-55545DC8",
        "Rate of UserResourceRead requests",
        50.0,
    )
    .describe(
        "The maximum combined call rate (requests per second) you can request for all API \
         operations in the UserResourceRead category. Provision your rate limit within this \
         quota from the Amazon Cognito console or APIs. For the list of included operations, \
         see \
         https://docs.aws.amazon.com/cognito/latest/developerguide/limits.html#category_operations.",
    )
    .period(1, "SECOND")
    .metered(call_count(COGNITO_USAGE_SERVICE, "UserResourceRead")),
    published_row(
        "cognito-idp",
        "L-681BB884",
        "User import jobs per user pool",
        1000.0,
    )
    .describe("The maximum number of user import jobs per user pool."),
    // comprehend — the flywheel training-dataset plane, whose sentence closes on the plane
    // itself rather than on a Region clause this service does not emit for it, two throttles
    // that answered no code at all and the inference-unit plane of one endpoint.
    published_row(
        "comprehend",
        "L-7CC66BB8",
        "MaxTrainDatasets per flywheel",
        50.0,
    )
    .describe("The maximum number of training datasets per flywheel"),
    published_row(
        "comprehend",
        "L-91446453",
        "DescribeDocumentClassificationJob throttle limit in transactions per second",
        10.0,
    )
    .fixed()
    .describe(
        "The maximum number of DescribeDocumentClassificationJob requests allowed per account \
         per second, in the current Region",
    ),
    published_row(
        "comprehend",
        "L-F67A0803",
        "DetectTargetedSentiment throttle limit in transactions per second",
        25.0,
    )
    .describe(
        "The maximum number of DetectTargetedSentiment requests allowed per account per second, \
         in the current Region",
    ),
    published_row(
        "comprehend",
        "L-70EC2949",
        "Endpoints max inference units per endpoint",
        50.0,
    ),
    // directconnect — the virtual-interface plane whose sentence names the interface classes
    // it covers, and two planes that answered no code at all, each metered with this
    // service's `AWS/Usage` resource count over the five-minute window those counts are
    // published over.
    published_row(
        "directconnect",
        "L-53A26B6D",
        "Total number of virtual interfaces per dedicated connection",
        54.0,
    )
    .fixed()
    .describe(
        "The maximum number of private, or public and transit virtual interfaces per AWS Direct \
         Connect dedicated connection.",
    ),
    published_row(
        "directconnect",
        "L-9BCB4CD9",
        "Transit gateways per AWS Direct Connect gateway",
        6.0,
    )
    .fixed()
    .period(5, "MINUTE")
    .metered(resource_count(
        DIRECT_CONNECT_USAGE_SERVICE,
        "TransitGatewaysPerDirectConnectGateway",
    )),
    published_row("directconnect", "L-42DEC0EF", "LAGs per Region", 10.0)
        .fixed()
        .period(5, "MINUTE")
        .metered(resource_count(DIRECT_CONNECT_USAGE_SERVICE, "LagsPerRegion")),
];

/// The whole `QuotaContext` the per-resource rows this fix adds publish:
/// `(ServiceCode, QuotaCode, ContextScope, ContextScopeType, AdjustableAtLevel)`.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of `directconnect`, which
/// states the resource scope and the resource type the gateway plane publishes, beside the
/// virtual-interface plane of a dedicated connection it states the same members for.
const RESOURCE_CONTEXTS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "directconnect",
        "L-9BCB4CD9",
        "RESOURCE",
        "AWS::DirectConnect::Gateways",
        "ALL",
    ),
    (
        "directconnect",
        "L-53A26B6D",
        "RESOURCE",
        "AWS::DirectConnect::Connections",
        "ALL",
    ),
];

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing and through the single default read alike
/// — and it is published under that one code only.
#[tokio::test]
async fn every_published_row_of_these_catalogs_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in ROWS.iter().filter(|row| &row.service_code == service_code) {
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
                match pinned_sentence(row) {
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the text published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published text fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
                    // No source available here states this row's own text, so the row either
                    // carries a wording of its own class or none at all — a choice of this
                    // catalog rather than a published fact. Only the modelled bound is
                    // asserted on whatever it carries.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            served.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a sentence this catalog words fits the modelled \
                             bound, got {} characters",
                            served.chars().count()
                        );
                    }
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
            }
        }
    }
}

/// RULE: a quota AWS publishes as a limit OF A RESOURCE reports the resource scope and the
/// resource type on every record of it, including the one that names no resource — the
/// member a client reads to learn the plane the limit is counted on.
#[tokio::test]
async fn a_per_resource_row_publishes_its_whole_quota_context() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for (service_code, quota_code, scope, scope_type, level) in RESOURCE_CONTEXTS {
        let case = format!("{service_code}/{quota_code}");
        let quota = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            quota["QuotaContext"],
            json!({
                "ContextScope": scope,
                "ContextScopeType": scope_type,
                "AdjustableAtLevel": level,
            }),
            "case {case}: a per-resource quota publishes the scope and the resource type its \
             plane is counted on, got {quota}"
        );
    }
}

/// RULE: a code read out of the default catalog is the key the value in force resolves
/// under, and `Adjustable` governs whether an increase may be asked for it at all — the
/// client-visible consequence of the member.
#[tokio::test]
async fn the_applied_read_follows_the_published_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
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
            "case {case}: the applied read resolves the same quota at its published default, \
             got {applied}"
        );

        let increase = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the only refusal under test is the
            // adjustability one.
            "DesiredValue": row.value * 2.0,
        });
        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", increase).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(row.value * 2.0)),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", increase).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// RULE over the whole table rather than one row: it spans what the rule generalises over,
/// so a later edit that narrows it to one service, one class or one shape of member fails
/// here rather than silently reducing the coverage.
#[test]
fn the_pinned_table_spans_the_class_the_rule_covers() {
    let services: std::collections::BTreeSet<&str> =
        ROWS.iter().map(|row| row.service_code).collect();
    let units: std::collections::BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    let windows: std::collections::BTreeSet<Option<(i64, &str)>> =
        ROWS.iter().map(|row| row.period).collect();
    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    let fixed = ROWS.iter().filter(|row| !row.adjustable).count();
    let undescribed = ROWS
        .iter()
        .filter(|row| pinned_sentence(row).is_none())
        .count();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "the table pins a row for every service code this suite reads, got {services:?}"
    );
    assert!(
        units.len() >= 4
            && windows.len() >= 3
            && metered >= 8
            && fixed >= 10
            && fixed < ROWS.len()
            && undescribed >= 4,
        "the table spans the units, windows, series, adjustabilities and unsourced sentences \
         the rule generalises over, got {} units, {} windows, {metered} metered, {fixed} fixed \
         and {undescribed} unsourced of {} rows",
        units.len(),
        windows.len(),
        ROWS.len()
    );
}
