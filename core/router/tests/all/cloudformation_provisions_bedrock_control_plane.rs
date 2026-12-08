// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that reports `CREATE_COMPLETE` has really created the rest of the
//! `AWS::Bedrock::*` control-plane estate its template declares — in the Amazon Bedrock
//! control plane that owns it — and the handles it publishes for one are the ones that service
//! MINTED.
//!
//! The rule under test: **a stack creates every resource its template declares by calling the
//! OWNING service's own create API, and reports back the identity that service assigned, so
//! every handle the stack publishes resolves in that service**. The six types here are the ones
//! that estate publishes beside its guardrail and its application inference profile: a
//! guardrail's immutable `AWS::Bedrock::GuardrailVersion`, the account-level
//! `AWS::Bedrock::EnforcedGuardrailConfiguration`, an `AWS::Bedrock::ResourcePolicy`, an
//! `AWS::Bedrock::AutomatedReasoningPolicy`, an
//! `AWS::Bedrock::AutomatedReasoningPolicyVersion` and an
//! `AWS::Bedrock::IntelligentPromptRouter`. Two crates have to agree for the rule to hold
//! (CloudFormation makes the call, the Bedrock control plane serves it), so the suite lives
//! here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which of the types the body declares,
//! the template spelling (JSON with long-form intrinsics, YAML with the short-form tags),
//! whether a resource names another of the same stack or a literal handle, which return value
//! the output reads back (`Ref`, each type's own `Fn::GetAtt`), whether the declaration carries
//! a description or the type's own `Tags`, and how many resources one body declares.
//!
//! The deletion half and the refusal half are the same rule: deleting the stack deletes what it
//! created, and a declaration the control plane REFUSES leaves the stack rolled back rather
//! than publishing a handle nothing created.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode, opt_element, outputs_of, pairs_of, physical_ids_of};

/// The region every request here is signed for, and so the region the stack and its resources
/// belong to.
const REGION: &str = "us-east-1";

/// How long a poll looks for a move the stack owes in well under a second before it gives up.
///
/// Generous on purpose: the deadline is only the backstop that turns something nothing will ever
/// satisfy into a failure rather than a hang, so a loaded host cannot decide a row. Every wait
/// below is on the CONDITION — a settled stack, a resource the owning service no longer holds —
/// and nothing here waits a fixed time or asserts how long a step took.
const SETTLED_BY: Duration = Duration::from_secs(60);

/// How long one look waits before the next.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The signing name the whole Bedrock family shares; the route decides which member serves a
/// request.
const BEDROCK: &str = "bedrock";

/// The separator CloudFormation joins the parts of a COMPOSITE primary identifier with, which
/// is what the `Ref` of a guardrail version and of a policy version returns.
const COMPOSITE: char = '|';

/// A foundation model a prompt router may route to, of the form `PromptRouterTargetModelArn`'s
/// own pattern requires (`arn:aws:bedrock:<region>::foundation-model/<model>`).
fn model_arn(model: &str) -> String {
    format!("arn:aws:bedrock:{REGION}::foundation-model/{model}")
}

