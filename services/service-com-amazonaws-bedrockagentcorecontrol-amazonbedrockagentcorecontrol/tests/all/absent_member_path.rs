// SPDX-License-Identifier: CC0-1.0

//! The MEMBER PATH a refusal of this control plane NAMES when the request leaves a
//! `@required` member undefined, end to end over HTTP.
//!
//! THE RULE: the path a constraint clause states is the MODEL's own traversal from the
//! operation's input to the offending member — one segment per structure AND per union
//! member name — so every segment of it is a member the request's shape really has and a
//! client can map the path back onto the body it sent. The sentence around it is AWS's
//! standard one, which `src/service/validation.rs` states for every violation class:
//! `1 validation error detected: Value null at '<member path>' failed to satisfy constraint:
//! Member must not be null`.
//!
//! WHAT THE ROWS VARY: how deep the offending member sits, how many UNION variants the
//! traversal crosses to reach it, which variant of one union is taken, which union it is,
//! and which operation carries it — so what each row asserts is the traversal, not one
//! configuration shape. A member at the top of the input, whose traversal crosses no union,
//! is in the table too: its path is already the model's and must be stated exactly as it is.
//!
//! Sources: `smithy_query(query="closure", operation="CreateGatewayTarget")` for every
//! member and `@required` marking below — `TargetConfiguration` = union{`mcp` ->
//! `McpTargetConfiguration` = union{`apiGateway` -> `ApiGatewayTargetConfiguration`
//! {`restApiId`, `stage`, `apiGatewayToolConfiguration` {`toolFilters`}}, `lambda` ->
//! `McpLambdaTargetConfiguration` {`lambdaArn`, `toolSchema`}, …}, …} and `PrivateEndpoint`
//! = union{`managedVpcResource` -> `ManagedVpcResource` {`vpcIdentifier`, …}, …} — and
//! `smithy_query(query="operation", operation="UpdateGatewayTarget")` for the second route.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// A `gatewayIdentifier` inside `GatewayIdentifier`'s pattern
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`. No row creates the gateway: a member the request
/// left undefined is refused by the boundary walk, before any handler resolves the resource
/// the path names.
const GATEWAY_ID: &str = "pathgateway-0123456789";

/// A `targetId` inside `TargetId`'s pattern `^[0-9a-zA-Z]{10}$`, for the update route.
const TARGET_ID: &str = "ABCDE12345";

/// A `lambdaArn` inside `LambdaFunctionArn`'s pattern, for the rows whose offending member is
/// somewhere else in the same configuration.
const LAMBDA_ARN: &str = "arn:aws:lambda:us-east-1:000000000000:function:probe";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the status, the error code the body's `__type` carries and its `message`.
struct Answer {
    status: u16,
    code: String,
    message: String,
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = Bytes::from(serde_json::to_vec(body).expect("the request body serializes"));
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    Answer {
        status,
        code: parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        message: parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    }
}

/// A complete API Gateway REST-API-stage target configuration, for a row whose offending
/// member is somewhere else in the request.
fn complete_api_gateway_configuration() -> Value {
    json!({"mcp": {"apiGateway": {
        "restApiId": "a1b2c3d4e5",
        "stage": "live",
        "apiGatewayToolConfiguration": {"toolFilters": []},
    }}})
}

/// AWS's sentence for ONE member the request left undefined, at `member_path`.
fn absent_member_refusal(member_path: &str) -> String {
    format!(
        "1 validation error detected: Value null at '{member_path}' failed to satisfy \
         constraint: Member must not be null"
    )
}

/// RULE: a `@required` member the request leaves undefined is refused with AWS's
/// constraint sentence naming the MODEL's whole traversal to that member — every union
/// variant on the way included — and a path that crosses no union is named exactly as the
/// model already spells it.
#[tokio::test]
async fn an_absent_member_is_named_by_the_models_whole_traversal() {
    let router = router();
    let create = format!("/gateways/{GATEWAY_ID}/targets/");
    let update = format!("/gateways/{GATEWAY_ID}/targets/{TARGET_ID}/");

    // (case, method, uri, the body the row sends, the member path the clause names)
    let rows: [(&str, &str, &str, Value, &str); 8] = [
        (
            "a REST API stage target that names no stage: two union variants deep",
            "POST",
            create.as_str(),
            json!({"targetConfiguration": {"mcp": {"apiGateway": {
                "restApiId": "a1b2c3d4e5",
                "apiGatewayToolConfiguration": {"toolFilters": []},
            }}}}),
            "targetConfiguration.mcp.apiGateway.stage",
        ),
        (
            "the sibling member of the same shape, left undefined instead",
            "POST",
            create.as_str(),
            json!({"targetConfiguration": {"mcp": {"apiGateway": {
                "stage": "live",
                "apiGatewayToolConfiguration": {"toolFilters": []},
            }}}}),
            "targetConfiguration.mcp.apiGateway.restApiId",
        ),
        (
            "a member one structure further in, under the same two variants",
            "POST",
            create.as_str(),
            json!({"targetConfiguration": {"mcp": {"apiGateway": {
                "restApiId": "a1b2c3d4e5",
                "stage": "live",
                "apiGatewayToolConfiguration": {},
            }}}}),
            "targetConfiguration.mcp.apiGateway.apiGatewayToolConfiguration.toolFilters",
        ),
        (
            "another variant of the same union: a Lambda target naming no function",
            "POST",
            create.as_str(),
            json!({"targetConfiguration": {"mcp": {"lambda": {
                "toolSchema": {"s3": {"uri": "s3://tools/schema.json"}},
            }}}}),
            "targetConfiguration.mcp.lambda.lambdaArn",
        ),
        (
            "the other required member of that variant",
            "POST",
            create.as_str(),
            json!({"targetConfiguration": {"mcp": {"lambda": {"lambdaArn": LAMBDA_ARN}}}}),
            "targetConfiguration.mcp.lambda.toolSchema",
        ),
        (
            "a different union of the same request: a managed VPC private endpoint",
            "POST",
            create.as_str(),
            json!({
                "targetConfiguration": complete_api_gateway_configuration(),
                "privateEndpoint": {"managedVpcResource": {
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "endpointIpAddressType": "IPV4",
                }},
            }),
            "privateEndpoint.managedVpcResource.vpcIdentifier",
        ),
        (
            "the same traversal on the other gateway-target write",
            "PUT",
            update.as_str(),
            json!({"targetConfiguration": {"mcp": {"apiGateway": {
                "restApiId": "a1b2c3d4e5",
                "apiGatewayToolConfiguration": {"toolFilters": []},
            }}}}),
            "targetConfiguration.mcp.apiGateway.stage",
        ),
        (
            // A traversal that crosses no union: the path the walk reports is already the
            // model's, so the clause states it unchanged.
            "a member at the top of the input, crossing no union",
            "POST",
            create.as_str(),
            json!({"name": "pathtarget"}),
            "targetConfiguration",
        ),
    ];

    for (case, method, uri, body, member_path) in rows {
        let answer = send(&router, method, uri, &body).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        let expected = absent_member_refusal(member_path);
        assert_eq!(
            answer.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message
        );
    }
}

/// The accepted half of the same rule: a configuration that defines every `@required`
/// member of the variant it chose is NOT refused for any of them — the path rendering
/// changes no decision about which requests are admitted.
#[tokio::test]
async fn a_configuration_defining_every_required_member_is_not_refused_for_one() {
    let router = router();
    let create = format!("/gateways/{GATEWAY_ID}/targets/");

    // (case, the target configuration the row sends) — one per union variant the rows above
    // refuse an absent member of.
    let rows: [(&str, Value); 2] = [
        (
            "a complete REST API stage configuration",
            complete_api_gateway_configuration(),
        ),
        (
            "a complete Lambda configuration",
            json!({"mcp": {"lambda": {
                "lambdaArn": LAMBDA_ARN,
                "toolSchema": {"s3": {"uri": "s3://tools/schema.json"}},
            }}}),
        ),
    ];

    for (case, configuration) in rows {
        let answer = send(
            &router,
            "POST",
            &create,
            &json!({
                "name": "completetarget",
                "targetConfiguration": configuration,
                "credentialProviderConfigurations": [
                    {"credentialProviderType": "GATEWAY_IAM_ROLE"}
                ],
            }),
        )
        .await;
        // The gateway the path names was never created, so this request earns the modelled
        // 404 of the resource it addresses — which is the answer of a request no constraint
        // clause refused.
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the addressed gateway's 404 rather than a constraint \
             refusal, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }
}
