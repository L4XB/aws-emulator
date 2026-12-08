// SPDX-License-Identifier: CC0-1.0

//! The CONTENT a default-quota row publishes under its own `QuotaCode`, for the seven
//! service codes whose catalogs carried a neighbouring quota's facts, no sentence at all,
//! or no row: `codecatalyst`, `databrew`, `fms`, `fsx`, `gamelift`, `glue` and `kms`.
//!
//! THE RULE: for a `ServiceCode`, `$.Quotas` carries one row per quota AWS publishes for
//! that service, and the row published under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description`
//! of the quota AWS publishes UNDER THAT CODE — the service's own wording, never a
//! paraphrase and never another code's row. A quota is published under exactly one code,
//! and a quota whose own code no source states is published under none rather than under a
//! neighbour's, so no code may be filled with a substitute row.
//!
//! `src/state/quota_rows.rs` and `src/state/quota_rows/*.rs` carry the rule for the whole
//! catalog; this suite asserts it on the rows that were misbound, textless or absent, and
//! on the invariants that make a substitute row impossible to hide:
//!
//! * the row a code answers is the same record on all four read planes
//!   (`ListAWSDefaultServiceQuotas`, `GetAWSDefaultServiceQuota`, `ListServiceQuotas`,
//!   `GetServiceQuota`), because `QuotaCode` is the only key any of them takes;
//! * a `QuotaName` and a `Description` each belong to ONE code of a service, which is
//!   exactly what a row borrowing a neighbour's facts would break;
//! * a row published over a WINDOW is metered by the series the window counts, and a
//!   counted or measured plane publishes neither a window nor a series — so a per-second
//!   throttle can never stand in for a capacity limit;
//! * a plane left with no code of its own answers under no code at all.
//!
//! The table spans what the rule generalises over rather than one row: all seven service
//! codes; rows that answered NOTHING before beside rows that answered another quota's
//! name, value, unit or sentence; counted, measured and rate rows; `Unit` `None` beside
//! `Megabytes`; rows published as adjustable beside rows published as fixed; values from
//! half a request per second to 262 144 GiB; and sentences this service closes with a stop
//! beside one it publishes without.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of
//! each of the seven service codes, which states which quota a code publishes and the
//! members published under it; where it states a quota but not one of its members, the row
//! tables name beside the row the class the member was taken from. No value here is a
//! per-run one: a published catalog row is the same for every caller.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `walk_pages`) is the one `quota_workflow.rs` owns.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::quota_workflow::{
    client, codes_publishing, default_quotas_by_code, emulator, walk_pages, Client,
};