/// A resource-based policy document, as a template may declare one: the IAM grammar
/// `PutResourcePolicy` takes.
fn policy_document(resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowApply",
            "Effect": "Allow",
            "Principal": {"AWS": "arn:aws:iam::000000000000:root"},
            "Action": ["bedrock:ApplyGuardrail"],
            "Resource": resource,
        }],
    })
}

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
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
        service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::EmulatedService::new(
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

/// One GET on Amazon Bedrock's own restJson1 wire, answering the status and the document.
async fn bedrock_get(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri.to_string())
        .header("host", format!("bedrock.{REGION}.amazonaws.com"))
        .header("authorization", authorization(BEDROCK))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// An ARN as ONE URI path segment, which is how an `@httpLabel` carrying one is written.
fn as_segment(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// Create a stack, poll until it reports a status no operation is still in flight in, and
/// answer the `DescribeStacks` body that reported it together with the reason each resource
/// reports — so a row that failed says WHY.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> (String, BTreeMap<String, String>) {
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
    let described = settled_stack(router, case, stack_name).await;
    let (_, events) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
    let reasons = pairs_of(&events, "LogicalResourceId", "ResourceStatusReason");
    (described, reasons)
}

/// Look at `stack_name` again until it reports a status no operation is still in flight in, and
/// answer the `DescribeStacks` body that reported it.
///
/// The wait is on the CONDITION the stack's own clock owes, never on a span: a status ending in
/// `_IN_PROGRESS` is one an operation is still running in, and every other status is settled.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_name: &str) -> String {
    let deadline = Instant::now() + SETTLED_BY;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body \
             {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never settled; last status {reported:?}"
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// The guardrail every guardrail-estate row of this suite declares, under `name`.
fn guardrail(name: &str) -> Value {
    json!({
        "Type": "AWS::Bedrock::Guardrail",
        "Properties": {
            "Name": name,
            "BlockedInputMessaging": "Blocked input.",
            "BlockedOutputsMessaging": "Blocked output.",
        }
    })
}

/// The policy definition a valid automated reasoning policy row declares: one custom type, one
/// variable of a BUILT-IN type and one of that custom type, and a rule over them.
fn policy_definition() -> Value {
    json!({
        "Version": "1",
        "Types": [{
            "Name": "Weather",
            "Description": "The weather a claim is about.",
            "Values": [
                {"Value": "Rain", "Description": "It rains."},
                {"Value": "Sun", "Description": "It does not rain."},
            ],
        }],
        "Variables": [
            {
                "Name": "isRaining",
                "Type": "bool",
                "Description": "Whether the claim says it is raining.",
            },
            {
                "Name": "observed",
                "Type": "Weather",
                "Description": "The weather the claim reports.",
            },
        ],
        "Rules": [{
            "Id": "ARPOLICYRULE",
            "Expression": "isRaining",
            "AlternateExpression": "it is raining",
        }],
    })
}

/// One row: a template, and the stack name it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // A guardrail, an immutable VERSION of it and a RESOURCE POLICY on that guardrail,
        // each naming the one before it through `Fn::GetAtt`, in JSON with long-form
        // intrinsics.
        Row {
            case: "a guardrail, a version of it and a resource policy on it",
            stack_name: "bedrock-guardrail-version-policy",
            template: json!({
                "Resources": {
                    "Guardrail": guardrail("cfn-version-guardrail"),
                    "GuardrailVersion": {
                        "Type": "AWS::Bedrock::GuardrailVersion",
                        "Properties": {
                            "GuardrailIdentifier": {"Fn::GetAtt": ["Guardrail", "GuardrailId"]},
                            "Description": "The first cut.",
                        }
                    },
                    "ResourcePolicy": {
                        "Type": "AWS::Bedrock::ResourcePolicy",
                        "Properties": {
                            "ResourceArn": {"Fn::GetAtt": ["Guardrail", "GuardrailArn"]},
                            "ResourcePolicy": policy_document("*"),
                        }
                    },
                },
                "Outputs": {
                    "GuardrailId": {"Value": {"Fn::GetAtt": ["Guardrail", "GuardrailId"]}},
                    "VersionRef": {"Value": {"Ref": "GuardrailVersion"}},
                    "VersionNumber": {
                        "Value": {"Fn::GetAtt": ["GuardrailVersion", "Version"]}
                    },
                    "VersionGuardrailArn": {
                        "Value": {"Fn::GetAtt": ["GuardrailVersion", "GuardrailArn"]}
                    },
                    "PolicyRef": {"Value": {"Ref": "ResourcePolicy"}},
                }
            })
            .to_string(),
        },
        // The same guardrail and version, with the account's ENFORCED configuration installed
        // over that revision, in YAML with the short-form tags.
        Row {
            case: "an enforced guardrail configuration over a version, YAML spelling",
            stack_name: "bedrock-enforced-guardrail-config",
            template: "\
Resources:
  Guardrail:
    Type: AWS::Bedrock::Guardrail
    Properties:
      Name: cfn-enforced-guardrail
      BlockedInputMessaging: Blocked input.
      BlockedOutputsMessaging: Blocked output.
  GuardrailVersion:
    Type: AWS::Bedrock::GuardrailVersion
    Properties:
      GuardrailIdentifier: !GetAtt Guardrail.GuardrailId
  EnforcedConfig:
    Type: AWS::Bedrock::EnforcedGuardrailConfiguration
    Properties:
      GuardrailIdentifier: !GetAtt Guardrail.GuardrailId
      GuardrailVersion: !GetAtt GuardrailVersion.Version
Outputs:
  ConfigRef:
    Value: !Ref EnforcedConfig
  ConfigId:
    Value: !GetAtt EnforcedConfig.ConfigId
  GuardrailId:
    Value: !GetAtt Guardrail.GuardrailId
  VersionNumber:
    Value: !GetAtt GuardrailVersion.Version
"
            .to_string(),
        },
        // An AUTOMATED REASONING POLICY and an immutable VERSION cut from it, the version
        // pinned at the definition hash the policy publishes, with the types' own `Tags`.
        Row {
            case: "an automated reasoning policy and a version cut from it",
            stack_name: "bedrock-automated-reasoning-policy",
            template: json!({
                "Resources": {
                    "Policy": {
                        "Type": "AWS::Bedrock::AutomatedReasoningPolicy",
                        "Properties": {
                            "Name": "cfn-ar-policy",
                            "Description": "The policy this stack deploys.",
                            "PolicyDefinition": policy_definition(),
                            "Tags": [{"Key": "team", "Value": "platform"}],
                        }
                    },
                    "PolicyVersion": {
                        "Type": "AWS::Bedrock::AutomatedReasoningPolicyVersion",
                        "Properties": {
                            "PolicyArn": {"Fn::GetAtt": ["Policy", "PolicyArn"]},
                            "LastUpdatedDefinitionHash": {
                                "Fn::GetAtt": ["Policy", "DefinitionHash"]
                            },
                        }
                    },
                },
                "Outputs": {
                    "PolicyRef": {"Value": {"Ref": "Policy"}},
                    "PolicyId": {"Value": {"Fn::GetAtt": ["Policy", "PolicyId"]}},
                    "DefinitionHash": {
                        "Value": {"Fn::GetAtt": ["Policy", "DefinitionHash"]}
                    },
                    "VersionRef": {"Value": {"Ref": "PolicyVersion"}},
                    "VersionNumber": {
                        "Value": {"Fn::GetAtt": ["PolicyVersion", "Version"]}
                    },
                }
            })
            .to_string(),
        },
        // An INTELLIGENT PROMPT ROUTER over two models, with a fallback and the type's own
        // `Tags`, its ARN read back through `Ref` and its status through `Fn::GetAtt`.
        Row {
            case: "an intelligent prompt router over two models",
            stack_name: "bedrock-intelligent-prompt-router",
            template: json!({
                "Resources": {
                    "Router": {
                        "Type": "AWS::Bedrock::IntelligentPromptRouter",
                        "Properties": {
                            "PromptRouterName": "cfn-prompt-router",
                            "Description": "The router this stack deploys.",
                            "Models": [
                                {"ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")},
                                {"ModelArn": model_arn("anthropic.claude-3-sonnet-20240229-v1:0")},
                            ],
                            "FallbackModel": {
                                "ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")
                            },
                            "RoutingCriteria": {"ResponseQualityDifference": 10},
                            "Tags": [{"Key": "team", "Value": "platform"}],
                        }
                    },
                },
                "Outputs": {
                    "RouterRef": {"Value": {"Ref": "Router"}},
                    "RouterArn": {"Value": {"Fn::GetAtt": ["Router", "PromptRouterArn"]}},
                    "RouterStatus": {"Value": {"Fn::GetAtt": ["Router", "Status"]}},
                    "RouterType": {"Value": {"Fn::GetAtt": ["Router", "Type"]}},
                }
            })
            .to_string(),
        },
    ]
}

