// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker AI's INFERENCE ROUTER slice: the
//! `CreateInferenceRouter` that mints one and the `DescribeInferenceRouter` that replays it.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one recorded call:
//!
//! * a create stores the router it was asked for and answers the ARN
//!   `arn:aws:sagemaker:<signed region>:<account>:inference-router/<name>`, whatever the
//!   name's shape and whichever Region the caller signed for, and the describe of that Region
//!   replays every routing target as stored — while a reader signing for another Region finds
//!   no router, because the name is unique "within your account in the current Amazon Web
//!   Services Region";
//! * "the router's status is Creating until it's ready to use", so the move to `InService` is
//!   owed by the clock and a reader materialises it only once it is due;
//! * the `RoutingStatus` of each destination is the service's reading of that destination,
//!   resolved against the store on every read: `Routable` for one that is serving,
//!   `Unroutable` for one this account does not hold in the Region, and `Unknown` for one
//!   SageMaker AI cannot check;
//! * a request the service cannot satisfy — two routing targets of one name, one destination
//!   twice in a target, or a destination of the wrong inference mode — is refused and stores
//!   nothing, while a destination that cannot be checked is accepted;
//! * a name already in use is refused with the modelled `ResourceAlreadyExists` and the stored
//!   router survives it, and a retried `ClientToken` answers the ARN the first call minted.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`], so what these tests exercise is what a real SDK
//! client gets. Every wait below looks again for the CONDITION under a deadline far longer
//! than the span this state gives the transition, so the suite does not depend on how fast the
//! host runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{
    error_code, message, primary_container, str_field, Emulator, ACCOUNT,
};

/// `InferenceRouterStatus`'s two members this slice reaches.
const STATUS_CREATING: &str = "Creating";
/// See [`STATUS_CREATING`].
const STATUS_IN_SERVICE: &str = "InService";

/// `RoutingStatus`'s three members, as the modelled enum spells them.
const ROUTABLE: &str = "Routable";
/// See [`ROUTABLE`].
const UNROUTABLE: &str = "Unroutable";
/// See [`ROUTABLE`].
const UNKNOWN: &str = "Unknown";

/// The routing preference a target that names none is served with: "The default is
/// `LocalRegionFirst`" (`RoutingTarget$RoutingPreference`).
const DEFAULT_ROUTING_PREFERENCE: &str = "LocalRegionFirst";

/// The other member of `InferenceRouterRoutingPreference`, which "is supported only for
/// asynchronous routing targets".
const INSTANCE_POOL_ORDER: &str = "InstancePoolOrder";

/// How long a poll keeps looking for a status before it gives up. Far longer than the span the
/// state gives a transition, so it bounds a broken emulator rather than the condition the test
/// waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// The ARN form every inference router carries.
fn router_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{region}:{ACCOUNT}:inference-router/{name}")
}

