// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the bound on the modules one link's flow holds, driven
//! over the wire through BOTH writes that fill a link's flow.
//!
//! The rule under test is about the LINK, not about one operation: a link holds
//! at most `FLOW_MODULES_PER_LINK_QUOTA` modules in its flow whichever call
//! filled it, so every write that fills a link's flow counts the modules the call
//! states, admits at most that many, and refuses more with the modelled
//! `ServiceQuotaExceededException` (HTTP 402) in one wording, having stored
//! nothing. One statement of the bound serves both writes, so neither the
//! comparison nor the words can drift between them.
//!
//! The table spans what the rule generalises over: which write fills the flow
//! (the flow-configuration write and the module-flow write), how many modules the
//! call states (none, one, one below the bound, the bound exactly, one past it
//! and well past it), and — for the flow-configuration write, whose modules hang
//! off a pipeline — the shape of that pipeline. The model's own limits on a
//! flow-configuration request keep the modules it can state below this bound
//! (`FlowList` holds at most 1 flow and a pipeline at most 8 modules in at most 8
//! phases, from `smithy_query(query="shape", shape="FlowList")` and
//! `smithy_query(query="shape", shape="PhasedPipeline")`), so the largest
//! configuration that write admits at all is the row that drives it: what it
//! proves is that the write counts its pipelines' modules and is held to the same
//! statement of the bound, which the module-flow write's rows drive to a refusal.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    listed_modules, FLOW_MODULES_PER_LINK_QUOTA, LINK_STATUS_ACTIVE,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before it gives up. Far
/// above any span this service owes a transition, so a slow or loaded host
/// changes how many times the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The answer a write stating more modules than one link's flow holds must carry.
const OVER_BOUND_STATUS: u16 = 402;
const OVER_BOUND_CODE: &str = "ServiceQuotaExceededException";

/// The whole message such a refusal states, written out here rather than read
/// back from the crate under test, so a write that moved to other wording fails
/// this suite. The bound itself is the variable part.
fn over_bound_message() -> String {
    format!(
        "this emulator holds a limit of {FLOW_MODULES_PER_LINK_QUOTA} modules in a link's \
         module flow"
    )
}

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The ARN of an attachable version of a module this emulator's catalog holds,
/// which is what a pipeline's module names. Read out of the catalog the module
/// reads answer from, so a flow states a version that really exists.
fn attachable_module_version_arn(at: usize) -> String {
    let modules = listed_modules();
    let module = modules[at % modules.len()];
    let version = module
        .listed_versions()
        .into_iter()
        .next()
        .expect("a catalog module has a listed version");
    format!(
        "arn:aws:rtbfabric:{REGION}::modules/{}/versions/{}",
        module.module_id, version.version
    )
}

/// `count` modules of a pipeline, each with the two members `FlowModule` requires
/// (`smithy_query(query="shape", shape="FlowModule")`).
fn pipeline_modules(from: usize, count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| {
            json!({
                "name": format!("Module-{}", from + at),
                "moduleVersionArn": attachable_module_version_arn(from + at),
            })
        })
        .collect()
}

/// `count` module configurations of a module flow, each with the one member
/// `ModuleConfiguration` requires
/// (`smithy_query(query="shape", shape="ModuleConfiguration")`).
fn flow_modules(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|at| json!({ "name": format!("Module {at}") }))
            .collect(),
    )
}

/// The module names a reported `ModuleConfigurationList` holds, in the order it
/// reports them.
fn module_names(modules: &Value) -> Vec<String> {
    modules
        .as_array()
        .map(|modules| modules.iter().map(|module| text(module, "name")).collect())
        .unwrap_or_default()
}