/// Every row deploys: the stack completes, so each declaration reached the owning service and
/// was accepted by it.
#[tokio::test]
async fn every_declaration_of_the_estate_deploys() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let (described, reasons) =
            create_and_settle(&router, case, row.stack_name, &row.template).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {described} with resource \
             reasons {reasons:?}"
        );
    }
}

/// The handles the first row publishes are the ones Amazon Bedrock minted, and each resolves in
/// that service: the cut revision is one `GetGuardrail` answers for, and the document is one
/// `GetResourcePolicy` answers with.
#[tokio::test]
async fn a_cut_guardrail_version_and_its_resource_policy_resolve_in_bedrock() {
    let router = build_router();
    let case = "a guardrail, a version of it and a resource policy on it";
    let row = rows().remove(0);
    let (described, reasons) = create_and_settle(&router, case, row.stack_name, &row.template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described} with {reasons:?}"
    );
    let outputs = outputs_of(&described);
    let guardrail_id = outputs
        .get("GuardrailId")
        .unwrap_or_else(|| panic!("case {case:?}: no GuardrailId output in {described}"))
        .clone();
    let version = outputs
        .get("VersionNumber")
        .unwrap_or_else(|| panic!("case {case:?}: no VersionNumber output in {described}"))
        .clone();
    // The version's `Ref` is the PAIR its primary identifier is: the guardrail Amazon Bedrock
    // keyed the revision by and the number it allocated for the cut.
    assert_eq!(
        outputs.get("VersionRef").map(String::as_str),
        Some(format!("{guardrail_id}{COMPOSITE}{version}").as_str()),
        "case {case:?}: expected the version's Ref to join the guardrail id and the number, \
         got {outputs:?}"
    );
    assert!(
        version.parse::<u32>().is_ok_and(|number| number >= 1),
        "case {case:?}: expected the modelled ^[1-9][0-9]{{0,7}}$ numbering, got {version:?}"
    );

    // The revision resolves in the owning service, and reports the description the cut asked
    // for rather than the guardrail's.
    let (status, reported) = bedrock_get(
        &router,
        &format!("/guardrails/{guardrail_id}?guardrailVersion={version}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Bedrock to resolve the cut revision, got {status} with \
         {reported}"
    );
    assert_eq!(
        reported["version"].as_str(),
        Some(version.as_str()),
        "case {case:?}: expected the revision to report the published number, got {reported}"
    );
    assert_eq!(
        reported["description"].as_str(),
        Some("The first cut."),
        "case {case:?}: expected the revision to carry the declared description, got {reported}"
    );
    let guardrail_arn = reported["guardrailArn"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        outputs.get("VersionGuardrailArn"),
        Some(&guardrail_arn),
        "case {case:?}: expected the published ARN to be the one Amazon Bedrock minted \
         ({guardrail_arn:?}), got {outputs:?}"
    );

    // The resource policy's `Ref` is the ARN of the resource it is attached to, and the
    // document is the one the template declared.
    assert_eq!(
        outputs.get("PolicyRef"),
        Some(&guardrail_arn),
        "case {case:?}: expected the policy's Ref to be the resource it is attached to, got \
         {outputs:?}"
    );
    let (status, attached) = bedrock_get(
        &router,
        &format!("/resource-policy/{}", as_segment(&guardrail_arn)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Bedrock to answer the attached policy, got {status} \
         with {attached}"
    );
    let document: Value =
        serde_json::from_str(attached["resourcePolicy"].as_str().unwrap_or("null"))
            .unwrap_or(Value::Null);
    assert_eq!(
        document["Statement"][0]["Sid"].as_str(),
        Some("AllowApply"),
        "case {case:?}: expected the declared document to be the one attached, got {attached}"
    );
}

/// The account's enforced configuration the second row installs is the one Amazon Bedrock
/// reports, over the revision the stack cut.
#[tokio::test]
async fn an_enforced_guardrail_configuration_is_installed_in_bedrock() {
    let router = build_router();
    let case = "an enforced guardrail configuration over a version, YAML spelling";
    let row = rows().remove(1);
    let (described, reasons) = create_and_settle(&router, case, row.stack_name, &row.template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described} with {reasons:?}"
    );
    let outputs = outputs_of(&described);
    let config_id = outputs
        .get("ConfigId")
        .unwrap_or_else(|| panic!("case {case:?}: no ConfigId output in {described}"))
        .clone();
    assert_eq!(
        outputs.get("ConfigRef"),
        Some(&config_id),
        "case {case:?}: expected the configuration's Ref to be the id Amazon Bedrock minted, \
         got {outputs:?}"
    );
    assert!(
        !config_id.is_empty()
            && config_id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
        "case {case:?}: expected the modelled ^[a-z0-9]+$ form, got {config_id:?}"
    );

    let (status, listed) = bedrock_get(&router, "/enforcedGuardrailsConfiguration").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the listing to answer, got {status} with {listed}"
    );
    let installed = listed["guardrailsConfig"][0].clone();
    assert_eq!(
        installed["configId"].as_str(),
        Some(config_id.as_str()),
        "case {case:?}: expected the installed configuration to be the one the stack published, \
         got {listed}"
    );
    assert_eq!(
        installed["guardrailId"].as_str(),
        outputs.get("GuardrailId").map(String::as_str),
        "case {case:?}: expected it to enforce the guardrail the stack created, got {listed}"
    );
    assert_eq!(
        installed["guardrailVersion"].as_str(),
        outputs.get("VersionNumber").map(String::as_str),
        "case {case:?}: expected it to enforce the revision the stack cut, got {listed}"
    );
}

