// SPDX-License-Identifier: CC0-1.0

//! A default-quota row reports the quota its OWN `QuotaCode` publishes.
//!
//! THE RULE: in `ListAWSDefaultServiceQuotas` and `GetAWSDefaultServiceQuota` the
//! `QuotaCode` is the row's identity, so the `QuotaName`, `Value`, `Unit`, `Adjustable`,
//! `Period`, `UsageMetric` and `Description` a row carries are the ones AWS publishes UNDER
//! THAT CODE and never a neighbouring quota's
//! (`smithy_query(query="shape", shape="ServiceQuota")`: `QuotaCode` "Specifies the quota
//! identifier", with the other members describing that same quota). A client resolves a
//! limit by the code alone, so a row whose members belong to another quota answers the
//! wrong limit, and the plane that row used to carry must stop answering the code it moved
//! off.
//!
//! The table spans what the rule generalises over rather than repeating one service's rows:
//! five service codes, and rows of every shape this catalog publishes — a counted plane of a
//! Region, a length and a size counted in `None` and in `Bytes`, the two halves of one sized
//! pair, a burst MULTIPLIER with neither window nor series, a concurrency plane, an
//! ADJUSTABLE and a FIXED counted plane of the same service, a plane metered over the
//! five-minute resource-count window and a plane metered with no window of its own. Each is
//! read through the listing AND through the code-keyed
//! single read, because a client reaches a quota either way.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`) is the one
//! `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{client, default_quotas_by_code, emulator};

/// The `UsageMetric` a row publishes, where it publishes one: the `AWS/Usage` display name
/// of the service and the `Resource` dimension of the plane counted.
struct Metered {
    usage_service: &'static str,
    resource: &'static str,
}