/// One row, as the code it is published under must report it.
struct Published {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// The sentence the row publishes, or `None` for a row whose own published sentence no
    /// source available here states, which therefore carries none.
    description: Option<&'static str>,
    /// `(PeriodValue, PeriodUnit, the `AWS/Usage` service name, the series the window
    /// counts)`, for a row AWS publishes as a RATE; `None` for a counted or measured plane.
    rate: Option<(i64, &'static str, &'static str, &'static str)>,
}

/// A counted or measured plane: published over no window and metered by no series.
const fn plane(
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    description: Option<&'static str>,
) -> Published {
    Published {
        service_code,
        quota_code,
        quota_name,
        value,
        unit,
        adjustable,
        description,
        rate: None,
    }
}

/// The rows this suite pins.
const PUBLISHED: &[Published] = &[
    // codecatalyst — two codes that answered no row at all: a counted plane whose sentence
    // this service closes with a stop, and one whose own sentence no source states, which
    // therefore publishes none.
    plane(
        "codecatalyst",
        "L-32F74AB5",
        "Comments per pull request",
        1000.0,
        "None",
        false,
        Some("The maximum number of comments per pull request."),
    ),
    plane(
        "codecatalyst",
        "L-9C14627A",
        "Workflows input artifacts per action",
        10.0,
        "None",
        false,
        None,
    ),
    // codecatalyst — a code that answered a row with no sentence, whose own sentence this
    // service publishes WITHOUT a closing stop.
    plane(
        "codecatalyst",
        "L-C5F8A35A",
        "Number of direct upstream repositories",
        10.0,
        "None",
        false,
        Some("The maximum number of direct upstream repositories for a package repository"),
    ),
    // databrew — a code that answered no row, and one that answered a row with no sentence:
    // both counted account planes, worded in this service's own sentence form.
    plane(
        "databrew",
        "L-940C8930",
        "Datasets per AWS account",
        100.0,
        "None",
        true,
        Some("The maximum number of datasets that you can create in this AWS account."),
    ),
    plane(
        "databrew",
        "L-131D2768",
        "Rulesets per dataset",
        10.0,
        "None",
        true,
        Some("The maximum number of rulesets that you can create for a dataset."),
    ),
    // fms — a code that answered a per-second API throttle now answering the policy limit
    // it publishes, and a code that answered an organization-wide list plane now answering
    // the organization's policy plane: both directions of the fault.
    plane(
        "fms",
        "L-DE1D154D",
        "Route 53 Resolver DNS Firewall rule groups per DNS Firewall policy",
        2.0,
        "None",
        true,
        Some(
            "The maximum number of Route 53 Resolver DNS Firewall rule groups that you can \
             use in a Firewall Manager DNS Firewall policy.",
        ),
    ),
    plane(
        "fms",
        "L-0B28E140",
        "Firewall Manager policies per organization per Region",
        50.0,
        "None",
        true,
        Some(
            "The maximum number of Firewall Manager policies for any pair of Region and \
             organization in AWS Organizations.",
        ),
    ),
    // fsx — a capacity plane whose value and sentence were another family's, and a code
    // that answered a per-file-system backup count now answering the capacity plane it
    // publishes.
    plane(
        "fsx",
        "L-88479C21",
        "OpenZFS SSD storage capacity",
        262_144.0,
        "None",
        true,
        Some(
            "The maximum amount of SSD storage capacity (in GiB) that you can configure for \
             all Amazon FSx for OpenZFS file systems in this account.",
        ),
    ),
    plane(
        "fsx",
        "L-736F3D6F",
        "Lustre Persistent HDD storage capacity (per file system)",
        100_800.0,
        "None",
        true,
        Some(
            "The maximum amount of HDD storage capacity (in GiB) that you can configure for \
             a single Amazon FSx for Lustre persistent file system.",
        ),
    ),
    // gamelift — a code that answered a per-API throttle now answering a MEASURED plane, in
    // the unit that plane's size is published in and as fixed, beside a counted plane that
    // answered another plane's name and limit.
    plane(
        "gamelift",
        "L-E8D8BD94",
        "Game session log file size",
        200.0,
        "Megabytes",
        false,
        Some(
            "The maximum file size (in megabytes) allowed for game session logs that are \
             uploaded to Amazon GameLift Servers at the conclusion of a game session.",
        ),
    ),
    plane(
        "gamelift",
        "L-8D885299",
        "Game server groups per region",
        20.0,
        "None",
        true,
        Some("The maximum number of game server groups allowed per region."),
    ),
    // glue — a code that answered a catalog-API throttle now answering the schema-version
    // plane it publishes, and a plane whose name and limit were understated.
    plane(
        "glue",
        "L-AD871090",
        "Number of Schema Versions.",
        10_000.0,
        "None",
        false,
        Some("The maximum number of Schema Versions per AWS Region for this account."),
    ),
    plane(
        "glue",
        "L-7DD7C33A",
        "Number of workflows",
        1000.0,
        "None",
        true,
        Some("The maximum number of workflows in your account."),
    ),
    // kms — two request rates no code answered before: one of the service's own
    // per-operation class, and the rate SHARED by the two data-key-pair operations for one
    // key spec, which is the smallest value this table spans.
    Published {
        service_code: "kms",
        quota_code: "L-BD96F100",
        quota_name: "EnableKey request rate",
        value: 5.0,
        unit: "None",
        adjustable: true,
        description: Some(
            "Maximum EnableKey requests per second. When you reach this quota, KMS rejects \
             requests for this operation for the remainder of the interval.",
        ),
        rate: Some((1, "SECOND", "KMS", "EnableKey")),
    },
    Published {
        service_code: "kms",
        quota_code: "L-AE57B391",
        quota_name: "GenerateDataKeyPair (RSA_3072) request rate",
        value: 0.5,
        unit: "None",
        adjustable: true,
        description: Some(
            "Maximum GenerateDataKeyPair (RSA_3072) requests per second. When you reach this \
             quota, KMS rejects requests for this operation for the remainder of the interval.",
        ),
        rate: Some((1, "SECOND", "KMS", "GenerateDataKeyPair (RSA_3072)")),
    },
];

/// The quotas a sourced binding DISPLACED: a quota this catalog used to publish under a
/// code the recording binds to another quota, and whose own code no source available here
/// states — so it is published under NO code of the service rather than under a
/// neighbour's.
///
/// SOURCE: the same recorded listings. Each name below is what one of the codes in
/// [`PUBLISHED`] used to answer with.
const DISPLACED: &[(&str, &str)] = &[
    ("fms", "Protocols lists per organization"),
    ("fms", "Rate of PutNotificationChannel requests"),
    ("fsx", "Lustre backups per file system"),
    ("gamelift", "Concurrent game session activations per instance"),
    ("gamelift", "Rate of DescribeFleetAttributes requests"),
    ("glue", "Rate of DeleteDatabase requests"),
];

/// Every catalog these rows belong to, keyed by `QuotaCode`, read over the wire once.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs: BTreeMap<&'static str, BTreeMap<String, Value>> = BTreeMap::new();
    for service_code in PUBLISHED
        .iter()
        .map(|row| row.service_code)
        .chain(DISPLACED.iter().map(|(service_code, _)| *service_code))
    {
        if !catalogs.contains_key(service_code) {
            catalogs.insert(
                service_code,
                default_quotas_by_code(caller, service_code).await,
            );
        }
    }
    catalogs
}