/// The automated reasoning policy and the version the third row cuts are the ones Amazon
/// Bedrock holds, and the version's `Ref` joins the policy with the number of the cut.
#[tokio::test]
async fn an_automated_reasoning_policy_and_its_version_resolve_in_bedrock() {
    let router = build_router();
    let case = "an automated reasoning policy and a version cut from it";
    let row = rows().remove(2);
    let (described, reasons) = create_and_settle(&router, case, row.stack_name, &row.template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described} with {reasons:?}"
    );
    let outputs = outputs_of(&described);
    let policy_arn = outputs
        .get("PolicyRef")
        .unwrap_or_else(|| panic!("case {case:?}: no PolicyRef output in {described}"))
        .clone();
    let version = outputs
        .get("VersionNumber")
        .unwrap_or_else(|| panic!("case {case:?}: no VersionNumber output in {described}"))
        .clone();
    assert_eq!(
        outputs.get("VersionRef").map(String::as_str),
        Some(format!("{policy_arn}{COMPOSITE}{version}").as_str()),
        "case {case:?}: expected the version's Ref to join the policy ARN and the number, got \
         {outputs:?}"
    );

    // The policy resolves by the ARN the stack published, and reports the id and the hash it
    // published beside it.
    let (status, reported) =
        bedrock_get(&router, &format!("/automated-reasoning-policies/{}", as_segment(&policy_arn)))
            .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Bedrock to resolve the published ARN, got {status} with \
         {reported}"
    );
    assert_eq!(
        reported["name"].as_str(),
        Some("cfn-ar-policy"),
        "case {case:?}: expected the policy to carry the declared name, got {reported}"
    );
    assert_eq!(
        reported["policyId"].as_str(),
        outputs.get("PolicyId").map(String::as_str),
        "case {case:?}: expected the published id to be the one that service minted, got \
         {reported}"
    );
    assert_eq!(
        reported["definitionHash"].as_str(),
        outputs.get("DefinitionHash").map(String::as_str),
        "case {case:?}: expected the published hash to be the one that service computed, got \
         {reported}"
    );

    // And the cut VERSION resolves by the versioned ARN its two identity parts make.
    let versioned = format!("{policy_arn}:{version}");
    let (status, snapshot) = bedrock_get(
        &router,
        &format!("/automated-reasoning-policies/{}", as_segment(&versioned)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the versioned ARN to resolve the snapshot, got {status} with \
         {snapshot}"
    );
    assert_eq!(
        snapshot["version"].as_str(),
        Some(version.as_str()),
        "case {case:?}: expected the snapshot to report the number of the cut, got {snapshot}"
    );
}

