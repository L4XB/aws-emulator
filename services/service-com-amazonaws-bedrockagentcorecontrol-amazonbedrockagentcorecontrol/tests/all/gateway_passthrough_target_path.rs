// SPDX-License-Identifier: CC0-1.0

//! What a gateway serves on the path of an HTTP PASSTHROUGH target: the request it forwards
//! to the endpoint that target names, and the answer it relays back.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A gateway endpoint publishes, beside its own protocol's transport path, one path per
//! > target: `<gateway endpoint>/<targetName>/<path>`. A request there on a `READY`
//! > PASSTHROUGH target is forwarded to that target's `endpoint` with the path at the target
//! > appended — a passthrough target "forwards requests directly to an external HTTP
//! > endpoint" (`smithy_query(query="shape",shape="HttpTargetConfiguration")`) — made as a
//! > session of the GATEWAY'S role signed for the service and Region the target's IAM
//! > credential provider names, and the status, media type and body that endpoint answered
//! > are relayed to the caller, refusal included.
//!
//! The rows differ along what the rule generalises over: the target's `protocolType` (`MCP`
//! and `CUSTOM`, two values of `PassthroughProtocolType`), the path at the target (one the
//! gateway's role may invoke at the stage and one it may not), the first segment (a target
//! the gateway holds and one it does not), and the request's own method and body.
//!
//! Everything about the api behind the targets is written through API Gateway's own control
//! plane, the role and its document live in the IAM store of the SAME shared engine, and
//! every assertion is made over the wire of the URL `CreateGateway` published — so what is
//! checked is what a client of that gateway sees.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;

use crate::gateway_mcp_endpoint::{mcp_message, split_url};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The stage the api behind the targets is deployed to.
const STAGE: &str = "live";

/// The resource path the gateway's role may invoke, and the one it may not.
const GRANTED_PATH: &str = "/echo";
/// See [`GRANTED_PATH`].
const UNGRANTED_PATH: &str = "/vault";

/// The body the granted method's `MOCK` integration answers, which is what proves a
/// forwarded request reached it.
const SERVED_BODY: &str = r#"{"served":"echo"}"#;

/// The name of the inline document the gateway role carries.
const POLICY_NAME: &str = "gateway-invoke";

/// The IAM action an invoke of a deployed method asks for.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// The sentence IAM opens an authorization failure with, which a relayed refusal carries.
const NOT_AUTHORIZED_CLAUSE: &str = "is not authorized to perform: execute-api:Invoke";

/// How long a session minted for one forwarded call may last, which the seeded role admits.
const SESSION_SECONDS: i32 = 3600;

/// How long a poll loop keeps looking for a clock-owed transition before giving up.
/// Generous on purpose: the loop waits for the CONDITION, and the span this service gives
/// the gateway family is far shorter than this, on any host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The terminal status the clock owes a freshly created gateway and target.
const READY: &str = "READY";

