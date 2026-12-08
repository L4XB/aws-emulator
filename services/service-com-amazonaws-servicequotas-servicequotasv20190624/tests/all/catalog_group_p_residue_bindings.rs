// SPDX-License-Identifier: CC0-1.0

//! A `QuotaCode` a service publishes answers a row of ITS OWN quota, asserted over the
//! codes of the `quicksight` and `redshift` catalogs whose quota a source names.
//!
//! The rule: for a given `ServiceCode`, every `QuotaCode` the service publishes resolves to
//! a row carrying the `QuotaName`, `Value`, `Unit`, `Adjustable`, `Period`, `UsageMetric` and
//! `Description` of the quota published UNDER THAT CODE — never a neighbouring quota's — and
//! one code carries one quota. So each row pinned here is asserted:
//!
//! * through `ListAWSDefaultServiceQuotas`, where its code appears exactly once;
//! * through the single `GetAWSDefaultServiceQuota` read, which returns the SAME record;
//! * through `GetServiceQuota`, so a client that read the code out of the default catalog
//!   resolves the value in force under the same key;
//! * through the quota's NAME, which is published under that one code and no other;
//! * through `RequestServiceQuotaIncrease`, the client-visible consequence of `Adjustable`:
//!   a row published as a hard limit refuses an increase, an adjustable one records it.
//!
//! SOURCE: the recorded default-quota listing of each of the two service codes for which
//! `QuotaCode` names which quota and for the `QuotaName`, `Value`, `Unit`, `Adjustable` and
//! `Description` it publishes under it, as `src/state/quota_rows/{quicksight,redshift}.rs`
//! carries them. A member that listing does not state is a choice of this catalog rather
//! than a published fact, so a row leaves it out of the pinning ([`Sentence::Unsourced`])
//! and this suite asserts nothing about it.
//!
//! The table spans the class rather than one recording's row: two services; a counted
//! resource plane beside planes measured in megabytes, a retention counted in DAYS and a
//! length counted in CHARACTERS; `None` beside `Megabytes` units; an adjustable row beside
//! hard limits; and limits from 4 to 50 000.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`) is the
//! one `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{client, codes_publishing, default_quotas_by_code, emulator};

