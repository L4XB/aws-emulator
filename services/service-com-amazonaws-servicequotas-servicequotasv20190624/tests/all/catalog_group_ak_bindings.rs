// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `sns`, `timestream`, `vpc`, `vpc-lattice`, `wafv2` and
//! `workspaces` that those catalogs publish under the `QuotaCode`s their recorded listings
//! bind, over the wire.
//!
//! THE RULE: a `QuotaCode` identifies exactly ONE quota, and the row `ListAWSDefaultService
//! Quotas` serves under it carries that quota's own published `QuotaName`, `Value`, `Unit`,
//! `Adjustable`, `Period`, `UsageMetric`, `QuotaContext` and `Description` — never a
//! neighbouring quota's, and never a paraphrase of the sentence AWS publishes. A row's
//! measurement block follows the row's CLASS: an API-rate row is published over a one-second
//! window and metered by that API's `AWS/Usage` `CallCount`, summed, under the `API` usage
//! type, while a counted plane is metered by that plane's `ResourceCount`, at its `Maximum`,
//! under the `Resource` usage type and over the window those counts are published over. A
//! quota counted on a RESOURCE reports the type of THAT resource in
//! `QuotaContext.ContextScopeType`, so quota-scoped tooling attributes the limit to the
//! resource type the quota is counted on.
//!
//! The rows below span what the rule generalises over rather than one recorded response: six
//! service codes; rate rows beside counted planes beside measured quotas; three wordings of
//! the per-API rate class (`<Api> Transactions per Second`, `<Api> request rate`, `Rate of
//! <Api> requests`); limits from 0 to 20480; adjustable rows beside hard limits; rows metered
//! by a call count beside rows metered by a resource count beside rows metered by nothing;
//! rows scoped to an `IPSet` and to a `RuleGroup` beside rows scoped to the account; and a
//! row whose own published sentence no source available here states, which pins nothing about
//! its text beyond the modelled bound.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the six
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric, scope and text it states — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the
//! one `quota_workflow.rs` owns, so this suite keeps no second copy of it. Each row is read
//! back through the listing, through the single default read and through the APPLIED read,
//! because a code a client resolves a limit by is the key all three answer.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The six catalogs this suite reads.
const SERVICE_CODES: &[&str] = &[
    "sns",
    "timestream",
    "vpc",
    "vpc-lattice",
    "wafv2",
    "workspaces",
];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const SNS_USAGE: &str = "SNS";
const TIMESTREAM_USAGE: &str = "Timestream";
const WAF_USAGE: &str = "AWS WAF";
const WORKSPACES_USAGE: &str = "WorkSpaces";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // sns — three rows of this service's per-API rate class, each published over the
        // one-second window and metered by that action's own call count, beside the account's
        // FILTER POLICY plane, a counted plane metered by its own resource count over the
        // window those counts are published over.
        published_row(
            "sns",
            "L-F514C636",
            "SetTopicAttributes Transactions per Second",
            900.0,
        )
        .describe("The maximum number of times the SetTopicAttributes action can be called per second.")
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "SetTopicAttributes")),
        published_row(
            "sns",
            "L-6521CF3A",
            "ListOriginationNumbers Transactions per Second",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of times the ListOriginationNumbers action can be called per \
             second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "ListOriginationNumbers")),
        published_row("sns", "L-039289D5", "ListTopics Transactions per Second", 30.0)
            .fixed()
            .describe("The maximum number of times the ListTopics action can be called per second.")
            .period(1, "SECOND")
            .metered(call_count(SNS_USAGE, "ListTopics")),
        published_row("sns", "L-4126E74A", "Filter Policies per Account", 10_000.0)
            .describe(
                "The maximum number of Amazon SNS filter policies that an AWS account can \
                 assign to Amazon SNS subscriptions (one subscription can have a maximum of \
                 one filter policy).",
            )
            .period(5, "MINUTE")
            .metered(resource_count(
                SNS_USAGE,
                "ApproximateNumberOfFilterPolicies",
            )),
        // timestream — the DIMENSIONS of one table, a counted plane in `Unit` `None` with no
        // window and no series; two rows of this service's own rate class, one of them a
        // figure of its class rather than of its own row; and the unique measures of one
        // table, whose published sentence names the two quotas that bound it.
        published_row("timestream", "L-3F031494", "Dimensions per table", 128.0)
            .fixed()
            .describe("The maximum number of dimensions per table."),
        published_row("timestream", "L-6B1915C6", "UpdateDatabase request rate", 1.0)
            .fixed()
            .describe("Maximum number of UpdateDatabase requests per second.")
            .period(1, "SECOND")
            .metered(call_count(TIMESTREAM_USAGE, "UpdateDatabase")),
        // The figure this row publishes is the one this service's READ-plane rate rows
        // carry, a choice of the catalog rather than a published fact; everything else about
        // the row is the rate class's.
        published_row("timestream", "L-16B72159", "PrepareQuery request rate", 5.0)
            .fixed()
            .describe("Maximum number of PrepareQuery requests per second.")
            .period(1, "SECOND")
            .metered(call_count(TIMESTREAM_USAGE, "PrepareQuery")),
        published_row(
            "timestream",
            "L-71D80F70",
            "Unique measures across multi-measure records per table",
            1024.0,
        )
        .fixed()
        .describe(
            "The unique measures in all the multi-measure records defined in a single table. A \
             single multi-measure record can have 'MaximumMeasureAttributesPerRecord' unique \
             measures, and a table can have 'MaximumMeasureAttributesPerTable' unique measures \
             defined across multi-measure records.",
        ),
        // vpc — the participant accounts one VPC's subnets may be shared with, the account's
        // outstanding peering-connection requests and the characters of one endpoint policy:
        // three planes of one service with three different limits and no window at all, each
        // carrying every clause AWS publishes in its sentence.
        published_row("vpc", "L-2C462E13", "Participant accounts per VPC", 100.0).describe(
            "The maximum number of distinct participant accounts that subnets in a VPC can be \
             shared with. This is a per VPC quota and applies across all the subnets shared in \
             a VPC.",
        ),
        published_row(
            "vpc",
            "L-DC9F7029",
            "Outstanding VPC peering connection requests",
            25.0,
        )
        .describe(
            "The maximum number of outstanding VPC peering connection requests that you've \
             requested.",
        ),
        published_row(
            "vpc",
            "L-3248932A",
            "Characters per VPC endpoint policy",
            20_480.0,
        )
        .fixed()
        .describe(
            "The maximum number of characters in a VPC endpoint policy, including white space.",
        ),
        // vpc-lattice — the target groups of the Region beside four association, creation and
        // containment limits, each worded as AWS words that plane and closed with the clause
        // that is the only signal the quota is raised by support request rather than
        // self-service.
        published_row("vpc-lattice", "L-BB11C6B9", "Target groups per region", 500.0).describe(
            "The maximum number of target groups per region. For additional capacity and limit \
             increases, contact AWS Support.",
        ),
        published_row("vpc-lattice", "L-3DEC3B9F", "Target groups per service", 10.0).describe(
            "The maximum number of target groups that you can associate with a service. For \
             additional capacity and limit increases, contact AWS Support.",
        ),
        published_row("vpc-lattice", "L-D64E952E", "Listeners per service", 2.0).describe(
            "The maximum number of listeners that you can create for a service. For additional \
             capacity and limit increases, contact AWS Support.",
        ),
        published_row("vpc-lattice", "L-D71303F3", "Targets per target group", 1000.0).describe(
            "The maximum number of targets that you can associate with a single target group. \
             For additional capacity and limit increases, contact AWS Support.",
        ),
        published_row(
            "vpc-lattice",
            "L-9BC96FEF",
            "Child Resource Configurations per Group Resource Configuration",
            60.0,
        )
        .describe(
            "The maximum number of child resource configurations in a group resource \
             configuration. For additional capacity and limit increases, contact AWS Support.",
        ),
        // wafv2 — the rule groups one account may create, a per-account plane metered by its
        // own resource count, beside the two rows whose plane is counted on a resource that is
        // NOT a web ACL (an IP set and a rule group).
        published_row(
            "wafv2",
            "L-C5BCD850",
            "Maximum rule groups per account in WAF for regional",
            100.0,
        )
        .describe("The maximum number of rule groups you can create in your account for regional.")
        .period(5, "MINUTE")
        .metered(resource_count(WAF_USAGE, "RuleGroupsPerAccountRegional")),
        published_row(
            "wafv2",
            "L-B24834C1",
            "Maximum number of IP addresses in an IP set in WAF for regional",
            10_000.0,
        )
        .fixed()
        .describe("The maximum number of IP addresses allowed in an IP set for regional."),
        // The capacity units of one rule group: a bare COUNT in `Unit` `None`, at the figure the
        // recorded listing publishes under that code.
        published_row(
            "wafv2",
            "L-91DEFBB6",
            "Maximum number of web ACL capacity units in a rule group in WAF for regional",
            5000.0,
        )
        .fixed()
        .describe(
            "The maximum number of web ACL capacity units allowed in a rule group for regional.",
        ),
        // workspaces — two CAPACITY planes of one hardware family: resource counts of the
        // account over the five-minute window those counts are published over, never the call
        // rate of an API. The second one's own sentence no source available here states, so
        // nothing about its text is pinned.
        published_row(
            "workspaces",
            "L-925915DC",
            "Graphics.g6.2xlarge WorkSpaces",
            0.0,
        )
        .describe(
            "The maximum number of Graphics.g6.2xlarge WorkSpaces in this account in the current \
             Region.",
        )
        .period(5, "MINUTE")
        .metered(resource_count(WORKSPACES_USAGE, "GraphicsG62xlargeWorkSpace")),
        published_row(
            "workspaces",
            "L-465DA8AF",
            "GeneralPurpose 4xlarge streaming instances for WorkSpaces",
            0.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE,
            "GeneralPurpose4xlargeStreamingInstancesForWorkSpace",
        )),
    ]
}

