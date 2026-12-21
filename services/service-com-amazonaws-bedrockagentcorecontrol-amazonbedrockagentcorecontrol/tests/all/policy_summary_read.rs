// SPDX-License-Identifier: CC0-1.0

//! `GetPolicySummary` — the metadata-only read of one policy — end to end over HTTP.
//!
//! RULE under test: **a metadata-only summary read reports the very resource the full read
//! of that resource reports, projected onto the members the summary's own output shape
//! declares and carrying none of the members it omits; and it resolves the resource only
//! through the parent its path names, so an identifier that parent holds nothing under is
//! the modelled `ResourceNotFoundException` for the addressed resource rather than a
//! success or a report about the parent.**
//!
//! Why it matters: a client uses the summary for discovery and inventory — it pages or
//! polls it instead of the full read because the summary needs no access to the customer's
//! key — so a summary whose identifiers, status, enforcement mode or timestamps differ from
//! the full read makes the two views of one policy disagree, and a summary that answers for
//! a policy stored in ANOTHER engine lets a caller read across an isolation boundary the
//! full read enforces.
//!
//! The rows differ along what the rule generalises over: the enforcement mode the policy
//! carries (the model's own default and the one a request names), whether the policy has a
//! description, which member of the definition union it was written with, whether a later
//! change has moved `updatedAt`, which engine of the account holds it, and — for the
//! refusals — whether the engine, the policy, or neither is the part the account does not
//! hold.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a row waits for a transition the clock owes a policy. Generous: the CONDITION is
/// polled, never timed, so a loaded host only takes more turns of the loop.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Every member `GetPolicySummaryResponse` declares
/// (`smithy_query(query="operation", operation="GetPolicySummary")`), each of which the full
/// read of the same policy declares too — the projection under test.
const SUMMARY_MEMBERS: &[&str] = &[
    "policyId",
    "name",
    "policyEngineId",
    "createdAt",
    "updatedAt",
    "policyArn",
    "status",
    "enforcementMode",
];

/// The members the full read carries that the summary declares none of: "does not include
/// the policy definition, description, or status reasons"
/// (`smithy_query(query="doc", shape="GetPolicySummary")`).
const WITHHELD_MEMBERS: &[&str] = &["definition", "description", "statusReasons"];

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

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// A Cedar definition, one member of the definition union
/// (`smithy_query(query="shape", shape="PolicyDefinition")`). Every statement constrains its
/// resource position, which a policy of this plane has to do.
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {"statement": format!(
        "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
    )}})
}

/// A Dogwood definition, the other statement-carrying member of the same union.
fn dogwood_definition(tool: &str) -> Value {
    json!({"policy": {"statement": format!(
        "forbid(principal, action, resource) when {{ tool == \"{tool}\" }};"
    )}})
}

/// Create a policy engine and answer its `policyEngineId`.
async fn create_engine(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(router, "POST", "/policy-engines", Some(&json!({"name": name}))).await;
    assert_eq!(
        created.status, 202,
        "setup: expected HTTP 202 from CreatePolicyEngine, got {} ({})",
        created.status, created.body
    );
    text(&created.body, "policyEngineId")
}

/// Create one policy in `engine_id` from `request` (its `name` and `definition` plus whatever
/// else the row names) and answer its `policyId`.
async fn create_policy(router: &MultiServiceRouter, engine_id: &str, request: &Value) -> String {
    let created = send(
        router,
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        Some(request),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup: expected HTTP 202 from CreatePolicy, got {} ({})",
        created.status, created.body
    );
    text(&created.body, "policyId")
}

