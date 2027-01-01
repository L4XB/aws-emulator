// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `sns`, `timestream`, `wafv2` and `workspaces` publish under the
//! `QuotaCode`s their recorded listings bind, read back over the wire.
//!
//! THE RULE: for one `ServiceCode`, the row served under a `QuotaCode` is THAT code's quota —
//! its own `QuotaName`, `Description` sentence, `Value`, `Unit`, `Adjustable`, `Period` and
//! `UsageMetric` — never a neighbouring plane's, and a row's measurement block follows its
//! CLASS: a per-API rate over the one-second window metered by that API's `AWS/Usage`
//! `CallCount`, summed under the `API` usage type; a counted plane of the account metered by
//! that plane's `ResourceCount`, at its `Maximum`, under the `Resource` usage type over the
//! five-minute window those counts are published over; a plane counted on one resource, one
//! topic or one access control group metered by no account-level series at all. A plane whose
//! code a sourced binding took answers the code that binding vacated, or — where it vacated
//! none — no row, because minting a code would assert an identity AWS never assigned.
//!
//! The rows below span what the rule generalises over rather than one recorded response: four
//! service codes; three wordings of the per-API rate class (`<Api> Transactions per Second`,
//! `<Api> request rate`, `Rate of <Api> requests`); rate rows beside counted planes of the
//! account beside planes counted on one resource; limits from 0 to 1000; adjustable rows
//! beside hard limits; rows metered by a call count beside rows metered by a resource count —
//! under the `None` usage class and under a capacity class of its own — beside rows metered by
//! nothing. One row of the SMS-sandbox rate class the finding did not cite is pinned beside the
//! two it did, because the figure is the class's rather than one row's.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the four
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and sentence it states — which is where `src/state/quota_rows/<code>.rs`
//! takes each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`, `resource_count`,
//! `classed_resource_count`) is the one `quota_workflow.rs` owns, so this suite keeps no
//! second copy of it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::quota_workflow::{
    call_count, classed_resource_count, client, codes_publishing, default_quotas_by_code, emulator,
    pinned_sentence, published_row, resource_count, served_facts, PublishedRow,
    DESCRIPTION_MAX_LENGTH,
};

/// The four catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["sns", "timestream", "wafv2", "workspaces"];