/// `(ServiceCode, QuotaCode, the resource type the quota is counted on)`: a quota counted on
/// a RESOURCE reports that resource's type, which is how quota-scoped tooling tells a limit
/// of an IP set from one of a rule group or of a web ACL.
const SCOPED_ROWS: &[(&str, &str, &str)] = &[
    ("wafv2", "L-B24834C1", "AWS::WAFv2::IPSet"),
    ("wafv2", "L-91DEFBB6", "AWS::WAFv2::RuleGroup"),
    ("wafv2", "L-D9F31E8A", "AWS::WAFv2::WebACL"),
];

/// The quota NAMES these catalogs publish under NO code: the planes the bindings above
/// displaced, for which no source available here gives a code. Minting one would publish a
/// quota under an identity AWS never assigned it.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("sns", "PublishBatch Transactions per Second"),
    // The message ATTRIBUTES of one message, which `L-CC5551AD` carried until the recorded
    // listing bound that code to the TRANSACTIONAL SMS delivery rate.
    ("sns", "Message Attributes per Message"),
    ("timestream", "Measure name length"),
    ("timestream", "Dimensions per series"),
    ("timestream", "Active queries per account"),
    ("vpc", "Gateway Load Balancer endpoints per VPC"),
    ("vpc", "Traffic mirror targets per Region"),
    ("vpc-lattice", "Tags per resource"),
    ("wafv2", "Scope-down statements per managed rule group"),
    ("wafv2", "Characters per regular expression"),
    ("wafv2", "Body inspection size for regional resources"),
    ("workspaces", "Registered directories"),
    ("workspaces", "Rate of CreateWorkspaces requests"),
];

