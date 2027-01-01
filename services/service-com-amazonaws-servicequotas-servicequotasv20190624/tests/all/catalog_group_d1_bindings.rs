// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `sns`, `timestream`, `wafv2` and `workspaces` publish under the
//! `QuotaCode`s their recorded listings bind, over the wire.
//!
//! THE RULE: a `QuotaCode` is the identity a client resolves a limit by, so every member of
//! the row published under a code — `QuotaName`, `Description`, `Value`, `Unit`,
//! `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `QuotaContext` — is the member
//! the service publishes UNDER THAT CODE and never a neighbouring quota's, and a row's
//! measurement block follows its CLASS: an API-rate row over the one-second window metered by
//! that API's `AWS/Usage` `CallCount`, summed under the `API` usage type; a counted plane of
//! the account metered by that plane's `ResourceCount`, at its `Maximum`, under the
//! `Resource` usage type over the five-minute window those counts are published over; a plane
//! counted on one resource or on one topic metered by no account-level series at all. A plane
//! whose code a sourced binding took is published under the code that binding vacated, or —
//! where the binding vacated none — under no row, because minting a code would assert an
//! identity AWS never assigned.
//!
//! The rows below span what the rule generalises over rather than one recorded response: four
//! service codes; three wordings of the per-API rate class (`<Api> Transactions per Second`,
//! `<Api> request rate`, `Rate of <Api> requests`); rate rows beside counted planes beside a
//! measured capacity; limits from 0 to 10 000; adjustable rows beside hard limits; rows
//! metered by a call count beside rows metered by a resource count beside rows metered by
//! nothing; and quotas counted on a web ACL, on an IP set, on a rule group and on one topic
//! beside quotas counted for the account.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the four
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric, scope and sentence it states — which is where
//! `src/state/quota_rows/<code>.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`) is the
//! one `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The four catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["sns", "timestream", "wafv2", "workspaces"];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const SNS_USAGE: &str = "SNS";
const TIMESTREAM_USAGE: &str = "Timestream";
const WORKSPACES_USAGE: &str = "WorkSpaces";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // sns — two rows of this service's per-API transaction-rate class, at the two rates the
        // recording states for them, beside the FILTER POLICIES of one TOPIC: a plane counted
        // on one topic, so it is metered by no account-level series and carries no window.
        published_row(
            "sns",
            "L-A228E0EB",
            "SetPlatformApplicationAttributes Transactions per Second",
            900.0,
        )
        .describe(
            "The maximum number of times the SetPlatformApplicationAttributes action can be \
             called per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "SetPlatformApplicationAttributes")),
        published_row("sns", "L-A05852B7", "AddPermission Transactions per Second", 10.0)
            .fixed()
            .describe(
                "The maximum number of times the AddPermission action can be called per second.",
            )
            .period(1, "SECOND")
            .metered(call_count(SNS_USAGE, "AddPermission")),
        // The sentence this plane is published with words it as the filter policies ONE TOPIC
        // assigns to its subscriptions, which the recording states.
        published_row("sns", "L-B96EDA7D", "Filter Policies per Topic", 200.0).describe(
            "The maximum number of Amazon SNS filter policies that an Amazon SNS topic can \
             assign to Amazon SNS subscriptions (one subscription can have a maximum of one \
             filter policy).",
        ),
        // timestream — three rows of that service's own wording of the rate class, at the one
        // and the five requests per second the recording states for them.
        published_row("timestream", "L-9F20DF3A", "ResumeBatchLoadTask request rate", 1.0)
            .fixed()
            .describe("Maximum number of ResumeBatchLoadTask requests per second.")
            .period(1, "SECOND")
            .metered(call_count(TIMESTREAM_USAGE, "ResumeBatchLoadTask")),
        published_row("timestream", "L-89E3B36D", "DescribeTable request rate", 5.0)
            .fixed()
            .describe("Maximum number of DescribeTable requests per second.")
            .period(1, "SECOND")
            .metered(call_count(TIMESTREAM_USAGE, "DescribeTable")),
        published_row("timestream", "L-FA296006", "DeleteScheduledQuery request rate", 1.0)
            .fixed()
            .describe("Maximum number of DeleteScheduledQuery requests per second.")
            .period(1, "SECOND")
            .metered(call_count(TIMESTREAM_USAGE, "DeleteScheduledQuery")),
        // wafv2 — the two association planes of one regional web ACL the recording binds,
        // beside the IP addresses of one IP set, the capacity units of one rule group and the
        // inspectable body size of two protections, which the service publishes in kilobytes
        // with the unit stated in the quota's own name rather than in `Unit`.
        published_row(
            "wafv2",
            "L-08788A4E",
            "Maximum number of AWS Verified Access instance associations per web ACL in WAF for \
             regional",
            100.0,
        )
        .describe(
            "The maximum number of AWS Verified Access instance associations per web ACL for \
             regional.",
        ),
        published_row(
            "wafv2",
            "L-E4E414A8",
            "Maximum number of custom response headers per web ACL or rule group for regional",
            100.0,
        )
        .describe(
            "The maximum number of custom response headers per web ACL or rule group for \
             regional.",
        ),
        published_row(
            "wafv2",
            "L-B24834C1",
            "Maximum number of IP addresses in an IP set in WAF for regional",
            10_000.0,
        )
        .fixed()
        .describe("The maximum number of IP addresses allowed in an IP set for regional."),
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
        published_row(
            "wafv2",
            "L-8B48556D",
            "Maximum size in kilobytes of a web request body that can be inspected for \
             Application Load Balancer and AWS AppSync protections",
            8.0,
        )
        .fixed()
        .describe(
            "The maximum size in kilobytes of a web request body that can be inspected for \
             Application Load Balancer and AWS AppSync protections.",
        ),
        // workspaces — two CAPACITY planes of one hardware family: resource counts of the
        // account over the five-minute window those counts are published over, never the call
        // rate of an API, each at the zero a new account starts a graphics family at.
        published_row("workspaces", "L-254B485B", "GraphicsPro WorkSpaces", 0.0)
            .describe(
                "The maximum number of GraphicsPro WorkSpaces in this account in the current \
                 Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(WORKSPACES_USAGE, "GraphicsProWorkSpace")),
        published_row("workspaces", "L-9C1F7EB2", "Graphics.g7.8xlarge WorkSpaces", 0.0)
            .describe(
                "The maximum number of Graphics.g7.8xlarge WorkSpaces in this account in the \
                 current Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(WORKSPACES_USAGE, "GraphicsG78xlargeWorkSpace")),
    ]
}

/// `(ServiceCode, QuotaCode, the resource type the quota is counted on)`: a quota counted on
/// a RESOURCE reports that resource's type, so quota-scoped tooling tells a limit of a web
/// ACL from one of an IP set or of a rule group.
const SCOPED_ROWS: &[(&str, &str, &str)] = &[
    ("wafv2", "L-08788A4E", "AWS::WAFv2::WebACL"),
    ("wafv2", "L-E4E414A8", "AWS::WAFv2::WebACL"),
    ("wafv2", "L-B24834C1", "AWS::WAFv2::IPSet"),
    ("wafv2", "L-91DEFBB6", "AWS::WAFv2::RuleGroup"),
];

/// The quota NAMES these catalogs publish under NO code: the planes the bindings above
/// displaced for which no code was vacated and no source available here states one. Minting a
/// code would publish a quota under an identity AWS never assigned it.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("sns", "Message Size"),
    // The message ATTRIBUTES of one message, which `L-CC5551AD` carried until the recorded
    // listing bound that code to the TRANSACTIONAL SMS delivery rate.
    ("sns", "Message Attributes per Message"),
    ("sns", "GetDataProtectionPolicy Transactions per Second"),
    ("sns", "FIFO Topics per Account"),
    ("sns", "PutDataProtectionPolicy Transactions per Second"),
    ("timestream", "Measure values per record"),
    ("timestream", "Query request rate"),
    ("timestream", "DescribeEndpoints request rate"),
    ("timestream", "Batch load tasks per account"),
    ("timestream", "Memory store retention"),
    ("wafv2", "IP set references per web ACL"),
    ("wafv2", "Web ACLs per CloudFront distribution"),
    ("wafv2", "Body inspection size for CloudFront distributions"),
    ("wafv2", "Request sampling window"),
    ("wafv2", "Labels per rule"),
    ("workspaces", "Rate of DeleteTags requests"),
    ("workspaces", "Rate of RebuildWorkspaces requests"),
    ("workspaces", "Rate of ModifyWorkspaceProperties requests"),
    ("workspaces", "Images"),
    ("workspaces", "Tags per resource"),
];