/// The `AWS/Usage` DISPLAY names these services' usage is published under, which are the
/// `Service` dimension of every metered row of their catalogs.
const SNS_USAGE: &str = "SNS";
const TIMESTREAM_USAGE: &str = "Timestream";
const WAF_USAGE: &str = "AWS WAF";
const WORKSPACES_USAGE: &str = "WorkSpaces";

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // sns — the two SMS-SANDBOX rates the recording binds, at the ONE call per second this
        // service publishes every sandbox rate at, beside a third row of that same class the
        // finding did not cite (the sandbox VERIFICATION rate), because the figure belongs to
        // the class and not to one row.
        published_row(
            "sns",
            "L-C1E19420",
            "ListSMSSandboxPhoneNumbers Transactions per Second",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of times the ListSMSSandboxPhoneNumbers action can be called \
             per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "ListSMSSandboxPhoneNumbers")),
        published_row(
            "sns",
            "L-7B7E3FB8",
            "CreateSMSSandboxPhoneNumber Transactions per Second",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of times the CreateSMSSandboxPhoneNumber action can be called \
             per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "CreateSMSSandboxPhoneNumber")),
        published_row(
            "sns",
            "L-B3509C67",
            "VerifySMSSandboxPhoneNumber Transactions per Second",
            1.0,
        )
        .fixed()
        .describe(
            "The maximum number of times the VerifySMSSandboxPhoneNumber action can be called \
             per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "VerifySMSSandboxPhoneNumber")),
        // The ATTRIBUTE-API rate the recording binds to this code, at the 900 calls per second
        // this service publishes its attribute APIs at.
        published_row(
            "sns",
            "L-820458B0",
            "GetTopicAttributes Transactions per Second",
            900.0,
        )
        .describe(
            "The maximum number of times the GetTopicAttributes action can be called per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE, "GetTopicAttributes")),
        // The FILTER POLICIES of ONE TOPIC: a plane counted on one topic, so it is metered by
        // no account-level series and carries no window, with the sentence the recording states
        // under this code.
        published_row("sns", "L-B96EDA7D", "Filter Policies per Topic", 200.0).describe(
            "The maximum number of Amazon SNS filter policies that an Amazon SNS topic can \
             assign to Amazon SNS subscriptions (one subscription can have a maximum of one \
             filter policy).",
        ),
        // timestream — the account's ON-DEMAND query capacity: a counted plane metered under a
        // capacity CLASS of its own rather than under the `None` class, over the window those
        // counts are published over, with the sentence that states the allowance of the ACCOUNT.
        published_row("timestream", "L-FEB34FC6", "Max allowed MaxQueryTCU", 1000.0)
            .fixed()
            .describe("The maximum allowed MaxQueryTCU in your account")
            .period(5, "MINUTE")
            .metered(classed_resource_count(
                TIMESTREAM_USAGE,
                "OnDemand",
                "QueryTCU",
            )),
        // Two rows of this service's OWN wording of the rate class, at the one request per
        // second it publishes its scheduled-query and account-settings APIs at.
        published_row(
            "timestream",
            "L-8BF444C0",
            "UpdateScheduledQuery request rate",
            1.0,
        )
        .fixed()
        .describe("Maximum number of UpdateScheduledQuery requests per second.")
        .period(1, "SECOND")
        .metered(call_count(TIMESTREAM_USAGE, "UpdateScheduledQuery")),
        published_row(
            "timestream",
            "L-A83B13DB",
            "DescribeAccountSettings request rate",
            1.0,
        )
        .fixed()
        .describe("Maximum number of DescribeAccountSettings requests per second.")
        .period(1, "SECOND")
        .metered(call_count(TIMESTREAM_USAGE, "DescribeAccountSettings")),
        // wafv2 — the WEB ACLS one account may create for regional: a per-account plane metered
        // by that plane's own resource count over the window those counts are published over.
        published_row(
            "wafv2",
            "L-2EC3DE7B",
            "Maximum web ACLs per account in WAF for regional",
            100.0,
        )
        .describe("The maximum number of web ACLs you can create in your account for regional.")
        .period(5, "MINUTE")
        .metered(resource_count(WAF_USAGE, "WebAclsPerAccountRegional")),
        // The CUSTOM HEADERS of one custom request definition: a bare COUNT in `Unit` `None`
        // rather than the measured window this code had carried. The sentence published under
        // this code is not among the data available here, so nothing about its text is pinned.
        published_row(
            "wafv2",
            "L-CCCD1D7B",
            "Maximum number of custom headers for a single custom request definition for regional",
            10.0,
        )
        .fixed(),
        // The TEXT TRANSFORMATIONS of one RULE STATEMENT, under the name and the sentence the
        // recording states for the plane.
        published_row(
            "wafv2",
            "L-041DD6D3",
            "Maximum number of text transformations per rule statement for regional",
            10.0,
        )
        .fixed()
        .describe("The maximum number of text transformations per rule statement for regional."),
        // The combined RESPONSE BODY CONTENT of one rule group or one web ACL, which the service
        // states the unit of in the quota's own name. Its published sentence is not among the
        // data available here, so nothing about its text is pinned.
        published_row(
            "wafv2",
            "L-6F32B880",
            "Maximum combined size in kilobytes of all response body content for a single rule \
             group or a single web ACL for regional",
            50.0,
        )
        .fixed(),
        // workspaces — the General Purpose POWER streaming instances of the account's WorkSpaces
        // Pools: a counted plane of the account, metered by that plane's own resource count.
        published_row(
            "workspaces",
            "L-07C6D3A5",
            "General Purpose Power streaming instances for WorkSpaces Pools",
            10.0,
        )
        .describe(
            "The maximum number of General Purpose Power streaming instances that can be used \
             for WorkSpaces Pools in this account in the current Region.",
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE,
            "GeneralPurposePowerStreamingInstancesForWorkSpacesPool",
        )),
        // The RULES of ONE IP ACCESS CONTROL GROUP: counted on one group rather than on the
        // account, so it is metered by no account-level series and carries no window.
        published_row("workspaces", "L-5782CB4D", "Rules per IP access control group", 10.0)
            .fixed()
            .describe(
                "The maximum number of rules per IP access control group in this account in the \
                 current Region.",
            ),
        // A CAPACITY plane of one hardware family, at the zero a new account starts a graphics
        // family at: a resource count of the account over the five-minute window those counts
        // are published over, never the per-second call rate this code had carried.
        published_row("workspaces", "L-34D55C89", "Graphics.g6f.4xlarge WorkSpaces", 0.0)
            .describe(
                "The maximum number of Graphics.g6f.4xlarge WorkSpaces in this account in the \
                 current Region.",
            )
            .period(5, "MINUTE")
            .metered(resource_count(
                WORKSPACES_USAGE,
                "GraphicsG6f4xlargeWorkSpace",
            )),
    ]
}

