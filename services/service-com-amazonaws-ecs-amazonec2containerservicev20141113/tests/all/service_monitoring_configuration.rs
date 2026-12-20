// SPDX-License-Identifier: CC0-1.0

//! The optional MONITORING configuration a service states, and where it is reported.
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A service's monitoring configuration is part of the workload configuration a release
//! > CAPTURES: the call that states it stores it and reports NOTHING of it back (no member of
//! > `Service` carries one), the service revision that release deployed reports it exactly as it
//! > was submitted, a service that stated none has no `monitoring` on its revision at all, and a
//! > later call that changes it releases a NEW revision carrying the new configuration while the
//! > revision already captured keeps the one it was released with.
//!
//! The docs the rows are read off:
//!
//! * `CreateServiceRequest$monitoring` / `UpdateServiceRequest$monitoring` /
//!   `ServiceRevision$monitoring`: "The optional monitoring configuration for the service, which
//!   defines the resolution for the service-level `CPUUtilization` and `MemoryUtilization`
//!   Amazon CloudWatch metrics. When not specified, Amazon ECS uses the default resolution of
//!   `60` seconds."
//! * `MetricConfiguration$metricNames`: "The list of metric names to configure. The supported
//!   metric names are `CPUUtilization` and `MemoryUtilization`", one to five of them, and
//!   `$resolutionSeconds`: "The resolution, in seconds, at which to collect the metrics. The
//!   valid values are `20` and `60`" (`smithy_query` query="shape" shape="MetricConfiguration").
//! * `ServiceRevision`: "Whenever you create or deploy a service, Amazon ECS automatically
//!   creates and captures the configuration that you're trying to deploy in the service
//!   revision."
//!
//! The rows differ along what the rule generalises over: WHICH of the two supported metrics the
//! configuration names (each alone, both in one entry, and one per entry), the RESOLUTION it
//! states for them (both published values, and a mix of the two), how many entries the list
//! carries, and a service that states no configuration at all.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct and a response that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, list, ok, register_definition, service, string};

/// The cluster every service below is created in.
const CLUSTER: &str = "monitored";

/// The two metric names a monitoring configuration may name
/// (`MetricConfiguration$metricNames`), spelled out here rather than imported so a wrong
/// constant in the implementation cannot make this suite pass.
const CPU_METRIC: &str = "CPUUtilization";
const MEMORY_METRIC: &str = "MemoryUtilization";

/// The two resolutions it may state (`MetricConfiguration$resolutionSeconds`: "The valid values
/// are `20` and `60`").
const HIGH_RESOLUTION_SECONDS: i64 = 20;
const DEFAULT_RESOLUTION_SECONDS: i64 = 60;

/// One row of the capture table: the configuration the create states, and `None` for a service
/// that states none.
struct Row {
    case: &'static str,
    monitoring: Option<Value>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a service that states no monitoring configuration",
            monitoring: None,
        },
        Row {
            case: "the high resolution for the CPU metric",
            monitoring: Some(json!({
                "metricConfigurations": [
                    { "metricNames": [CPU_METRIC], "resolutionSeconds": HIGH_RESOLUTION_SECONDS },
                ],
            })),
        },
        Row {
            case: "the high resolution for the memory metric",
            monitoring: Some(json!({
                "metricConfigurations": [
                    {
                        "metricNames": [MEMORY_METRIC],
                        "resolutionSeconds": HIGH_RESOLUTION_SECONDS,
                    },
                ],
            })),
        },
        Row {
            case: "both metrics at the high resolution, in one entry",
            monitoring: Some(json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC, MEMORY_METRIC],
                        "resolutionSeconds": HIGH_RESOLUTION_SECONDS,
                    },
                ],
            })),
        },
        Row {
            case: "one entry per metric, at either resolution",
            monitoring: Some(json!({
                "metricConfigurations": [
                    { "metricNames": [CPU_METRIC], "resolutionSeconds": HIGH_RESOLUTION_SECONDS },
                    {
                        "metricNames": [MEMORY_METRIC],
                        "resolutionSeconds": DEFAULT_RESOLUTION_SECONDS,
                    },
                ],
            })),
        },
        Row {
            case: "the default resolution, stated outright",
            monitoring: Some(json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC, MEMORY_METRIC],
                        "resolutionSeconds": DEFAULT_RESOLUTION_SECONDS,
                    },
                ],
            })),
        },
        Row {
            case: "an empty configuration, which configures nothing",
            monitoring: Some(json!({ "metricConfigurations": [] })),
        },
    ]
}

/// The ARN of the service revision the service's current rollout released, read back through
/// `DescribeServiceDeployments` — the reader whose own doc points at it.
async fn released_revision(router: &MultiServiceRouter, service_body: &Value, case: &str) -> String {
    let deployment_arn = string(service_body, "currentServiceDeployment", case);
    let body = ok(
        router,
        "DescribeServiceDeployments",
        json!({ "serviceDeploymentArns": [deployment_arn] }),
        case,
    )
    .await;
    let deployments = list(&body, "serviceDeployments", case);
    let deployment = deployments
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the rollout of the service"));
    string(&deployment["targetServiceRevision"], "arn", case)
}

/// The ONE revision `arn` names, read back through `DescribeServiceRevisions`.
async fn describe_revision(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServiceRevisions",
        json!({ "serviceRevisionArns": [arn] }),
        case,
    )
    .await;
    let failures = list(&body, "failures", case);
    assert!(
        failures.is_empty(),
        "case {case:?}: expected the revision {arn} to be described, got failures {failures:?}"
    );
    let revisions = list(&body, "serviceRevisions", case);
    revisions
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the revision {arn} to be described"))
        .clone()
}

