// SPDX-License-Identifier: CC0-1.0

//! A HIGH-RESOLUTION target-tracking policy is only supported on an ECS service that is
//! COLLECTING the metric at that resolution, driven through the whole assembled router.
//!
//! RULE: a predefined metric type is a series of the owning service's own, collected at a
//! published resolution — the high-resolution ones every twenty seconds, which is the period
//! their alarms are evaluated at — so `PutScalingPolicy` accepts a target-tracking policy over
//! one only where the service that owns the resource is collecting that metric that finely, and
//! refuses it with HTTP 400 `ValidationException` "High-resolution metrics are not fully enabled
//! on the ECS service." otherwise, attaching no policy. For an Amazon ECS service that
//! resolution is the one its monitoring configuration states — "the optional monitoring
//! configuration for the service, which defines the resolution for the service-level
//! `CPUUtilization` and `MemoryUtilization` Amazon CloudWatch metrics. When not specified,
//! Amazon ECS uses the default resolution of `60` seconds" — as the service revision it has
//! RELEASED carries it, so a service put on the finer resolution by an `UpdateService` becomes
//! eligible with the revision that release captures. A policy over a regular-resolution metric
//! is not subject to the precondition at all.
//!
//! Why this suite is HERE rather than beside one service's own: the resolution is a fact only
//! Amazon ECS has, so the rule can only be driven on an emulator where that service is mounted
//! beside Application Auto Scaling — which is what `build_router` assembles.
//!
//! The rows differ along what the rule generalises over: WHICH high-resolution metric the policy
//! tracks (the CPU one and the memory one), WHICH of the service's metrics the configuration
//! names (one of them, both, and none), and whether the resolution was stated by the create or
//! by a later update — plus the regular-resolution policy the precondition does not reach.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above the size `boot_serve.rs` uses.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The region every call is signed for.
const REGION: &str = "us-east-1";

/// The cluster every service of this suite runs in, and the image its containers name.
const CLUSTER: &str = "highres";
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The two metric names an ECS monitoring configuration may name, and the predefined metric
/// types Application Auto Scaling publishes for each of them at either resolution.
const CPU_METRIC: &str = "CPUUtilization";
const MEMORY_METRIC: &str = "MemoryUtilization";
const CPU_HIGH_RESOLUTION: &str = "ECSServiceAverageCPUUtilizationHighResolution";
const MEMORY_HIGH_RESOLUTION: &str = "ECSServiceAverageMemoryUtilizationHighResolution";
const CPU_REGULAR: &str = "ECSServiceAverageCPUUtilization";

/// The resolutions a monitoring configuration may state (`MetricConfiguration$resolutionSeconds`:
/// "The valid values are `20` and `60`").
const HIGH_RESOLUTION_SECONDS: i64 = 20;
const DEFAULT_RESOLUTION_SECONDS: i64 = 60;

/// The whole sentence a policy over a high-resolution metric is refused with on a service that
/// is not collecting it that finely.
const NOT_ENABLED: &str = "High-resolution metrics are not fully enabled on the ECS service.";

/// The capacity window every target below is registered with, and the utilisation the policies
/// track.
const MIN_CAPACITY: i64 = 1;
const MAX_CAPACITY: i64 = 4;
const TARGET_VALUE: f64 = 50.0;

/// The alarms a target-tracking policy of this namespace IS: one per direction on the metric it
/// tracks.
const TRACKING_ALARMS: usize = 2;

/// One request dispatched through the router, and what came back.
struct Answer {
    status: u16,
    body: Value,
    text: String,
}

impl Answer {
    /// The `__type` discriminator an awsJson error body carries, without its namespace.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
            .unwrap_or_default()
    }

    /// The `Message` an error body carries, whichever casing the protocol rendered it in.
    fn error_message(&self) -> String {
        self.body
            .get("Message")
            .or_else(|| self.body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The `Authorization` header a call carries while the router authenticates nothing.
fn credential_scope(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 \
         Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// One `awsJson1_1` call, the way a client makes one: a POST naming the operation in
/// `X-Amz-Target`.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", credential_scope(signing_name))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    Answer {
        status,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    }
}

/// One Amazon ECS call.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let answer = json_call(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ECS {operation} to answer 200, got {} {}",
        answer.status, answer.text
    );
    answer.body
}