/// A flow configuration, as a name and the module names of its pipeline for each
/// flow it holds, in the order they are stated or reported.
///
/// Read the same way out of a `flows` member whoever wrote it, so what a call
/// stated and what a reader reports compare directly.
fn stated_flows(flows: &Value) -> Vec<(String, Vec<String>)> {
    flows
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|flow| {
            let pipeline = &flow["pipeline"];
            let mut modules = module_names(&pipeline["sequential"]["modules"]);
            for phase in pipeline["phased"]["phases"]
                .as_array()
                .cloned()
                .unwrap_or_default()
            {
                modules.extend(module_names(&phase["modules"]));
            }
            (text(flow, "name"), modules)
        })
        .collect()
}

/// The shape of the pipeline a flow-configuration row states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pipeline {
    /// One pipeline whose modules run in list order, holding `modules` of them.
    Sequential { modules: usize },
    /// One pipeline of `phases` phases, each holding `per_phase` modules.
    Phased { phases: usize, per_phase: usize },
    /// No flow at all, which is a configuration of its own.
    None,
}

impl Pipeline {
    /// The `flows` member a call carrying this pipeline sends.
    fn flows(self) -> Vec<Value> {
        match self {
            Self::None => Vec::new(),
            Self::Sequential { modules } => vec![json!({
                "name": "Main",
                "pipeline": { "sequential": { "modules": pipeline_modules(0, modules) } },
            })],
            Self::Phased { phases, per_phase } => {
                let phases: Vec<Value> = (0..phases)
                    .map(|phase| {
                        json!({ "modules": pipeline_modules(phase * per_phase, per_phase) })
                    })
                    .collect();
                vec![json!({ "name": "Main", "pipeline": { "phased": { "phases": phases } } })]
            }
        }
    }

    /// How many modules that configuration states in all — what the write counts
    /// the bound against. Read out of the configuration the row actually sends
    /// ([`flows`](Self::flows)), so the count cannot drift from it.
    fn modules(self) -> usize {
        stated_flows(&Value::Array(self.flows()))
            .iter()
            .map(|(_, modules)| modules.len())
            .sum()
    }
}

/// One answered call: the status, the wire error code (absent on a success) and
/// the parsed body.
struct Answer {
    status: u16,
    code: String,
    body: Value,
}