/// RULE: a quota one of these services publishes answers its OWN code, carrying that quota's
/// published facts and text — through the listing, through the single default read and
/// through the applied read alike — and it is published under that one code only.
#[tokio::test]
async fn every_sourced_binding_answers_its_own_code() {
    let engine = emulator();

    // Two Regions, because a binding is a fact of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "ap-northeast-1"] {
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

                match pinned_sentence(row) {
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the sentence published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published sentence fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
                    // No source available here states this row's own sentence, so it carries a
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

                // The APPLIED read resolves the same quota at the same default: the value in
                // force for a code with no increase behind it is that code's published default.
                // A quota the service publishes as adjustable ONLY for an individual resource
                // has no account-wide plane to read, so that read is refused instead.
                if listed["QuotaContext"]["AdjustableAtLevel"] == json!("PER_RESOURCE") {
                    let (status, error) = caller.refused("GetServiceQuota", pair).await;
                    assert_eq!(
                        (status, error.as_str()),
                        (400, "IllegalArgumentException"),
                        "case {case}: a quota adjustable only for an individual resource has no \
                         account-wide applied record"
                    );
                } else {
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
                        "case {case}: the applied read resolves the same quota at its published \
                         default, got {applied}"
                    );
                }
            }
        }
    }
}

/// RULE: a quota counted on a RESOURCE reports the type of the resource it is counted on, so
/// two limits of one service counted on different resource types cannot be told apart only by
/// reading them.
#[tokio::test]
async fn a_resource_scoped_row_names_the_resource_it_is_counted_on() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, "wafv2").await;

    for (service_code, quota_code, scope_type) in SCOPED_ROWS {
        let case = format!("{service_code}/{quota_code}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
        assert_eq!(
            (
                quota["QuotaContext"]["ContextScope"].clone(),
                quota["QuotaContext"]["ContextScopeType"].clone(),
            ),
            (json!("RESOURCE"), json!(scope_type)),
            "case {case}: expected the quota counted on {scope_type} under the RESOURCE scope, \
             got {quota}"
        );
    }
}