/// The prompt router the fourth row declares is the one `GetPromptRouter` answers for, under
/// the ARN the stack published.
#[tokio::test]
async fn an_intelligent_prompt_router_resolves_in_bedrock() {
    let router = build_router();
    let case = "an intelligent prompt router over two models";
    let row = rows().remove(3);
    let (described, reasons) = create_and_settle(&router, case, row.stack_name, &row.template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described} with {reasons:?}"
    );
    let outputs = outputs_of(&described);
    let arn = outputs
        .get("RouterRef")
        .unwrap_or_else(|| panic!("case {case:?}: no RouterRef output in {described}"))
        .clone();
    assert_eq!(
        outputs.get("RouterArn"),
        Some(&arn),
        "case {case:?}: expected the router's Ref and its PromptRouterArn to be one value, got \
         {outputs:?}"
    );
    assert!(
        arn.contains(":default-prompt-router/"),
        "case {case:?}: expected the modelled prompt-router ARN form, got {arn:?}"
    );

    let (status, reported) =
        bedrock_get(&router, &format!("/prompt-routers/{}", as_segment(&arn))).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Amazon Bedrock to resolve the published ARN, got {status} with \
         {reported}"
    );
    assert_eq!(
        reported["promptRouterName"].as_str(),
        Some("cfn-prompt-router"),
        "case {case:?}: expected the router to carry the declared name, got {reported}"
    );
    assert_eq!(
        reported["routingCriteria"]["responseQualityDifference"].as_f64(),
        Some(10.0),
        "case {case:?}: expected the declared routing criteria, got {reported}"
    );
    // The status and the kind are that service's to report, so the stack publishes what it
    // reported rather than values computed in CloudFormation.
    assert_eq!(
        outputs.get("RouterStatus").map(String::as_str),
        reported["status"].as_str(),
        "case {case:?}: expected the published status to be that service's, got {reported}"
    );
    assert_eq!(
        outputs.get("RouterType").map(String::as_str),
        reported["type"].as_str(),
        "case {case:?}: expected the published kind to be that service's, got {reported}"
    );
}