/// One row, pinned member for member under the code AWS publishes it under.
struct Row {
    service_code: &'static str,
    quota_code: &'static str,
    quota_name: &'static str,
    value: f64,
    unit: &'static str,
    adjustable: bool,
    /// `Period`, for a row AWS publishes one for.
    period: Option<(i64, &'static str)>,
    metric: Option<Metered>,
}

/// The rows this suite pins.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of the five service codes,
/// which state which quota each code publishes and the members it publishes under it.
const ROWS: &[Row] = &[
    // A counted plane of a Region, published as fixed and metered by no series.
    Row {
        service_code: "apigateway",
        quota_code: "L-B97207D0",
        quota_name: "Edge-optimized APIs",
        value: 120.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // A LENGTH plane, counted in the `None` this service publishes a length in rather than
    // in a unit of its own.
    Row {
        service_code: "apigateway",
        quota_code: "L-A7033131",
        quota_name: "Regional API URL Length",
        value: 10_240.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // The two halves of ONE sized pair, published per API type in BYTES and at limits of
    // their own: the same plane measured on two different API types is two quotas, each
    // under its own code.
    Row {
        service_code: "apigateway",
        quota_code: "L-20D165D9",
        quota_name: "Maximum Combined Header Size for HTTP APIs",
        value: 10_240.0,
        unit: "Bytes",
        adjustable: false,
        period: None,
        metric: None,
    },
    Row {
        service_code: "apigateway",
        quota_code: "L-ED2CA6A0",
        quota_name: "Maximum Combined Header Size for REST APIs",
        value: 20_480.0,
        unit: "Bytes",
        adjustable: false,
        period: None,
        metric: None,
    },
    // A burst MULTIPLIER: a factor on one API's replenishment rate, so it publishes neither
    // a window nor a series.
    Row {
        service_code: "athena",
        quota_code: "L-722F8D5C",
        quota_name: "Burst multiplier quota for StartQueryExecution API",
        value: 5.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // A CONCURRENCY plane, counted in `None`.
    Row {
        service_code: "athena",
        quota_code: "L-5A8D5237",
        quota_name: "Apache Spark DPU concurrency",
        value: 160.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // Two counted planes of ONE service published the opposite way round on adjustability:
    // the images of a repository may be raised, the parts of a layer may not.
    Row {
        service_code: "ecr",
        quota_code: "L-03A36CE1",
        quota_name: "Images per repository",
        value: 100_000.0,
        unit: "None",
        adjustable: true,
        period: None,
        metric: None,
    },
    Row {
        service_code: "ecr",
        quota_code: "L-EF8F6F4E",
        quota_name: "Layer parts",
        value: 4200.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // A plane CloudWatch publishes a resource count for, over the five-minute window those
    // counts are published on.
    Row {
        service_code: "ecr",
        quota_code: "L-CFEB8E8D",
        quota_name: "Registered repositories",
        value: 100_000.0,
        unit: "None",
        adjustable: true,
        period: Some((5, "MINUTE")),
        metric: Some(Metered {
            usage_service: "ECR",
            resource: "RepositoryCount",
        }),
    },
    // Two counted planes of a FILE SYSTEM, both published as fixed and metered by no
    // series: a lock plane counted across pairs, and the links to one file.
    Row {
        service_code: "elasticfilesystem",
        quota_code: "L-C8C0D2A0",
        quota_name: "Locks across unique file/process pairs",
        value: 65_536.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    Row {
        service_code: "elasticfilesystem",
        quota_code: "L-A139E5A7",
        quota_name: "File hard links",
        value: 177.0,
        unit: "None",
        adjustable: false,
        period: None,
        metric: None,
    },
    // A plane counted inside ONE balancer: metered by its own resource count, with no
    // window.
    Row {
        service_code: "elasticloadbalancing",
        quota_code: "L-CE3125E5",
        quota_name: "Registered Instances per Classic Load Balancer",
        value: 1000.0,
        unit: "None",
        adjustable: true,
        period: None,
        metric: Some(Metered {
            usage_service: "Elastic Load Balancing",
            resource: "RegisteredInstancesPerClassicLoadBalancer",
        }),
    },
    // A per-Region plane metered over the five-minute resource-count window, under the
    // `Resource` dimension the recorded listing states for it.
    Row {
        service_code: "elasticloadbalancing",
        quota_code: "L-643C34F9",
        quota_name: "Proxies per Region",
        value: 25.0,
        unit: "None",
        adjustable: true,
        period: Some((5, "MINUTE")),
        metric: Some(Metered {
            usage_service: "Elastic Load Balancing",
            resource: "Proxy",
        }),
    },
];

/// The planes these bindings DISPLACED, each named as this catalog had published it: a
/// displaced plane never goes on answering the code it moved off, because that code now
/// names another quota.
const DISPLACED: &[(&str, &str, &str)] = &[
    ("apigateway", "Tags per API stage", "L-B97207D0"),
    (
        "apigateway",
        "WebSocket idle connection timeout",
        "L-A7033131",
    ),
    ("athena", "Burst multiplier quota for GetWorkGroup API", "L-722F8D5C"),
    ("athena", "DML query timeout", "L-5A8D5237"),
    ("ecr", "Layer parts per image layer", "L-03A36CE1"),
    ("ecr", "Rate of DeleteRepository requests", "L-EF8F6F4E"),
    (
        "elasticfilesystem",
        "Rate of DescribeMountTargets requests",
        "L-C8C0D2A0",
    ),
    (
        "elasticfilesystem",
        "Rate of DeleteFileSystem requests",
        "L-A139E5A7",
    ),
    (
        "elasticloadbalancing",
        "Targets per target group per Network Load Balancer",
        "L-CE3125E5",
    ),
];

/// The members a row publishes, as both reads report them.
fn served_members(quota: &Value) -> Value {
    json!({
        "QuotaName": quota["QuotaName"],
        "Value": quota["Value"],
        "Unit": quota["Unit"],
        "Adjustable": quota["Adjustable"],
        "Period": quota["Period"],
        "UsageMetric": quota["UsageMetric"],
    })
}

/// The members the table says the row publishes.
fn expected_members(row: &Row) -> Value {
    json!({
        "QuotaName": row.quota_name,
        "Value": row.value,
        "Unit": row.unit,
        "Adjustable": row.adjustable,
        "Period": match row.period {
            Some((period_value, period_unit)) => {
                json!({"PeriodValue": period_value, "PeriodUnit": period_unit})
            }
            None => Value::Null,
        },
        "UsageMetric": match &row.metric {
            Some(metered) => json!({
                "MetricNamespace": "AWS/Usage",
                "MetricName": "ResourceCount",
                "MetricStatisticRecommendation": "Maximum",
                "MetricDimensions": {
                    "Service": metered.usage_service,
                    "Class": "None",
                    "Resource": metered.resource,
                    "Type": "Resource",
                },
            }),
            None => Value::Null,
        },
    })
}

#[tokio::test]
async fn a_row_reports_the_quota_its_own_code_publishes() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-2");

    let mut service_code = "";
    let mut catalog = Default::default();
    for row in ROWS {
        if service_code != row.service_code {
            service_code = row.service_code;
            catalog = default_quotas_by_code(&caller, service_code).await;
        }
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
            panic!("case {case}: expected the catalog to publish a row under this code")
        });
        assert_eq!(
            served_members(listed),
            expected_members(row),
            "case {case}: expected the members published under this code, got {listed}"
        );
        assert!(
            listed["Description"]
                .as_str()
                .is_some_and(|sentence| !sentence.is_empty()),
            "case {case}: a published quota carries its own sentence, got {listed}"
        );

        // The code-keyed single read answers the same record: the code is the only key it
        // takes.
        let read = caller
            .ok(
                "GetAWSDefaultServiceQuota",
                json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code}),
            )
            .await["Quota"]
            .clone();
        assert_eq!(
            served_members(&read),
            expected_members(row),
            "case {case}: the single read answers the quota this code publishes, got {read}"
        );

        // One quota, one code: no other row of the service answers this row's plane.
        let holders: Vec<&String> = catalog
            .iter()
            .filter(|(_, quota)| quota["QuotaName"] == json!(row.quota_name))
            .map(|(code, _)| code)
            .collect();
        assert_eq!(
            holders,
            vec![row.quota_code],
            "case {case}: expected the plane under exactly its own code, got {holders:?}"
        );
    }
}

#[tokio::test]
async fn a_displaced_plane_leaves_the_code_it_moved_off() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");

    let mut service_code = "";
    let mut catalog = Default::default();
    for (row_service_code, quota_name, vacated) in DISPLACED {
        if service_code != *row_service_code {
            service_code = row_service_code;
            catalog = default_quotas_by_code(&caller, service_code).await;
        }
        let case = format!("{row_service_code} {quota_name:?}");
        let holders: Vec<&String> = catalog
            .iter()
            .filter(|(_, quota)| quota["QuotaName"] == json!(quota_name))
            .map(|(code, _)| code)
            .collect();
        assert!(
            holders.iter().all(|code| code.as_str() != *vacated),
            "case {case}: the plane must not answer {vacated}, which now names another \
             quota, got {holders:?}"
        );
        assert!(
            holders.len() <= 1,
            "case {case}: a plane answers one code at most, got {holders:?}"
        );
    }
}