/// The emulator the rows run against: this service's control plane and gateway endpoint, and
/// API Gateway beside it on the one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answer off the wire.
struct Answer {
    status: u16,
    body: Value,
    text: String,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator: the suite exercises routing, the handlers
        // and the authorization decisions rather than this process's SigV4 keys.
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// A SigV4 credential scope for `signing_name`, which is what the router routes on.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One request through the router.
    async fn dispatch(
        &self,
        method: &str,
        host: &str,
        uri: &str,
        signing_name: &str,
        body: Option<&Value>,
    ) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host)
            .header("authorization", Self::authorization(signing_name));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        Answer {
            status,
            body: mcp_message(response.body()),
            text,
        }
    }

    /// One API Gateway control-plane call, which must answer `expected`.
    async fn api(
        &self,
        what: &str,
        method: &str,
        uri: &str,
        body: Option<&Value>,
        expected: u16,
    ) -> Value {
        let answer = self
            .dispatch(
                method,
                &format!("apigateway.{REGION}.amazonaws.com"),
                uri,
                "apigateway",
                body,
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "setup {what}: expected HTTP {expected}, got {} with {}",
            answer.status, answer.body
        );
        answer.body
    }

    /// One AgentCore control-plane call.
    async fn control(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        self.dispatch(
            method,
            &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
            uri,
            "bedrock-agentcore",
            body,
        )
        .await
    }

    /// One signed request to a path the gateway at `url` publishes, driven the way a client
    /// holding that URL drives it: the URL's own host, the path under it.
    async fn gateway(&self, case: &str, url: &str, method: &str, body: Option<&Value>) -> Answer {
        let (host, path) = split_url(case, url);
        self.dispatch(method, &host, &path, "bedrock-agentcore", body)
            .await
    }

    /// Stand up the api the targets forward to: one method per path of [`GRANTED_PATH`] and
    /// [`UNGRANTED_PATH`], behind a `MOCK` integration, deployed to [`STAGE`]. Answers the
    /// api's id.
    async fn given_rest_api(&self, name: &str) -> String {
        let api = self
            .api(
                "CreateRestApi",
                "POST",
                "/restapis",
                Some(&json!({"name": name})),
                201,
            )
            .await;
        let api_id = string_of("CreateRestApi", &api, "id");
        let root = string_of("CreateRestApi", &api, "rootResourceId");
        for path in [GRANTED_PATH, UNGRANTED_PATH] {
            let created = self
                .api(
                    "CreateResource",
                    "POST",
                    &format!("/restapis/{api_id}/resources/{root}"),
                    Some(&json!({"pathPart": path.trim_start_matches('/')})),
                    201,
                )
                .await;
            let resource_id = string_of("CreateResource", &created, "id");
            let route = format!("/restapis/{api_id}/resources/{resource_id}/methods/POST");
            self.api(
                "PutMethod",
                "PUT",
                &route,
                Some(&json!({"authorizationType": "AWS_IAM"})),
                201,
            )
            .await;
            self.api(
                "PutIntegration",
                "PUT",
                &format!("{route}/integration"),
                Some(&json!({"type": "MOCK"})),
                201,
            )
            .await;
            self.api(
                "PutMethodResponse",
                "PUT",
                &format!("{route}/responses/200"),
                Some(&json!({})),
                201,
            )
            .await;
            self.api(
                "PutIntegrationResponse",
                "PUT",
                &format!("{route}/integration/responses/200"),
                Some(&json!({"responseTemplates": {"application/json": SERVED_BODY}})),
                201,
            )
            .await;
        }
        self.api(
            "CreateDeployment",
            "POST",
            &format!("/restapis/{api_id}/deployments"),
            Some(&json!({"stageName": STAGE})),
            201,
        )
        .await;
        api_id
    }

    /// Record the role `name` as `iam:CreateRole` records it, allowed `INVOKE_ACTION` on
    /// `resource` alone. Answers the role's ARN.
    fn given_role(&self, name: &str, resource: &str) -> String {
        let role_arn = format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id());
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.roles.insert(
            iam::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: sts::role_id(&role_arn),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: Some(SESSION_SECONDS),
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        store.role_inline_policies.insert(
            iam::name_key(name),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": INVOKE_ACTION,
                            "Resource": resource,
                        }],
                    })
                    .to_string(),
                },
            )]),
        );
        role_arn
    }

    /// Create an `MCP` gateway whose role is `role_arn`, and answer its `(id, url)`.
    async fn given_gateway(&self, name: &str, role_arn: &str) -> (String, String) {
        let answer = self
            .control(
                "POST",
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": role_arn,
                    "protocolType": "MCP",
                    "authorizerType": "AWS_IAM",
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGateway: expected HTTP 202, got {} with {}",
            answer.status, answer.body
        );
        let gateway_id = string_of("CreateGateway", &answer.body, "gatewayId");
        self.settled(&format!("/gateways/{gateway_id}/")).await;
        (
            gateway_id,
            string_of("CreateGateway", &answer.body, "gatewayUrl"),
        )
    }

    /// Create a passthrough target named `name` on `gateway_id`, forwarding to the stage of
    /// `api_id` and signing outbound as the gateway's role for `execute-api`.
    async fn given_passthrough_target(
        &self,
        gateway_id: &str,
        name: &str,
        endpoint: &str,
        protocol_type: &str,
    ) {
        let answer = self
            .control(
                "POST",
                &format!("/gateways/{gateway_id}/targets/"),
                Some(&json!({
                    "name": name,
                    "targetConfiguration": {"http": {"passthrough": {
                        "endpoint": endpoint,
                        "protocolType": protocol_type,
                    }}},
                    "credentialProviderConfigurations": [{
                        "credentialProviderType": "GATEWAY_IAM_ROLE",
                        "credentialProvider": {"iamCredentialProvider": {
                            "service": "execute-api",
                            "region": REGION,
                        }},
                    }],
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGatewayTarget {name:?}: expected HTTP 202, got {} with {}",
            answer.status, answer.body
        );
        let target_id = string_of("CreateGatewayTarget", &answer.body, "targetId");
        self.settled(&format!("/gateways/{gateway_id}/targets/{target_id}/"))
            .await;
    }

    /// Read a resource again until it reports `READY`: the transition is the clock's, so the
    /// loop looks for the CONDITION rather than waiting a fixed time.
    async fn settled(&self, uri: &str) {
        let started = Instant::now();
        loop {
            let read = self.control("GET", uri, None).await;
            let status = read.body["status"].as_str().unwrap_or_default().to_string();
            if status == READY {
                return;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup {uri:?}: expected the clock-owed transition to {READY}, last read \
                 {status:?} ({})",
                read.body
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// The address the stage of `api_id` is reached at ON THIS EMULATOR, which is what a client
/// configures a passthrough target with: this process's own endpoint, the reserved prefix
/// the data plane serving deployed stages reads, then the api and the stage.
fn stage_endpoint(api_id: &str) -> String {
    format!("https://127.0.0.1:9297/_aws/execute-api/{api_id}/{STAGE}")
}

/// The address AWS ITSELF publishes that stage at, which is the other spelling a client
/// configures a passthrough target with: `{rest-api-id}.execute-api.{region}.amazonaws.com`,
/// a host this emulator answers for.
fn published_stage_endpoint(api_id: &str) -> String {
    format!("https://{api_id}.execute-api.{REGION}.amazonaws.com/{STAGE}")
}

/// A required string member of a response body.
fn string_of(what: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("{what} must carry a non-empty {member:?}, got {body}"))
}

/// The address a target's own path is reached at, for a gateway publishing `url`: the
/// gateway's endpoint with its transport path replaced by the target's name and the path at
/// it, which is the join a client holding the URL makes.
fn target_url(url: &str, target: &str, at_target: &str) -> String {
    format!(
        "{}/{target}{at_target}",
        url.trim_end_matches('/').trim_end_matches("/mcp")
    )
}

/// RULE: a request on a passthrough target's own path is forwarded to the endpoint the target
/// names, as a session of the gateway's role, and the endpoint's answer is what the caller
/// reads.
#[tokio::test]
async fn a_passthrough_target_forwards_the_callers_request_to_its_endpoint() {
    let emulator = Emulator::new();
    let api_id = emulator.given_rest_api("passthrough-api").await;
    // The role may invoke the granted path of this stage and nothing else, so one forwarded
    // call is served and the other draws the stage's own refusal.
    let role_arn = emulator.given_role(
        "PassthroughGatewayRole",
        &format!("arn:aws:execute-api:{REGION}:*:{api_id}/{STAGE}/POST{GRANTED_PATH}"),
    );
    let (gateway_id, url) = emulator
        .given_gateway("passthroughgateway", &role_arn)
        .await;
    // One target per `PassthroughProtocolType` the recorded run configures, and one per
    // spelling of the stage's address: what a passthrough target forwards depends on neither
    // the protocol it declares nor which address of that one stage it was configured with.
    for (target, protocol_type, endpoint) in [
        ("crates", "MCP", stage_endpoint(&api_id)),
        ("lids", "CUSTOM", stage_endpoint(&api_id)),
        ("pallets", "MCP", published_stage_endpoint(&api_id)),
    ] {
        emulator
            .given_passthrough_target(&gateway_id, target, &endpoint, protocol_type)
            .await;
    }

    // (case, the target the path names, the path at it, the status the caller reads)
    let rows: Vec<(&str, &str, &str, u16)> = vec![
        ("an MCP passthrough target", "crates", GRANTED_PATH, 200),
        ("a CUSTOM passthrough target", "lids", GRANTED_PATH, 200),
        (
            "a target configured with the address AWS publishes for the stage",
            "pallets",
            GRANTED_PATH,
            200,
        ),
        (
            "a path outside the gateway role's grant",
            "crates",
            UNGRANTED_PATH,
            403,
        ),
    ];
    for (case, target, at_target, expected) in rows {
        let answer = emulator
            .gateway(
                case,
                &target_url(&url, target, at_target),
                "POST",
                Some(&json!({"asked": case})),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected the endpoint's own HTTP {expected}, got {} with {:?}",
            answer.status, answer.text
        );
        match expected {
            200 => assert_eq!(
                answer.body,
                serde_json::from_str::<Value>(SERVED_BODY).unwrap_or(Value::Null),
                "case {case:?}: expected the integration's body {SERVED_BODY}, got {:?}",
                answer.text
            ),
            _ => {
                assert!(
                    answer.text.contains(NOT_AUTHORIZED_CLAUSE),
                    "case {case:?}: expected the stage's own refusal to be relayed, got {:?}",
                    answer.text
                );
                assert!(
                    answer.text.contains(&api_id),
                    "case {case:?}: expected the refusal to name the method of api \
                     {api_id:?}, got {:?}",
                    answer.text
                );
            }
        }
    }

    // A first segment naming no target of this gateway addresses nothing it publishes.
    let unknown = emulator
        .gateway(
            "a path naming no target",
            &target_url(&url, "nosuchtarget", GRANTED_PATH),
            "POST",
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        (
            unknown.status,
            unknown.body["__type"].as_str().unwrap_or_default(),
        ),
        (404, "ResourceNotFoundException"),
        "case \"a path naming no target\": expected the endpoint's not-found, got {} with {:?}",
        unknown.status,
        unknown.text
    );

    // Forwarding changes nothing a later caller sees: the same call is served again.
    let again = emulator
        .gateway(
            "the same call again",
            &target_url(&url, "crates", GRANTED_PATH),
            "POST",
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        again.status, 200,
        "case \"the same call again\": expected the forward to be served again, got {} with \
         {:?}",
        again.status, again.text
    );
}

/// RULE: the gateway's own MCP endpoint is unchanged by the paths its targets publish — a
/// passthrough target declares no tool, so the gateway advertises none for it.
#[tokio::test]
async fn a_passthrough_target_publishes_a_path_and_advertises_no_tool() {
    let emulator = Emulator::new();
    let api_id = emulator.given_rest_api("passthrough-tools-api").await;
    let role_arn = emulator.given_role(
        "PassthroughToolsGatewayRole",
        &format!("arn:aws:execute-api:{REGION}:*:{api_id}/{STAGE}/POST{GRANTED_PATH}"),
    );
    let (gateway_id, url) = emulator
        .given_gateway("passthroughtoolsgateway", &role_arn)
        .await;
    emulator
        .given_passthrough_target(&gateway_id, "crates", &stage_endpoint(&api_id), "MCP")
        .await;

    let listed = emulator
        .gateway(
            "tools/list",
            &url,
            "POST",
            Some(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})),
        )
        .await;
    assert_eq!(
        (listed.status, &listed.body["result"]["tools"]),
        (200, &json!([])),
        "case \"tools/list\": expected a gateway whose only target is a passthrough to \
         advertise no tool, got {} with {:?}",
        listed.status,
        listed.text
    );
}
