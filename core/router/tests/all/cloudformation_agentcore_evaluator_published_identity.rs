// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack publishes for an evaluator — and for its sibling type whose
//! create mints the same kind of identity — is the identity the Amazon Bedrock AgentCore
//! control plane itself reports for that resource.
//!
//! The rule under test: **a provisioned resource's `Ref` is the primary identifier the owning
//! service's create answered — for these AgentCore types the ARN it minted — and each
//! read-only `<Type>Id` attribute is the identifier that same answer carried, so the pair a
//! stack publishes is the pair that service's OWN LISTING reports for the resource, and the
//! published id is the label its calls bind.** A stack that published anything else would hand
//! a client, another resource of the same template or a later API call an identifier that
//! service does not know, while reporting the stack created.
//!
//! Two crates have to agree for that to hold — CloudFormation makes the create and the AgentCore
//! control plane serves it — so the suite lives here: a crate-local test can only ever see one
//! side of it. The sibling suites `cloudformation_agentcore_estate_identities.rs` and
//! `cloudformation_provisions_the_agentcore_estate.rs` pin the same rule against each type's own
//! READ; this one pins it against the account-wide LISTING a client finds a templated resource
//! through, and against a reference wired from one resource of a stack into another.
//!
//! What the rows span: the resource FAMILY (an evaluator, a dataset), the evaluation LEVEL an
//! evaluator is declared at and so the placeholder set its instructions may write, the form of
//! the declared NAME at both bounds of the modelled name pattern (one character, and the
//! longest the pattern admits, with digits and an underscore in between), whether the
//! declaration states a description, and whether the type's listing pages its page size and
//! resume token as query parameters or in its body — every page of it walked, which is how a
//! client finds a resource a listing takes no name filter for.
//!
//! Nothing here waits a fixed time: a deployment's transition and the control plane's are both
//! clock-owed, so every wait polls the condition until it holds or a generous deadline passes
//! ([`settled_stack`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery percent-encoder and the XML readers every awsQuery suite in this crate shares,
// written once in `all/query_wire.rs`.
use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The Region every request here is signed for, and so the Region the stack and its AgentCore
/// resources belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// The signing name the AgentCore control plane shares with the AgentCore data plane
/// (`sigv4Name: bedrock-agentcore`): the route decides which of the two serves a request.
const AGENTCORE: &str = "bedrock-agentcore";

/// The service principal an execution role this control plane assumes has to admit.
const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the spans the stack and the control plane owe, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a deployment that created everything it declared rests in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How big a page each listing below is asked for, so the walk over `nextToken` is really
/// walked rather than answered whole in one page.
const PAGE_SIZE: i64 = 1;

/// How many pages a walk reads before it gives up, so a listing that kept answering a token
/// fails the test instead of looping: generously more than the resources any row creates.
const PAGE_LIMIT: usize = 64;

/// The emulator with the services these rows exercise, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, the AgentCore control plane the stack
/// calls, IAM — because that control plane resolves an execution role against this account's IAM
/// before it stores the resource that runs as it — and Amazon CloudWatch Logs, for the log group
/// an online evaluation reads agent traces from.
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
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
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

/// Create a stack, acknowledging the IAM resources a template may declare, wait for it to rest
/// in a terminal status and assert that status is the one a stack that created everything it
/// declared rests in — quoting the resource events, which are what say why, when it is not.
async fn completed_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack_name),
            ("TemplateBody", template),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let body = settled_stack(router, case, stack_name).await;
    if opt_element(&body, "StackStatus").as_deref() != Some(CREATE_COMPLETE) {
        let (_, events) =
            cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        panic!(
            "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {body} with \
             events {events}"
        );
    }
    body
}

/// Poll `DescribeStacks` until the stack rests in a terminal status, answering that body.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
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

/// One output the stack must report, as the text it carries.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// Where a listing takes the page size and the resume token: as query parameters of its URI, or
/// as members of its request body — which differs between the two families below
/// (`smithy_query(query="operation",operation="ListEvaluators,ListDatasets")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paging {
    Query,
    Body,
}

/// How one type's account-wide listing is read: the operation's own binding, the member its page
/// of summaries travels under, and the summary members carrying the resource's name and the pair
/// under test.
#[derive(Debug, Clone, Copy)]
struct Listing {
    operation: &'static str,
    uri: &'static str,
    paging: Paging,
    items: &'static str,
    name_member: &'static str,
    id_member: &'static str,
    arn_member: &'static str,
}