/// `(ServiceCode, the code a binding vacated, the rate published under it now)`: a plane a
/// sourced binding displaced is published under the code that binding left, so the code goes
/// on answering a row — a code AWS publishes a quota under that resolved nothing would make a
/// quota that exists in AWS look nonexistent.
const MOVED_ONTO: &[(&str, &str, &str)] = &[(
    "sns",
    "L-9A72FF33",
    "GetSMSAttributes Transactions per Second",
)];

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing and through the single default read alike —
/// and it is published under that one code only.
#[tokio::test]
async fn every_sourced_binding_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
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
                    // No source available here states this row's own text, so it carries a
                    // wording of its class and only the modelled bound is asserted.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                            "case {case}: a quota the service describes publishes a sentence \
                             within the modelled bound, got {listed}"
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
                    "case {case}: the single default read returns the record the listing carries, \
                     got {single}"
                );

                // And the APPLIED read resolves the same quota at the same default, because
                // the value in force for a code with no increase behind it is the published
                // default of THAT code.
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

/// RULE: a quota counted on a RESOURCE reports the type of the resource it is counted on, so
/// two limits of one service that are counted on different resource types cannot be told
/// apart only by reading them.
#[tokio::test]
async fn a_resource_scoped_row_names_the_resource_it_is_counted_on() {
    let engine = emulator();
    let caller = client(&engine, "ap-south-1");
    let catalog = default_quotas_by_code(&caller, "wafv2").await;

    for (service_code, quota_code, scope_type) in SCOPED_ROWS {
        let case = format!("{service_code}/{quota_code}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
        assert_eq!(
            quota["QuotaContext"]["ContextScopeType"],
            json!(scope_type),
            "case {case}: expected the quota to be counted on {scope_type}, got {quota}"
        );
        assert_eq!(
            quota["QuotaContext"]["ContextScope"],
            json!("RESOURCE"),
            "case {case}: a quota counted on a resource reports the RESOURCE scope, got {quota}"
        );
    }
}

/// RULE over the WHOLE catalog rather than the pinned rows: a row's measurement block follows
/// its CLASS. A quota published as an API call rate is metered by that API's `CallCount`,
/// summed under the `API` usage type over the one-second window the rate is measured on, and a
/// COUNTED PLANE is metered by its `ResourceCount`, at the `Maximum` seen under the `Resource`
/// usage type over the window those counts are published over — so a capacity plane is never
/// published as an API call rate, nor a rate as a count of resources in use.
#[tokio::test]
async fn a_rows_measurement_block_follows_its_class() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let rate_window = json!({"PeriodValue": 1, "PeriodUnit": "SECOND"});
    let count_window = json!({"PeriodValue": 5, "PeriodUnit": "MINUTE"});
    let mut rates = 0_usize;
    let mut counts = 0_usize;
    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            let Some(metric) = quota.get("UsageMetric") else {
                continue;
            };
            let usage_type = metric["MetricDimensions"]["Type"].clone();
            let statistic = metric["MetricStatisticRecommendation"].clone();
            let window = quota.get("Period").cloned().unwrap_or(Value::Null);
            match metric["MetricName"].as_str() {
                Some("CallCount") => {
                    rates += 1;
                    assert_eq!(
                        (statistic, usage_type, window),
                        (json!("Sum"), json!("API"), rate_window.clone()),
                        "case {case}: a call-count row is one API's rate, summed over the second \
                         it is measured on, got {quota}"
                    );
                }
                // A usage series read over a RATE window is the usage ADDED UP over it; one
                // read over the window resource counts are published on is the largest count
                // seen in it.
                Some("ResourceCount") if window == rate_window => {
                    rates += 1;
                    assert_eq!(
                        statistic,
                        json!("Sum"),
                        "case {case}: a plane metered over a rate window reports the usage added \
                         up over it, got {quota}"
                    );
                }
                Some("ResourceCount") => {
                    counts += 1;
                    assert_eq!(
                        (statistic, usage_type, window),
                        (json!("Maximum"), json!("Resource"), count_window.clone()),
                        "case {case}: a counted plane reports the largest count of the plane \
                         over the window those counts are published on, got {quota}"
                    );
                }
                other => panic!("case {case}: expected a published usage series, got {other:?}"),
            }
        }
    }

    assert!(
        rates >= 10 && counts >= 10,
        "expected the rule asserted over both classes of these catalogs, got {rates} rate rows \
         and {counts} counted planes"
    );
}

