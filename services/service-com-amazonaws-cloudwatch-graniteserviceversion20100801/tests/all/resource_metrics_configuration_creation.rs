// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `CreateResourceMetricsConfiguration`: the ONE configuration a resource
//! can have, the second create that is refused because it already has one, and the resource type
//! that can have none at all.
//!
//! The rule under test: a resource whose detailed metrics this service collects has at most one
//! resource metrics configuration, created under the ARN of that resource with the metric
//! selection the request carried and one instant as both its creation and its update instant;
//! a create for a resource that already has one leaves that configuration exactly as it was and
//! is refused as a conflict, and a create for a resource no detailed metrics are collected for is
//! refused as a fault of the request before anything is written.
//!
//! Every table row is a distinct input along what that rule generalises over — the service and
//! resource type the ARN names, the partition and Region it names them in, which separator its
//! resource part uses, how many metric names the selection lists, and whether a selection is
//! present — and the covered kinds are iterated off the catalog this service publishes
//! (`state::DETAILED_METRIC_RESOURCE_TYPES`), so no row is the single case the suite was written
//! around. What each create left behind is asserted where a client sees it: through
//! `GetResourceMetricsConfiguration`, the reader that reports this store.

use crate::harness::{
    build_router_with_engine, call, call_in_query_mode, call_in_region, error_code, error_message,
    now_secs,
};
use crate::resource_metrics_configurations::{read, reported, ACCOUNT, UNSUPPORTED_RESOURCE_TYPE};
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use smithy_server_runtime::MultiServiceRouter;

/// The header a query-compatible client reads the legacy code and the fault side from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The legacy report of the request-validation class.
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The shape id a body names the conflict this service's own API declares under — the fully
/// qualified id of the modelled `ConflictException`, in this service's versioned package.
const CONFLICT_SHAPE_ID: &str = "com.amazonaws.cloudwatch.v2010_08_01#ConflictException";

/// The ARN of one resource of the kind `(vendor, resource_type)` names, in `partition` and
/// `region`, written with `separator` between the resource type and the id.
///
/// The form the sibling coverage suite builds an ARN of a covered kind in, widened with the
/// PARTITION, because what a create records is keyed by the whole ARN.
fn resource_arn(
    partition: &str,
    vendor: &str,
    region: &str,
    resource_type: &str,
    separator: char,
    id: &str,
) -> String {
    format!("arn:{partition}:{vendor}:{region}:{ACCOUNT}:{resource_type}{separator}{id}")
}

/// Create the configuration of `resource_arn`, carrying `include_metrics` as its one metric
/// selection when the case states one, and answer the HTTP status and body.
async fn create(
    router: &MultiServiceRouter,
    resource_arn: &str,
    include_metrics: Option<&[&str]>,
) -> (u16, Value) {
    call(router, "CreateResourceMetricsConfiguration", &request(resource_arn, include_metrics)).await
}

/// The request body of such a create: an omitted selection is omitted, which is not the same
/// request as an empty one.
fn request(resource_arn: &str, include_metrics: Option<&[&str]>) -> Value {
    match include_metrics {
        None => json!({"ResourceArn": resource_arn}),
        Some(names) => json!({
            "ResourceArn": resource_arn,
            "MetricSelections": [{"IncludeMetrics": names}],
        }),
    }
}

/// The metric selections a reported configuration carries, as the names of each selection.
fn selections_of(configuration: &Value) -> Option<Vec<Vec<String>>> {
    configuration.get("MetricSelections").map(|reported| {
        reported
            .as_array()
            .expect("the metric selections are reported as an array")
            .iter()
            .map(|selection| {
                selection
                    .get("IncludeMetrics")
                    .and_then(Value::as_array)
                    .expect("a selection names the metrics it includes")
                    .iter()
                    .map(|name| {
                        name.as_str()
                            .expect("a metric name is reported as text")
                            .to_string()
                    })
                    .collect()
            })
            .collect()
    })
}

/// The ARNs the store holds a configuration for, which is what a refused create must leave
/// exactly as it found it.
fn held_configurations(engine: &engine::InMemoryEngine) -> Vec<String> {
    let state = cloudwatch::service_state(engine).expect("the service store is reachable");
    let store = state.lock();
    let mut arns: Vec<String> = store.resource_metrics_configurations.keys().cloned().collect();
    arns.sort();
    arns
}