/// Every `(id, arn)` pair a type's own listing reports for the resource named `name`, read one
/// page at a time: these listings take no name filter, so a client walks every page and narrows
/// on the summary's own name — which is how the resource a template declared is found.
async fn listed_identities(
    router: &MultiServiceRouter,
    case: &str,
    listing: &Listing,
    name: &str,
) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut resume: Option<String> = None;
    for _ in 0..PAGE_LIMIT {
        let (uri, body) = match listing.paging {
            Paging::Query => {
                let mut uri = format!("{}?maxResults={PAGE_SIZE}", listing.uri);
                if let Some(token) = &resume {
                    uri.push_str(&format!("&nextToken={}", form_encode(token)));
                }
                (uri, None)
            }
            Paging::Body => {
                let mut body = json!({"maxResults": PAGE_SIZE});
                if let Some(token) = &resume {
                    body["nextToken"] = json!(token);
                }
                (listing.uri.to_string(), Some(body))
            }
        };
        let (status, page) = agentcore(router, "POST", &uri, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {}, got {status} with {page}",
            listing.operation
        );
        let summaries = page[listing.items].as_array().cloned().unwrap_or_default();
        for summary in &summaries {
            if summary[listing.name_member].as_str() == Some(name) {
                found.push((
                    summary[listing.id_member]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    summary[listing.arn_member]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ));
            }
        }
        match page["nextToken"].as_str() {
            Some(token) => resume = Some(token.to_string()),
            None => return found,
        }
    }
    panic!(
        "case {case:?}: {} kept answering a nextToken for more than {PAGE_LIMIT} pages",
        listing.operation
    );
}

/// The listing of the evaluators an account holds (`ListEvaluators`, `POST /evaluators`, whose
/// `maxResults` and `nextToken` are `@httpQuery` parameters).
const EVALUATORS: Listing = Listing {
    operation: "ListEvaluators",
    uri: "/evaluators",
    paging: Paging::Query,
    items: "evaluators",
    name_member: "evaluatorName",
    id_member: "evaluatorId",
    arn_member: "evaluatorArn",
};

/// The listing of the datasets an account holds (`ListDatasets`, `POST /datasets/list`, whose
/// `maxResults` and `nextToken` travel in the request BODY).
const DATASETS: Listing = Listing {
    operation: "ListDatasets",
    uri: "/datasets/list",
    paging: Paging::Body,
    items: "datasets",
    name_member: "datasetName",
    id_member: "datasetId",
    arn_member: "datasetArn",
};

/// A template whose one resource is `logical`, publishing its `Ref` and each attribute in
/// `attributes`, so one row's assertions read every value its type publishes.
fn one_resource_template(
    logical: &str,
    resource_type: &str,
    properties: Value,
    attributes: &[&str],
) -> String {
    let mut outputs = json!({"Ref": {"Value": {"Ref": logical}}});
    for attribute in attributes {
        outputs[*attribute] = json!({"Value": {"Fn::GetAtt": [logical, attribute]}});
    }
    json!({
        "Resources": {logical: {"Type": resource_type, "Properties": properties}},
        "Outputs": outputs
    })
    .to_string()
}

/// An LLM-as-a-Judge configuration whose instructions reference `placeholder`, with the rating
/// scale and model configuration `CreateEvaluator` requires of one.
fn llm_as_a_judge(placeholder: &str) -> Value {
    json!({
        "LlmAsAJudge": {
            "Instructions": format!("Rate the agent given {{{placeholder}}}."),
            "RatingScale": {"Numerical": [
                {"Definition": "the answer is wrong", "Value": 1.0, "Label": "poor"},
                {"Definition": "the answer is right", "Value": 5.0, "Label": "excellent"}
            ]},
            "ModelConfig": {"BedrockEvaluatorModelConfig": {"ModelId": "amazon.nova-lite-v1:0"}}
        }
    })
}

/// A `Source` carrying one inline example with the fields the AgentCore evaluation schemas
/// require of one: the scenario it belongs to and the turn's input.
fn inline_examples() -> Value {
    json!({
        "InlineExamples": {
            "Examples": [{
                "scenario_id": "scenario-one",
                "input": "the first turn",
                "expected": {"score": 1}
            }]
        }
    })
}