/// Create one row's service and answer the `Service` the create reported.
async fn create_service(
    router: &MultiServiceRouter,
    name: &str,
    definition: &str,
    monitoring: Option<&Value>,
    case: &str,
) -> Value {
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": definition,
        "desiredCount": 1,
        "launchType": "EC2",
    });
    if let Some(monitoring) = monitoring {
        request["monitoring"] = monitoring.clone();
    }
    let body = ok(router, "CreateService", request, case).await;
    body["service"].clone()
}

/// What a revision must report for `monitoring`: the configuration as submitted, and nothing at
/// all for a release of a service that stated none.
fn assert_reports_monitoring(revision: &Value, expected: Option<&Value>, case: &str) {
    match expected {
        Some(expected) => assert_eq!(
            &revision["monitoring"],
            expected,
            "case {case:?}: expected the revision to carry the configuration it was released \
             with, got {revision}"
        ),
        None => assert!(
            revision["monitoring"].is_null(),
            "case {case:?}: a release of a service that stated no configuration carries none, \
             got {revision}"
        ),
    }
}

/// RULE: the create stores the configuration without reporting it, and the revision it released
/// reports it exactly as submitted.
#[tokio::test]
async fn a_release_captures_the_monitoring_configuration_it_was_submitted_with() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let family = format!("monitored-{index}");
        let name = format!("monitored-service-{index}");
        let definition = register_definition(&router, &family, case).await;
        let created = create_service(
            &router,
            &name,
            &definition,
            row.monitoring.as_ref(),
            case,
        )
        .await;

        // The create reports nothing of it: no member of `Service` carries a monitoring
        // configuration, so a client reads the resolution off the revision instead.
        assert!(
            created["monitoring"].is_null(),
            "case {case:?}: expected the create to echo no monitoring configuration, got \
             {created}"
        );

        let revision_arn = released_revision(&router, &created, case).await;
        let revision = describe_revision(&router, &revision_arn, case).await;
        assert_reports_monitoring(&revision, row.monitoring.as_ref(), case);
    }
}

/// RULE: a call that CHANGES the configuration releases a new revision carrying it, the revision
/// already captured keeps the configuration it was released with, and a call that re-states the
/// configuration the service already holds releases nothing.
#[tokio::test]
async fn an_update_that_changes_the_configuration_releases_a_revision_carrying_it() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    // The configurations an update moves the service BETWEEN, so the rows differ along which
    // direction the change goes: onto the high resolution from none, between the two
    // resolutions, and off a configuration onto the default one stated outright.
    let moves: Vec<(&str, Option<Value>, Value)> = vec![
        (
            "a service created with none, updated onto the high resolution",
            None,
            json!({
                "metricConfigurations": [
                    { "metricNames": [CPU_METRIC], "resolutionSeconds": HIGH_RESOLUTION_SECONDS },
                ],
            }),
        ),
        (
            "a service created at the default resolution, updated onto the high one",
            Some(json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC, MEMORY_METRIC],
                        "resolutionSeconds": DEFAULT_RESOLUTION_SECONDS,
                    },
                ],
            })),
            json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC, MEMORY_METRIC],
                        "resolutionSeconds": HIGH_RESOLUTION_SECONDS,
                    },
                ],
            }),
        ),
        (
            "a service created at the high resolution, updated back to the default",
            Some(json!({
                "metricConfigurations": [
                    { "metricNames": [CPU_METRIC], "resolutionSeconds": HIGH_RESOLUTION_SECONDS },
                ],
            })),
            json!({
                "metricConfigurations": [
                    {
                        "metricNames": [CPU_METRIC],
                        "resolutionSeconds": DEFAULT_RESOLUTION_SECONDS,
                    },
                ],
            }),
        ),
    ];

    for (index, (case, created_with, updated_to)) in moves.iter().enumerate() {
        let family = format!("remonitored-{index}");
        let name = format!("remonitored-service-{index}");
        let definition = register_definition(&router, &family, case).await;
        let created = create_service(
            &router,
            &name,
            &definition,
            created_with.as_ref(),
            case,
        )
        .await;
        let first_revision = released_revision(&router, &created, case).await;

        let updated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": name,
                "monitoring": updated_to,
            }),
            case,
        )
        .await;
        let updated = updated["service"].clone();
        // The update reports nothing of it either.
        assert!(
            updated["monitoring"].is_null(),
            "case {case:?}: expected the update to echo no monitoring configuration, got \
             {updated}"
        );

        let second_revision = released_revision(&router, &updated, case).await;
        assert_ne!(
            second_revision, first_revision,
            "case {case:?}: expected the change to release a new revision, got {second_revision}"
        );
        let revision = describe_revision(&router, &second_revision, case).await;
        assert_reports_monitoring(&revision, Some(updated_to), case);

        // "A service revision contains a record of the workload configuration Amazon ECS is
        // attempting to deploy": the revision the create released is that call's record, so the
        // change does not reach into it.
        let first = describe_revision(&router, &first_revision, case).await;
        assert_reports_monitoring(&first, created_with.as_ref(), case);

        // And an update that re-states the configuration the service already holds changes
        // nothing for the scheduler to roll out, so it releases no revision of its own.
        let restated = ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": name,
                "monitoring": updated_to,
            }),
            case,
        )
        .await;
        let restated_revision = released_revision(&router, &restated["service"], case).await;
        assert_eq!(
            restated_revision, second_revision,
            "case {case:?}: expected a re-stated configuration to release nothing, got \
             {restated_revision}"
        );
    }
}
