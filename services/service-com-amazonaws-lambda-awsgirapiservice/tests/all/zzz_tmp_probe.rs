// SPDX-License-Identifier: CC0-1.0

//! What Lambda's RECURSIVE-LOOP guardrail answers the HANDLER whose own invocation it stops:
//! the refusal a self-invoking function reads back from the AWS SDK its runtime ships.
//!
//! RULE: Lambda counts how many invocations of one function one request chain has produced and,
//! at the published depth of 16, has detected a recursive loop — so a function whose recursive
//! loop detection configuration is `Terminate` (which is what a new function reads) has that
//! invocation STOPPED. A SYNCHRONOUS invocation the guardrail stops is the modelled
//! `RecursiveInvocationException` at HTTP 400 with the message "The invocation request exceeded
//! maximum recursion depth.", and that refusal is what the CALLER reads — including a caller
//! that is itself a handler invoking its own function, which reads it as the error its SDK
//! raises. The stopped invocation never reaches the handler, so the chain stops one level short
//! of where the handler itself would have stopped; a chain that has not reached that depth is
//! served exactly as any other invocation.
//!
//! The chain a request belongs to is the one its own tracing header names, and the invocation a
//! handler makes through that SDK carries the invocation's own context
//! (`crate::state::execution::trace_context`) — which is what makes a hop a handler produces a
//! hop of the chain its own invocation belongs to, and therefore one the guardrail counts.
//!
//! What the suites beside this one pin is the guardrail's own counting and metering — the depth
//! it fires at, over each invocation type and each `RecursiveLoop`, and the
//! `RecursiveInvocationsDropped` datapoint it publishes ([`crate::recursive_loop_guardrail`]),
//! and a self-invoking chain of queued events ([`crate::handler_lambda_sdk`]). What this one
//! adds is the answer a stopped SYNCHRONOUS invocation gives: its sentence, and the fact that a
//! handler whose own call is refused reads that sentence rather than a failure of its own run.
//!
//! The rows differ along what the rule generalises over: how deep the chain the handler's own
//! call belongs to already is — one that has not reached the published depth, and one whose next
//! hop is the hop that reaches it.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_function_active, call, call_signed_by, router_on, Answer,
};

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `GetFunctionRecursionConfig` is bound (`GET
/// /2024-08-31/functions/{FunctionName}/recursion-config`).
const RECURSION_CONFIG_URI: &str = "/2024-08-31/functions";

/// The execution role the function of this suite runs as.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime it runs, and the handler its package ships at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The request header a tracing header arrives on, as X-Ray spells it — which is how a row
/// names the CHAIN its invocations belong to.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// The `RecursiveLoop` a function reads before anyone sets one, which is the value that has
/// Lambda stop a loop it detects (`PutFunctionRecursionConfig$RecursiveLoop`).
const TERMINATE: &str = "Terminate";

/// The depth AWS publishes for the guardrail: one request chain reaching this many invocations
/// of one function is one Lambda has detected a recursive loop in.
const PUBLISHED_DEPTH: u32 = 16;

/// The wire code and the sentence an invocation the guardrail stopped is refused with
/// (`smithy_query(query="shape", shape="RecursiveInvocationException")`: a client error at HTTP
/// 400; the sentence is fixed text with no variable part).
const STOPPED_CODE: &str = "RecursiveInvocationException";
/// See [`STOPPED_CODE`].
const STOPPED_MESSAGE: &str = "The invocation request exceeded maximum recursion depth.";

/// The handler of the chain: it invokes its OWN function at the next level and waits for the
/// answer, reporting the deepest level that ran and the refusal its own call was answered with
/// where it was answered one.
///
/// Nothing of the refusal is composed here: the code and the message are read off the error the
/// SDK raised for the answer this emulator gave, so what a row asserts came back over the wire.
const CHAIN_SOURCE: &str = r#"
import json

import boto3


def lambda_handler(event, context):
    level = event["level"]
    stop = event["stop"]
    if level >= stop:
        return {"deepest": level, "code": None, "message": None}
    client = boto3.client("lambda")
    try:
        answered = client.invoke(
            FunctionName=context.function_name,
            InvocationType="RequestResponse",
            Payload=json.dumps({"level": level + 1, "stop": stop}).encode(),
        )
    except Exception as error:
        reported = (getattr(error, "response", None) or {}).get("Error") or {}
        return {
            "deepest": level,
            "code": reported.get("Code") or type(error).__name__,
            "message": reported.get("Message") or str(error),
        }
    body = answered["Payload"].read().decode()
    if answered.get("FunctionError"):
        return {"deepest": level, "code": "FunctionError", "message": body[:300]}
    return json.loads(body)
"#;

