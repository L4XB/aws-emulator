// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows `sns`, `wafv2` and `workspaces` publish under the `QuotaCode`s
//! their recorded listings bind, and the PLANE a per-resource row is served on.
//!
//! THE RULE: a `QuotaCode` identifies one quota, so the row published under it carries the
//! `QuotaName`, `Description`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`,
//! `UsageMetric` and `QuotaContext` of the quota the service publishes UNDER THAT CODE and
//! never a neighbouring row's — and `QuotaContext$AdjustableAtLevel` is part of that row:
//! `PER_RESOURCE` is published for a quota an increase may be asked for only for an
//! individual resource, so such a quota has the resource plane and NOT the account-wide one
//! (`AdjustableAtLevelEnum`'s own member documentation), while a code AWS publishes a quota
//! under always answers exactly one row.
//!
//! The table spans what the rule generalises over: three `ServiceCode`s; per-API RATE rows
//! (the one-second window metered by that API's `AWS/Usage` `CallCount`, summed under the
//! `API` usage type) beside counted planes of the account (that plane's `ResourceCount`, at
//! its `Maximum`, under the `Resource` usage type over the five-minute window those counts
//! are published over) beside rows that publish neither; rows counted on a RESOURCE beside
//! rows managed for the account; adjustable rows beside fixed ones; and limits from zero to
//! nine hundred. The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it.

