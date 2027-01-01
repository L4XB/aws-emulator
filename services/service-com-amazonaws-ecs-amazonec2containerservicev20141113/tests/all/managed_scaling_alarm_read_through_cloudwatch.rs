// SPDX-License-Identifier: CC0-1.0

//! WHICH CloudWatch read resolves the alarm Amazon ECS's managed-scaling policy is driven by.
//!
//! # The rule under test
//!
//! The alarm that policy owns is an alarm of the account like any other, so:
//!
//! > **Every CloudWatch read that resolves an alarm resolves THAT one — the read over the series
//! > it grades (`DescribeAlarmsForMetric`), the read over the name AWS gives a group's
//! > target-tracking alarms (`DescribeAlarms` under that prefix), and the read over the whole
//! > account (`DescribeAlarms` with no filter) — each reporting the very alarm the policy names,
//! > grading it against the provider's own `targetCapacity`, while the provider's managed scaling
//! > is re-targeted and while a `targetCapacity` outside the published range is refused.**
//!
//! # What this suite adds, and what it leaves to its siblings
//!
//! [`crate::managed_scaling_wiring_tracks_its_target`] owns the WIRING rule itself — that the
//! policy and its alarm state the provider's target capacity, that an in-range update moves them
//! and that a value outside the range is refused and moves nothing — and it reads the alarm
//! through the names the POLICY reports, so it begins at Amazon EC2 Auto Scaling's
//! `DescribePolicies`. Its readers are reused here rather than written again
//! ([`crate::managed_scaling_wiring_tracks_its_target::reported_policy`],
//! [`crate::managed_scaling_wiring_tracks_its_target::scale_out_alarm`]): what this suite drives
//! is only the client that never calls that service at all — the one that graphs the
//! `AWS/ECS/ManagedScaling` series or waits for its reservation alarm — and whose every route to
//! that alarm has to reach the same one.
//!
//! The rows differ along what the rule generalises over: the target capacity the provider is
//! created with, the in-range value it is re-targeted to, and the value outside the published
//! range the refusal is read with. Every row drives every route.
//!
//! Every wait here ends on the CONDITION a client polls for, never on a span of the clock.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cloudwatch, create_auto_scaling_group, create_cluster, emulator_with_ec2_and_cloudwatch, list,
    ok, poll_until, refusal, string, POLL_INTERVAL,
};
use crate::managed_scaling_wiring_tracks_its_target::{
    expected_dimensions, reported_policy, scale_out_alarm,
};

/// The series the alarm grades, spelled out here rather than imported from the implementation,
/// so a wrong constant in the implementation cannot make a row pass.
const METRIC_NAMESPACE: &str = "AWS/ECS/ManagedScaling";
const METRIC_NAME: &str = "CapacityProviderReservation";

/// The comparison the alarm that makes the policy ADD capacity grades the metric with.
const SCALE_OUT_COMPARISON: &str = "GreaterThanThreshold";

/// The prefix AWS gives the alarms of a target-tracking scaling policy on an Auto Scaling group,
/// followed by the group's own name — what a client filters `DescribeAlarms` by when it is
/// looking for the scaling alarms of one group (`TargetTracking-<group>-AlarmHigh-<id>`).
const TARGET_TRACKING_ALARM_PREFIX: &str = "TargetTracking-";

/// The error code and the sentence a `targetCapacity` outside the published range is refused
/// with: AWS's fixed text, which states the bounds and carries nothing from the request.
const CLIENT_EXCEPTION: &str = "ClientException";
const TARGET_CAPACITY_MESSAGE: &str =
    "The managed scaling target capacity value is invalid. Specify an integer greater than 0 \
     and less than or equal to 100 and try again.";

/// How many times a row looks again at an alarm that must NOT have moved after a refusal.
/// Together with the shared poll interval a window past the span an applied update takes, so an
/// unmoved threshold is one that held rather than one read before anything could have moved it.
const QUIET_LOOKS: usize = 6;

/// One row: the estate it builds, the target capacity the provider is created with, the value an
/// in-range update moves it to, and the value outside the published range that moves nothing.
struct Row {
    case: &'static str,
    cluster: &'static str,
    provider: &'static str,
    group: &'static str,
    created_with: i64,
    retarget_to: i64,
    outside: i64,
}

const ROWS: &[Row] = &[
    Row {
        case: "the top of the published range, re-targeted down",
        cluster: "mscwfull",
        provider: "mscwfullprovider",
        group: "mscw-full",
        created_with: 100,
        retarget_to: 80,
        // One step past the top of the range.
        outside: 101,
    },
    Row {
        case: "the bottom of the published range, re-targeted to the top",
        cluster: "mscwfloor",
        provider: "mscwfloorprovider",
        group: "mscw-floor",
        created_with: 1,
        retarget_to: 100,
        // The far side of the bottom of the range.
        outside: 0,
    },
];