/// Lambda alone, on its own engine: everything this suite drives is this service's own.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    router_on(&engine)
}

/// Create the function `name` running the chain's handler, and wait out the provisioning window
/// the create documents.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            // Far above what a level of the chain takes, so nothing a row asserts is decided by
            // how fast this host happens to be running.
            "Timeout": 120,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(CHAIN_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// A tracing header naming one chain, in the form X-Ray documents (`Root=1-<8 hex>-<24 hex>`)
/// — `tag` distinguishes one row's chain from another's inside the id's random part.
fn chain_header(tag: u32) -> String {
    format!("Root=1-5759e988-bd862e3fe1be46a99427{tag:04};Sampled=1")
}

/// One SYNCHRONOUS invocation of `name`, as part of the chain `header` names, running the
/// chain's levels up to `stop` from `level`.
async fn invoke_in_chain(
    router: &MultiServiceRouter,
    name: &str,
    header: &str,
    level: u32,
    stop: u32,
) -> Answer {
    call_signed_by(
        router,
        None,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        &json!({ "level": level, "stop": stop }),
        &[(TRACE_HEADER, header)],
    )
    .await
}

/// What one row expects of the invocation it makes.
struct Expected {
    /// The deepest level of the chain that RAN.
    deepest: u32,
    /// The refusal the handler's own call was answered with, and `None` for a row whose call
    /// was served.
    refusal: Option<(&'static str, &'static str)>,
}

/// RULE: a handler whose own invocation of its function is stopped by the guardrail reads the
/// modelled refusal and its sentence, and the stopped invocation never runs — while the same
/// call inside a chain that has not reached the published depth is served.
#[tokio::test]
async fn a_handler_reads_the_guardrails_refusal_of_its_own_invocation() {
    const FUNCTION: &str = "recursion-depth-handler";

    let router = router();
    given_function(&router, "the chain's function", FUNCTION).await;

    // The configuration the guardrail reads is the one a new function carries, which is what
    // makes a loop it detects one Lambda stops.
    let configured = call(
        &router,
        "GET",
        &format!("{RECURSION_CONFIG_URI}/{FUNCTION}/recursion-config"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        (configured.status, configured.string("RecursiveLoop")),
        (200, Some(TERMINATE.to_string())),
        "a new function must read {TERMINATE}, got {} {}",
        configured.status,
        configured.text()
    );

    // How deep the chain a row's own invocation belongs to already is when that invocation
    // arrives. The chain's own levels are counted on top of it: the invocation this row makes
    // is one hop, and the call its handler makes is the next.
    //
    // (case, hops of the chain already made, the level the handler stops at, what it comes to)
    let rows: [(&str, u32, u32, Expected); 3] = [
        (
            "a chain the handler's own call is well inside",
            0,
            3,
            Expected {
                deepest: 3,
                refusal: None,
            },
        ),
        (
            "a chain whose next hop is the one that reaches the published depth",
            PUBLISHED_DEPTH - 2,
            3,
            Expected {
                deepest: 1,
                refusal: Some((STOPPED_CODE, STOPPED_MESSAGE)),
            },
        ),
        (
            "a chain one hop short of that, so the handler's own call is served",
            PUBLISHED_DEPTH - 3,
            2,
            Expected {
                deepest: 2,
                refusal: None,
            },
        ),
    ];

    for (index, (case, already, stop, expected)) in rows.into_iter().enumerate() {
        let header = chain_header(u32::try_from(index).unwrap_or_default());
        // The hops the chain has already made, each a served invocation of this same function
        // that invokes nothing itself — so what they move is the depth the chain is at and
        // nothing else.
        for hop in 0..already {
            let primed = invoke_in_chain(&router, FUNCTION, &header, 1, 1).await;
            assert_eq!(
                (primed.status, primed.header("x-amz-function-error")),
                (200, None),
                "case {case:?}: hop {hop} of the chain must be served, got {} {}",
                primed.status,
                primed.text()
            );
        }
        let answered = invoke_in_chain(&router, FUNCTION, &header, 1, stop).await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the invocation this row makes must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let document = answered.json();
        let read = |member: &str| -> Option<String> {
            document
                .get(member)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let deepest = u32::try_from(
            document
                .get("deepest")
                .and_then(Value::as_u64)
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(
            deepest, expected.deepest,
            "case {case:?}: expected level {} to be the deepest that ran, got {}",
            expected.deepest,
            answered.text()
        );
        assert_eq!(
            (read("code"), read("message")),
            (
                expected.refusal.map(|(code, _)| code.to_string()),
                expected.refusal.map(|(_, message)| message.to_string()),
            ),
            "case {case:?}: expected the handler's own call answered {:?}, got {}",
            expected.refusal,
            answered.text()
        );
    }
}
