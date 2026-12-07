// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack does with an `AWS::BedrockAgentCore::Evaluator` whose
//! LLM-as-a-Judge instructions write a placeholder the AgentCore control plane defines no
//! substitution for.
//!
//! The rule under test: **a resource whose owning service REFUSES the create fails, and the
//! stack rolls back — the resource's event carries that service's own sentence quoted in the
//! provider envelope, the stack settles `ROLLBACK_COMPLETE`, and nothing is left behind in the
//! owning service.** The refusal itself is the AgentCore control plane's: an evaluator's
//! instructions may write only the placeholders that service defines, so a template that writes
//! another token is not deployable, and a deployment pipeline that waits for a terminal stack
//! status sees the rollback rather than a success over a judge prompt the service would never
//! have accepted.
//!
//! Two crates have to agree for that to hold — CloudFormation makes the call and the control
//! plane refuses it — so the suite lives here: a crate-local test can only ever see one side of
//! it. The same rule's happy path is `cloudformation_provisions_the_agentcore_estate.rs`.
//!
//! What the rows span: the form of the undefined token (a defined name in the doubled braces a
//! templating language uses, and a name the service defines nothing for), beside the positive
//! control — the identical template whose instructions write a token the service DOES define,
//! which must still deploy and read back.
//!
//! Nothing here waits a fixed time: a deployment's transition is clock-owed, so every wait polls
//! the condition until it holds or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate shares,
// written once in `all/query_wire.rs`.
use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore control plane shares with the AgentCore data plane.
const AGENTCORE: &str = "bedrock-agentcore";

/// How long a clock-owed transition is waited for before the wait is a failure.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The sentence the control plane refuses instructions writing an undefined placeholder with:
/// fixed text and the names that service defines, in the order it lists them. Spelled out here
/// rather than read off the implementation, so a drift in either is a failing test.
const UNDEFINED_PLACEHOLDER_MESSAGE: &str =
    "Instructions contain invalid placeholders. Allowed placeholders: context, assistant_turn, \
     tool_turn, available_tools, actual_tool_trajectory, expected_tool_trajectory, assertions, \
     expected_response, system_instructions, user_message, available_skills, invoked_skill, \
     skill_content";

/// The class CloudFormation puts a provider's report of a REFUSED request in.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The emulator with the two services these rows exercise, on ONE engine.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AgentCore control-plane operation over its own restJson1 wire.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|document| document.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "host",
            format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        )
        .header("content-type", "application/json")
        .header("authorization", authorization(AGENTCORE))
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answer)
}