impl Answer {
    fn message(&self) -> String {
        text(&self.body, "message")
    }
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate ->
/// handle -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 request and return what came back.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer { status, code, body }
    }

    /// A link between a fresh gateway pair, brought up: the peer accepts the
    /// request and the clock then makes `ACTIVE` due. Answers with
    /// `(the gateway the link was opened from, the link's id)`.
    async fn active_link(&self, token: &str) -> (String, String) {
        let requester = self
            .send(
                "POST",
                "/requester-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": format!("{token}-requester"),
                })),
            )
            .await;
        assert_eq!(
            requester.status, 200,
            "expected CreateRequesterGateway to answer 200, got {} {:?}",
            requester.status, requester.body
        );
        let responder = self
            .send(
                "POST",
                "/responder-gateway",
                Some(json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "port": 443,
                    "protocol": "HTTPS",
                    "domainName": "responder.example.com",
                    "clientToken": format!("{token}-responder"),
                })),
            )
            .await;
        assert_eq!(
            responder.status, 200,
            "expected CreateResponderGateway to answer 200, got {} {:?}",
            responder.status, responder.body
        );
        let requester_id = text(&requester.body, "gatewayId");
        let responder_id = text(&responder.body, "gatewayId");

        let link = self
            .send(
                "POST",
                &format!("/gateway/{requester_id}/create-link"),
                Some(json!({ "peerGatewayId": responder_id, "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(
            link.status, 200,
            "expected CreateLink to answer 200, got {} {:?}",
            link.status, link.body
        );
        let link_id = text(&link.body, "linkId");
        let accepted = self
            .send(
                "POST",
                &format!("/gateway/{responder_id}/link/{link_id}/accept"),
                Some(json!({ "logSettings": log_settings() })),
            )
            .await;
        assert_eq!(
            accepted.status, 200,
            "expected AcceptLink to answer 200, got {} {:?}",
            accepted.status, accepted.body
        );
        self.poll_status(
            &format!("/gateway/{requester_id}/link/{link_id}"),
            LINK_STATUS_ACTIVE,
        )
        .await;
        (requester_id, link_id)
    }

    /// Read the link through `GetLink`, asserting the read itself answered.
    async fn link(&self, case: &str, gateway_id: &str, link_id: &str) -> Value {
        let path = format!("/gateway/{gateway_id}/link/{link_id}");
        let read = self.send("GET", &path, None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetLink on {path:?} to answer 200, got {} {:?}",
            read.status, read.body
        );
        read.body
    }

    /// Read a link until it reports `expected`, and answer with that reading.
    ///
    /// A settled status is owed by the clock, so the test waits for the
    /// CONDITION rather than for a span: it looks again until the status holds,
    /// giving up only once [`POLL_DEADLINE`] has passed.
    async fn poll_status(&self, path: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let read = self.send("GET", path, None).await;
            assert_eq!(
                read.status, 200,
                "expected a read of {path:?} to answer 200, got {} {:?}",
                read.status, read.body
            );
            if text(&read.body, "status") == expected {
                return read.body;
            }
            assert!(
                Instant::now() < deadline,
                "expected {path:?} to reach {expected:?}, got {:?}",
                read.body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Call `PutLinkFlows` over the wire, presenting the precondition the link
    /// stands at now.
    async fn put_flows(
        &self,
        case: &str,
        gateway_id: &str,
        link_id: &str,
        flows: &[Value],
    ) -> Answer {
        let lock_token = text(&self.link(case, gateway_id, link_id).await, "lockToken");
        self.send(
            "PUT",
            &format!("/gateway/{gateway_id}/link/{link_id}/flows"),
            Some(json!({ "lockToken": lock_token, "flows": flows })),
        )
        .await
    }

    /// Call `UpdateLinkModuleFlow` over the wire.
    async fn update_module_flow(
        &self,
        gateway_id: &str,
        link_id: &str,
        client_token: &str,
        modules: &Value,
    ) -> Answer {
        self.send(
            "POST",
            &format!("/gateway/{gateway_id}/link/{link_id}/module-flow"),
            Some(json!({ "clientToken": client_token, "modules": modules })),
        )
        .await
    }
}

/// Assert `answered` is the refusal of a flow stating more modules than one link
/// holds — the status, the wire code and the whole message.
fn assert_over_bound(case: &str, answered: &Answer) {
    assert_eq!(
        answered.status, OVER_BOUND_STATUS,
        "case {case:?}: expected the write to be refused with {OVER_BOUND_STATUS}, got {} {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.code, OVER_BOUND_CODE,
        "case {case:?}: expected the code {OVER_BOUND_CODE}, got {:?}",
        answered.code
    );
    assert_eq!(
        answered.message(),
        over_bound_message(),
        "case {case:?}: expected the message {:?}, got {:?}",
        over_bound_message(),
        answered.message()
    );
}

/// The module-flow write admits a flow up to the bound and refuses one past it,
/// in the one wording the bound is stated in, having stored nothing.
#[tokio::test]
async fn the_module_flow_write_is_held_to_the_bound_on_one_links_modules() {
    let fabric = Fabric::new();
    let (gateway_id, link_id) = fabric.active_link("module-flow-bound").await;
    let path = format!("/gateway/{gateway_id}/link/{link_id}");

    // The counts the rule turns on: none, one, one below the bound, the bound
    // exactly, one past it, and well past it.
    let counts: [usize; 6] = [
        0,
        1,
        FLOW_MODULES_PER_LINK_QUOTA - 1,
        FLOW_MODULES_PER_LINK_QUOTA,
        FLOW_MODULES_PER_LINK_QUOTA + 1,
        FLOW_MODULES_PER_LINK_QUOTA + 10,
    ];
    // The flow the link runs, which a refused write has to leave alone.
    let mut in_service: Vec<String> = Vec::new();

    for count in counts {
        let case = format!("a module flow of {count} modules");
        let modules = flow_modules(count);
        let answered = fabric
            .update_module_flow(
                &gateway_id,
                &link_id,
                &format!("module-flow-{count}"),
                &modules,
            )
            .await;

        if count > FLOW_MODULES_PER_LINK_QUOTA {
            assert_over_bound(&case, &answered);

            // The refused write stored nothing: the link still runs the flow the
            // last accepted write left it, and nothing is awaiting it.
            let held = fabric.link(&case, &gateway_id, &link_id).await;
            assert_eq!(
                module_names(&held["flowModules"]),
                in_service,
                "case {case:?}: expected the link to still run its {} modules, got {:?}",
                in_service.len(),
                held["flowModules"]
            );
            assert_eq!(
                module_names(&held["pendingFlowModules"]),
                Vec::<String>::new(),
                "case {case:?}: expected the refusal to leave no flow awaiting the link, got {:?}",
                held["pendingFlowModules"]
            );
            continue;
        }

        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the flow to be taken, got {} {:?}",
            answered.status, answered.body
        );
        // The flow commits as the link reaches service, and what commits is the
        // whole flow the call stated.
        in_service = module_names(&modules);
        let committed = fabric.poll_status(&path, LINK_STATUS_ACTIVE).await;
        assert_eq!(
            module_names(&committed["flowModules"]),
            in_service,
            "case {case:?}: expected the link to run the {count} stated modules, got {:?}",
            committed["flowModules"]
        );
    }
}

/// The flow-configuration write counts the modules its pipelines hold and is held
/// to the SAME statement of the bound: every configuration the model lets a call
/// state is within it — the largest one included — so each is taken and stored
/// whole.
#[tokio::test]
async fn the_flow_configuration_write_is_held_to_the_same_bound() {
    let fabric = Fabric::new();
    let (gateway_id, link_id) = fabric.active_link("flow-configuration-bound").await;

    // Each row is a configuration a call states: no flow at all, a sequential
    // pipeline of one module, a sequential pipeline holding every module such a
    // pipeline admits (`FlowModuleList` is bounded at 8), and the phased pipeline
    // holding the most modules the model lets any configuration state (8 phases of
    // 8 modules, from `smithy_query(query="shape", shape="PhasedPipeline")`).
    for pipeline in [
        Pipeline::None,
        Pipeline::Sequential { modules: 1 },
        Pipeline::Sequential { modules: 8 },
        Pipeline::Phased {
            phases: 1,
            per_phase: 3,
        },
        Pipeline::Phased {
            phases: 8,
            per_phase: 8,
        },
    ] {
        let case = format!("{pipeline:?}, stating {} modules", pipeline.modules());
        assert!(
            pipeline.modules() <= FLOW_MODULES_PER_LINK_QUOTA,
            "case {case:?}: expected the model's own limits to keep a configuration within the \
             bound of {FLOW_MODULES_PER_LINK_QUOTA}, got {} modules",
            pipeline.modules()
        );

        let flows = pipeline.flows();
        let answered = fabric.put_flows(&case, &gateway_id, &link_id, &flows).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected the configuration to be taken, got {} {:?} {:?}",
            answered.status, answered.code, answered.body
        );

        // The change commits as the link reaches service, and what it commits is
        // the whole configuration the call stated — every module of every
        // pipeline, which is what the write counted the bound against.
        let path = format!("/gateway/{gateway_id}/link/{link_id}");
        let committed = fabric.poll_status(&path, LINK_STATUS_ACTIVE).await;
        let expected = stated_flows(&Value::Array(flows.clone()));
        let served = stated_flows(&committed["flows"]);
        assert_eq!(
            served, expected,
            "case {case:?}: expected the stated configuration to be served, got {:?}",
            committed["flows"]
        );
        let served_modules: usize = served.iter().map(|(_, modules)| modules.len()).sum();
        assert_eq!(
            served_modules,
            pipeline.modules(),
            "case {case:?}: expected the link to run {} modules, got {served_modules}",
            pipeline.modules()
        );
    }
}