/// One Application Auto Scaling call, answered whatever its status.
async fn aas(router: &MultiServiceRouter, operation: &str, body: Value) -> Answer {
    json_call(
        router,
        "application-autoscaling",
        "AnyScaleFrontendService",
        operation,
        body,
    )
    .await
}

/// A monitoring configuration naming `metrics` at `resolution`.
fn monitoring(metrics: &[&str], resolution: i64) -> Value {
    json!({
        "metricConfigurations": [
            { "metricNames": metrics, "resolutionSeconds": resolution },
        ],
    })
}

/// One row: the service, the configuration it is created with, an optional configuration a later
/// update puts on it, the predefined metric the policy tracks, and whether the policy is
/// accepted.
struct Row {
    case: &'static str,
    service: &'static str,
    created_with: Option<Value>,
    updated_to: Option<Value>,
    metric_type: &'static str,
    accepted: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the CPU metric, on a service collecting it every twenty seconds",
            service: "fastcpu",
            created_with: Some(monitoring(&[CPU_METRIC], HIGH_RESOLUTION_SECONDS)),
            updated_to: None,
            metric_type: CPU_HIGH_RESOLUTION,
            accepted: true,
        },
        Row {
            case: "the CPU metric, on a service that states no configuration",
            service: "plaincpu",
            created_with: None,
            updated_to: None,
            metric_type: CPU_HIGH_RESOLUTION,
            accepted: false,
        },
        Row {
            case: "the CPU metric, on a service that states the default resolution outright",
            service: "slowcpu",
            created_with: Some(monitoring(
                &[CPU_METRIC, MEMORY_METRIC],
                DEFAULT_RESOLUTION_SECONDS,
            )),
            updated_to: None,
            metric_type: CPU_HIGH_RESOLUTION,
            accepted: false,
        },
        Row {
            case: "the CPU metric, on a service whose MEMORY alone is collected that finely",
            service: "fastmemory",
            created_with: Some(monitoring(&[MEMORY_METRIC], HIGH_RESOLUTION_SECONDS)),
            updated_to: None,
            metric_type: CPU_HIGH_RESOLUTION,
            accepted: false,
        },
        Row {
            case: "the MEMORY metric, on that same service",
            service: "fastmemorytracked",
            created_with: Some(monitoring(&[MEMORY_METRIC], HIGH_RESOLUTION_SECONDS)),
            updated_to: None,
            metric_type: MEMORY_HIGH_RESOLUTION,
            accepted: true,
        },
        Row {
            case: "the CPU metric, on a service an update put on the finer resolution",
            service: "updatedcpu",
            created_with: None,
            updated_to: Some(monitoring(&[CPU_METRIC], HIGH_RESOLUTION_SECONDS)),
            metric_type: CPU_HIGH_RESOLUTION,
            accepted: true,
        },
        Row {
            case: "a regular-resolution policy, which the precondition does not reach",
            service: "regularcpu",
            created_with: None,
            updated_to: None,
            metric_type: CPU_REGULAR,
            accepted: true,
        },
    ]
}

/// The three identity members of one row's `ecs` scalable target.
fn target(service: &str) -> Value {
    json!({
        "ServiceNamespace": "ecs",
        "ResourceId": format!("service/{CLUSTER}/{service}"),
        "ScalableDimension": "ecs:service:DesiredCount",
    })
}