/// One row: a declaration of one type, and how a client reads the resource back out of the
/// control plane by what the stack published.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    resource_type: &'static str,
    properties: Value,
    /// The property the declaration states the resource's NAME in, which the listing is
    /// narrowed on: the value is read out of `properties` itself, so the row holds it once.
    name_property: &'static str,
    /// The attribute carrying the ARN the control plane minted, which this type's `Ref` answers.
    arn_attribute: &'static str,
    /// The attribute carrying the identifier the type's own calls bind.
    id_attribute: &'static str,
    /// The ARN path segment this type is addressed under, as its ARN pattern spells it.
    arn_segment: &'static str,
    /// The listing that reports the resource for this account.
    listing: Listing,
    /// The type's own read, given the published identifier.
    read_uri: fn(&str) -> String,
}

/// The name a row's declaration states, read out of the properties document it is declared in
/// so that the value the listing is narrowed on is the very value the template carries.
fn declared_name(case: &str, properties: &Value, property: &str) -> String {
    properties[property]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the declaration to state {property}, got {properties}")
        })
        .to_string()
}

/// A name of the longest form the AgentCore name patterns admit: an initial letter and 47 more
/// characters (`CustomEvaluatorName`/`DatasetName`: `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
fn longest_name(prefix: &str) -> String {
    let mut name = prefix.to_string();
    while name.len() < 48 {
        name.push('x');
    }
    name
}

/// The rows: declarations differing in the family, in the evaluation level and so in the
/// placeholder set the instructions may write, in the form and the length of the declared name,
/// in whether a description is stated, and in where the type's listing carries its paging.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an evaluator evaluating a single request-response interaction",
            stack_name: "agentcore-published-identity-trace",
            resource_type: "AWS::BedrockAgentCore::Evaluator",
            properties: json!({
                "EvaluatorName": "traceJudge",
                "Description": "deployed by a CloudFormation stack",
                "Level": "TRACE",
                // `assistant_turn` is a per-turn placeholder, which a level scoped to one
                // interaction allows.
                "EvaluatorConfig": llm_as_a_judge("assistant_turn")
            }),
            name_property: "EvaluatorName",
            arn_attribute: "EvaluatorArn",
            id_attribute: "EvaluatorId",
            arn_segment: "evaluator",
            listing: EVALUATORS,
            read_uri: |id| format!("/evaluators/{id}"),
        },
        Row {
            case: "an evaluator evaluating a whole conversation session, stating no description",
            stack_name: "agentcore-published-identity-session",
            resource_type: "AWS::BedrockAgentCore::Evaluator",
            properties: json!({
                "EvaluatorName": "Session_Judge_2",
                "Level": "SESSION",
                // `context` is session-wide, so it is allowed at every level.
                "EvaluatorConfig": llm_as_a_judge("context")
            }),
            name_property: "EvaluatorName",
            arn_attribute: "EvaluatorArn",
            id_attribute: "EvaluatorId",
            arn_segment: "evaluator",
            listing: EVALUATORS,
            read_uri: |id| format!("/evaluators/{id}"),
        },
        Row {
            case: "an evaluator evaluating one tool invocation, named one character long",
            stack_name: "agentcore-published-identity-tool-call",
            resource_type: "AWS::BedrockAgentCore::Evaluator",
            properties: json!({
                "EvaluatorName": "E",
                "Level": "TOOL_CALL",
                "EvaluatorConfig": llm_as_a_judge("available_tools")
            }),
            name_property: "EvaluatorName",
            arn_attribute: "EvaluatorArn",
            id_attribute: "EvaluatorId",
            arn_segment: "evaluator",
            listing: EVALUATORS,
            read_uri: |id| format!("/evaluators/{id}"),
        },
        Row {
            case: "an evaluator named the longest the modelled name pattern admits",
            stack_name: "agentcore-published-identity-longest-name",
            resource_type: "AWS::BedrockAgentCore::Evaluator",
            properties: json!({
                "EvaluatorName": longest_name("judge_48_"),
                "Level": "TRACE",
                "EvaluatorConfig": llm_as_a_judge("user_message")
            }),
            name_property: "EvaluatorName",
            arn_attribute: "EvaluatorArn",
            id_attribute: "EvaluatorId",
            arn_segment: "evaluator",
            listing: EVALUATORS,
            read_uri: |id| format!("/evaluators/{id}"),
        },
        Row {
            case: "a dataset, the sibling family whose create mints the same kind of identity \
                   and whose listing pages in its body",
            stack_name: "agentcore-published-identity-dataset",
            resource_type: "AWS::BedrockAgentCore::Dataset",
            properties: json!({
                "DatasetName": "stackIdentityDataset",
                "Description": "deployed by a CloudFormation stack",
                "SchemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1",
                "Source": inline_examples()
            }),
            name_property: "DatasetName",
            arn_attribute: "DatasetArn",
            id_attribute: "DatasetId",
            arn_segment: "dataset",
            listing: DATASETS,
            read_uri: |id| format!("/datasets/{id}"),
        },
    ]
}