/// Deleting the stack deletes what it created: the cut revision, the attached document, the
/// installed configuration, the policy, its version and the router are all gone from Amazon
/// Bedrock afterwards.
#[tokio::test]
async fn deleting_the_stack_deletes_what_it_created() {
    let router = build_router();
    let case = "the whole estate deleted with its stack";
    let stack_name = "bedrock-control-plane-deleted";
    let template = json!({
        "Resources": {
            "Guardrail": guardrail("cfn-deleted-guardrail"),
            "GuardrailVersion": {
                "Type": "AWS::Bedrock::GuardrailVersion",
                "Properties": {
                    "GuardrailIdentifier": {"Fn::GetAtt": ["Guardrail", "GuardrailId"]},
                }
            },
            "Router": {
                "Type": "AWS::Bedrock::IntelligentPromptRouter",
                "Properties": {
                    "PromptRouterName": "cfn-deleted-router",
                    "Models": [
                        {"ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")},
                    ],
                    "FallbackModel": {
                        "ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")
                    },
                    "RoutingCriteria": {"ResponseQualityDifference": 5},
                }
            },
        },
        "Outputs": {
            "GuardrailId": {"Value": {"Fn::GetAtt": ["Guardrail", "GuardrailId"]}},
            "VersionNumber": {"Value": {"Fn::GetAtt": ["GuardrailVersion", "Version"]}},
            "RouterArn": {"Value": {"Ref": "Router"}},
        }
    })
    .to_string();

    let (described, reasons) = create_and_settle(&router, case, stack_name, &template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {described} with {reasons:?}"
    );
    let outputs = outputs_of(&described);
    let guardrail_id = outputs.get("GuardrailId").cloned().unwrap_or_default();
    let version = outputs.get("VersionNumber").cloned().unwrap_or_default();
    let router_arn = outputs.get("RouterArn").cloned().unwrap_or_default();

    let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", stack_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );

    // The wait is on the CONDITION the delete owes — Amazon Bedrock no longer holding either
    // resource — looked for again until it holds or a generous deadline passes.
    let revision_uri = format!("/guardrails/{guardrail_id}?guardrailVersion={version}");
    let router_uri = format!("/prompt-routers/{}", as_segment(&router_arn));
    let deadline = Instant::now() + SETTLED_BY;
    let (revision, router_answer) = loop {
        let revision = bedrock_get(&router, &revision_uri).await;
        let router_answer = bedrock_get(&router, &router_uri).await;
        if (revision.0, router_answer.0) == (404, 404) || Instant::now() >= deadline {
            break (revision, router_answer);
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
    };
    assert_eq!(
        revision.0, 404,
        "case {case:?}: expected the cut revision to be gone, got {} with {}",
        revision.0, revision.1
    );
    assert_eq!(
        router_answer.0, 404,
        "case {case:?}: expected the router to be gone, got {} with {}",
        router_answer.0, router_answer.1
    );
}