/// `(ServiceCode, the code a binding vacated, the plane published under it now)`: a plane a
/// sourced binding displaced is published under the code that binding left, so that code goes
/// on answering a row — a code AWS publishes a quota under that resolved nothing would make a
/// quota that exists in AWS look nonexistent.
const MOVED_ONTO: &[(&str, &str, &str)] = &[(
    "sns",
    "L-9A72FF33",
    "GetSMSAttributes Transactions per Second",
)];

/// The quota NAMES these catalogs publish under NO code: the planes the bindings above
/// displaced for which no code was vacated and no source available here states one. Minting a
/// code would publish a quota under an identity AWS never assigned it.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("sns", "PublishBatch Transactions per Second"),
    // The message ATTRIBUTES of one message, which `L-CC5551AD` carried until the recorded
    // listing bound that code to the TRANSACTIONAL SMS delivery rate.
    ("sns", "Message Attributes per Message"),
    ("sns", "PutDataProtectionPolicy Transactions per Second"),
    ("sns", "FIFO Topics per Account"),
    ("timestream", "Batch load tasks per account"),
    ("timestream", "Memory store retention"),
    ("timestream", "ListTagsForResource request rate"),
    ("wafv2", "Web ACLs per Region"),
    ("wafv2", "Request sampling window"),
    ("wafv2", "Labels per rule"),
    ("wafv2", "Text transformations per rule"),
    ("workspaces", "Images"),
    ("workspaces", "Rate of RebuildWorkspaces requests"),
    ("workspaces", "Rate of ModifyWorkspaceProperties requests"),
    ("workspaces", "Tags per resource"),
];

/// RULE: the row one of these services serves under a `QuotaCode` is that code's own quota,
/// carrying that quota's published facts and text — through the listing, through the single
/// default read and through the applied read alike — and it is published under that one code
/// only.
#[tokio::test]
async fn every_code_resolves_to_its_own_published_quota() {
    let engine = emulator();

    // Two Regions, because a binding is a fact of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "ap-southeast-2"] {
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

/// RULE: a plane whose code a sourced binding took answers the code that binding vacated, or no
/// code at all where it vacated none — it never goes on answering the code it moved off, and no
/// quota of a catalog is published twice.
#[tokio::test]
async fn a_displaced_plane_answers_the_vacated_code_or_none() {
    let engine = emulator();
    let caller = client(&engine, "eu-north-1");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;

        for (_, code, moved) in MOVED_ONTO
            .iter()
            .filter(|(service, _, _)| service == service_code)
        {
            let case = format!("{service_code}/{code}");
            let row = catalog
                .get(*code)
                .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
            assert_eq!(
                row["QuotaName"].as_str(),
                Some(*moved),
                "case {case}: expected the plane the binding displaced onto this code, got {row}"
            );
        }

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
/// catalogs, both adjustabilities, every window shape, a resource count under the `None` class
/// beside one under a capacity class of its own beside call counts beside unmetered rows, and
/// limits from zero to a thousand.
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
    let classes: BTreeSet<&str> = rows
        .iter()
        .filter_map(|row| row.metric.as_ref().map(|metric| metric.class))
        .collect();
    let limits: BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        windows.len() == 3
            && classes.len() == 2
            && rows.iter().any(|row| row.adjustable)
            && rows.iter().any(|row| !row.adjustable)
            && rows.iter().any(|row| row.metric.is_none())
            && limits.len() >= 5
            && limits.contains(&0)
            && limits.contains(&1000),
        "expected the table to span the windows {windows:?}, the usage classes {classes:?}, both \
         adjustabilities, metered and unmetered rows and the limits {limits:?} these catalogs \
         publish"
    );
}