/// What a row publishes for `Description`.
enum Sentence {
    /// AWS's own published sentence, verbatim.
    Published(&'static str),
    /// AWS publishes a sentence for this quota that no source available here states, so the
    /// row words one in its service's own voice: a choice of this catalog rather than a
    /// published fact, which this suite therefore does not pin.
    Unsourced,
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
}

/// The rows this suite pins.
fn rows() -> Vec<Row> {
    vec![
        // quicksight — the DAYS a pinned or in-folder conversation's history is retained
        // for, the SIZE one file attachment may reach and the LENGTH a custom agent's
        // instructions may run to: three planes whose code, name and limit the recorded
        // listing states and whose sentence it does not, so each publishes the wording of
        // its own class and this suite pins everything but that.
        Row {
            service_code: "quicksight",
            quota_code: "L-197D9B71",
            quota_name: "Pinned and in-folder conversation history retention in days",
            value: 750.0,
            unit: "None",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-1BEE4AC3",
            quota_name: "Maximum file attachment size",
            value: 50.0,
            unit: "Megabytes",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-FDFAC9CF",
            quota_name: "Maximum custom agent instruction length",
            value: 50_000.0,
            unit: "None",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        // quicksight — the two rows whose quota was already published under its own code and
        // whose SENTENCE the recorded listing states: an index's data capacity, published as
        // a hard limit, and the automation's credentials, published as adjustable and worded
        // without a closing period.
        Row {
            service_code: "quicksight",
            quota_code: "L-2EDD261C",
            quota_name: "Maximum total data capacity of an index",
            value: 60_000.0,
            unit: "Megabytes",
            adjustable: false,
            sentence: Sentence::Published(
                "The maximum total data capacity in megabytes (MBs) of an index.",
            ),
        },
        Row {
            service_code: "quicksight",
            quota_code: "L-29203CBA",
            quota_name: "Amazon Quick Automate Maximum Credentials",
            value: 200.0,
            unit: "None",
            adjustable: true,
            sentence: Sentence::Published(
                "Maximum number of credentials allowed across all Automation Groups in \
                 Amazon Quick Automate",
            ),
        },
        // redshift — the SNAPSHOT plane of the account, the one plane of this set the
        // service publishes as adjustable, with the sentence it words a plane of the
        // account's Region in.
        Row {
            service_code: "redshift",
            quota_code: "L-2E428669",
            quota_name: "Snapshots",
            value: 700.0,
            unit: "None",
            adjustable: true,
            sentence: Sentence::Published(
                "The maximum number of snapshots for this account in the current AWS Region.",
            ),
        },
        // redshift — a plane MEASURED in megabytes rather than counted, and the TABLE planes
        // of two further cluster node types: hard limits of the load path and of the node
        // type whose sentences this catalog words after their sourced siblings.
        Row {
            service_code: "redshift",
            quota_code: "L-4D30B127",
            quota_name: "Single row size when loading by COPY",
            value: 4.0,
            unit: "Megabytes",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        Row {
            service_code: "redshift",
            quota_code: "L-986F545D",
            quota_name: "Tables for large cluster node type",
            value: 9900.0,
            unit: "None",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        Row {
            service_code: "redshift",
            quota_code: "L-7438E5E3",
            quota_name: "Tables for xlplus cluster node type with a multiple-node cluster",
            value: 20_000.0,
            unit: "None",
            adjustable: false,
            sentence: Sentence::Unsourced,
        },
        // redshift — the CONNECTIONS an RA3 cluster may carry, whose sentence the recorded
        // listing words around the CLUSTER rather than its nodes.
        Row {
            service_code: "redshift",
            quota_code: "L-7CB1CC00",
            quota_name: "Maximum number of connections for RA3 nodes",
            value: 2000.0,
            unit: "None",
            adjustable: false,
            sentence: Sentence::Published("The maximum number of connections to an RA3 cluster."),
        },
    ]
}

/// The members of `quota` this suite pins, as one comparable value.
fn pinned_members(quota: &Value) -> Value {
    json!({
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "GlobalQuota": quota["GlobalQuota"],
    })
}

/// What the pinned members of `row` must read.
fn expected_members(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "GlobalQuota": false,
    })
}

/// Every pinned code resolves to its own quota's row in the published catalog, and the
/// quota it publishes is published under that one code and no other.
#[tokio::test]
async fn a_published_code_resolves_to_its_own_quota_in_the_listing() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region and the rule is about the
    // catalog rather than about one Region's view of it.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in ["quicksight", "redshift"] {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let quota = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got \
                         none among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });

                assert_eq!(
                    pinned_members(quota),
                    expected_members(row),
                    "case {case}: expected the quota published under this code, got {quota}"
                );
                assert_eq!(
                    quota["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS default quota's ARN names the Region, the service \
                     code and the quota code, got {quota}"
                );
                match row.sentence {
                    Sentence::Published(sentence) => assert_eq!(
                        quota["Description"],
                        json!(sentence),
                        "case {case}: expected AWS's published sentence, got {quota}"
                    ),
                    // The published sentence is not among the data available here, so the row
                    // words one of its own class: nothing to assert but that it reads as a
                    // sentence of this service rather than as an empty member.
                    Sentence::Unsourced => assert!(
                        quota["Description"].as_str().is_some_and(|sentence| {
                            sentence.len() > 10 && sentence.len() <= 350
                        }),
                        "case {case}: a row publishes a sentence within the modelled length, \
                         got {quota}"
                    ),
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );
            }
        }
    }
}

/// The single read and the applied read resolve the same key: a client that read a code out
/// of the default catalog reads the record back, and reads the value in force under it.
#[tokio::test]
async fn the_single_and_applied_reads_resolve_the_same_code() {
    let engine = emulator();
    let region = "ap-northeast-1";
    let caller = client(&engine, region);

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let default = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            pinned_members(&default),
            expected_members(&row),
            "case {case}: the single read returns the quota published under the code, got \
             {default}"
        );

        let listed = default_quotas_by_code(&caller, row.service_code).await;
        assert_eq!(
            listed.get(row.quota_code),
            Some(&default),
            "case {case}: the listing carries the record the single read returned, got {:?}",
            listed.get(row.quota_code)
        );

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaCode"].clone(),
                applied["QuotaName"].clone(),
                applied["Value"].clone()
            ),
            (
                json!(row.quota_code),
                json!(row.quota_name),
                json!(row.value)
            ),
            "case {case}: the applied read resolves the same quota at its default value, got \
             {applied}"
        );
    }
}

/// `Adjustable` governs whether an increase can be asked for the code at all: a row this
/// service publishes as a hard limit refuses one, an adjustable row records it.
#[tokio::test]
async fn adjustability_governs_whether_an_increase_is_accepted() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let request = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the refusal under test is the adjustability
            // one rather than the "not above the value in force" one.
            "DesiredValue": row.value * 2.0,
        });

        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", request).await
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
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", request).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}