/// Look again until the policy reports `ACTIVE`, which is what a caller polling the status
/// member does. The deadline only catches a policy that never settles at all.
async fn poll_until_active(
    router: &MultiServiceRouter,
    case: &str,
    engine_id: &str,
    policy_id: &str,
) {
    let started = Instant::now();
    loop {
        let read = send(
            router,
            "GET",
            &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            None,
        )
        .await;
        if read.status == 200 && text(&read.body, "status") == "ACTIVE" {
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the policy never reached ACTIVE, last answer {} ({})",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `GetPolicySummary`: `GET /policy-engines/{policyEngineId}/policy-summaries/{policyId}`.
async fn get_summary(router: &MultiServiceRouter, engine_id: &str, policy_id: &str) -> Answer {
    send(
        router,
        "GET",
        &format!("/policy-engines/{engine_id}/policy-summaries/{policy_id}"),
        None,
    )
    .await
}

/// A summary read reports the stored policy projected onto the summary's own members: each
/// one is what the full read of the same policy reports, and no member the summary withholds
/// is on the wire.
#[tokio::test]
async fn a_summary_read_projects_the_stored_policy_onto_the_summary_members() {
    let router = router();
    // Two engines of the same account, so the rows cover a policy read through the engine
    // that holds it whichever engine that is.
    let first_engine = create_engine(&router, "Summary_first_engine").await;
    let second_engine = create_engine(&router, "Summary_second_engine").await;

    // (case, the engine that holds it, the create request, whether a later change moves
    // `updatedAt`). The rows differ in the enforcement mode (the model's `ACTIVE` default
    // against a mode the request names), the presence of a description, the member of the
    // definition union, the engine, and whether the policy has been modified since creation.
    let rows: [(&str, &str, Value, bool); 4] = [
        (
            "the model's default enforcement mode, no description",
            &first_engine,
            json!({"name": "Summary_defaults", "definition": cedar_definition("invokeTool")}),
            false,
        ),
        (
            "a named enforcement mode and a description",
            &first_engine,
            json!({
                "name": "Summary_log_only",
                "definition": cedar_definition("readMemory"),
                "description": "withheld from the summary",
                "enforcementMode": "LOG_ONLY",
            }),
            false,
        ),
        (
            "the other definition member, in the other engine",
            &second_engine,
            json!({
                "name": "Summary_dogwood",
                "definition": dogwood_definition("search"),
                "enforcementMode": "ACTIVE",
            }),
            false,
        ),
        (
            "a policy a later change has modified",
            &second_engine,
            json!({"name": "Summary_modified", "definition": cedar_definition("listTools")}),
            true,
        ),
    ];

    for (case, engine_id, request, modified) in rows {
        let policy_id = create_policy(&router, engine_id, &request).await;
        poll_until_active(&router, case, engine_id, &policy_id).await;
        if modified {
            let changed = send(
                &router,
                "PATCH",
                &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
                Some(&json!({
                    "description": {"optionalValue": "changed after creation"},
                    "enforcementMode": "LOG_ONLY",
                })),
            )
            .await;
            assert_eq!(
                changed.status, 202,
                "case {case:?}: expected HTTP 202 from UpdatePolicy, got {} ({})",
                changed.status, changed.body
            );
            poll_until_active(&router, case, engine_id, &policy_id).await;
        }

        let summary = get_summary(&router, engine_id, &policy_id).await;
        assert_eq!(
            summary.status, 200,
            "case {case:?}: expected HTTP 200 from GetPolicySummary, got {} ({})",
            summary.status, summary.body
        );
        let read = send(
            &router,
            "GET",
            &format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetPolicy, got {} ({})",
            read.status, read.body
        );

        for member in SUMMARY_MEMBERS {
            let reported = summary.body.get(member).cloned().unwrap_or(Value::Null);
            let expected = read.body.get(member).cloned().unwrap_or(Value::Null);
            assert!(
                !reported.is_null(),
                "case {case:?}: the summary declares {member} as a member, got \
                 {}",
                summary.body
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: the summary's {member} is the read's, expected {expected:?}, got \
                 {reported:?}"
            );
        }
        for member in WITHHELD_MEMBERS {
            assert!(
                summary.body.get(member).is_none(),
                "case {case:?}: the summary declares no {member} member, got {}",
                summary.body
            );
        }

        // The identifiers and the ARN are the stored policy's own, nested under the engine
        // that evaluates it (`PolicyArn`'s pattern).
        assert_eq!(
            text(&summary.body, "policyId"),
            policy_id,
            "case {case:?}: the summary names the policy the path addressed, got {}",
            summary.body
        );
        assert_eq!(
            text(&summary.body, "policyEngineId"),
            engine_id,
            "case {case:?}: the summary names the engine that holds the policy, got {}",
            summary.body
        );
        let expected_arn = format!(
            "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:policy-engine/{engine_id}/policy/\
             {policy_id}"
        );
        assert_eq!(
            text(&summary.body, "policyArn"),
            expected_arn,
            "case {case:?}: expected the stored ARN {expected_arn:?}, got {}",
            summary.body
        );
        assert_eq!(
            text(&summary.body, "name"),
            text(&request, "name"),
            "case {case:?}: the summary reports the name the create stored, got {}",
            summary.body
        );
        let expected_mode = if modified {
            "LOG_ONLY".to_string()
        } else {
            request
                .get("enforcementMode")
                .and_then(Value::as_str)
                .unwrap_or("ACTIVE")
                .to_string()
        };
        assert_eq!(
            text(&summary.body, "enforcementMode"),
            expected_mode,
            "case {case:?}: expected the enforcement mode {expected_mode:?}, got {}",
            summary.body
        );
    }
}

/// A summary read resolves the policy only through the engine its path names, and reports the
/// POLICY it was addressed to whenever that pair resolves nothing: whether the engine is one
/// this account does not hold, the policy lives in another engine of the same account, or no
/// policy of that id was ever created — and a policy whose accepted deletion the clock has
/// made due is gone from the summary too.
#[tokio::test]
async fn a_summary_read_resolves_the_policy_only_through_the_engine_that_holds_it() {
    let router = router();
    let holding_engine = create_engine(&router, "Scoped_holding_engine").await;
    let other_engine = create_engine(&router, "Scoped_other_engine").await;
    let policy_id = create_policy(
        &router,
        &holding_engine,
        &json!({"name": "Scoped_policy", "definition": cedar_definition("invokeTool")}),
    )
    .await;
    poll_until_active(&router, "the stored policy", &holding_engine, &policy_id).await;

    // A policy to delete, so the walk also covers an identifier that named a policy until the
    // clock removed it.
    let deleted_id = create_policy(
        &router,
        &holding_engine,
        &json!({"name": "Scoped_deleted", "definition": cedar_definition("readMemory")}),
    )
    .await;
    poll_until_active(&router, "the deleted policy", &holding_engine, &deleted_id).await;
    let accepted = send(
        &router,
        "DELETE",
        &format!("/policy-engines/{holding_engine}/policies/{deleted_id}"),
        None,
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "setup: expected HTTP 202 from DeletePolicy, got {} ({})",
        accepted.status, accepted.body
    );

    // The summary of the holding engine's policy still answers, so the refusals below are
    // about the pair addressed and not about the policy plane being unreadable.
    let served = get_summary(&router, &holding_engine, &policy_id).await;
    assert_eq!(
        served.status, 200,
        "case \"the engine that holds it\": expected HTTP 200, got {} ({})",
        served.status, served.body
    );

    // An identifier that satisfies `ResourceId` (len 12..59,
    // `^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$`) and that no resource of this account carries,
    // so the walk reaches the handler rather than the constraint refusal.
    let absent_engine = "Absent_engine-abcdefghij";
    let absent_policy = "Absent_policy-abcdefghij";

    // (case, the engine the path names, the policy the path names) — the refusal names the
    // POLICY the route was addressed to in every one of them.
    let rows: [(&str, &str, &str); 4] = [
        (
            "the policy read through another engine of the account",
            &other_engine,
            &policy_id,
        ),
        (
            "an engine this account does not hold",
            absent_engine,
            &policy_id,
        ),
        (
            "a policy identifier nothing was created under",
            &holding_engine,
            absent_policy,
        ),
        (
            "neither the engine nor the policy exists",
            absent_engine,
            absent_policy,
        ),
    ];

    for (case, engine_id, named_policy) in rows {
        let refused = get_summary(&router, engine_id, named_policy).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected HTTP 404 from GetPolicySummary, got {} ({})",
            refused.status, refused.body
        );
        let code = error_code(&refused.body);
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {code:?} ({})",
            refused.body
        );
        let expected = format!("Policy with ID {named_policy} not found");
        assert_eq!(
            text(&refused.body, "message"),
            expected,
            "case {case:?}: expected the message {expected:?}, got {}",
            refused.body
        );
    }

    // The deleted policy: its removal is the clock's, so the summary reports it until that
    // instant and refuses from then on. Polled for the CONDITION, never timed.
    let started = Instant::now();
    loop {
        let refused = get_summary(&router, &holding_engine, &deleted_id).await;
        if refused.status == 404 {
            let expected = format!("Policy with ID {deleted_id} not found");
            assert_eq!(
                text(&refused.body, "message"),
                expected,
                "case \"a policy the clock removed\": expected the message {expected:?}, got {}",
                refused.body
            );
            break;
        }
        assert_eq!(
            refused.status, 200,
            "case \"a policy the clock removed\": until the removal is due the summary is served, \
             got {} ({})",
            refused.status, refused.body
        );
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case \"a policy the clock removed\": the policy was never removed, last answer {} \
             ({})",
            refused.status,
            refused.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The policy left alone is still readable through its own engine: the removal above took
    // nothing else with it.
    let still_there = get_summary(&router, &holding_engine, &policy_id).await;
    assert_eq!(
        still_there.status, 200,
        "case \"the policy left alone\": expected HTTP 200, got {} ({})",
        still_there.status, still_there.body
    );
}