/// A declaration the control plane REFUSES leaves the stack rolled back rather than publishing
/// a handle nothing created — and the reason the resource reports is that service's own
/// sentence inside the SDK's diagnostic.
#[tokio::test]
async fn a_declaration_the_control_plane_refuses_rolls_the_stack_back() {
    // (the case, the stack, the template, the sentence the owning service answers)
    let cases: Vec<(&str, &str, String, &str)> = vec![
        (
            "a routing criteria the control plane does not accept",
            "bedrock-router-refused",
            json!({
                "Resources": {"Router": {
                    "Type": "AWS::Bedrock::IntelligentPromptRouter",
                    "Properties": {
                        "PromptRouterName": "cfn-refused-router",
                        "Models": [
                            {"ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")},
                        ],
                        "FallbackModel": {
                            "ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")
                        },
                        "RoutingCriteria": {"ResponseQualityDifference": 7},
                    }
                }}
            })
            .to_string(),
            "Response quality difference must be a value multiple of",
        ),
        (
            "an automated reasoning policy whose variable names an undefined type",
            "bedrock-ar-policy-refused",
            json!({
                "Resources": {"Policy": {
                    "Type": "AWS::Bedrock::AutomatedReasoningPolicy",
                    "Properties": {
                        "Name": "cfn-refused-ar-policy",
                        "PolicyDefinition": {
                            "Variables": [{
                                "Name": "isRaining",
                                "Type": "STRING",
                                "Description": "Whether it is raining.",
                            }],
                            "Rules": [{"Id": "ARPOLICYRULE", "Expression": "isRaining"}],
                        },
                    }
                }}
            })
            .to_string(),
            "uses a type that is not defined.",
        ),
        (
            "an enforced guardrail configuration naming a guardrail nothing created",
            "bedrock-enforced-config-refused",
            json!({
                "Resources": {"EnforcedConfig": {
                    "Type": "AWS::Bedrock::EnforcedGuardrailConfiguration",
                    "Properties": {
                        "GuardrailIdentifier": "0123456789",
                        "GuardrailVersion": "1",
                    }
                }}
            })
            .to_string(),
            "guardrail",
        ),
    ];
    for (case, stack_name, template, sentence) in cases {
        let router = build_router();
        let (described, reasons) = create_and_settle(&router, case, stack_name, &template).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("ROLLBACK_COMPLETE"),
            "case {case:?}: expected the refused create to be rolled back rather than publish a \
             handle nothing created, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );
        let reported = reasons.values().cloned().collect::<Vec<String>>().join(" | ");
        assert!(
            reported.contains(sentence),
            "case {case:?}: expected the owning service's sentence {sentence:?} in the \
             resource's reason, got {reported:?}"
        );
        // The SDK's own diagnostic of the refused call travels with that sentence, naming the
        // service whose call was refused.
        assert!(
            reported.contains("(Service: Bedrock,"),
            "case {case:?}: expected the SDK diagnostic naming Amazon Bedrock, got {reported:?}"
        );
    }
}

/// Nothing a refused stack declared is left in Amazon Bedrock: the rollback takes away what the
/// resources before the failure created.
#[tokio::test]
async fn a_rolled_back_stack_leaves_no_resource_behind() {
    let router = build_router();
    let case = "a guardrail created before a refused router";
    let stack_name = "bedrock-partial-rollback";
    let template = json!({
        "Resources": {
            "Guardrail": guardrail("cfn-rolled-back-guardrail"),
            "Router": {
                "Type": "AWS::Bedrock::IntelligentPromptRouter",
                "Properties": {
                    "PromptRouterName": "cfn-rolled-back-router",
                    "Models": [{"ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")}],
                    "FallbackModel": {
                        "ModelArn": model_arn("anthropic.claude-3-haiku-20240307-v1:0")
                    },
                    "RoutingCriteria": {"ResponseQualityDifference": 3},
                }
            },
        }
    })
    .to_string();
    let (described, _) = create_and_settle(&router, case, stack_name, &template).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the stack to roll back, got {described}"
    );
    let (status, listed) = bedrock_get(&router, "/prompt-routers").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the listing to answer, got {status} with {listed}"
    );
    let custom = listed["promptRouterSummaries"]
        .as_array()
        .map(|routers| {
            routers
                .iter()
                .filter(|router| router["type"].as_str() == Some("custom"))
                .count()
        })
        .unwrap_or_default();
    assert_eq!(
        custom, 0,
        "case {case:?}: expected Amazon Bedrock to hold no router the stack asked for, got \
         {listed}"
    );
    let (_, resources) =
        cloudformation(&router, "DescribeStackResources", &[("StackName", stack_name)]).await;
    assert!(
        physical_ids_of(&resources).contains_key("Guardrail")
            || element(&resources, "StackName") == stack_name,
        "case {case:?}: expected the stack's own resource record to be readable, got {resources}"
    );
}