/// Call `target` in `region` and require a 200, returning the parsed output.
async fn ok_in(emulator: &Emulator, region: &str, target: &str, body: &Value) -> Value {
    let (status, parsed) = emulator.call_in(region, target, body).await;
    assert_eq!(
        status, 200,
        "case {region} {target} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// One routing target naming `destinations`, real-time unless `asynchronous`.
fn routing_target(name: &str, destinations: &[String], asynchronous: bool) -> Value {
    let mut target = json!({
        "Name": name,
        "Destinations": destinations
            .iter()
            .map(|arn| json!({ "ResourceArn": arn }))
            .collect::<Vec<Value>>(),
    });
    if asynchronous {
        // `RoutingTargetAsyncInferenceOutputConfig` makes both paths required.
        target["AsyncInferenceConfig"] = json!({
            "OutputConfig": {
                "S3OutputPath": "s3://inference-router-suite/out",
                "S3FailurePath": "s3://inference-router-suite/failed",
            },
        });
    }
    target
}

/// An endpoint of this account in the signed Region that is SERVING, with the inference mode
/// `asynchronous` asks for: the model, the configuration and the endpoint a destination needs,
/// polled until the clock-owed `Creating` -> `InService` transition has been materialised.
///
/// Answers the endpoint's ARN, which is what a `DestinationResourceArn` names.
async fn serving_endpoint(emulator: &Emulator, prefix: &str, asynchronous: bool) -> String {
    let model = format!("{prefix}-model");
    let config = format!("{prefix}-cfg");
    let endpoint = format!("{prefix}-ep");
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": model, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
    let mut config_body = json!({
        "EndpointConfigName": config,
        "ProductionVariants": [{
            "VariantName": "AllTraffic",
            "ModelName": model,
            "InitialInstanceCount": 1,
            "InstanceType": "ml.m5.large",
        }],
    });
    if asynchronous {
        config_body["AsyncInferenceConfig"] = json!({
            "OutputConfig": { "S3OutputPath": "s3://inference-router-suite/async" },
        });
    }
    emulator.ok("CreateEndpointConfig", &config_body).await;
    emulator
        .ok(
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeEndpoint", &json!({ "EndpointName": endpoint }))
            .await;
        let status = str_field(&described, "EndpointStatus");
        if status == STATUS_IN_SERVICE {
            return str_field(&described, "EndpointArn");
        }
        assert!(
            Instant::now() < deadline,
            "case {prefix}: the endpoint must reach {STATUS_IN_SERVICE}, last saw {status}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Describe `name` and keep looking until it reports `InService`, which the clock owes it.
async fn poll_until_in_service(emulator: &Emulator, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeInferenceRouter", &json!({ "InferenceRouterName": name }))
            .await;
        let status = str_field(&described, "Status");
        if status == STATUS_IN_SERVICE {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the router must reach {STATUS_IN_SERVICE}, last saw {status}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// The routing targets a describe reported, as a list of `(name, destination ARNs with their
/// routing statuses)`.
fn reported_targets(described: &Value) -> Vec<(String, Vec<(String, String)>)> {
    described
        .get("RoutingTargets")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("RoutingTargets must be reported in {described}"))
        .iter()
        .map(|target| {
            let destinations = target
                .get("Destinations")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("Destinations must be reported in {target}"))
                .iter()
                .map(|destination| {
                    (
                        str_field(destination, "ResourceArn"),
                        destination
                            .get("RoutingStatus")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect();
            (str_field(target, "Name"), destinations)
        })
        .collect()
}

/// RULE: a create stores the router it was asked for and answers its ARN, and the describe of
/// the Region it was created in replays the name, the ARN and every routing target as stored —
/// whatever the name's shape, whichever Region the caller signed for and whichever optional
/// members the request carried.
#[tokio::test]
async fn a_created_router_round_trips_through_describe_for_every_request_shape() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "round-trip", false).await;
    let asynchronous_destination = serving_endpoint(&emulator, "round-trip-async", true).await;
    // Rows differ along the axes the rule generalises over: the Region signed for, the name's
    // shape (one character, digits, hyphens and the 63-character modelled maximum), the number
    // of routing targets and destinations, the inference mode of a target, the routing
    // preference it names, and whether the request carried tags.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "one real-time target in the default Region",
            "us-east-1",
            json!({
                "InferenceRouterName": "r",
                "RoutingTargets": [routing_target("llama", std::slice::from_ref(&destination), false)],
            }),
        ),
        (
            "a digits-and-hyphens name in another Region",
            "eu-west-1",
            json!({
                "InferenceRouterName": "router-7-fleet",
                "RoutingTargets": [routing_target("t1", std::slice::from_ref(&destination), false)],
                "Tags": [{ "Key": "team", "Value": "inference" }],
            }),
        ),
        (
            "the longest name the model admits",
            "us-west-2",
            json!({
                // `InferenceRouterName` is `len 1..63`.
                "InferenceRouterName": format!("r{}", "o".repeat(62)),
                "RoutingTargets": [routing_target("t1", std::slice::from_ref(&destination), false)],
            }),
        ),
        (
            "an asynchronous target with a routing preference",
            "us-east-1",
            json!({
                "InferenceRouterName": "async-router",
                "RoutingTargets": [{
                    "Name": "claude",
                    "Destinations": [{ "ResourceArn": asynchronous_destination.clone() }],
                    "RoutingPreference": "LocalRegionFirst",
                    "AsyncInferenceConfig": {
                        "OutputConfig": {
                            "S3OutputPath": "s3://inference-router-suite/out",
                            "S3FailurePath": "s3://inference-router-suite/failed",
                            "NotificationConfig": {
                                "SuccessTopic": format!("arn:aws:sns:us-east-1:{ACCOUNT}:done"),
                            },
                        },
                        "ClientConfig": { "MaxTimeInBacklogSeconds": 60 },
                    },
                }],
            }),
        ),
        (
            "an asynchronous target carrying the preference only it may name",
            "us-east-1",
            json!({
                "InferenceRouterName": "pool-order-router",
                "RoutingTargets": [{
                    "Name": "claude",
                    "Destinations": [{ "ResourceArn": asynchronous_destination.clone() }],
                    "RoutingPreference": INSTANCE_POOL_ORDER,
                    "AsyncInferenceConfig": {
                        "OutputConfig": {
                            "S3OutputPath": "s3://inference-router-suite/out",
                            "S3FailurePath": "s3://inference-router-suite/failed",
                        },
                    },
                }],
            }),
        ),
        (
            "several targets, one of them with several destinations",
            "us-east-1",
            json!({
                "InferenceRouterName": "many-targets",
                "RoutingTargets": [
                    routing_target(
                        "first",
                        &[destination.clone(), format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint/absent")],
                        false,
                    ),
                    routing_target("second", std::slice::from_ref(&destination), false),
                ],
                "Tags": [
                    { "Key": "team", "Value": "inference" },
                    { "Key": "stage", "Value": "test" },
                ],
            }),
        ),
    ];

    for (case, region, request) in cases {
        let name = str_field(&request, "InferenceRouterName");
        let created = ok_in(&emulator, region, "CreateInferenceRouter", &request).await;
        assert_eq!(
            str_field(&created, "InferenceRouterArn"),
            router_arn(region, &name),
            "case {case}: expected the ARN of the signed Region, got {created}"
        );

        let described = ok_in(
            &emulator,
            region,
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
        assert_eq!(
            str_field(&described, "InferenceRouterName"),
            name,
            "case {case}: the name must be replayed as stored, got {described}"
        );
        assert_eq!(
            str_field(&described, "InferenceRouterArn"),
            router_arn(region, &name),
            "case {case}: the ARN must be replayed as minted, got {described}"
        );
        let sent = request
            .get("RoutingTargets")
            .and_then(Value::as_array)
            .expect("the request carries routing targets");
        let reported = reported_targets(&described);
        assert_eq!(
            reported.len(),
            sent.len(),
            "case {case}: every routing target must be replayed, got {reported:?}"
        );
        for (target, (reported_name, destinations)) in sent.iter().zip(reported.iter()) {
            assert_eq!(
                reported_name,
                &str_field(target, "Name"),
                "case {case}: the routing targets must be replayed in order, got {reported:?}"
            );
            let sent_destinations: Vec<String> = target
                .get("Destinations")
                .and_then(Value::as_array)
                .expect("a routing target carries destinations")
                .iter()
                .map(|destination| str_field(destination, "ResourceArn"))
                .collect();
            let reported_destinations: Vec<String> = destinations
                .iter()
                .map(|(arn, _)| arn.clone())
                .collect();
            assert_eq!(
                reported_destinations, sent_destinations,
                "case {case}: every destination must be replayed as stored, got {destinations:?}"
            );
            let reported_target = described
                .get("RoutingTargets")
                .and_then(Value::as_array)
                .and_then(|targets| {
                    targets
                        .iter()
                        .find(|candidate| candidate.get("Name") == target.get("Name"))
                })
                .unwrap_or_else(|| panic!("case {case}: {reported_name} must be reported"));
            assert_eq!(
                reported_target.get("AsyncInferenceConfig"),
                target.get("AsyncInferenceConfig"),
                "case {case}: AsyncInferenceConfig must be replayed as stored, got \
                 {reported_target}"
            );
            // The routing preference the target was created with, which is the documented
            // default for a target that named none.
            let expected_preference = target
                .get("RoutingPreference")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_ROUTING_PREFERENCE);
            assert_eq!(
                reported_target.get("RoutingPreference").and_then(Value::as_str),
                Some(expected_preference),
                "case {case}: expected RoutingPreference {expected_preference}, got \
                 {reported_target}"
            );
        }

        // The name identifies a router in the Region it was created in, so a reader signing
        // for another Region finds none.
        let elsewhere = if region == "us-east-1" {
            "eu-central-1"
        } else {
            "us-east-1"
        };
        let (status, body) = emulator
            .call_in(
                elsewhere,
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFound"),
            "case {case}: a reader signing for {elsewhere} must find no router, got {body}"
        );
    }
}

/// RULE: "the router's status is Creating until it's ready to use" — the move to `InService` is
/// owed by the CLOCK, so a caller that describes the router straight after creating it still
/// observes `Creating`, one that keeps looking observes `InService`, and the instants reported
/// move with the transition rather than with the read.
#[tokio::test]
async fn a_router_advances_from_creating_to_in_service_once_the_clock_owes_it() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "clock", false).await;
    let name = "clock-router";
    emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": name,
                "RoutingTargets": [routing_target("t1", std::slice::from_ref(&destination), false)],
            }),
        )
        .await;

    let described = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
    assert_eq!(
        str_field(&described, "Status"),
        STATUS_CREATING,
        "case straight after the create: expected {STATUS_CREATING}, got {described}"
    );
    let created_at = described
        .get("CreationTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("CreationTime must be reported in {described}"));
    assert_eq!(
        described.get("LastModifiedTime").and_then(Value::as_f64),
        Some(created_at),
        "case straight after the create: nothing has changed the router since, got {described}"
    );
    assert!(
        described.get("StatusReason").is_none(),
        "case straight after the create: nothing failed, so no StatusReason may be reported, \
         got {described}"
    );

    let settled = poll_until_in_service(&emulator, "waiting out the span", name).await;
    let settled_at = settled
        .get("LastModifiedTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("LastModifiedTime must be reported in {settled}"));
    assert!(
        settled_at > created_at,
        "case waiting out the span: LastModifiedTime must move to the instant the transition \
         was due, got {settled_at} against a create at {created_at}"
    );
    assert_eq!(
        settled.get("CreationTime").and_then(Value::as_f64),
        Some(created_at),
        "case waiting out the span: CreationTime must not move, got {settled}"
    );
    // A second read reports exactly what the first one did: the transition was owed by the
    // clock, so materialising it changed nothing for a later caller.
    let again = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": name }),
        )
        .await;
    assert_eq!(
        (
            again.get("Status"),
            again.get("CreationTime"),
            again.get("LastModifiedTime")
        ),
        (
            settled.get("Status"),
            settled.get("CreationTime"),
            settled.get("LastModifiedTime")
        ),
        "case reading twice: a read must not change what a later caller sees, got {again}"
    );
}

/// RULE: the `RoutingStatus` of a destination is what this account's state says about it —
/// `Routable` for a destination that is serving, `Unroutable` for one the account does not
/// hold in the Region, and `Unknown` for one SageMaker AI cannot check.
#[tokio::test]
async fn each_destination_reports_the_routing_status_the_store_backs() {
    let emulator = Emulator::new();
    let endpoint = serving_endpoint(&emulator, "routing", false).await;
    // An inference component is served by the endpoint hosting it, so it reports that
    // endpoint's reading.
    emulator
        .ok(
            "CreateInferenceComponent",
            &json!({
                "InferenceComponentName": "routing-component",
                "EndpointName": "routing-ep",
                "Specification": {
                    "ModelName": "routing-model",
                    "ComputeResourceRequirements": { "MinMemoryRequiredInMb": 1024 },
                },
                "RuntimeConfig": { "CopyCount": 1 },
            }),
        )
        .await;
    let component = format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/routing-component");
    // Rows differ along what the rule generalises over: the resource kind a destination names,
    // whether this account holds it in the Region, and whether SageMaker AI can check it at
    // all (another account, another Region).
    let cases: Vec<(&str, String, &str)> = vec![
        ("an endpoint of this account that is serving", endpoint, ROUTABLE),
        ("an inference component on a serving endpoint", component, ROUTABLE),
        (
            "an endpoint this account does not hold",
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint/nothing-here"),
            UNROUTABLE,
        ),
        (
            "an endpoint of another account",
            "arn:aws:sagemaker:us-east-1:111122223333:endpoint/elsewhere".to_string(),
            UNKNOWN,
        ),
        (
            "an endpoint of another Region",
            format!("arn:aws:sagemaker:us-west-2:{ACCOUNT}:endpoint/elsewhere"),
            UNKNOWN,
        ),
        (
            "an inference component of another account",
            "arn:aws:sagemaker:us-east-1:111122223333:inference-component/elsewhere".to_string(),
            UNKNOWN,
        ),
    ];

    for (index, (case, destination, expected)) in cases.into_iter().enumerate() {
        let name = format!("routing-status-{index}");
        emulator
            .ok(
                "CreateInferenceRouter",
                &json!({
                    "InferenceRouterName": name,
                    "RoutingTargets": [routing_target("t1", std::slice::from_ref(&destination), false)],
                }),
            )
            .await;
        let described = emulator
            .ok(
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        let reported = reported_targets(&described);
        let status = reported
            .first()
            .and_then(|(_, destinations)| destinations.first())
            .map(|(_, status)| status.clone())
            .unwrap_or_else(|| panic!("case {case}: a destination must be reported in {described}"));
        assert_eq!(
            status, expected,
            "case {case}: expected RoutingStatus {expected} for {destination}, got {status}"
        );
    }
}

/// RULE: a request the service cannot satisfy is refused and stores NOTHING — two routing
/// targets of one name, one destination named twice in a target, or a destination whose
/// inference mode is not the one the routing target requires. A destination SageMaker AI
/// cannot check is ACCEPTED, whatever mode the target asks for.
#[tokio::test]
async fn creating_a_router_is_refused_when_the_request_cannot_be_satisfied() {
    let emulator = Emulator::new();
    let real_time = serving_endpoint(&emulator, "refusal", false).await;
    let asynchronous = serving_endpoint(&emulator, "refusal-async", true).await;
    let unchecked = "arn:aws:sagemaker:us-east-1:111122223333:endpoint/elsewhere".to_string();
    let refused: Vec<(&str, Value, String)> = vec![
        (
            "two routing targets of one name",
            json!({
                "InferenceRouterName": "refused-duplicate-target",
                "RoutingTargets": [
                    routing_target("same", std::slice::from_ref(&real_time), false),
                    routing_target("same", std::slice::from_ref(&real_time), false),
                ],
            }),
            "Inference router lists the routing target same more than once. Each routing \
             target name may appear at most once within an inference router."
                .to_string(),
        ),
        (
            "one destination named twice in a target",
            json!({
                "InferenceRouterName": "refused-duplicate-destination",
                "RoutingTargets": [
                    routing_target("t1", &[real_time.clone(), real_time.clone()], false),
                ],
            }),
            format!(
                "Routing target t1 lists the destination {real_time} more than once. Each \
                 destination may appear at most once within a routing target."
            ),
        ),
        (
            "a real-time destination in an asynchronous target",
            json!({
                "InferenceRouterName": "refused-async-mode",
                "RoutingTargets": [routing_target("t1", std::slice::from_ref(&real_time), true)],
            }),
            "is not an asynchronous inference endpoint.".to_string(),
        ),
        (
            "an asynchronous destination in a real-time target",
            json!({
                "InferenceRouterName": "refused-real-time-mode",
                "RoutingTargets": [routing_target("t1", std::slice::from_ref(&asynchronous), false)],
            }),
            "is an asynchronous inference endpoint.".to_string(),
        ),
        (
            "a real-time target asking for the asynchronous-only routing preference",
            json!({
                "InferenceRouterName": "refused-pool-order",
                "RoutingTargets": [{
                    "Name": "t1",
                    "Destinations": [{ "ResourceArn": real_time.clone() }],
                    "RoutingPreference": INSTANCE_POOL_ORDER,
                }],
            }),
            "supported only for asynchronous routing targets.".to_string(),
        ),
    ];

    for (case, request, clause) in refused {
        let name = str_field(&request, "InferenceRouterName");
        let (status, body) = emulator.call("CreateInferenceRouter", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case}: expected a 400 ValidationException, got {status} with {body}"
        );
        assert!(
            message(&body).contains(clause.as_str()),
            "case {case}: the refusal must state the rule, got {:?}",
            message(&body)
        );
        let (describe_status, described) = emulator
            .call(
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            (describe_status, error_code(&described).as_str()),
            (400, "ResourceNotFound"),
            "case {case}: a refused create must store nothing, got {described}"
        );
    }

    // A destination nothing here can check is accepted, in a target of either mode.
    for (case, mode) in [("real-time", false), ("asynchronous", true)] {
        let name = format!("accepts-unchecked-{case}");
        let created = emulator
            .ok(
                "CreateInferenceRouter",
                &json!({
                    "InferenceRouterName": name,
                    "RoutingTargets": [routing_target("t1", std::slice::from_ref(&unchecked), mode)],
                }),
            )
            .await;
        assert_eq!(
            str_field(&created, "InferenceRouterArn"),
            router_arn("us-east-1", &name),
            "case {case}: a destination SageMaker AI cannot check must be accepted, got {created}"
        );
    }
}

/// RULE: the name identifies one router for this account in this Region, so a create naming one
/// that already exists is refused with the modelled `ResourceAlreadyExists` and the stored
/// router survives it; and a retried `ClientToken` answers the ARN the first call minted,
/// while the same token presented for another router is a different request and conflicts.
#[tokio::test]
async fn a_second_create_neither_replaces_the_stored_router_nor_mints_a_second_one() {
    let emulator = Emulator::new();
    let destination = serving_endpoint(&emulator, "idempotency", false).await;
    let first = emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "taken",
                "RoutingTargets": [routing_target("first", std::slice::from_ref(&destination), false)],
                "ClientToken": "token-1",
            }),
        )
        .await;
    let minted = str_field(&first, "InferenceRouterArn");

    // A retry of that one call: the same token answers the ARN it already minted, and adds no
    // second router.
    let retried = emulator
        .ok(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "taken",
                "RoutingTargets": [routing_target("first", std::slice::from_ref(&destination), false)],
                "ClientToken": "token-1",
            }),
        )
        .await;
    assert_eq!(
        str_field(&retried, "InferenceRouterArn"),
        minted,
        "case a retried client token: expected the ARN the first call minted, got {retried}"
    );

    // The same token for another router asks for something else, so it conflicts.
    let (status, body) = emulator
        .call(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "other",
                "RoutingTargets": [routing_target("first", std::slice::from_ref(&destination), false)],
                "ClientToken": "token-1",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ConflictException"),
        "case a token spent on another router: expected a 400 ConflictException, got {status} \
         with {body}"
    );
    assert!(
        message(&body).contains("different request parameters"),
        "case a token spent on another router: the refusal must state the rule, got {:?}",
        message(&body)
    );

    // A create of a name already in use is refused, and what is stored under it stays.
    let (taken_status, taken_body) = emulator
        .call(
            "CreateInferenceRouter",
            &json!({
                "InferenceRouterName": "taken",
                "RoutingTargets": [routing_target("second", std::slice::from_ref(&destination), false)],
            }),
        )
        .await;
    assert_eq!(
        (taken_status, error_code(&taken_body).as_str()),
        (400, "ResourceAlreadyExists"),
        "case a name already in use: expected a 400 ResourceAlreadyExists, got {taken_status} \
         with {taken_body}"
    );
    assert_eq!(
        message(&taken_body),
        format!("Cannot create already existing inference router \"{minted}\"."),
        "case a name already in use: the refusal must quote the ARN already held"
    );
    let described = emulator
        .ok(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": "taken" }),
        )
        .await;
    let reported = reported_targets(&described);
    assert_eq!(
        reported.first().map(|(name, _)| name.as_str()),
        Some("first"),
        "case a name already in use: the stored router must survive the refusal, got {reported:?}"
    );
    let (other_status, other_body) = emulator
        .call(
            "DescribeInferenceRouter",
            &json!({ "InferenceRouterName": "other" }),
        )
        .await;
    assert_eq!(
        (other_status, error_code(&other_body).as_str()),
        (400, "ResourceNotFound"),
        "case a token spent on another router: the refused create must store nothing, got \
         {other_body}"
    );
}

/// RULE: a describe of an inference router this account does not hold in the Region signed for
/// is refused with the modelled `ResourceNotFound`, quoting the `InferenceRouterName` the
/// request carried — the identifier the family's not-found sentence names a resource by.
#[tokio::test]
async fn describing_a_router_the_account_does_not_hold_is_refused_as_not_found() {
    let emulator = Emulator::new();
    // Rows differ along the name's shape and the Region signed for.
    for (region, name) in [
        ("us-east-1", "absent"),
        ("eu-west-1", "absent"),
        ("us-east-1", "a"),
        ("us-east-1", "never-created-7"),
    ] {
        let (status, body) = emulator
            .call_in(
                region,
                "DescribeInferenceRouter",
                &json!({ "InferenceRouterName": name }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFound"),
            "case {region} {name}: expected a 400 ResourceNotFound, got {status} with {body}"
        );
        assert_eq!(
            message(&body),
            format!("Could not find inference router \"{name}\"."),
            "case {region} {name}: the refusal must quote the name the request carried"
        );
    }
}