use serde_json::{json, Value};
use service_com_amazonaws_servicequotas_servicequotasv20190624::state::{
    LEVEL_ACCOUNT, LEVEL_PER_RESOURCE,
};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, PublishedRow, ACCOUNT, DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` DISPLAY names CloudWatch publishes these two services' usage under, which
/// is the `Service` dimension of every metered row of their catalogs.
const SNS_USAGE: &str = "SNS";
const WORKSPACES_USAGE: &str = "WorkSpaces";

/// `(ContextScopeType, AdjustableAtLevel)` for a row published as a quota OF A RESOURCE.
type ResourcePlane = (&'static str, &'static str);

/// One binding this suite pins: the published row, and the resource plane it is counted on.
struct Bound {
    row: PublishedRow,
    /// `None` for a quota managed for the account, which publishes no `QuotaContext` at all.
    resource_plane: Option<ResourcePlane>,
}

/// The bindings this suite pins.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each `ServiceCode`, which
/// is the reference for which quota a code publishes, for the level its per-resource plane is
/// raised at, and for each row's window and usage series. The catalog these are seeded from
/// is `src/state/quota_rows/<service>.rs`, which names the source of every member beside it.
fn bindings() -> Vec<Bound> {
    vec![
        // sns — three per-API RATE rows: the sandbox ACCOUNT-STATUS read and the TAGGING
        // action the service publishes at ten calls per second, and the endpoint DELETE it
        // publishes at nine hundred, each metered by its own action's call count.
        Bound {
            row: published_row(
                "sns",
                "L-2EE2434F",
                "GetSMSSandboxAccountStatus Transactions per Second",
                10.0,
            )
            .fixed()
            .describe(
                "The maximum number of times the GetSMSSandboxAccountStatus action can be \
                 called per second.",
            )
            .period(1, "SECOND")
            .metered(call_count(SNS_USAGE, "GetSMSSandboxAccountStatus")),
            resource_plane: None,
        },
        Bound {
            row: published_row("sns", "L-BF824DE9", "TagResource Transactions per Second", 10.0)
                .fixed()
                .describe(
                    "The maximum number of times the TagResource action can be called per \
                     second.",
                )
                .period(1, "SECOND")
                .metered(call_count(SNS_USAGE, "TagResource")),
            resource_plane: None,
        },
        Bound {
            row: published_row(
                "sns",
                "L-2FE42A3E",
                "DeleteEndpoint Transactions per Second",
                900.0,
            )
            .period(1, "SECOND")
            .describe(
                "The maximum number of times the DeleteEndpoint action can be called per \
                 second.",
            )
            .metered(call_count(SNS_USAGE, "DeleteEndpoint")),
            resource_plane: None,
        },
        // wafv2 — three planes of ONE regional web ACL, raised for an individual web ACL:
        // the load-balancer and the ELB Proxy association planes, and the token domains the
        // service publishes a sentence of its own for.
        Bound {
            row: published_row(
                "wafv2",
                "L-C5E4D334",
                "Maximum number of ALB associations per web ACL in WAF for regional",
                100.0,
            )
            .describe("The maximum number of ALB associations per web ACL for regional."),
            resource_plane: Some(("AWS::WAFv2::WebACL", LEVEL_PER_RESOURCE)),
        },
        Bound {
            row: published_row(
                "wafv2",
                "L-0E0676C4",
                "Maximum number of ELB Proxy associations per web ACL in WAF for regional",
                100.0,
            ),
            resource_plane: Some(("AWS::WAFv2::WebACL", LEVEL_PER_RESOURCE)),
        },
        Bound {
            row: published_row(
                "wafv2",
                "L-11D00F38",
                "Number of token domains per web ACL for regional",
                10.0,
            )
            .describe("The number of token domains per web ACL for regional."),
            resource_plane: Some(("AWS::WAFv2::WebACL", LEVEL_PER_RESOURCE)),
        },
        // wafv2 — a plane of one web ACL the service raises ACCOUNT-wide, and one counted
        // for the account: the rule holds across the levels, not only at `PER_RESOURCE`.
        Bound {
            row: published_row(
                "wafv2",
                "L-D9F31E8A",
                "Maximum number of web ACL capacity units in a web ACL in WAF for regional",
                5000.0,
            )
            .fixed()
            .describe(
                "The maximum number of web ACL capacity units allowed in a web ACL for \
                 regional.",
            ),
            resource_plane: Some(("AWS::WAFv2::WebACL", LEVEL_ACCOUNT)),
        },
        // workspaces — two counted planes of the account, each metered by that plane's own
        // resource count over the window those counts are published over rather than as a
        // per-second call count of an API: the 8xlarge streaming instances and one hardware
        // bundle, both at the zero a new account starts such a plane at.
        Bound {
            row: published_row(
                "workspaces",
                "L-C266A5F4",
                "GeneralPurpose 8xlarge streaming instances for WorkSpaces",
                0.0,
            )
            .period(5, "MINUTE")
            .metered(resource_count(
                WORKSPACES_USAGE,
                "GeneralPurpose8xlargeStreamingInstancesForWorkSpace",
            )),
            resource_plane: None,
        },
        Bound {
            row: published_row(
                "workspaces",
                "L-3AC69A9E",
                "Graphics.g6.xlarge WorkSpaces",
                0.0,
            )
            .period(5, "MINUTE")
            .metered(resource_count(WORKSPACES_USAGE, "GraphicsG6xlargeWorkSpace")),
            resource_plane: None,
        },
    ]
}

/// `(ServiceCode, the code a binding vacated, the plane published under it now)`: a plane a
/// sourced binding took to its own code is published under the code that binding left, so
/// the code goes on answering a row — a code AWS publishes a quota under that resolved
/// nothing would make a quota that exists in AWS look nonexistent.
const MOVED_ONTO: &[(&str, &str, &str)] = &[
    ("workspaces", "L-BCACAEBC", "WorkSpaces Images"),
    ("cassandra", "L-29E90199", "Max number of tags per resource"),
];

/// The quota NAMES these catalogs publish under NO code: the planes a binding above
/// displaced for which no code was vacated and no source available here states one. Minting
/// a code would publish a quota under an identity AWS never assigned it.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("workspaces", "Connection aliases per account"),
    ("workspaces", "Rate of DescribeTags requests"),
    ("workspaces", "Rate of DescribeIpGroups requests"),
    // The bundle-listing rate, which `L-C76331EA` carried until the recorded listing bound
    // that code to the `Graphics.gr6f.4xlarge` bundle plane: that binding vacated no code, so
    // the rate is left with none of its own.
    ("workspaces", "Rate of DescribeWorkspaceBundles requests"),
    ("sns", "PublishBatch Transactions per Second"),
];

/// The table spans the classes the rule generalises over, so no row can be dropped without
/// the suite saying so.
#[test]
fn the_table_spans_the_classes_the_rule_covers() {
    let bindings = bindings();
    let services: Vec<&str> = {
        let mut seen: Vec<&str> = bindings.iter().map(|bound| bound.row.service_code).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    let windows: Vec<&str> = {
        let mut seen: Vec<&str> = bindings
            .iter()
            .filter_map(|bound| bound.row.period.map(|(_, unit)| unit))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    let levels: Vec<&str> = {
        let mut seen: Vec<&str> = bindings
            .iter()
            .filter_map(|bound| bound.resource_plane.map(|(_, level)| level))
            .collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    };
    let actual = (
        services.len(),
        windows.len(),
        levels.len(),
        bindings.iter().any(|bound| bound.resource_plane.is_none()),
        bindings.iter().any(|bound| bound.row.adjustable),
        bindings.iter().any(|bound| !bound.row.adjustable),
        bindings.iter().any(|bound| bound.row.metric.is_none()),
        bindings.iter().any(|bound| bound.row.value == 0.0),
        bindings.iter().any(|bound| bound.row.value >= 900.0),
    );
    assert_eq!(
        actual,
        (3, 2, 2, true, true, true, true, true, true),
        "case table: expected three services {services:?}, both published windows \
         {windows:?}, both adjustment levels {levels:?}, account-managed rows beside \
         resource-scoped ones, adjustable beside fixed, unmetered rows, a limit of zero and \
         a limit of nine hundred, got {actual:?}"
    );
}

/// RULE: the row published under a code carries the members of the quota the service
/// publishes under THAT code — through the listing and the single default read alike — and
/// that quota is published under that one code only.
#[tokio::test]
async fn each_code_publishes_the_quota_the_recording_binds_to_it() {
    let engine = emulator();

    // Two Regions, because a binding is a fact of the published catalog rather than of one
    // Region's view of it.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for bound in bindings() {
            let row = &bound.row;
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let catalog = default_quotas_by_code(&caller, row.service_code).await;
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

            // A row published as a quota OF A RESOURCE names the plane it is counted on and
            // the level an increase for it is asked at; one managed for the account carries
            // no context at all.
            match bound.resource_plane {
                Some((scope_type, level)) => assert_eq!(
                    listed["QuotaContext"],
                    json!({
                        "ContextScope": "RESOURCE",
                        "ContextScopeType": scope_type,
                        "AdjustableAtLevel": level,
                    }),
                    "case {case}: expected the published per-resource plane, got {listed}"
                ),
                None => assert!(
                    listed.get("QuotaContext").is_none_or(Value::is_null),
                    "case {case}: a quota managed for the account carries no context, got \
                     {listed}"
                ),
            }

            match pinned_sentence(row) {
                Some(sentence) => assert_eq!(
                    listed["Description"],
                    json!(sentence),
                    "case {case}: expected the sentence published under this code \
                     {sentence:?}, got {listed}"
                ),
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

            // The single default read answers the identical record for the same key.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing \
                 carries, got {single}"
            );

            let carriers = codes_publishing(&catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );
        }
    }
}

/// RULE: the planes a quota HAS are the ones its published level gives it — a quota raised
/// only for an individual resource is read and raised on the resource plane and refused on
/// the account-wide one, while a quota raised account-wide is the other way round.
#[tokio::test]
async fn the_published_level_decides_the_plane_a_call_is_served_on() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");

    for bound in bindings() {
        let row = &bound.row;
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let context = format!(
            "arn:aws:{}:eu-central-1:{ACCOUNT}:probe",
            row.service_code
        );
        let mut scoped = pair.clone();
        scoped["ContextId"] = json!(context);
        let per_resource_only = bound
            .resource_plane
            .is_some_and(|(_, level)| level == LEVEL_PER_RESOURCE);

        if per_resource_only {
            let record = caller.ok("GetServiceQuota", scoped.clone()).await["Quota"].clone();
            assert_eq!(
                (
                    record["QuotaContext"]["ContextId"].clone(),
                    record["Value"].clone(),
                ),
                (json!(context), json!(row.value)),
                "case {case}: the record must name the resource asked for and carry this \
                 quota's published value, got {record}"
            );

            let (status, error) = caller.refused("GetServiceQuota", pair.clone()).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota raised only for an individual resource has no \
                 account-wide record"
            );
        } else {
            let record = caller.ok("GetServiceQuota", pair.clone()).await["Quota"].clone();
            assert_eq!(
                record["Value"],
                json!(row.value),
                "case {case}: the account-wide record carries this quota's published value, \
                 got {record}"
            );

            let (status, error) = caller.refused("GetServiceQuota", scoped.clone()).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota with no per-resource plane refuses a ContextId"
            );
        }

        // An increase is taken on exactly that plane, and only where the code is published
        // as adjustable at all.
        let desired = row.value.max(1.0) * 2.0;
        let mut increase = if per_resource_only { scoped } else { pair };
        increase["DesiredValue"] = json!(desired);
        if row.adjustable {
            let accepted = caller.ok("RequestServiceQuotaIncrease", increase).await;
            let requested = &accepted["RequestedQuota"];
            assert_eq!(
                (
                    requested["QuotaCode"].as_str(),
                    requested["QuotaName"].as_str(),
                    requested["DesiredValue"].as_f64(),
                ),
                (
                    Some(row.quota_code),
                    Some(row.quota_name),
                    Some(desired)
                ),
                "case {case}: the accepted request must name the quota published under the \
                 code, got {accepted}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", increase).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota the service publishes as fixed refuses an increase"
            );
        }
    }
}

/// RULE: a plane whose code a sourced binding took answers the code that binding vacated, or
/// no code at all where it vacated none — it never goes on answering the code it moved off.
#[tokio::test]
async fn a_displaced_plane_answers_the_vacated_code_or_none() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for (service_code, vacated, name) in MOVED_ONTO {
        let case = format!("{service_code}/{vacated}");
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let row = catalog
            .get(*vacated)
            .unwrap_or_else(|| panic!("case {case}: a published code answers a row, got none"));
        assert_eq!(
            row["QuotaName"],
            json!(name),
            "case {case}: expected the displaced plane under the vacated code, got {row}"
        );
        let carriers = codes_publishing(&catalog, name);
        assert_eq!(
            carriers,
            vec![&(*vacated).to_string()],
            "case {case}: the displaced plane is published under one code only, got \
             {carriers:?}"
        );
    }

    for (service_code, name) in UNPUBLISHED {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let carriers = codes_publishing(&catalog, name);
        assert!(
            carriers.is_empty(),
            "case {service_code}/{name:?}: a plane left with no code of its own is published \
             under none, got it under {carriers:?}"
        );
    }
}
