// SPDX-License-Identifier: CC0-1.0

//! An inference router created through SageMaker AI's control plane is one its DATA PLANE
//! really holds.
//!
//! The rule: `CreateInferenceRouter` is the only operation either model binds that creates a
//! router, and `SageMakerInferenceRouterRuntime` serves `InvokeInferenceRouter` out of its own
//! registry of routers, routing targets and destinations — so the create is what registers the
//! router there. A caller that creates a router and then invokes it must reach THAT router and
//! THAT routing target, and the router must send the request to the destination the create
//! listed; a name nothing created reaches no router at all.
//!
//! Two services, so this suite lives here rather than in either crate: the SageMaker control
//! plane that creates the router and the inference-router runtime that routes by it, mounted on
//! one shared engine the way `router/src/lib.rs` mounts them.
//!
//! Rows span what the rule generalises over: a routing target the router holds, a routing
//! target it does not, and a router nothing created.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every emulator ARN carries.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every call below signs for.
const REGION: &str = "us-east-1";

/// How long a poll keeps looking for the endpoint to serve before it gives up: far longer than
/// the span the state gives that transition, so it bounds a broken emulator rather than the
/// condition the test waits for.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits before looking again.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// A SigV4 `Authorization` header whose credential scope names `region` and the signing name
/// the SageMaker family shares. The signature is never checked: the router here runs with
/// request authentication off, and the scope is carried only so minted ARNs name that Region.
fn authorization_in(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/sagemaker/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// [`authorization_in`] for [`REGION`].
fn authorization() -> String {
    authorization_in(REGION)
}

/// The SageMaker control plane and the inference router's data plane on ONE shared engine.
fn assembled_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sagemakerinferencerouterruntime_sagemakerinferencerouterruntime::EmulatedService::new(engine),
    );
    router
}

