// SPDX-License-Identifier: CC0-1.0

//! The identity a CloudFormation stack PUBLISHES for an `AWS::BedrockAgentCore::BrowserProfile`
//! and for the browser beside it.
//!
//! The rule under test: **the identity a stack publishes for a resource — its `Ref`, its
//! physical resource id and each `Fn::GetAtt` attribute — is the value the OWNING service
//! reports for that resource under the member of the same name.** A browser profile is
//! addressed by the `profileId` the AgentCore control plane minted, which `CreateBrowserProfile`
//! answers beside the `profileArn` built around it, and `GetBrowserProfile` and
//! `ListBrowserProfiles` report that same pair — so `Ref` hands over the `profileId` and
//! `Fn::GetAtt ProfileArn` the `profileArn`, and a client that wires either into another
//! resource, a stack `Output` or a call of that service addresses the profile the control plane
//! holds.
//!
//! Two crates have to agree for that to hold — CloudFormation makes the call and the AgentCore
//! control plane serves it — so the suite lives here: a crate-local test can only ever see one
//! side of it. The sibling suites `cloudformation_provisions_the_agentcore_estate.rs` and
//! `cloudformation_agentcore_estate_identities.rs` pin the same rule for the rest of that
//! estate.
//!
//! What the rows span: whether the declaration NAMES the profile or leaves CloudFormation to,
//! the sandbox declared beside it (a `AWS::BedrockAgentCore::BrowserCustom`, whose own identity
//! is its `browserId`), `Ref` beside each attribute the two types publish, and reading the
//! published values back both by ADDRESS (`GetBrowserProfile`, `GetBrowser`) and through the
//! LISTING of the account's profiles.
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
use crate::query_wire::{form_encode, opt_element, outputs_of, physical_ids_of};

/// The Region every request here is signed for, and so the Region the stack and its AgentCore
/// resources belong to.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore control plane shares with the AgentCore data plane
/// (`sigv4Name: bedrock-agentcore`): the route decides which of the two serves a request.
const AGENTCORE: &str = "bedrock-agentcore";

/// How long a clock-owed transition is waited for before the wait is a failure: generously more
/// than the spans the stack and the control plane owe, so a loaded host still reaches the
/// condition.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the two services these rows exercise, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, and the AgentCore control plane the
/// stack calls.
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

/// Call one AgentCore control-plane operation over its own restJson1 wire, on the method and
/// URI its `@http` binding names.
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

/// Whether a stack status is one a deployment STOPS in: CloudFormation's own statuses end in
/// `_IN_PROGRESS` while work is outstanding.
fn is_terminal(stack_status: &str) -> bool {
    stack_status.ends_with("_COMPLETE") || stack_status.ends_with("_FAILED")
}