/// WHICH CloudWatch read a reading came from — each one a route a client really takes to the
/// managed-scaling alarm without calling Amazon EC2 Auto Scaling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `DescribeAlarmsForMetric`, over the series the alarm grades: the read of a client that
    /// knows the metric it is watching and nothing else.
    ForMetric,
    /// `DescribeAlarms` filtered by the prefix AWS names a group's target-tracking alarms with.
    NamePrefix,
    /// `DescribeAlarms` over the whole account, which has to resolve this alarm like any other.
    WholeAccount,
}

/// The routes every row drives, in the order it drives them.
const ROUTES: [Route; 3] = [Route::ForMetric, Route::NamePrefix, Route::WholeAccount];

impl Route {
    /// How a row names this route in its assertions.
    fn named(self) -> &'static str {
        match self {
            Self::ForMetric => "DescribeAlarmsForMetric over the managed-scaling series",
            Self::NamePrefix => "DescribeAlarms under the target-tracking alarm name prefix",
            Self::WholeAccount => "DescribeAlarms over the whole account",
        }
    }

    /// The CloudWatch call this route makes for `row`.
    fn request(self, row: &Row) -> (&'static str, Value) {
        match self {
            Self::ForMetric => (
                "DescribeAlarmsForMetric",
                json!({
                    "Namespace": METRIC_NAMESPACE,
                    "MetricName": METRIC_NAME,
                    "Dimensions": expected_dimensions(row.provider, row.cluster)
                        .into_iter()
                        .map(|(name, value)| json!({ "Name": name, "Value": value }))
                        .collect::<Vec<Value>>(),
                }),
            ),
            Self::NamePrefix => (
                "DescribeAlarms",
                json!({
                    "AlarmNamePrefix": format!("{TARGET_TRACKING_ALARM_PREFIX}{}", row.group),
                }),
            ),
            Self::WholeAccount => ("DescribeAlarms", json!({})),
        }
    }
}

/// The scale-out alarm of `row` that `route` reports — an EMPTY document while that route
/// reports none, which is what a client polling for the wiring sees before it exists.
///
/// The alarms of every other row are in the account too, so a reading is the one alarm grading
/// THIS pair's series above its threshold.
async fn seen_through(router: &MultiServiceRouter, row: &Row, route: Route) -> Value {
    let case = row.case;
    let (operation, body) = route.request(row);
    let answered = cloudwatch(router, operation, body).await;
    let mut grading: Vec<Value> = list(&answered, "MetricAlarms", case)
        .into_iter()
        .filter(|alarm| alarm["ComparisonOperator"] == json!(SCALE_OUT_COMPARISON))
        .filter(|alarm| alarm["Namespace"] == json!(METRIC_NAMESPACE))
        .filter(|alarm| alarm["MetricName"] == json!(METRIC_NAME))
        .filter(|alarm| {
            list(alarm, "Dimensions", case)
                .into_iter()
                .map(|dimension| {
                    (
                        string(&dimension, "Name", case),
                        string(&dimension, "Value", case),
                    )
                })
                .collect::<Vec<(String, String)>>()
                == expected_dimensions(row.provider, row.cluster)
        })
        .collect();
    assert!(
        grading.len() <= 1,
        "case {case:?}: expected at most one {SCALE_OUT_COMPARISON} alarm over this pair's \
         series through {}, got {grading:?}",
        route.named()
    );
    grading.pop().unwrap_or_else(|| json!({}))
}

/// The alarm the POLICY names, read the way [`crate::managed_scaling_wiring_tracks_its_target`]
/// reads it: through Amazon EC2 Auto Scaling's `DescribePolicies` and then CloudWatch. This is
/// the alarm every route below has to reach.
async fn named_by_the_policy(router: &MultiServiceRouter, row: &Row, threshold: f64) -> Value {
    let case = row.case;
    let policy = poll_until(
        case,
        &format!("the managed policy on {} to report its alarms", row.group),
        || reported_policy(router, row.group, case),
        |reported| !list(reported, "Alarms", case).is_empty(),
    )
    .await;
    let alarms: Vec<String> = list(&policy, "Alarms", case)
        .into_iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an alarm name, got {name}"))
                .to_string()
        })
        .collect();
    let alarm = scale_out_alarm(router, &alarms, case).await;
    assert_eq!(
        alarm["Threshold"].as_f64(),
        Some(threshold),
        "case {case:?}: expected the policy's own scale-out alarm to grade against {threshold}, \
         got {alarm}"
    );
    alarm
}