/// A create records the configuration it reports: held for the resource the request named, with
/// the selection that request carried and one instant as both of its stamps, and read back
/// through the reader of this store exactly as the create reported it.
#[tokio::test]
async fn creates_the_configuration_it_reports() {
    // The rows span the covered service and resource type, the partition and Region, the
    // separator the resource part uses, and the metric selection — absent (every available
    // metric), one name, several, and the modelled maximum of `MetricNameList` (`@length 1..500`,
    // `smithy_query(query="shape",shape="MetricNameList")`).
    let many: Vec<String> = (0..500).map(|index| format!("Metric{index}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let cases: [(&str, String, Option<&[&str]>); 6] = [
        (
            "a container cluster, collecting every available metric",
            resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "orders-production"),
            None,
        ),
        (
            "a container cluster, one metric named",
            resource_arn("aws", "ecs", "eu-west-1", "cluster", '/', "checkout"),
            Some(&["CpuUtilized"]),
        ),
        (
            "a container cluster in another partition, several metrics named",
            resource_arn(
                "aws-us-gov",
                "ecs",
                "us-gov-west-1",
                "cluster",
                '/',
                "restricted",
            ),
            Some(&["MemoryUtilized", "NetworkRxBytes"]),
        ),
        (
            "a cluster of the other covered container service",
            resource_arn("aws", "eks", "ap-southeast-2", "cluster", '/', "analytics"),
            Some(&["pod_cpu_utilization", "pod_memory_utilization"]),
        ),
        (
            "a cluster, as many metrics named as one selection holds",
            resource_arn("aws-cn", "eks", "cn-north-1", "cluster", '/', "batch"),
            Some(&many),
        ),
        (
            "a cache fleet, whose resource part is written with a colon",
            resource_arn(
                "aws",
                "elasticache",
                "us-west-2",
                "replicationgroup",
                ':',
                "sessions",
            ),
            Some(&["CurrConnections", "CacheHits"]),
        ),
    ];

    for (case, arn, include_metrics) in cases {
        let (router, engine) = build_router_with_engine();
        // A generous window around the call, read off the same clock the store stamps a
        // configuration from: the instant must be when the configuration was created, not a
        // value carried over from the request.
        let before = now_secs() - 1.0;
        let (status, body) = create(&router, &arn, include_metrics).await;
        let after = now_secs() + 1.0;
        assert_eq!(
            status, 200,
            "case {case:?}: creating the configuration must answer HTTP 200, got {status} with \
             body {body}"
        );
        let configuration = reported(&body);
        assert_eq!(
            configuration.get("ResourceArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the configuration must be reported for the resource it was created \
             for, got {configuration}"
        );
        let created = configuration
            .get("CreatedAt")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: the configuration must report CreatedAt"));
        let updated = configuration
            .get("UpdatedAt")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case:?}: the configuration must report UpdatedAt"));
        assert!(
            (before..=after).contains(&created),
            "case {case:?}: the creation instant must be when the configuration was created, got \
             {created} outside {before}..={after}"
        );
        assert_eq!(
            updated, created,
            "case {case:?}: a configuration nothing has updated must report its creation instant \
             as its update instant, got {configuration}"
        );
        let expected: Option<Vec<Vec<String>>> = include_metrics.map(|names| {
            vec![names
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>()]
        });
        assert_eq!(
            selections_of(configuration),
            expected,
            "case {case:?}: the selection must be the one the request carried, got \
             {configuration}"
        );

        // The configuration is read back where a client sees it, through the reader of this
        // store, and nothing else was created beside it.
        let (status, read_back) = read(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created configuration must be readable, got {status} with body \
             {read_back}"
        );
        assert_eq!(
            reported(&read_back),
            configuration,
            "case {case:?}: the reader must report exactly the configuration the create did"
        );
        assert_eq!(
            held_configurations(&engine),
            vec![arn.clone()],
            "case {case:?}: the store must hold one configuration, for the resource it was \
             created for"
        );
    }
}

/// A resource has only ONE configuration: a second create is refused as a conflict, naming the
/// ARN it was made with, and the configuration the resource already has is left exactly as it
/// was — for every kind of resource the published catalog covers.
#[tokio::test]
async fn a_second_create_is_refused_and_changes_nothing() {
    assert!(
        !cloudwatch::DETAILED_METRIC_RESOURCE_TYPES.is_empty(),
        "case \"the published catalog\": a catalog with no kind in it leaves these cases no \
         resource able to hold a configuration at all"
    );

    for &(vendor, resource_type) in &cloudwatch::DETAILED_METRIC_RESOURCE_TYPES {
        // Both forms a resource part is written in, and both halves of the selection rule: the
        // second create differs from the first in the selection it carries, so a store that
        // took it would be visible in what the reader reports.
        for (case, separator, first, second) in [
            (
                format!("{vendor} {resource_type}, a named selection then another"),
                '/',
                Some(&["CpuUtilized"][..]),
                Some(&["MemoryUtilized", "NetworkRxBytes"][..]),
            ),
            (
                format!("{vendor} {resource_type}, every metric then a named selection"),
                ':',
                None,
                Some(&["CurrConnections"][..]),
            ),
        ] {
            let (router, engine) = build_router_with_engine();
            let arn = resource_arn(
                "aws",
                vendor,
                "us-west-2",
                resource_type,
                separator,
                "a-resource",
            );
            let (status, created) = create(&router, &arn, first).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first create must answer HTTP 200, got {status} with body \
                 {created}"
            );

            let (status, body) = create(&router, &arn, second).await;
            assert_eq!(
                status, 409,
                "case {case:?}: a second create for a configured resource must be refused with \
                 HTTP 409, got {status} with body {body}"
            );
            assert_eq!(
                body.get("__type").and_then(Value::as_str),
                Some(CONFLICT_SHAPE_ID),
                "case {case:?}: the refusal must name the conflict the API declares in full, got \
                 {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("Resource with ARN '{arn}' already exists"),
                "case {case:?}: the refusal must name the ARN it was made with, got {body}"
            );

            let (status, read_back) = read(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the configuration the resource already had must still be there, \
                 got {status} with body {read_back}"
            );
            assert_eq!(
                reported(&read_back),
                reported(&created),
                "case {case:?}: the refused create must leave the configuration exactly as the \
                 first one made it"
            );
            assert_eq!(
                held_configurations(&engine),
                vec![arn.clone()],
                "case {case:?}: the refused create must not add a second configuration"
            );
        }
    }
}