/// Whether a stack status is one a deployment STOPS in.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Create a stack and wait for it to rest in a terminal status, answering that `DescribeStacks`
/// body.
async fn settled_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200 while waiting, got {status} {body}"
        );
        if opt_element(&body, "StackStatus").is_some_and(|held| is_terminal(&held)) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never rested in a terminal status; last saw {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `(evaluatorId, evaluatorArn)` pair `ListEvaluators` reports for an evaluator named
/// `name`. `ListEvaluators` (`POST /evaluators`) takes no name filter — only `maxResults` and
/// `nextToken`, as query parameters — so the page is read whole and narrowed on the summary's
/// own `evaluatorName`, which is how a client finds the evaluator a template declared.
async fn listed_evaluators(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String)> {
    let (status, listed) = agentcore(router, "POST", "/evaluators", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListEvaluators, got {status} ({listed})"
    );
    listed["evaluators"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .filter(|summary| summary["evaluatorName"].as_str() == Some(name))
                .map(|summary| {
                    (
                        summary["evaluatorId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                        summary["evaluatorArn"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A template whose single resource is an evaluator carrying `instructions`, publishing the
/// values the type returns. `Level`, `EvaluatorConfig` and the rating scale are what
/// `CreateEvaluator` requires of an LLM-as-a-Judge evaluator.
fn template(evaluator_name: &str, instructions: &str) -> String {
    json!({
        "Resources": {
            "Evaluator": {
                "Type": "AWS::BedrockAgentCore::Evaluator",
                "Properties": {
                    "EvaluatorName": evaluator_name,
                    "Level": "TRACE",
                    "EvaluatorConfig": {
                        "LlmAsAJudge": {
                            "Instructions": instructions,
                            "RatingScale": {"Numerical": [
                                {"Value": 1.0, "Label": "poor",
                                 "Definition": "the agent answered badly"},
                                {"Value": 5.0, "Label": "excellent",
                                 "Definition": "the agent answered well"}
                            ]},
                            "ModelConfig": {"BedrockEvaluatorModelConfig": {
                                "ModelId": "amazon.nova-lite-v1:0"
                            }}
                        }
                    }
                }
            }
        },
        "Outputs": {
            "EvaluatorId": {"Value": {"Fn::GetAtt": ["Evaluator", "EvaluatorId"]}},
            "EvaluatorArn": {"Value": {"Ref": "Evaluator"}}
        }
    })
    .to_string()
}

/// An evaluator whose instructions write a placeholder the control plane defines no
/// substitution for fails its resource and rolls the stack back: the event quotes that
/// service's own sentence under the class of a refused request, and the control plane holds no
/// evaluator under the templated name.
#[tokio::test]
async fn an_undeployable_evaluator_rolls_the_stack_back_with_the_services_own_reason() {
    // (case, the stack's name, the evaluator's name, the instructions the template writes)
    let rows: [(&str, &str, &str, &str); 2] = [
        (
            "a defined name written in doubled braces",
            "agentcore-evaluator-doubled-braces",
            "stackBadBraces",
            "Rate this response: {{assistant_turn}}",
        ),
        (
            "a name the service defines nothing for",
            "agentcore-evaluator-undefined-name",
            "stackBadName",
            "Rate this response: {agent_answer}",
        ),
    ];

    for (case, stack_name, evaluator_name, instructions) in rows {
        let router = build_router();
        let body = settled_stack(
            &router,
            case,
            stack_name,
            &template(evaluator_name, instructions),
        )
        .await;
        assert_eq!(
            opt_element(&body, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: a template the owning service refuses is rolled back, got {body}"
        );

        // The resource's own event is the only account a client gets of WHY: the control
        // plane's sentence, quoted in the provider envelope, under the class of a refused
        // request.
        let (status, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackEvents, got {status} ({events})"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        let quoted = reasons
            .iter()
            .find(|reason| reason.contains(UNDEFINED_PLACEHOLDER_MESSAGE))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a failure reason quoting the control plane's \
                     sentence, got {reasons:?}"
                )
            });
        for expected in [
            "Service: Bedrock AgentCore Control",
            "Operation: CreateEvaluator",
            "Status Code: 400",
            "Error Code: ValidationException",
            &format!("HandlerErrorCode: {INVALID_REQUEST}"),
        ] {
            assert!(
                quoted.contains(expected),
                "case {case:?}: the reason names {expected:?}, got {quoted:?}"
            );
        }
        let failed = elements(&events, "ResourceStatus");
        assert!(
            failed.iter().any(|status| status == "CREATE_FAILED"),
            "case {case:?}: the refused resource is reported CREATE_FAILED, got {failed:?}"
        );

        // Nothing was left behind: the control plane holds no evaluator under that name, so
        // the name is free for a corrected template.
        let listed = listed_evaluators(&router, case, evaluator_name).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: the rolled-back stack left no evaluator under {evaluator_name:?}, \
             got {listed:?}"
        );

        // The refusal belongs to the control plane, which answers it to a direct caller too.
        let (status, refused) = agentcore(
            &router,
            "POST",
            "/evaluators/create",
            Some(json!({
                "evaluatorName": "directBadJudge",
                "level": "TRACE",
                "evaluatorConfig": {"llmAsAJudge": {
                    "instructions": instructions,
                    "ratingScale": {"numerical": [
                        {"value": 1.0, "label": "poor",
                         "definition": "the agent answered badly"},
                        {"value": 5.0, "label": "excellent",
                         "definition": "the agent answered well"}
                    ]},
                    "modelConfig": {"bedrockEvaluatorModelConfig": {
                        "modelId": "amazon.nova-lite-v1:0"
                    }}
                }}
            })),
        )
        .await;
        assert_eq!(
            (status, refused["message"].as_str()),
            (400, Some(UNDEFINED_PLACEHOLDER_MESSAGE)),
            "case {case:?}: CreateEvaluator refuses the same instructions itself, got {status} \
             ({refused})"
        );
    }
}

/// The positive control: the identical template whose instructions write a token the service
/// DOES define deploys, and the evaluator reads back through the control plane under the
/// identity the stack published.
#[tokio::test]
async fn a_deployable_evaluator_still_completes_and_reads_back() {
    let router = build_router();
    let case = "instructions writing a defined placeholder";
    let evaluator_name = "stackGoodJudge";
    let instructions = "Rate the helpfulness of this response: {assistant_turn}";
    let body = settled_stack(
        &router,
        case,
        "agentcore-evaluator-deployable",
        &template(evaluator_name, instructions),
    )
    .await;
    assert_eq!(
        opt_element(&body, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: a deployable template completes, got {body}"
    );

    let outputs = outputs_of(&body);
    let evaluator_id = outputs
        .get("EvaluatorId")
        .unwrap_or_else(|| panic!("case {case:?}: no EvaluatorId output in {body}"))
        .clone();
    let evaluator_arn = outputs
        .get("EvaluatorArn")
        .unwrap_or_else(|| panic!("case {case:?}: no EvaluatorArn output in {body}"))
        .clone();

    let (status, reported) = agentcore(
        &router,
        "GET",
        &format!("/evaluators/{evaluator_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the control plane holds the evaluator the stack published, got {status} \
         ({reported})"
    );
    assert_eq!(
        (
            reported["evaluatorId"].as_str(),
            reported["evaluatorArn"].as_str(),
            reported["evaluatorConfig"]["llmAsAJudge"]["instructions"].as_str()
        ),
        (
            Some(evaluator_id.as_str()),
            Some(evaluator_arn.as_str()),
            Some(instructions)
        ),
        "case {case:?}: the read reports the identity the stack published and the instructions \
         the template wrote, got {reported}"
    );

    let listed = listed_evaluators(&router, case, evaluator_name).await;
    assert_eq!(
        listed,
        vec![(evaluator_id, evaluator_arn)],
        "case {case:?}: the evaluator listed under the templated name is the one the stack \
         published, got {listed:?}"
    );
}