/// Assert that every route resolves the alarm the policy names, grading against `threshold`.
async fn assert_every_route_reaches_it(
    router: &MultiServiceRouter,
    row: &Row,
    threshold: f64,
    what: &str,
) {
    let case = row.case;
    let named = named_by_the_policy(router, row, threshold).await;
    let wanted = string(&named, "AlarmName", case);
    for route in ROUTES {
        let reported = poll_until(
            case,
            &format!(
                "{} to report {wanted} grading {METRIC_NAMESPACE} {METRIC_NAME} against \
                 {threshold} {what}",
                route.named()
            ),
            || seen_through(router, row, route),
            |alarm| alarm["Threshold"].as_f64() == Some(threshold),
        )
        .await;
        assert_eq!(
            string(&reported, "AlarmName", case),
            wanted,
            "case {case:?} ({what}): expected {} to resolve the very alarm the policy names, \
             got {reported}",
            route.named()
        );
        assert_eq!(
            reported["AlarmArn"], named["AlarmArn"],
            "case {case:?} ({what}): expected {} to report the alarm's own ARN, got {reported}",
            route.named()
        );
        assert_eq!(
            reported["AlarmActions"], named["AlarmActions"],
            "case {case:?} ({what}): expected {} to report the policy the alarm executes, got \
             {reported}",
            route.named()
        );
    }
}

/// Re-target the provider's managed scaling to `target`.
async fn retarget(router: &MultiServiceRouter, row: &Row, target: i64) {
    ok(
        router,
        "UpdateCapacityProvider",
        json!({
            "name": row.provider,
            "autoScalingGroupProvider": {
                "managedScaling": { "status": "ENABLED", "targetCapacity": target },
            },
        }),
        row.case,
    )
    .await;
}

/// THE RULE: every CloudWatch read resolves the managed-scaling scale-out alarm the policy names
/// — as created, after an in-range re-target, and across a refused one.
#[tokio::test]
async fn the_managed_scaling_alarm_is_resolved_by_every_cloudwatch_read() {
    let router = emulator_with_ec2_and_cloudwatch();

    for row in ROWS {
        let case = row.case;
        create_auto_scaling_group(&router, row.group, case).await;
        create_cluster(&router, row.cluster, case).await;
        ok(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "autoScalingGroupArn": row.group,
                    "managedScaling": {
                        "status": "ENABLED",
                        "targetCapacity": row.created_with,
                    },
                    "managedTerminationProtection": "DISABLED",
                },
            }),
            case,
        )
        .await;
        ok(
            &router,
            "PutClusterCapacityProviders",
            json!({
                "cluster": row.cluster,
                "capacityProviders": [row.provider],
                "defaultCapacityProviderStrategy": [],
            }),
            case,
        )
        .await;

        #[allow(clippy::cast_precision_loss)]
        let created = row.created_with as f64;
        assert_every_route_reaches_it(&router, row, created, "as created").await;

        // The series the alarm grades is one CloudWatch LISTS for this pair, which is how a
        // client watching the namespace finds it in the first place.
        let listed = cloudwatch(
            &router,
            "ListMetrics",
            json!({ "Namespace": METRIC_NAMESPACE, "MetricName": METRIC_NAME }),
        )
        .await;
        let of_this_pair: Vec<Value> = list(&listed, "Metrics", case)
            .into_iter()
            .filter(|metric| {
                list(metric, "Dimensions", case)
                    .into_iter()
                    .map(|dimension| {
                        (
                            string(&dimension, "Name", case),
                            string(&dimension, "Value", case),
                        )
                    })
                    .collect::<Vec<(String, String)>>()
                    == expected_dimensions(row.provider, row.cluster)
            })
            .collect();
        assert_eq!(
            of_this_pair.len(),
            1,
            "case {case:?}: expected CloudWatch to list the managed-scaling series of this pair \
             exactly once, got {of_this_pair:?}"
        );

        // An in-range update moves the alarm every route reaches.
        retarget(&router, row, row.retarget_to).await;
        #[allow(clippy::cast_precision_loss)]
        let retargeted = row.retarget_to as f64;
        assert_every_route_reaches_it(&router, row, retargeted, "after the update").await;

        // A target capacity OUTSIDE the published range is refused and moves none of them — not
        // at the next read, and not later either.
        let (code, message) = refusal(
            &router,
            "UpdateCapacityProvider",
            json!({
                "name": row.provider,
                "autoScalingGroupProvider": {
                    "managedScaling": { "status": "ENABLED", "targetCapacity": row.outside },
                },
            }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, TARGET_CAPACITY_MESSAGE),
            "case {case:?}: expected {} to be refused with the range sentence",
            row.outside
        );
        for look in 0..QUIET_LOOKS {
            for route in ROUTES {
                let held = seen_through(&router, row, route).await;
                assert_eq!(
                    held["Threshold"].as_f64(),
                    Some(retargeted),
                    "case {case:?}: look {look} after refusing {}: expected {} to still report \
                     the alarm grading against {retargeted}, got {held}",
                    row.outside,
                    route.named()
                );
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert_every_route_reaches_it(&router, row, retargeted, "after the refusal").await;
    }
}