/// The `Ref` a stack publishes for one of these resources is the ARN the control plane minted,
/// its `<Type>Id` attribute is the identifier that create answered, and the pair is the one the
/// account's own listing reports for the declared name — so a client that found the resource by
/// name and a client that read the stack's outputs hold the same two values.
#[tokio::test]
async fn a_published_identity_is_the_one_the_control_planes_listing_reports() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let name = declared_name(case, &row.properties, row.name_property);
        let template = one_resource_template(
            "Declared",
            row.resource_type,
            row.properties.clone(),
            &[row.arn_attribute, row.id_attribute],
        );
        let body = completed_stack(&router, case, row.stack_name, &template).await;

        let arn = published(case, &body, row.arn_attribute);
        let id = published(case, &body, row.id_attribute);
        assert_eq!(
            published(case, &body, "Ref"),
            arn,
            "case {case:?}: this type's primary identifier is the ARN the control plane minted, \
             so `Ref` must answer it ({arn:?}), got {body}"
        );

        // The ARN is the one this emulator mints for this account and Region, and the
        // identifier the stack published is its last path segment — the label the type's own
        // calls bind (`EvaluatorArn`/`DatasetArn` patterns).
        let resource_path = format!("{}/{id}", row.arn_segment);
        let fields: Vec<&str> = arn.splitn(6, ':').collect();
        assert_eq!(
            fields,
            vec![
                "arn",
                "aws",
                AGENTCORE,
                REGION,
                ACCOUNT,
                resource_path.as_str()
            ],
            "case {case:?}: expected the published ARN to carry the published id as its last \
             segment, got {arn:?}"
        );

        // What the account's own listing reports for the declared name: exactly one resource,
        // under the pair the stack published for it.
        let listed = listed_identities(&router, case, &row.listing, &name).await;
        assert_eq!(
            listed,
            vec![(id.clone(), arn.clone())],
            "case {case:?}: expected {} to report the resource the stack published \
             ({id:?}, {arn:?}), got {listed:?}",
            row.listing.operation
        );

        // ...and the published id addresses it in that service's own read, which reports the
        // same pair back.
        let (status, reported) = agentcore(&router, "GET", &(row.read_uri)(&id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the control plane to resolve the resource the stack \
             published ({id:?}), got {status} with {reported}"
        );
        assert_eq!(
            (
                reported[row.listing.id_member].as_str(),
                reported[row.listing.arn_member].as_str(),
                reported[row.listing.name_member].as_str(),
            ),
            (Some(id.as_str()), Some(arn.as_str()), Some(name.as_str())),
            "case {case:?}: expected the read to report the identity the stack published for \
             the declared name, got {reported}"
        );
    }
}

/// An IAM role this control plane may assume, as a template resource.
fn execution_role(role_name: &str) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": role_name,
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": AGENTCORE_PRINCIPAL},
                    "Action": "sts:AssumeRole"
                }]
            }
        }
    })
}

/// A template declaring an evaluator and an online evaluation configuration that evaluates with
/// `evaluated`, the evaluator reference the row wires in. `CreateOnlineEvaluationConfig` takes a
/// `@required` rule, data source configuration, execution role and `enableOnCreate`, and the
/// evaluation is asked to RUN — which is what puts the evaluators it names in use.
fn wired_template(evaluator_name: &str, evaluated: Value) -> String {
    json!({
        "Resources": {
            "ExecRole": execution_role("stack-wired-evaluation-role"),
            "LogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": "/aws/bedrock-agentcore/stack-wired-traces"}
            },
            "Evaluator": {
                "Type": "AWS::BedrockAgentCore::Evaluator",
                "Properties": {
                    "EvaluatorName": evaluator_name,
                    "Level": "TRACE",
                    "EvaluatorConfig": llm_as_a_judge("assistant_turn")
                }
            },
            "Config": {
                "Type": "AWS::BedrockAgentCore::OnlineEvaluationConfig",
                "Properties": {
                    "OnlineEvaluationConfigName": "stackWiredConfig",
                    "Rule": {"SamplingConfig": {"SamplingPercentage": 100}},
                    "DataSourceConfig": {"CloudWatchLogs": {
                        "LogGroupNames": [{"Ref": "LogGroup"}],
                        "ServiceNames": ["stackAgentService"]
                    }},
                    "Evaluators": [{"EvaluatorId": evaluated}],
                    "EnableOnCreate": true,
                    "EvaluationExecutionRoleArn": {"Fn::GetAtt": ["ExecRole", "Arn"]}
                }
            }
        },
        "Outputs": {
            "Ref": {"Value": {"Ref": "Evaluator"}},
            "EvaluatorArn": {"Value": {"Fn::GetAtt": ["Evaluator", "EvaluatorArn"]}},
            "EvaluatorId": {"Value": {"Fn::GetAtt": ["Evaluator", "EvaluatorId"]}},
            "ConfigId": {"Value": {"Fn::GetAtt": ["Config", "OnlineEvaluationConfigId"]}}
        }
    })
    .to_string()
}

