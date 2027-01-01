// SPDX-License-Identifier: CC0-1.0

//! The MEMBERS a published default-quota row carries, for the appliance, private-CA-enrolment,
//! computing, personalization, speech, infrastructure-template, recycle-bin and private-re:Post
//! catalogs — and for two catalogs outside that set, because the rule is the catalog's rather
//! than these codes'.
//!
//! THE RULE: a `QuotaCode` a service publishes answers ONE quota, and the row it answers carries
//! every member AWS publishes under that code — `QuotaName`, `Value`, `Unit`, `Adjustable`,
//! `GlobalQuota`, `Period`, `UsageMetric` and `Description`. So:
//!
//! * no reader drops a member: the record `ListAWSDefaultServiceQuotas` serves, the one
//!   `GetAWSDefaultServiceQuota` serves for the same code, and the applied record
//!   `ListServiceQuotas` / `GetServiceQuota` serve carry the same published members, because all
//!   four project ONE seeded row;
//! * a row whose quota AWS describes publishes that sentence rather than nothing, and
//! * the sentence a row publishes is its OWN: two codes of one service never answer the same
//!   text, because a sentence shared with a neighbour describes the neighbour's quota.
//!
//! A client that reads a limit through one operation and its description through another sees one
//! quota either way, which is the fault this suite exists to catch: a dropped `Description` makes
//! a quota AWS describes look undescribed, and a sentence borrowed from the row beside it states
//! another quota's fact under this code.
//!
//! SOURCE: `smithy_query(query="shape", shape="ServiceQuota")` for the members a row carries and
//! the `@length 0..350` bound on `Description`; AWS's published default-quota data for each
//! `ServiceCode` (what `aws service-quotas list-aws-default-service-quotas --service-code <code>`
//! reports), as `src/state/quota_rows/<code>.rs` cites it, for which codes publish a sentence at
//! all.
//!
//! The harness (`client`, `default_quotas_by_code`, `emulator`, `walk_pages`,
//! `DESCRIPTION_MAX_LENGTH`) is the one `quota_workflow.rs` owns, so this suite keeps no second
//! copy of it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, default_quotas_by_code, emulator, walk_pages, Client, DESCRIPTION_MAX_LENGTH,
};

/// The catalogs this suite reads: the eight the appliance-through-private-re:Post bundle covers,
/// and two from other families — the rule is the catalog's, not these codes'.
const SERVICES: &[&str] = &[
    "panorama",
    "pca-connector-scep",
    "pcs",
    "personalize",
    "polly",
    "proton",
    "rbin",
    "repostspace",
    "appmesh",
    "apprunner",
];

/// The rows of those catalogs that publish NO sentence: a quota whose own published text, and
/// whose class's wording, no source available here states carries none rather than a sentence
/// worded in this emulator. Every OTHER row publishes one.
///
/// SOURCE: `src/state/quota_rows/personalize.rs`, whose training plane is the one row of these
/// catalogs that is published with neither its own sentence nor a sentence of its class — this
/// service words a sentence for its RATE rows only, and a count is another shape.
const ROWS_WITH_NO_PUBLISHED_SENTENCE: &[(&str, &str)] = &[("personalize", "L-E30A1A43")];

/// The members a published row carries, read off a served record — everything the catalog
/// publishes, and nothing a reader adds of its own (the ARN a default record carries differs
/// from the applied one's, and the applied level belongs to the increase rather than to the
/// published quota).
fn published_members(record: &Value) -> Value {
    json!({
        "ServiceCode": record["ServiceCode"],
        "ServiceName": record["ServiceName"],
        "QuotaCode": record["QuotaCode"],
        "QuotaName": record["QuotaName"],
        "Value": record["Value"],
        "Unit": record["Unit"],
        "Adjustable": record["Adjustable"],
        "GlobalQuota": record["GlobalQuota"],
        "Period": record.get("Period").cloned().unwrap_or(Value::Null),
        "UsageMetric": record.get("UsageMetric").cloned().unwrap_or(Value::Null),
        "Description": record.get("Description").cloned().unwrap_or(Value::Null),
    })
}