/// Create a stack, wait for it to settle, and answer the `DescribeStacks` body — asserting it
/// completed, with the events quoted on failure because what a failed resource reports is what
/// says why.
async fn completed_stack(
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
    let settled = loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200 while waiting, got {status} {body}"
        );
        if opt_element(&body, "StackStatus").is_some_and(|held| is_terminal(&held)) {
            break body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stack never rested in a terminal status; last saw {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    if opt_element(&settled, "StackStatus").as_deref() != Some("CREATE_COMPLETE") {
        let (_, events) =
            cloudformation(router, "DescribeStackEvents", &[("StackName", stack_name)]).await;
        panic!(
            "case {case:?}: expected the stack to complete, got {settled} with events {events}"
        );
    }
    settled
}

/// One output the stack must report, as the text it carries.
fn published(case: &str, body: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// `GetBrowserProfile` on one id (`GET /browser-profiles/{profileId}`).
async fn get_browser_profile(router: &MultiServiceRouter, profile_id: &str) -> (u16, Value) {
    agentcore(
        router,
        "GET",
        &format!("/browser-profiles/{profile_id}"),
        None,
    )
    .await
}

/// `GetBrowser` on one id (`GET /browsers/{browserId}`).
async fn get_browser(router: &MultiServiceRouter, browser_id: &str) -> (u16, Value) {
    agentcore(router, "GET", &format!("/browsers/{browser_id}"), None).await
}

/// Every `(profileId, profileArn)` pair `ListBrowserProfiles` reports, optionally narrowed to
/// one name (`POST /browser-profiles`, with `name` in the body).
async fn listed_profiles(
    router: &MultiServiceRouter,
    case: &str,
    name: Option<&str>,
) -> Vec<(String, String)> {
    let body = match name {
        Some(name) => json!({"name": name}),
        None => json!({}),
    };
    let (status, listed) = agentcore(router, "POST", "/browser-profiles", Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListBrowserProfiles, got {status} ({listed})"
    );
    listed["profileSummaries"]
        .as_array()
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| {
                    (
                        summary["profileId"].as_str().unwrap_or_default().to_string(),
                        summary["profileArn"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A template declaring a browser and a browser profile, publishing `Ref` and each attribute
/// the two types carry. `NetworkConfiguration` is `@required` on `CreateBrowser`, and `PUBLIC`
/// is the network mode a browser sandbox is created in.
fn template(profile_name: Option<&str>) -> String {
    let mut profile = json!({"Description": "deployed by a CloudFormation stack"});
    if let Some(name) = profile_name {
        profile["Name"] = json!(name);
    }
    json!({
        "Resources": {
            "Browser": {
                "Type": "AWS::BedrockAgentCore::BrowserCustom",
                "Properties": {
                    "Name": "stackBrowser",
                    "NetworkConfiguration": {"NetworkMode": "PUBLIC"}
                }
            },
            "Profile": {
                "Type": "AWS::BedrockAgentCore::BrowserProfile",
                "Properties": profile
            }
        },
        "Outputs": {
            "BrowserId": {"Value": {"Ref": "Browser"}},
            "BrowserArn": {"Value": {"Fn::GetAtt": ["Browser", "BrowserArn"]}},
            "ProfileId": {"Value": {"Ref": "Profile"}},
            "ProfileArn": {"Value": {"Fn::GetAtt": ["Profile", "ProfileArn"]}}
        }
    })
    .to_string()
}

/// The stack's published identity for the profile and the browser is the identity the control
/// plane itself reports: the `Ref` of each is the id that service minted, the `Fn::GetAtt` ARN
/// is the ARN it built around that id, and both resolve through that service's own reads and
/// its listing.
#[tokio::test]
async fn a_deployed_browser_profile_publishes_the_identity_agentcore_reports() {
    // (case, the stack's name, the Name the template states for the profile)
    let rows: [(&str, &str, Option<&str>); 2] = [
        (
            "a profile the template names",
            "agentcore-browser-profile-named",
            Some("stackBrowserProfileOne"),
        ),
        (
            "a profile the template leaves CloudFormation to name",
            "agentcore-browser-profile-unnamed",
            None,
        ),
    ];

    for (case, stack_name, profile_name) in rows {
        let router = build_router();
        let body = completed_stack(&router, case, stack_name, &template(profile_name)).await;

        let profile_id = published(case, &body, "ProfileId");
        let profile_arn = published(case, &body, "ProfileArn");
        let browser_id = published(case, &body, "BrowserId");
        let browser_arn = published(case, &body, "BrowserArn");

        // The profile the control plane holds under the published id is the one the stack
        // created, and it reports the published pair.
        let (status, reported) = get_browser_profile(&router, &profile_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the control plane holds the profile the stack published \
             ({profile_id:?}), got {status} ({reported})"
        );
        assert_eq!(
            (
                reported["profileId"].as_str(),
                reported["profileArn"].as_str()
            ),
            (Some(profile_id.as_str()), Some(profile_arn.as_str())),
            "case {case:?}: the stack's (Ref, GetAtt ProfileArn) is the pair GetBrowserProfile \
             reports, got {reported}"
        );

        // ...and so does the LISTING of the account's profiles, which is how a client finds a
        // profile it did not keep the id of.
        let profiles = listed_profiles(&router, case, None).await;
        assert!(
            profiles.contains(&(profile_id.clone(), profile_arn.clone())),
            "case {case:?}: ListBrowserProfiles reports the pair the stack published \
             ({profile_id:?}, {profile_arn:?}), got {profiles:?}"
        );
        if let Some(name) = profile_name {
            let by_name = listed_profiles(&router, case, Some(name)).await;
            assert_eq!(
                by_name,
                vec![(profile_id.clone(), profile_arn.clone())],
                "case {case:?}: the profile listed under the templated name {name:?} is the one \
                 the stack published, got {by_name:?}"
            );
        }

        // The sibling browser in the same stack is in the same position: its `Ref` is the
        // `browserId` that service minted and its ARN attribute the ARN it reports.
        let (status, browser) = get_browser(&router, &browser_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the control plane holds the browser the stack published \
             ({browser_id:?}), got {status} ({browser})"
        );
        assert_eq!(
            (
                browser["browserId"].as_str(),
                browser["browserArn"].as_str()
            ),
            (Some(browser_id.as_str()), Some(browser_arn.as_str())),
            "case {case:?}: the stack's (Ref, GetAtt BrowserArn) is the pair GetBrowser reports, \
             got {browser}"
        );

        // The identity a stack publishes is also the resource's PHYSICAL id, which is what a
        // later update or delete addresses it by.
        let (status, resources) =
            cloudformation(&router, "DescribeStackResources", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} \
             ({resources})"
        );
        let physical = physical_ids_of(&resources);
        assert_eq!(
            (
                physical.get("Profile").map(String::as_str),
                physical.get("Browser").map(String::as_str)
            ),
            (Some(profile_id.as_str()), Some(browser_id.as_str())),
            "case {case:?}: each resource's physical id is the identity its type publishes, got \
             {physical:?}"
        );
    }
}