/// RULE: a plane whose code a sourced binding took is published under no code of this catalog
/// where that binding vacated none — it never goes on answering the code it moved off, and no
/// quota of a catalog is published twice.
///
/// The vacated-code cases of these catalogs live in the suites that pin the bindings which
/// vacated them; this suite carries the planes left with no code at all.
#[tokio::test]
async fn a_displaced_plane_answers_the_vacated_code_or_none() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;

        for (_, name) in UNPUBLISHED
            .iter()
            .filter(|(service, _)| service == service_code)
        {
            let holders = codes_publishing(&catalog, name);
            assert!(
                holders.is_empty(),
                "case {service_code} {name:?}: a plane with no code of its own is published \
                 under no row, got {holders:?}"
            );
        }

        // And within each catalog one quota is published under exactly one code.
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (code, quota) in &catalog {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            assert!(
                names.insert(name),
                "case {service_code}/{code}: one quota is published under one code, got {name:?} \
                 twice"
            );
        }
    }
}

/// The pinned table spans the class it asserts rather than one recorded row: all four
/// catalogs, both adjustabilities, every window shape, metered beside unmetered rows, and
/// limits across four orders of magnitude.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();
    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = rows.iter().map(|row| row.period).collect();
    let limits: BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        windows.len() == 3
            && rows.iter().any(|row| row.adjustable)
            && rows.iter().any(|row| !row.adjustable)
            && rows.iter().any(|row| row.metric.is_some())
            && rows.iter().any(|row| row.metric.is_none())
            && limits.len() >= 5
            && limits.contains(&0)
            && limits.contains(&10_000),
        "expected the table to span the windows {windows:?}, both adjustabilities, metered and \
         unmetered rows and the limits {limits:?} these catalogs publish"
    );
}