/// The `Period` and `UsageMetric` a row publishes: the window and the series it counts for
/// a rate, and neither for a counted or measured plane.
fn published_window_and_series(row: &Published) -> (Value, Value) {
    match row.rate {
        Some((period_value, period_unit, usage_service, series)) => (
            json!({"PeriodValue": period_value, "PeriodUnit": period_unit}),
            json!({
                "MetricNamespace": "AWS/Usage",
                "MetricName": "CallCount",
                "MetricStatisticRecommendation": "Sum",
                "MetricDimensions": {
                    "Service": usage_service,
                    "Resource": series,
                    "Type": "API",
                    "Class": "None",
                },
            }),
        ),
        None => (Value::Null, Value::Null),
    }
}

/// RULE: the row published under a `QuotaCode` carries that quota's own members — its name,
/// value, unit, adjustability, scope, window, series and sentence — and the default listing
/// and the code-keyed default read answer the same record.
#[tokio::test]
async fn a_row_carries_the_members_published_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-2";
    let caller = client(&engine, region);

    let catalogs = catalogs(&caller).await;
    for row in PUBLISHED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: every code this catalog publishes keeps a row, got the codes \
                     {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });

        assert_eq!(
            (
                listed["QuotaName"].as_str(),
                listed["Value"].as_f64(),
                listed["Unit"].as_str(),
                listed["Adjustable"].as_bool(),
                listed["GlobalQuota"].as_bool(),
            ),
            (
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                Some(false),
            ),
            "case {case}: expected the quota AWS publishes under this code, got {listed}"
        );
        assert_eq!(
            listed["Description"].as_str(),
            row.description,
            "case {case}: a row carries its own quota's sentence, and none where no source \
             states one, got {listed}"
        );

        let (window, series) = published_window_and_series(row);
        assert_eq!(
            listed["Period"], window,
            "case {case}: a rate is published over its own window and a counted or measured \
             plane over none, got {listed}"
        );
        assert_eq!(
            listed["UsageMetric"], series,
            "case {case}: a rate is metered by the series its window counts and a counted or \
             measured plane by none, got {listed}"
        );
        assert_eq!(
            listed["QuotaArn"],
            json!(format!(
                "arn:aws:servicequotas:{region}::{}/{}",
                row.service_code, row.quota_code
            )),
            "case {case}: a default quota's ARN names the Region and no account, got {listed}"
        );

        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            &read, listed,
            "case {case}: the code-keyed read must answer the record the listing carries, got \
             {read}"
        );
    }

    // A guard on the table above, not on the emulator: the rows must span the shapes the
    // rule holds over, or the assertions would be one shape repeated.
    let services: std::collections::BTreeSet<&str> =
        PUBLISHED.iter().map(|row| row.service_code).collect();
    let rates = PUBLISHED.iter().filter(|row| row.rate.is_some()).count();
    let fixed = PUBLISHED.iter().filter(|row| !row.adjustable).count();
    let measured = PUBLISHED.iter().filter(|row| row.unit != "None").count();
    let undescribed = PUBLISHED
        .iter()
        .filter(|row| row.description.is_none())
        .count();
    assert!(
        services.len() == 7
            && rates >= 2
            && rates < PUBLISHED.len()
            && fixed >= 2
            && measured >= 1
            && undescribed >= 1,
        "case the pinned table: expected rows spanning every service code, both kinds of \
         window, both adjustabilities, a measured unit and a row with no stated sentence, got \
         {} services, {rates} rates, {fixed} fixed, {measured} measured and {undescribed} \
         undescribed of {} rows",
        services.len(),
        PUBLISHED.len()
    );
}