/// A create for a resource whose detailed metrics this service collects none of is refused as a
/// fault of the request, in the same words every other operation on such a configuration refuses
/// it, and writes nothing.
#[tokio::test]
async fn refuses_a_resource_no_detailed_metrics_are_collected_for() {
    // The rows span the service namespace, the resource type within a service that DOES carry
    // detailed metrics for another type, the separator the resource part uses, and whether a
    // selection is carried. Each ARN satisfies the modelled `ResourceArn` pattern
    // (`^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$`,
    // `smithy_query(query="shape",shape="ResourceArn")`), so each one reaches the handler.
    let cases: [(&str, String, Option<&[&str]>); 7] = [
        (
            "a queue",
            format!("arn:aws:sqs:us-east-1:{ACCOUNT}:orders"),
            None,
        ),
        (
            "a function",
            format!("arn:aws:lambda:us-east-1:{ACCOUNT}:function:checkout"),
            Some(&["Invocations"]),
        ),
        (
            "a table",
            format!("arn:aws:dynamodb:us-east-1:{ACCOUNT}:table/orders"),
            Some(&["ConsumedReadCapacityUnits"]),
        ),
        (
            "a role, whose ARN names no Region",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role"),
            None,
        ),
        (
            "a compute instance, whose extra collection its own service switches on",
            format!("arn:aws:ec2:us-west-2:{ACCOUNT}:instance/i-00000000000000001"),
            Some(&["CPUUtilization"]),
        ),
        (
            "another type of the same service as a covered one",
            format!("arn:aws:ecs:us-east-1:{ACCOUNT}:service/orders/checkout"),
            Some(&["CpuUtilized"]),
        ),
        (
            "a single cache cluster, beside the covered type of the same service",
            format!("arn:aws:elasticache:us-west-2:{ACCOUNT}:cluster:sessions-001"),
            None,
        ),
    ];

    for (case, arn, include_metrics) in cases {
        let (router, engine) = build_router_with_engine();
        let (status, headers, body) = call_in_query_mode(
            &router,
            "CreateResourceMetricsConfiguration",
            &request(&arn, include_metrics),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a resource no detailed metrics are collected for must be refused with \
             HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: the refusal must carry the request-validation class, got {body}"
        );
        let reported_code = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported_code, VALIDATION_REPORT,
            "case {case:?}: the refusal must report the code a CloudWatch client branches on, got \
             {reported_code:?} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            UNSUPPORTED_RESOURCE_TYPE,
            "case {case:?}: the refusal must say what about the request cannot be served, got \
             {body}"
        );
        assert!(
            held_configurations(&engine).is_empty(),
            "case {case:?}: a refused create must write nothing, got {:?}",
            held_configurations(&engine)
        );
    }
}

/// A configuration is held under the ARN of the resource it applies to, and that ARN names the
/// partition, Region and account that resource lives in — so the Region the create is signed for
/// neither scopes what it writes nor selects what a later reader of it sees.
#[tokio::test]
async fn the_signing_region_does_not_scope_the_configuration() {
    let (router, engine) = build_router_with_engine();
    let arn = resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "orders-production");
    let (status, created) = call_in_region(
        &router,
        "eu-west-1",
        "CreateResourceMetricsConfiguration",
        &request(&arn, Some(&["CpuUtilized"])),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a create signed for another Region\": creating must answer HTTP 200, got {status} \
         with body {created}"
    );

    for region in ["us-east-1", "eu-west-1", "ap-northeast-1"] {
        let (status, body) = call_in_region(
            &router,
            region,
            "GetResourceMetricsConfiguration",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: the configuration must be readable, got {status} with body {body}"
        );
        assert_eq!(
            reported(&body),
            reported(&created),
            "case {region:?}: every reader must report the configuration the create made"
        );
    }

    // A second create signed for a third Region is the same resource's second configuration, so
    // it is refused like any other.
    let (status, body) = call_in_region(
        &router,
        "ap-northeast-1",
        "CreateResourceMetricsConfiguration",
        &request(&arn, Some(&["MemoryUtilized"])),
    )
    .await;
    assert_eq!(
        status, 409,
        "case \"a second create signed for a third Region\": the resource already has its one \
         configuration, got {status} with body {body}"
    );
    assert_eq!(
        held_configurations(&engine),
        vec![arn],
        "case \"after the calls\": the store must hold exactly the one configuration created"
    );
}