/// One control-plane call in `region` (`awsJson1_1`, `X-Amz-Target: SageMaker.<Op>`).
async fn control_plane_in(
    router: &MultiServiceRouter,
    region: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("SageMaker.{target}"))
        .header("authorization", authorization_in(region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One control-plane call in `region` that must be answered 200.
async fn ok_in(router: &MultiServiceRouter, region: &str, target: &str, body: &Value) -> Value {
    let (status, parsed) = control_plane_in(router, region, target, body).await;
    assert_eq!(
        status, 200,
        "case {region} {target} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// One control-plane call that must be answered 200.
async fn ok(router: &MultiServiceRouter, target: &str, body: &Value) -> Value {
    ok_in(router, REGION, target, body).await
}

/// One data-plane invocation of `router_name`'s routing target `target_name`: the status, the
/// error code the answer named and its message.
async fn invoke(
    router: &MultiServiceRouter,
    router_name: &str,
    target_name: &str,
) -> (u16, String, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/inference-routers/{router_name}/invocations"))
        .header("content-type", "application/json")
        .header("x-amzn-sagemaker-routing-target-name", target_name)
        .header("authorization", authorization())
        .body(Bytes::from_static(b"{\"inputs\":\"routing probe\"}"))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    let code = if header_code.is_empty() {
        parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    let message = parsed
        .get("message")
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (
        status,
        code.rsplit(['#', '/']).next().unwrap_or_default().to_string(),
        message,
    )
}

/// A SageMaker endpoint of this account that is SERVING, polled until the clock-owed
/// `Creating` -> `InService` transition has been materialised; answers its ARN.
async fn serving_endpoint(router: &MultiServiceRouter) -> String {
    ok(
        router,
        "CreateModel",
        &json!({ "ModelName": "routed-model", "PrimaryContainer": { "Image": "demo:1" } }),
    )
    .await;
    ok(
        router,
        "CreateEndpointConfig",
        &json!({
            "EndpointConfigName": "routed-cfg",
            "ProductionVariants": [{
                "VariantName": "AllTraffic",
                "ModelName": "routed-model",
                "InitialInstanceCount": 1,
                "InstanceType": "ml.m5.large",
            }],
        }),
    )
    .await;
    ok(
        router,
        "CreateEndpoint",
        &json!({ "EndpointName": "routed-ep", "EndpointConfigName": "routed-cfg" }),
    )
    .await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ok(
            router,
            "DescribeEndpoint",
            &json!({ "EndpointName": "routed-ep" }),
        )
        .await;
        let status = described
            .get("EndpointStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == "InService" {
            return described
                .get("EndpointArn")
                .and_then(Value::as_str)
                .expect("a serving endpoint reports its ARN")
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "the endpoint the router routes to must reach InService, last saw {status}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

#[tokio::test]
async fn a_router_the_control_plane_created_routes_to_the_destination_it_listed() {
    let router = assembled_router();
    let destination = serving_endpoint(&router).await;
    let created = ok(
        &router,
        "CreateInferenceRouter",
        &json!({
            "InferenceRouterName": "created-router",
            "RoutingTargets": [{
                "Name": "scorer",
                "Destinations": [{ "ResourceArn": destination.clone() }],
            }],
        }),
    )
    .await;
    assert_eq!(
        created.get("InferenceRouterArn").and_then(Value::as_str),
        Some(format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:inference-router/created-router").as_str()),
        "the create must answer the router's ARN, got {created}"
    );

    // The router the create registered takes the invocation and sends it to the destination
    // the create listed: the answer names THAT endpoint. Nothing here runs the destination's
    // own model container, so what it reports about the destination is that it did not
    // respond — but the router, its routing target and its destination all resolved, which is
    // what the create is responsible for.
    let (status, code, message) = invoke(&router, "created-router", "scorer").await;
    assert!(
        message.contains(&destination),
        "case a routing target the router holds: the answer must name the destination the \
         create listed ({destination}), got {status} {code} {message:?}"
    );
    assert_ne!(
        code, "ValidationException",
        "case a routing target the router holds: the router and the target must resolve, got \
         {status} {code} {message:?}"
    );

    // A routing target the router does not hold is refused as that target, naming the router
    // it was looked for in — so what the create registered is exactly the targets it carried.
    let (status, code, message) = invoke(&router, "created-router", "absent-target").await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case a routing target the router does not hold: expected a 400 ValidationException, \
         got {status} {code} {message:?}"
    );
    assert_eq!(
        message,
        "Could not find routing target \"absent-target\". It belongs to no inference router \
         \"created-router\".",
        "case a routing target the router does not hold: the refusal must name the target and \
         the router"
    );

    // And a router nothing created reaches none: the registry holds only what a create put
    // there.
    let (status, code, message) = invoke(&router, "never-created", "scorer").await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (
            400,
            "ValidationException",
            "Could not find inference router \"never-created\"."
        ),
        "case a router nothing created: expected the family's not-found refusal, got {status} \
         {code} {message:?}"
    );
}

/// RULE: the data plane addresses a router by the NAME its route carries, so one name names one
/// router there. A router of the same name created in ANOTHER Region does not take over that
/// name and does not add its destinations to it: an invocation keeps reaching the destinations
/// of the Region that holds the name, never the other Region's.
#[tokio::test]
async fn a_second_regions_router_of_one_name_does_not_reach_the_first_regions_destinations() {
    let router = assembled_router();
    let destination = serving_endpoint(&router).await;
    ok(
        &router,
        "CreateInferenceRouter",
        &json!({
            "InferenceRouterName": "shared-name",
            "RoutingTargets": [{
                "Name": "scorer",
                "Destinations": [{ "ResourceArn": destination.clone() }],
            }],
        }),
    )
    .await;

    // The same name in another Region names another router: the control plane keys routers by
    // Region and name, so this create succeeds and reports its own Region's ARN. Its
    // destination is one no account state here can check, which is what a destination in
    // another Region is.
    let elsewhere = "eu-west-1";
    let other_destination =
        format!("arn:aws:sagemaker:{elsewhere}:{ACCOUNT}:endpoint/other-region-ep");
    let created = ok_in(
        &router,
        elsewhere,
        "CreateInferenceRouter",
        &json!({
            "InferenceRouterName": "shared-name",
            "RoutingTargets": [{
                "Name": "other-target",
                "Destinations": [{ "ResourceArn": other_destination.clone() }],
            }],
        }),
    )
    .await;
    assert_eq!(
        created.get("InferenceRouterArn").and_then(Value::as_str),
        Some(
            format!("arn:aws:sagemaker:{elsewhere}:{ACCOUNT}:inference-router/shared-name")
                .as_str()
        ),
        "the second Region's create must answer its own Region's ARN, got {created}"
    );

    // The name still names the first Region's router: its own routing target answers for its
    // own destination, and nothing of the other Region's router is reachable under it.
    let (status, code, message) = invoke(&router, "shared-name", "scorer").await;
    assert!(
        message.contains(&destination) && !message.contains(&other_destination),
        "case the Region that holds the name: the answer must name that Region's destination \
         ({destination}) and no other Region's, got {status} {code} {message:?}"
    );
    let (status, code, message) = invoke(&router, "shared-name", "other-target").await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case the other Region's routing target: it must belong to no router of this name, got \
         {status} {code} {message:?}"
    );
    assert_eq!(
        message,
        "Could not find routing target \"other-target\". It belongs to no inference router \
         \"shared-name\".",
        "case the other Region's routing target: the refusal must name the target and the router"
    );
}