/// The applied records of one service code, keyed by `QuotaCode`: the value in force for each
/// published quota, which with no increase asked for is the published default.
async fn applied_quotas_by_code(caller: &Client, service_code: &str) -> BTreeMap<String, Value> {
    let listed = walk_pages(
        caller,
        "ListServiceQuotas",
        &json!({"ServiceCode": service_code}),
        "Quotas",
        Some(100),
    )
    .await;
    listed
        .into_iter()
        .map(|quota| {
            (
                quota["QuotaCode"].as_str().unwrap_or_default().to_string(),
                quota,
            )
        })
        .collect()
}

/// RULE: every reader of a published quota serves the SAME members, because all of them project
/// one seeded row — so a member present in the published default is never dropped on the way to
/// one of them.
#[tokio::test]
async fn every_reader_serves_the_same_published_members() {
    let engine = emulator();
    let caller = client(&engine, "us-west-2");

    let mut checked = 0_usize;
    for service_code in SERVICES {
        let defaults = default_quotas_by_code(&caller, service_code).await;
        assert!(
            !defaults.is_empty(),
            "case {service_code}: a code AWS publishes quotas for answers rows, got none"
        );
        let applied = applied_quotas_by_code(&caller, service_code).await;

        for (quota_code, listed) in &defaults {
            let case = format!("{service_code}/{quota_code}");
            let wanted = published_members(listed);

            for (operation, record) in [
                (
                    "GetAWSDefaultServiceQuota",
                    caller
                        .ok(
                            "GetAWSDefaultServiceQuota",
                            json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
                        )
                        .await["Quota"]
                        .clone(),
                ),
                (
                    "GetServiceQuota",
                    caller
                        .ok(
                            "GetServiceQuota",
                            json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
                        )
                        .await["Quota"]
                        .clone(),
                ),
                (
                    "ListServiceQuotas",
                    applied.get(quota_code.as_str()).cloned().unwrap_or_else(|| {
                        panic!(
                            "case {case}: the applied listing carries every published quota, got \
                             {:?}",
                            applied.keys().collect::<Vec<_>>()
                        )
                    }),
                ),
            ] {
                assert_eq!(
                    published_members(&record),
                    wanted,
                    "case {case} through {operation}: expected the members published under this \
                     code, got {record}"
                );
            }
            checked += 1;
        }
    }

    assert!(
        checked > 40,
        "expected the rule to be read over every row of these catalogs, got {checked}"
    );
}

/// RULE: a row whose quota AWS describes publishes that sentence — and publishes its OWN, never
/// the one a neighbouring code's quota is described by.
#[tokio::test]
async fn every_row_publishes_its_own_sentence() {
    let engine = emulator();
    let caller = client(&engine, "eu-central-1");

    let expected_silent: BTreeSet<(String, String)> = ROWS_WITH_NO_PUBLISHED_SENTENCE
        .iter()
        .map(|(service_code, quota_code)| (service_code.to_string(), quota_code.to_string()))
        .collect();
    let mut silent: BTreeSet<(String, String)> = BTreeSet::new();

    for service_code in SERVICES {
        let defaults = default_quotas_by_code(&caller, service_code).await;
        let mut sentences: BTreeMap<String, String> = BTreeMap::new();

        for (quota_code, quota) in &defaults {
            let case = format!("{service_code}/{quota_code}");
            let Some(sentence) = quota["Description"].as_str() else {
                silent.insert((service_code.to_string(), quota_code.clone()));
                continue;
            };

            assert!(
                !sentence.trim().is_empty() && sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                "case {case}: a published sentence is text within the modelled bound, got {} \
                 characters: {sentence:?}",
                sentence.chars().count()
            );

            if let Some(neighbour) = sentences.insert(sentence.to_string(), quota_code.clone()) {
                panic!(
                    "case {case}: a row publishes its own sentence, got the one {neighbour} \
                     publishes too: {sentence:?}"
                );
            }
        }
    }

    assert_eq!(
        silent, expected_silent,
        "case catalog: exactly the rows whose sentence no source states publish none"
    );
}