/// RULE, on the APPLIED plane: while nothing is applied over it, the code resolves the same
/// quota at its published default through the applied listing and the applied read, so a
/// client that read a limit by its code reads one quota whichever plane it asks.
#[tokio::test]
async fn an_applied_read_resolves_the_same_quota_by_its_code() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    let mut applied_listings: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for row in PUBLISHED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let applied = caller.ok("GetServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaName"].as_str(),
                applied["Value"].as_f64(),
                applied["Unit"].as_str(),
                applied["Adjustable"].as_bool(),
                applied["Description"].as_str(),
            ),
            (
                Some(row.quota_name),
                Some(row.value),
                Some(row.unit),
                Some(row.adjustable),
                row.description,
            ),
            "case {case}: the applied plane resolves the same quota at its published default, \
             got {applied}"
        );

        if !applied_listings.contains_key(row.service_code) {
            let listing = walk_pages(
                &caller,
                "ListServiceQuotas",
                &json!({"ServiceCode": row.service_code}),
                "Quotas",
                None,
            )
            .await;
            applied_listings.insert(row.service_code, listing);
        }
        let served = applied_listings[row.service_code]
            .iter()
            .find(|quota| quota["QuotaCode"] == json!(row.quota_code))
            .unwrap_or_else(|| {
                panic!("case {case}: the applied listing publishes every published code")
            });
        assert_eq!(
            (served["QuotaName"].as_str(), served["Value"].as_f64()),
            (Some(row.quota_name), Some(row.value)),
            "case {case}: the applied listing names the same quota as the applied read, got \
             {served}"
        );
    }
}

/// RULE, the other half: a quota is published under exactly ONE code of its service, a
/// sentence belongs to ONE code of it, and a plane left with no code of its own is
/// published under none — which is what a row borrowing a neighbour's facts would break.
#[tokio::test]
async fn one_code_per_quota_and_none_for_a_displaced_plane() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let catalogs = catalogs(&caller).await;
    for row in PUBLISHED {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let claimants = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            claimants,
            vec![&row.quota_code.to_string()],
            "case {case}: {:?} is published under exactly one code, got {claimants:?}",
            row.quota_name
        );
    }

    for (service_code, quota_name) in DISPLACED {
        let claimants = codes_publishing(&catalogs[*service_code], quota_name);
        assert!(
            claimants.is_empty(),
            "case {service_code} {quota_name:?}: a quota whose own code no source states is \
             published under none, got {claimants:?}"
        );
    }

    // The invariant over the WHOLE catalog of each of these services, not only the pinned
    // rows: a name and a sentence each belong to one code, so a row that borrowed either
    // from a neighbour shows up here whether or not it is in the table above.
    for (service_code, catalog) in &catalogs {
        let mut by_name: BTreeMap<&str, &String> = BTreeMap::new();
        let mut by_sentence: BTreeMap<&str, &String> = BTreeMap::new();
        for (code, quota) in catalog {
            if let Some(name) = quota["QuotaName"].as_str() {
                if let Some(first) = by_name.insert(name, code) {
                    panic!(
                        "case {service_code}/{code}: a quota is published under one code, got \
                         {name:?} under {code} and under {first}"
                    );
                }
            }
            if let Some(sentence) = quota["Description"].as_str() {
                if let Some(first) = by_sentence.insert(sentence, code) {
                    panic!(
                        "case {service_code}/{code}: a published sentence belongs to one quota, \
                         got {sentence:?} under {code} and under {first}"
                    );
                }
            }
        }
    }
}