/// RULE: a plane whose code a sourced binding took answers the code that binding vacated or no
/// code at all — it never goes on answering the code it moved off, and a plane this catalog
/// can cite no code for is published under no row rather than under a neighbour's.
#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;

        for (_, quota_name) in UNPUBLISHED
            .iter()
            .filter(|(code, _)| code == service_code)
        {
            let holders = codes_publishing(&catalog, quota_name);
            assert!(
                holders.is_empty(),
                "case {service_code} {quota_name:?}: a plane with no code of its own is published \
                 under no row, got {holders:?}"
            );
        }

        for (_, quota_code, quota_name) in
            MOVED_ONTO.iter().filter(|(code, _, _)| code == service_code)
        {
            let case = format!("{service_code}/{quota_code}");
            let quota = catalog
                .get(*quota_code)
                .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
            assert_eq!(
                quota["QuotaName"],
                json!(quota_name),
                "case {case}: expected the plane the binding displaced onto this code, got {quota}"
            );
        }

        // And within each catalog one quota is published under exactly one code.
        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            names.push(name);
        }
        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} rows \
             naming {} quotas",
            names.len()
        );
    }
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly drop
/// out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut names: Vec<&str> = table.iter().map(|row| row.quota_name).collect();
    names.sort_unstable();
    names.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        names.len(),
        table.len(),
        "expected each pinned row to name its own quota, got {names:?}"
    );
    assert!(
        table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| row.period == Some((1, "SECOND")))
            && table.iter().any(|row| row.period == Some((5, "MINUTE")))
            && table.iter().any(|row| row.period.is_none())
            && table
                .iter()
                .any(|row| row.metric.as_ref().is_some_and(|m| m.metric_name == "CallCount"))
            && table.iter().any(|row| row
                .metric
                .as_ref()
                .is_some_and(|m| m.metric_name == "ResourceCount"))
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value == 0.0)
            && table.iter().any(|row| row.value >= 20_480.0),
        "expected the table to span the published row classes, got {} rows",
        table.len()
    );
}