/// The consequence of the same rule inside one template: an `Fn::GetAtt` of the evaluator's id
/// wired into another resource of the stack names the evaluator the control plane holds, so that
/// service reports THAT evaluator in use by the evaluation — and reports it NOT in use when the
/// evaluation was wired to a different evaluator instead.
#[tokio::test]
async fn an_evaluator_reference_a_template_wires_in_names_the_evaluator_the_service_holds() {
    // (case, the stack's name, the evaluator's name, the reference the configuration evaluates
    //  with, whether the declared evaluator is then in use by that evaluation)
    let rows: [(&str, &str, &str, Value, bool); 2] = [
        (
            "the configuration evaluates with the stack's own evaluator",
            "agentcore-wired-evaluator",
            "wiredJudge",
            json!({"Fn::GetAtt": ["Evaluator", "EvaluatorId"]}),
            true,
        ),
        (
            // A built-in evaluator is one the SERVICE provides, named by the `Builtin.…` form
            // the `EvaluatorId` pattern admits: a reference to one names no evaluator this
            // template declared.
            "the configuration evaluates with a built-in evaluator instead",
            "agentcore-wired-builtin",
            "unwiredJudge",
            json!("Builtin.Helpfulness"),
            false,
        ),
    ];

    for (case, stack_name, evaluator_name, evaluated, in_use) in rows {
        let router = build_router();
        let body = completed_stack(
            &router,
            case,
            stack_name,
            &wired_template(evaluator_name, evaluated),
        )
        .await;

        let arn = published(case, &body, "EvaluatorArn");
        let id = published(case, &body, "EvaluatorId");
        assert_eq!(
            published(case, &body, "Ref"),
            arn,
            "case {case:?}: an evaluator's `Ref` is the ARN the control plane minted, got {body}"
        );

        let (status, reported) = agentcore(&router, "GET", &format!("/evaluators/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the control plane to resolve the evaluator the stack \
             published ({id:?}), got {status} with {reported}"
        );
        assert_eq!(
            (
                reported["evaluatorId"].as_str(),
                reported["evaluatorArn"].as_str(),
                reported["evaluatorName"].as_str(),
            ),
            (Some(id.as_str()), Some(arn.as_str()), Some(evaluator_name)),
            "case {case:?}: expected the read to report the identity the stack published, got \
             {reported}"
        );

        // The evaluation holds the evaluators it names in use: an evaluator a running
        // evaluation evaluates with is locked for modification, which only the evaluator the
        // reference really named can be.
        assert_eq!(
            reported["lockedForModification"].as_bool().unwrap_or(false),
            in_use,
            "case {case:?}: expected the evaluator the stack published to be reported in use by \
             the running evaluation: {in_use}, got {reported}"
        );
        let listed = listed_identities(&router, case, &EVALUATORS, evaluator_name).await;
        assert_eq!(
            listed,
            vec![(id.clone(), arn.clone())],
            "case {case:?}: expected ListEvaluators to report the evaluator the stack published \
             ({id:?}, {arn:?}), got {listed:?}"
        );

        // ...and the configuration itself reports the reference the template wired into it as
        // the identifier that service knows the evaluator by.
        let config_id = published(case, &body, "ConfigId");
        let (status, config) = agentcore(
            &router,
            "GET",
            &format!("/online-evaluation-configs/{config_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the control plane to resolve the configuration the stack \
             published ({config_id:?}), got {status} with {config}"
        );
        let referenced = if in_use {
            id.clone()
        } else {
            "Builtin.Helpfulness".to_string()
        };
        assert_eq!(
            config["evaluators"]
                .as_array()
                .map(|evaluators| evaluators
                    .iter()
                    .map(|reference| reference["evaluatorId"].as_str().unwrap_or_default())
                    .collect::<Vec<_>>()),
            Some(vec![referenced.as_str()]),
            "case {case:?}: expected the configuration to evaluate with {referenced:?}, got \
             {config}"
        );
    }
}