/// Create one row's ECS service (and apply the update it names), then register its target.
async fn given_estate(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ecs(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.service,
            "containerDefinitions": [{
                "name": "app",
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", "sleep 1700"],
                "cpu": 128,
                "memory": 128,
            }],
        }),
        case,
    )
    .await;
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": row.service,
        "taskDefinition": row.service,
        "desiredCount": MIN_CAPACITY,
        "launchType": "EC2",
    });
    if let Some(configuration) = row.created_with.as_ref() {
        request["monitoring"] = configuration.clone();
    }
    ecs(router, "CreateService", request, case).await;
    if let Some(configuration) = row.updated_to.as_ref() {
        ecs(
            router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": row.service,
                "monitoring": configuration,
            }),
            case,
        )
        .await;
    }

    let mut registration = target(row.service);
    registration["MinCapacity"] = json!(MIN_CAPACITY);
    registration["MaxCapacity"] = json!(MAX_CAPACITY);
    let registered = aas(router, "RegisterScalableTarget", registration).await;
    assert_eq!(
        registered.status, 200,
        "case {case:?}: expected the registration to answer 200, got {} {}",
        registered.status, registered.text
    );
}

/// Put one row's target-tracking policy.
async fn put_policy(router: &MultiServiceRouter, row: &Row) -> Answer {
    let mut request = target(row.service);
    request["PolicyName"] = json!(format!("{}-policy", row.service));
    request["PolicyType"] = json!("TargetTrackingScaling");
    request["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": TARGET_VALUE,
        "PredefinedMetricSpecification": { "PredefinedMetricType": row.metric_type },
    });
    aas(router, "PutScalingPolicy", request).await
}

/// The policies `DescribeScalingPolicies` reports for one row's target.
async fn described(router: &MultiServiceRouter, row: &Row) -> Vec<Value> {
    let answer = aas(router, "DescribeScalingPolicies", target(row.service)).await;
    assert_eq!(
        answer.status, 200,
        "case {:?}: expected DescribeScalingPolicies to answer 200, got {} {}",
        row.case, answer.status, answer.text
    );
    answer.body["ScalingPolicies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_high_resolution_policy_needs_the_services_own_collection_resolution() {
    std::thread::Builder::new()
        .name("high-resolution-policy-precondition".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(async {
                let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
                let mut router = build_router(engine);
                router.set_request_authentication(false);

                ecs(
                    &router,
                    "CreateCluster",
                    json!({ "clusterName": CLUSTER }),
                    "the cluster",
                )
                .await;

                for row in rows() {
                    let case = row.case;
                    given_estate(&router, &row).await;
                    let answer = put_policy(&router, &row).await;
                    let listed = described(&router, &row).await;

                    if row.accepted {
                        assert_eq!(
                            answer.status, 200,
                            "case {case:?}: expected the policy to be accepted, got {} {}",
                            answer.status, answer.text
                        );
                        // A target-tracking policy IS its alarms, so an accepted one reports
                        // the pair it minted and reads back as a policy of the target.
                        let alarms = answer.body["Alarms"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        assert_eq!(
                            alarms.len(),
                            TRACKING_ALARMS,
                            "case {case:?}: expected {TRACKING_ALARMS} alarms, got {:?}",
                            answer.body["Alarms"]
                        );
                        assert_eq!(
                            listed.len(),
                            1,
                            "case {case:?}: expected the accepted policy to read back, got \
                             {listed:?}"
                        );
                    } else {
                        assert_eq!(
                            answer.status, 400,
                            "case {case:?}: expected HTTP 400, got {} {}",
                            answer.status, answer.text
                        );
                        assert_eq!(
                            answer.error_code(),
                            "ValidationException",
                            "case {case:?}: expected a ValidationException, got {}",
                            answer.text
                        );
                        assert_eq!(
                            answer.error_message(),
                            NOT_ENABLED,
                            "case {case:?}: expected the refusal {NOT_ENABLED:?}, got {:?}",
                            answer.error_message()
                        );
                        // A refused put attaches nothing.
                        assert!(
                            listed.is_empty(),
                            "case {case:?}: expected no policy to be attached, got {listed:?}"
                        );
                    }
                }
            });
        })
        .expect("spawn the suite thread")
        .join()
        .expect("the suite thread completes");
}
